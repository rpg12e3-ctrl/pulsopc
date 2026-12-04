//! Cópia das preferências (exportar/importar e OneDrive), arquivo de diagnóstico local,
//! modo seguro automático depois de um lote de ajustes, limpeza do Histórico e resumo semanal.
//!
//! Nada aqui envia dados para lugar nenhum: tudo fica em arquivos no próprio PC (ou na pasta
//! do OneDrive que a própria pessoa já sincroniza).

use crate::engine::{self, HistEntry, Store};
use crate::sys;
use crate::tweaks::Root;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Versão do formato de exportação. Arquivos de outra versão são recusados.
pub const EXPORT_VERSION: u32 = 1;
/// Tamanho máximo aceito para um arquivo importado (bem acima de qualquer exportação real).
const MAX_IMPORT_BYTES: u64 = 256 * 1024;
/// Limites das listas importadas.
const MAX_GAMES: usize = 200;
const MAX_CLOSE: usize = 100;
const MAX_TWEAKS: usize = 400;

// ---------------------------------------------------------------- caminhos e gravação

/// %APPDATA%\PulsoPC (mesma pasta do state.json; o caminho é refeito aqui porque o de
/// engine.rs é privado).
fn app_dir() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    base.join("PulsoPC")
}

fn safemode_path() -> PathBuf {
    app_dir().join("safemode.json")
}

/// Grava sem deixar arquivo pela metade: escreve num temporário ao lado e troca de uma vez.
fn write_atomic(p: &Path, text: &str) -> Result<(), String> {
    use std::io::Write;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("Não foi possível criar a pasta {}: {}", d.display(), e))?;
    }
    let mut tmp_name = p.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(".tmp");
    let tmp = p.with_file_name(tmp_name);
    let res = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, p)
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Não foi possível salvar {}: {}", p.display(), e));
    }
    Ok(())
}

fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

// ---------------------------------------------------------------- exportar / importar

/// Formato do arquivo exportado. Só preferências da pessoa: nunca as cópias de desfazer
/// (`backups`), o Histórico, DNS/plano de energia antigos ou qualquer coisa deste PC.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct ExportFile {
    pulsopc_export: u32,
    app_version: String,
    profile: Option<String>,
    game_boost: Option<bool>,
    custom_games: Vec<String>,
    boost_close: Vec<String>,
    auto_free_memory: Option<bool>,
    auto_free_threshold: Option<u32>,
    style: Option<String>,
    dark: Option<bool>,
    fx: Option<bool>,
    color_primary: Option<[u8; 3]>,
    color_accent2: Option<[u8; 3]>,
    tray_on_close: Option<bool>,
    weekly_clean: Option<bool>,
    auto_profile: Option<bool>,
    /// Ids dos ajustes que estavam aplicados (só os nomes, sem valores).
    tweaks: Vec<String>,
}

/// Preferências lidas e já conferidas de um arquivo exportado.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ImportedSettings {
    pub profile: Option<String>,
    pub game_boost: Option<bool>,
    pub custom_games: Vec<String>,
    pub boost_close: Vec<String>,
    pub auto_free_memory: Option<bool>,
    pub auto_free_threshold: Option<u32>,
    pub style: Option<String>,
    pub dark: Option<bool>,
    pub fx: Option<bool>,
    pub color_primary: Option<[u8; 3]>,
    pub color_accent2: Option<[u8; 3]>,
    pub tray_on_close: Option<bool>,
    pub weekly_clean: Option<bool>,
    pub auto_profile: Option<bool>,
    /// Ajustes que estavam aplicados e existem nesta versão. Reaplicar fica com quem chamou.
    pub tweaks: Vec<&'static str>,
    /// Itens ignorados (nome inválido, ajuste que não existe mais...), para mostrar à pessoa.
    pub skipped: Vec<String>,
}

fn to_export(store: &Store) -> ExportFile {
    let mut tweaks: Vec<String> = store.backups.keys().cloned().collect();
    tweaks.sort();
    ExportFile {
        pulsopc_export: EXPORT_VERSION,
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        profile: store.profile.clone(),
        game_boost: Some(store.game_boost),
        custom_games: store.custom_games.clone(),
        boost_close: store.boost_close.clone(),
        auto_free_memory: Some(store.auto_free_memory),
        auto_free_threshold: Some(store.auto_free_threshold),
        style: store.style.clone(),
        dark: store.dark,
        fx: store.fx,
        color_primary: store.color_primary,
        color_accent2: store.color_accent2,
        tray_on_close: store.tray_on_close,
        weekly_clean: store.weekly_clean,
        auto_profile: store.auto_profile,
        tweaks,
    }
}

fn export_text(store: &Store) -> Result<String, String> {
    serde_json::to_string_pretty(&to_export(store)).map_err(|e| format!("Não foi possível montar a exportação: {}", e))
}

/// Exporta as preferências para `path` (JSON). Não inclui valores de desfazer nem Histórico.
pub fn export_settings(store: &Store, path: &Path) -> Result<(), String> {
    write_atomic(path, &export_text(store)?)
}

/// Nome de programa aceitável: só o nome do .exe, sem pasta, aspas ou caracteres de comando.
fn valid_exe(name: &str) -> bool {
    (5..=64).contains(&name.len())
        && name.ends_with(".exe")
        && !name.starts_with(['.', ' '])
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | ' ' | '+' | '(' | ')'))
}

/// Confere e normaliza uma lista de .exe (minúsculas, sem repetidos).
fn clean_exes(list: &[String], max: usize, what: &str, blocked: &dyn Fn(&str) -> bool, skipped: &mut Vec<String>) -> Result<Vec<String>, String> {
    if list.len() > max {
        return Err(format!("A lista de {} tem {} itens (o máximo é {}).", what, list.len(), max));
    }
    let mut out: Vec<String> = Vec::new();
    for raw in list {
        let n = raw.trim().to_lowercase();
        if !valid_exe(&n) || blocked(&n) {
            skipped.push(format!("{}: \"{}\" ignorado", what, raw.chars().take(40).collect::<String>()));
        } else if !out.contains(&n) {
            out.push(n);
        }
    }
    Ok(out)
}

/// Confere o conteúdo já lido de um arquivo exportado.
fn parse_import(text: &str) -> Result<ImportedSettings, String> {
    let f: ExportFile = serde_json::from_str(text).map_err(|_| "O arquivo não é uma exportação válida do PulsoPC.".to_string())?;
    if f.pulsopc_export != EXPORT_VERSION {
        return Err(if f.pulsopc_export == 0 {
            "O arquivo não é uma exportação do PulsoPC.".into()
        } else {
            format!("Este arquivo é de uma versão de exportação desconhecida ({}).", f.pulsopc_export)
        });
    }
    let mut skipped = Vec::new();
    let custom_games = clean_exes(&f.custom_games, MAX_GAMES, "jogos", &|_| false, &mut skipped)?;
    let boost_close = clean_exes(
        &f.boost_close,
        MAX_CLOSE,
        "programas fechados no Game Boost",
        &|n| crate::boost::NEVER_TOUCH.contains(&n) || crate::pages_data::is_protected(n),
        &mut skipped,
    )?;
    if f.tweaks.len() > MAX_TWEAKS {
        return Err(format!("A lista de ajustes tem {} itens (o máximo é {}).", f.tweaks.len(), MAX_TWEAKS));
    }
    let mut tweaks: Vec<&'static str> = Vec::new();
    for id in &f.tweaks {
        match crate::tweaks::find(id) {
            Some(t) if !crate::tweaks::is_retired(t.id) => {
                if !tweaks.contains(&t.id) {
                    tweaks.push(t.id);
                }
            }
            _ => skipped.push(format!("ajuste \"{}\" não existe nesta versão", id.chars().take(40).collect::<String>())),
        }
    }
    let profile = match f.profile.as_deref() {
        None => None,
        Some(p @ ("balanced" | "gaming" | "battery")) => Some(p.to_string()),
        Some(_) => {
            skipped.push("perfil desconhecido ignorado".into());
            None
        }
    };
    let style = match f.style.as_deref() {
        None => None,
        Some(s @ ("cyber" | "dark" | "light")) => Some(s.to_string()),
        Some(_) => {
            skipped.push("estilo visual desconhecido ignorado".into());
            None
        }
    };
    Ok(ImportedSettings {
        profile,
        game_boost: f.game_boost,
        custom_games,
        boost_close,
        auto_free_memory: f.auto_free_memory,
        // Mesma faixa do controle na interface.
        auto_free_threshold: f.auto_free_threshold.map(|v| v.clamp(60, 95)),
        style,
        dark: f.dark,
        fx: f.fx,
        color_primary: f.color_primary,
        color_accent2: f.color_accent2,
        tray_on_close: f.tray_on_close,
        weekly_clean: f.weekly_clean,
        auto_profile: f.auto_profile,
        tweaks,
        skipped,
    })
}

/// Lê e confere um arquivo exportado. Recusa versão desconhecida, arquivo grande demais ou
/// listas longas demais; nomes inválidos e ajustes inexistentes são ignorados (ver `skipped`).
pub fn import_settings(path: &Path) -> Result<ImportedSettings, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Não foi possível abrir {}: {}", path.display(), e))?;
    if meta.len() > MAX_IMPORT_BYTES {
        return Err("O arquivo é grande demais para ser uma exportação do PulsoPC.".into());
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("Não foi possível ler {}: {}", path.display(), e))?;
    parse_import(text.trim_start_matches('\u{feff}'))
}

/// Aplica só as preferências importadas. Os ajustes (`s.tweaks`) NÃO são aplicados aqui.
/// Quem chama deve salvar o estado depois.
pub fn apply_imported(store: &mut Store, s: &ImportedSettings) {
    if s.profile.is_some() {
        store.profile = s.profile.clone();
    }
    if let Some(v) = s.game_boost {
        store.game_boost = v;
    }
    store.custom_games = s.custom_games.clone();
    store.boost_close = s.boost_close.clone();
    if let Some(v) = s.auto_free_memory {
        store.auto_free_memory = v;
    }
    if let Some(v) = s.auto_free_threshold {
        store.auto_free_threshold = v;
    }
    if s.style.is_some() {
        store.style = s.style.clone();
    }
    if s.dark.is_some() {
        store.dark = s.dark;
    }
    if s.fx.is_some() {
        store.fx = s.fx;
    }
    if s.color_primary.is_some() {
        store.color_primary = s.color_primary;
    }
    if s.color_accent2.is_some() {
        store.color_accent2 = s.color_accent2;
    }
    if s.tray_on_close.is_some() {
        store.tray_on_close = s.tray_on_close;
    }
    if s.weekly_clean.is_some() {
        store.weekly_clean = s.weekly_clean;
    }
    if s.auto_profile.is_some() {
        store.auto_profile = s.auto_profile;
    }
}

// ---------------------------------------------------------------- OneDrive

/// Pasta do OneDrive da pessoa (variável `OneDrive` ou `OneDriveConsumer`), se existir.
pub fn onedrive_dir() -> Option<PathBuf> {
    ["OneDrive", "OneDriveConsumer"]
        .iter()
        .filter_map(std::env::var_os)
        .map(PathBuf::from)
        .find(|p| !p.as_os_str().is_empty() && p.is_dir())
}

/// Grava a mesma exportação em `<OneDrive>\PulsoPC\pulsopc-config.json`.
pub fn backup_to_onedrive(store: &Store) -> Result<PathBuf, String> {
    let dir = onedrive_dir().ok_or_else(|| "O OneDrive não foi encontrado neste PC.".to_string())?;
    let p = dir.join("PulsoPC").join("pulsopc-config.json");
    export_settings(store, &p)?;
    Ok(p)
}

// ---------------------------------------------------------------- diagnóstico

/// Troca, sem diferenciar maiúsculas de minúsculas (ASCII), cada ocorrência de `needle`.
fn replace_ci(text: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() {
        return text.to_string();
    }
    let (t, n) = (text.as_bytes(), needle.as_bytes());
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let mut last = 0;
    while i + n.len() <= t.len() {
        if text.is_char_boundary(i) && text.is_char_boundary(i + n.len()) && t[i..i + n.len()].eq_ignore_ascii_case(n) {
            out.push_str(&text[last..i]);
            out.push_str(with);
            i += n.len();
            last = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&text[last..]);
    out
}

/// Troca palavras com cara de e-mail (algo@algo.algo) por `<email>`.
fn scrub_emails(text: &str) -> String {
    fn flush(w: &mut String, out: &mut String) {
        let core = w.trim_end_matches(['.', ':', '!', '?']);
        let looks = core.split_once('@').is_some_and(|(a, b)| !a.is_empty() && b.contains('.') && !b.starts_with('.'));
        if looks {
            let tail = w[core.len()..].to_string();
            out.push_str("<email>");
            out.push_str(&tail);
        } else {
            out.push_str(w);
        }
        w.clear();
    }
    let mut out = String::with_capacity(text.len());
    let mut word = String::new();
    for c in text.chars() {
        if c.is_whitespace() || matches!(c, '"' | '\'' | '<' | '>' | '(' | ')' | ',' | ';') {
            flush(&mut word, &mut out);
            out.push(c);
        } else {
            word.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

/// Privacidade do diagnóstico: troca a pasta do perfil e o nome de usuário por `<usuario>`,
/// o nome do computador por `<computador>` e e-mails por `<email>`. Nomes curtos demais
/// (menos de 3 letras) não são trocados soltos para não estragar o texto, mas a pasta do
/// perfil inteira sempre é.
fn scrub(text: &str, profile_dir: Option<&str>, user: Option<&str>, computer: Option<&str>) -> String {
    // E-mails primeiro: depois da troca do nome, "maria@x.com" já não pareceria um e-mail.
    let mut t = scrub_emails(text);
    if let Some(p) = profile_dir.map(|p| p.trim_end_matches(['\\', '/'])).filter(|p| p.len() >= 3) {
        t = replace_ci(&t, p, "<usuario>");
        t = replace_ci(&t, &p.replace('\\', "/"), "<usuario>");
    }
    // O nome do computador antes do usuário: ele costuma conter o nome da pessoa.
    if let Some(c) = computer.filter(|c| c.len() >= 3) {
        t = replace_ci(&t, c, "<computador>");
    }
    if let Some(u) = user.filter(|u| u.len() >= 3) {
        t = replace_ci(&t, u, "<usuario>");
    }
    t
}

/// "dd/mm/aaaa HH:MM" → "aaaa-mm-dd_HHMM" (para nome de arquivo).
fn file_stamp(now_text: &str) -> String {
    match parse_time(now_text) {
        Some((y, mo, d, h, mi)) => format!("{:04}-{:02}-{:02}_{:02}{:02}", y, mo, d, h, mi),
        None => unix_now().to_string(),
    }
}

/// Área de Trabalho real (pode estar redirecionada para o OneDrive); senão, a pasta temporária.
fn desktop_dir() -> PathBuf {
    if let Some(engine::RegPrev::Str(s)) = sys::reg_read(Root::Cu, r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders", "Desktop") {
        let p = PathBuf::from(s.trim());
        if p.is_dir() {
            return p;
        }
    }
    if let Some(up) = std::env::var_os("USERPROFILE") {
        let p = PathBuf::from(up).join("Desktop");
        if p.is_dir() {
            return p;
        }
    }
    std::env::temp_dir()
}

fn windows_build() -> String {
    let key = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion";
    let text = |name: &str| match sys::reg_read(Root::Lm, key, name) {
        Some(engine::RegPrev::Str(s)) => Some(s.trim().to_string()),
        Some(engine::RegPrev::Dword(d)) => Some(d.to_string()),
        _ => None,
    };
    let mut s = format!("build {}", text("CurrentBuildNumber").unwrap_or_else(|| "desconhecido".into()));
    if let Some(ubr) = text("UBR") {
        s.push('.');
        s.push_str(&ubr);
    }
    if let Some(v) = text("DisplayVersion") {
        s.push_str(&format!(" ({})", v));
    }
    s
}

fn status_text(st: engine::Status) -> &'static str {
    match st {
        engine::Status::Unknown => "desconhecido",
        engine::Status::Applied => "aplicado",
        engine::Status::Partial => "parcial",
        engine::Status::NotApplied => "não aplicado (desfeito por fora)",
        engine::Status::Unsupported => "não suportado neste PC",
        engine::Status::NeedsAdmin => "precisa de administrador para conferir",
    }
}

/// Monta o texto do diagnóstico (antes da limpeza de privacidade).
fn diagnostic_text(store: &Store, extra: &[String]) -> String {
    let mut l: Vec<String> = Vec::new();
    l.push("PulsoPC — arquivo de diagnóstico".into());
    l.push("Gerado só neste PC; nada foi enviado. Nome de usuário, pasta do perfil, nome do computador e e-mails foram trocados por marcadores.".into());
    l.push(String::new());
    l.push(format!("Versão do app: {}", env!("CARGO_PKG_VERSION")));
    l.push(format!("Windows: {}", windows_build()));
    l.push(format!("Hardware: {}", crate::profile::hw().summary()));
    l.push(format!("Administrador: {}", if sys::is_admin() { "sim" } else { "não" }));
    l.push(format!("Gerado em: {}", sys::now_text()));
    l.push(String::new());
    let mut ids: Vec<&String> = store.backups.keys().collect();
    ids.sort();
    l.push(format!("Ajustes aplicados pelo app ({}):", ids.len()));
    for id in ids {
        match crate::tweaks::find(id) {
            Some(t) => l.push(format!("  {} — {}", t.id, status_text(engine::status(t)))),
            None => l.push(format!("  {} — não existe nesta versão", id)),
        }
    }
    l.push(String::new());
    let start = store.history.len().saturating_sub(100);
    l.push(format!("Histórico (últimos {}):", store.history.len() - start));
    for h in &store.history[start..] {
        l.push(format!("  {} — {}{}", h.time, h.what, if h.undone { " [desfeito]" } else { "" }));
    }
    if !extra.is_empty() {
        l.push(String::new());
        l.push("Informações adicionais:".into());
        for e in extra {
            l.push(format!("  {}", e));
        }
    }
    l.join("\r\n") + "\r\n"
}

/// Grava `PulsoPC-diagnostico-<data>.txt` na Área de Trabalho (ou na pasta temporária).
/// Privacidade: o arquivo é só local, nada é enviado. Antes de gravar, o texto inteiro passa
/// por `scrub`: a pasta do perfil (USERPROFILE) e o nome de usuário (USERNAME) viram
/// `<usuario>`, o nome do computador (COMPUTERNAME) vira `<computador>` e e-mails viram
/// `<email>`. O nome do computador e o e-mail da conta nunca são coletados.
pub fn write_diagnostic(store: &Store, extra: &[String]) -> Result<PathBuf, String> {
    let text = diagnostic_text(store, extra);
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
    let clean = scrub(&text, env("USERPROFILE").as_deref(), env("USERNAME").as_deref(), env("COMPUTERNAME").as_deref());
    let p = desktop_dir().join(format!("PulsoPC-diagnostico-{}.txt", file_stamp(&sys::now_text())));
    write_atomic(&p, &clean)?;
    Ok(p)
}

// ---------------------------------------------------------------- modo seguro automático

/// Lote de ajustes recém-aplicado, vigiado até o Windows provar que inicia bem.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct SafeBatch {
    pub ids: Vec<String>,
    /// Segundos Unix de quando o lote foi aplicado.
    pub applied_at: u64,
    /// Quantas inicializações novas já foram vistas desde então.
    pub boots_checked: u32,
    /// Hora (segundos Unix) da última inicialização vista.
    pub last_boot: u64,
}

/// Depois de 14 dias sem problema, o lote deixa de ser vigiado de qualquer jeito.
const SAFE_MAX_AGE: u64 = 14 * 86_400;
/// Eventos 41 e 6008 da mesma queda saem juntos, com poucos minutos de diferença: contam como uma.
const INCIDENT_GAP: u64 = 600;
/// Variação aceita na hora de inicialização (ela é calculada e pode oscilar alguns segundos).
const BOOT_JITTER: u64 = 120;

fn read_batch() -> Result<Option<SafeBatch>, ()> {
    match std::fs::read_to_string(safemode_path()) {
        Ok(t) => serde_json::from_str::<SafeBatch>(&t).map(Some).map_err(|_| ()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(()),
    }
}

fn write_batch(b: &SafeBatch) -> Result<(), String> {
    let t = serde_json::to_string_pretty(b).map_err(|e| e.to_string())?;
    write_atomic(&safemode_path(), &t)
}

/// Registra um lote recém-aplicado. Se já havia um vigiado, junta os dois e mantém a hora
/// do mais antigo (as quedas depois dele continuam contando).
pub fn arm(ids: &[&str]) {
    if ids.is_empty() {
        return;
    }
    let mut b = match read_batch() {
        Ok(Some(b)) if !b.ids.is_empty() => b,
        _ => SafeBatch { applied_at: unix_now(), ..Default::default() },
    };
    for id in ids {
        if !b.ids.iter().any(|x| x == id) {
            b.ids.push((*id).to_string());
        }
    }
    b.boots_checked = 0;
    b.last_boot = sysinfo::System::boot_time();
    let _ = write_batch(&b);
}

/// Para de vigiar (apaga o arquivo).
pub fn disarm() {
    let _ = std::fs::remove_file(safemode_path());
}

/// Lê a saída do PowerShell: um número (segundos Unix) por linha; o resto é ignorado.
fn parse_event_times(out: &str) -> Vec<u64> {
    out.lines().filter_map(|l| l.trim().parse::<u64>().ok()).collect()
}

/// Quantas quedas diferentes houve depois de `applied_at` (eventos a menos de
/// `INCIDENT_GAP` segundos um do outro são a mesma queda).
fn crash_incidents(times: &[u64], applied_at: u64) -> usize {
    let mut t: Vec<u64> = times.iter().copied().filter(|&x| x > applied_at).collect();
    t.sort_unstable();
    let mut n = 0;
    let mut last: Option<u64> = None;
    for x in t {
        if last.is_none_or(|l| x - l > INCIDENT_GAP) {
            n += 1;
        }
        last = Some(x);
    }
    n
}

#[derive(Debug, PartialEq)]
enum SafeAction {
    /// Desfazer o lote.
    Revert,
    /// Parar de vigiar.
    Disarm,
    /// Continuar vigiando (com o estado atualizado).
    Keep(SafeBatch),
}

/// Decisão pura. `incidents` é `None` quando o registro de eventos não pôde ser lido.
fn decide(b: &SafeBatch, incidents: Option<usize>, boot: u64, now: u64) -> SafeAction {
    if b.ids.is_empty() {
        return SafeAction::Disarm;
    }
    if incidents.is_some_and(|n| n >= 2) {
        return SafeAction::Revert;
    }
    if now.saturating_sub(b.applied_at) > SAFE_MAX_AGE {
        return SafeAction::Disarm;
    }
    let mut nb = b.clone();
    if boot != 0 {
        if nb.last_boot == 0 {
            nb.last_boot = boot;
        } else if boot.abs_diff(nb.last_boot) > BOOT_JITTER {
            nb.boots_checked = nb.boots_checked.saturating_add(1);
            nb.last_boot = boot;
        }
    }
    // Duas inicializações sem queda (cada queda conhecida "gasta" uma inicialização).
    if let Some(n) = incidents {
        if nb.boots_checked as usize >= 2 + n {
            return SafeAction::Disarm;
        }
    }
    SafeAction::Keep(nb)
}

/// Horários (segundos Unix) dos eventos 41 (Kernel-Power) e 6008 depois de `since`.
fn query_crash_events(since: u64) -> Result<Vec<u64>, String> {
    let script = format!(
        "$s=[DateTimeOffset]::FromUnixTimeSeconds({}).LocalDateTime; \
         Get-WinEvent -FilterHashtable @{{LogName='System'; Id=41,6008; StartTime=$s}} -ErrorAction SilentlyContinue | \
         ForEach-Object {{ ([DateTimeOffset]$_.TimeCreated).ToUnixTimeSeconds() }}; exit 0",
        since
    );
    sys::ps_timeout(&script, std::time::Duration::from_secs(60)).map(|o| parse_event_times(&o))
}

/// Chamar uma vez ao abrir o app. Se o Windows caiu 2 vezes ou mais depois do último lote de
/// ajustes, desfaz o lote e devolve uma mensagem para mostrar. Nunca entra em pânico;
/// arquivo danificado = para de vigiar.
pub fn check_on_start(store: &Mutex<Store>) -> Option<String> {
    let b = match read_batch() {
        Ok(Some(b)) => b,
        Ok(None) => return None,
        Err(()) => {
            disarm();
            return None;
        }
    };
    let incidents = if b.ids.is_empty() { Some(0) } else { query_crash_events(b.applied_at).ok().map(|t| crash_incidents(&t, b.applied_at)) };
    match decide(&b, incidents, sysinfo::System::boot_time(), unix_now()) {
        SafeAction::Disarm => {
            disarm();
            None
        }
        SafeAction::Keep(nb) => {
            if nb != b {
                let _ = write_batch(&nb);
            }
            None
        }
        SafeAction::Revert => Some(revert_batch(&b, incidents.unwrap_or(0), store)),
    }
}

fn lock_store(store: &Mutex<Store>) -> std::sync::MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn revert_batch(b: &SafeBatch, incidents: usize, store: &Mutex<Store>) -> String {
    let _g = engine::work_lock();
    let mut done = 0usize;
    let mut failed: Vec<String> = Vec::new();
    for id in &b.ids {
        let Some(t) = crate::tweaks::find(id) else { continue };
        // Já desfeito por outro caminho: nada a fazer.
        if !lock_store(store).backups.contains_key(t.id) {
            continue;
        }
        match engine::revert(t, store) {
            Ok(()) => done += 1,
            Err(_) => failed.push(t.id.to_string()),
        }
    }
    let msg = if failed.is_empty() {
        format!(
            "Modo seguro: o Windows desligou de forma inesperada {} vezes depois dos últimos ajustes. {} ajuste(s) daquele lote foram desfeitos por precaução.",
            incidents, done
        )
    } else {
        format!(
            "Modo seguro: o Windows desligou de forma inesperada {} vezes depois dos últimos ajustes. {} ajuste(s) foram desfeitos; {} não puderam ser desfeitos agora (abra o app como administrador para tentar de novo).",
            incidents,
            done,
            failed.len()
        )
    };
    {
        let mut s = lock_store(store);
        s.log(msg.clone(), None);
        s.save();
    }
    if failed.is_empty() {
        disarm();
    } else {
        // Continua vigiando só o que faltou: a próxima abertura tenta de novo.
        let _ = write_batch(&SafeBatch { ids: failed, ..b.clone() });
    }
    msg
}

// ---------------------------------------------------------------- Histórico

/// "dd/mm/aaaa HH:MM" → (ano, mês, dia, hora, minuto).
fn parse_time(t: &str) -> Option<(i64, u32, u32, u32, u32)> {
    let (date, time) = t.trim().split_once(' ')?;
    let mut d = date.split('/');
    let day: u32 = d.next()?.parse().ok()?;
    let month: u32 = d.next()?.parse().ok()?;
    let year: i64 = d.next()?.parse().ok()?;
    if d.next().is_some() {
        return None;
    }
    let (h, m) = time.trim().split_once(':')?;
    let (h, m): (u32, u32) = (h.parse().ok()?, m.parse().ok()?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || h > 23 || m > 59 || !(1970..=9999).contains(&year) {
        return None;
    }
    Some((year, month, day, h, m))
}

/// Dias desde 01/01/1970 (calendário civil).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m as i64 + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Minutos desde 1970 (hora local) de um texto "dd/mm/aaaa HH:MM".
fn text_minutes(t: &str) -> Option<i64> {
    let (y, mo, d, h, mi) = parse_time(t)?;
    Some(days_from_civil(y, mo, d) * 1440 + h as i64 * 60 + mi as i64)
}

/// Mantém só as entradas dos últimos `days` dias (as que não dá para ler ficam).
fn prune_entries(hist: &mut Vec<HistEntry>, now_text: &str, days: u64) {
    let Some(now) = text_minutes(now_text) else { return };
    let limit = (days.min(1_000_000) as i64) * 1440;
    hist.retain(|h| text_minutes(&h.time).is_none_or(|t| now - t <= limit));
}

/// Apaga do Histórico as entradas com mais de `days` dias. Quem chama salva o estado.
pub fn prune_history(store: &mut Store, days: u64) {
    prune_entries(&mut store.history, &sys::now_text(), days);
}

/// Resumo dos últimos 7 dias do Histórico, em linhas prontas para mostrar.
pub fn weekly_report(store: &Store, now_text: &str) -> Vec<String> {
    let Some(now) = text_minutes(now_text) else {
        return vec!["Não foi possível ler a data de hoje para montar o resumo.".into()];
    };
    let week: Vec<&HistEntry> = store
        .history
        .iter()
        .filter(|h| text_minutes(&h.time).is_some_and(|t| t <= now && now - t <= 7 * 1440))
        .collect();
    let count = |f: &dyn Fn(&str) -> bool| week.iter().filter(|h| f(&h.what)).count();
    let applied = count(&|w| w.starts_with("Aplicado:"));
    let undone = count(&|w| w.starts_with("Desfeito:"));
    let frees = count(&|w| w.starts_with("Liberação automática"));
    let games = count(&|w| w.starts_with("Sessão de jogo") || w.starts_with("Game Boost: sessão de"));
    let cleans = count(&|w| w.starts_with("Limpeza"));
    let reapplied = count(&|w| w.starts_with("Reaplicado"));
    if applied + undone + frees + games + cleans + reapplied == 0 {
        return vec!["Nenhuma atividade registrada nos últimos 7 dias.".into()];
    }
    let mut out = vec!["Resumo dos últimos 7 dias:".to_string()];
    let mut add = |n: usize, one: &str, many: &str| {
        if n > 0 {
            out.push(format!("{} {}", n, if n == 1 { one } else { many }));
        }
    };
    add(applied, "ajuste aplicado", "ajustes aplicados");
    add(undone, "ajuste desfeito", "ajustes desfeitos");
    add(reapplied, "ajuste reaplicado (o Windows tinha desfeito)", "ajustes reaplicados (o Windows tinha desfeito)");
    add(frees, "liberação automática de memória", "liberações automáticas de memória");
    add(games, "sessão de jogo", "sessões de jogo");
    add(cleans, "limpeza", "limpezas");
    out
}

// ---------------------------------------------------------------- testes

#[cfg(test)]
mod tests {
    use super::*;

    fn h(time: &str, what: &str) -> HistEntry {
        HistEntry { time: time.into(), what: what.into(), tweak: None, undone: false }
    }

    fn any_tweak_id() -> &'static str {
        crate::tweaks::TWEAKS.iter().find(|t| !crate::tweaks::is_retired(t.id)).map(|t| t.id).unwrap_or("")
    }

    fn tmp_file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("pulsopc-test-{}-{}", std::process::id(), name))
    }

    #[test]
    fn export_import_round_trip() {
        let id = any_tweak_id();
        assert!(!id.is_empty());
        let mut s = Store {
            profile: Some("gaming".into()),
            game_boost: true,
            custom_games: vec!["Jogo.exe".into(), "outro jogo.exe".into()],
            boost_close: vec!["chrome.exe".into()],
            auto_free_memory: true,
            auto_free_threshold: 80,
            style: Some("light".into()),
            fx: Some(false),
            color_primary: Some([1, 2, 3]),
            tray_on_close: Some(false),
            weekly_clean: Some(true),
            auto_profile: Some(false),
            ..Default::default()
        };
        s.backups.insert(id.to_string(), vec![engine::Prev::Cmd("segredo".into())]);
        s.backups.insert("nao-existe-mais".into(), vec![]);
        s.history.push(h("01/01/2026 10:00", "Aplicado: x"));
        let p = tmp_file("roundtrip.json");
        export_settings(&s, &p).expect("export");
        let text = std::fs::read_to_string(&p).unwrap_or_default();
        assert!(text.contains("\"pulsopc_export\": 1"));
        assert!(!text.contains("segredo"), "valores de desfazer nunca vão para a exportação");
        assert!(!text.contains("history"));
        let imp = import_settings(&p).expect("import");
        let _ = std::fs::remove_file(&p);
        assert_eq!(imp.profile.as_deref(), Some("gaming"));
        assert_eq!(imp.custom_games, vec!["jogo.exe".to_string(), "outro jogo.exe".to_string()]);
        assert_eq!(imp.boost_close, vec!["chrome.exe".to_string()]);
        assert_eq!(imp.tweaks, vec![id]);
        assert_eq!(imp.skipped.len(), 1);
        let mut t = Store::default();
        apply_imported(&mut t, &imp);
        assert!(t.game_boost && t.auto_free_memory);
        assert_eq!(t.auto_free_threshold, 80);
        assert_eq!(t.style.as_deref(), Some("light"));
        assert_eq!(t.color_primary, Some([1, 2, 3]));
        assert_eq!(t.tray_on_close, Some(false));
        assert!(t.backups.is_empty(), "importar não aplica ajustes");
    }

    #[test]
    fn import_rejects_bad_input() {
        assert!(parse_import("não é json").is_err());
        assert!(parse_import("{}").is_err());
        assert!(parse_import(r#"{"pulsopc_export": 2}"#).is_err());
        let many: Vec<String> = (0..MAX_GAMES + 1).map(|i| format!("\"j{}.exe\"", i)).collect();
        assert!(parse_import(&format!(r#"{{"pulsopc_export":1,"custom_games":[{}]}}"#, many.join(","))).is_err());
        let r = parse_import(
            r#"{"pulsopc_export":1,"custom_games":["..\\evil.exe","a;b.exe","ok.exe","x"],
               "boost_close":["discord.exe","lsass.exe"],"tweaks":["; rm -rf"],
               "profile":"turbo","style":"neon","auto_free_threshold":5}"#,
        )
        .expect("parse");
        assert_eq!(r.custom_games, vec!["ok.exe".to_string()]);
        assert!(r.boost_close.is_empty());
        assert!(r.tweaks.is_empty());
        assert_eq!(r.profile, None);
        assert_eq!(r.style, None);
        assert_eq!(r.auto_free_threshold, Some(60));
        assert_eq!(r.skipped.len(), 8);
    }

    #[test]
    fn time_parsing() {
        assert_eq!(days_from_civil(1970, 1, 1), 0);
        assert_eq!(days_from_civil(2000, 3, 1), 11_017);
        assert_eq!(text_minutes("02/01/1970 00:01"), Some(1441));
        assert_eq!(text_minutes("lixo"), None);
        assert_eq!(text_minutes("32/01/2026 10:00"), None);
        assert_eq!(file_stamp("03/12/2026 09:05"), "2026-12-03_0905");
    }

    #[test]
    fn prune_keeps_recent_and_unparsable() {
        let mut v = vec![
            h("01/10/2026 10:00", "velho"),
            h("25/11/2026 10:00", "recente"),
            h("data estranha", "ilegível"),
            h("03/12/2026 08:00", "hoje"),
        ];
        prune_entries(&mut v, "03/12/2026 10:00", 30);
        let w: Vec<&str> = v.iter().map(|e| e.what.as_str()).collect();
        assert_eq!(w, vec!["recente", "ilegível", "hoje"]);
        // Data de hoje ilegível: não apaga nada.
        prune_entries(&mut v, "???", 0);
        assert_eq!(v.len(), 3);
    }

    #[test]
    fn weekly_report_counts() {
        let s = Store {
            history: vec![
                h("20/11/2026 10:00", "Aplicado: antigo"),
                h("28/11/2026 10:00", "Aplicado: A"),
                h("29/11/2026 10:00", "Aplicado: B"),
                h("29/11/2026 11:00", "Desfeito: B"),
                h("30/11/2026 10:00", "Liberação automática (livre: 1 GB): 200 MB a mais"),
                h("01/12/2026 20:00", "Game Boost: sessão de jogo.exe começou"),
                h("02/12/2026 10:00", "Limpeza semanal automática: 1 GB"),
                h("02/12/2026 12:00", "Reaplicado sozinho (o Windows tinha desfeito): C"),
            ],
            ..Default::default()
        };
        let r = weekly_report(&s, "03/12/2026 10:00");
        assert_eq!(r[0], "Resumo dos últimos 7 dias:");
        assert!(r.contains(&"2 ajustes aplicados".to_string()));
        assert!(r.contains(&"1 ajuste desfeito".to_string()));
        assert!(r.contains(&"1 liberação automática de memória".to_string()));
        assert!(r.contains(&"1 sessão de jogo".to_string()));
        assert!(r.contains(&"1 limpeza".to_string()));
        assert!(r.iter().any(|l| l.starts_with("1 ajuste reaplicado")));
        assert_eq!(weekly_report(&Store::default(), "03/12/2026 10:00").len(), 1);
    }

    #[test]
    fn event_filter_and_incidents() {
        let t = parse_event_times("1000\r\n1100\r\nlixo\r\n 5000 \r\n9000\r\n");
        assert_eq!(t, vec![1000, 1100, 5000, 9000]);
        // Antes (ou na hora) do lote não conta; 41+6008 da mesma queda contam uma vez.
        assert_eq!(crash_incidents(&t, 1000), 3);
        assert_eq!(crash_incidents(&[2000, 2030, 2400], 1000), 1);
        assert_eq!(crash_incidents(&[500, 900], 1000), 0);
        assert_eq!(crash_incidents(&[], 0), 0);
    }

    #[test]
    fn safe_mode_decisions() {
        let b = SafeBatch { ids: vec!["x".into()], applied_at: 1_000, boots_checked: 0, last_boot: 900 };
        assert_eq!(decide(&b, Some(2), 900, 2_000), SafeAction::Revert);
        assert_eq!(decide(&SafeBatch::default(), Some(0), 900, 2_000), SafeAction::Disarm);
        // Mesma inicialização: só continua vigiando.
        assert_eq!(decide(&b, Some(0), 905, 2_000), SafeAction::Keep(b.clone()));
        // Nova inicialização limpa: conta uma.
        let SafeAction::Keep(b1) = decide(&b, Some(0), 5_000, 6_000) else { panic!("esperava Keep") };
        assert_eq!((b1.boots_checked, b1.last_boot), (1, 5_000));
        // Segunda inicialização limpa: para de vigiar.
        assert_eq!(decide(&b1, Some(0), 9_000, 10_000), SafeAction::Disarm);
        // Uma queda conhecida: precisa de mais uma inicialização limpa.
        assert!(matches!(decide(&b1, Some(1), 9_000, 10_000), SafeAction::Keep(_)));
        // Sem conseguir ler os eventos, não para de vigiar por inicializações.
        assert!(matches!(decide(&b1, None, 9_000, 10_000), SafeAction::Keep(_)));
        // Velho demais: para.
        assert_eq!(decide(&b, Some(0), 900, 1_000 + SAFE_MAX_AGE + 1), SafeAction::Disarm);
        // Arquivo danificado não desserializa (check_on_start então desarma).
        assert!(serde_json::from_str::<SafeBatch>("{lixo").is_err());
    }

    #[test]
    fn privacy_scrub() {
        let t = "Pasta C:\\Users\\Maria\\AppData e c:\\users\\maria\\x; usuário MARIA no PC-DA-MARIA, contato maria@exemplo.com.br.";
        let s = scrub(t, Some("C:\\Users\\Maria"), Some("Maria"), Some("PC-DA-MARIA"));
        assert!(!s.to_lowercase().contains("maria"), "{}", s);
        assert!(s.contains("<usuario>\\AppData"));
        assert!(s.contains("<computador>"));
        assert!(s.contains("<email>."));
        // Nome curto demais não é trocado solto.
        assert_eq!(scrub("ab abc", None, Some("ab"), None), "ab abc");
        assert_eq!(replace_ci("ÁéA a", "a", "_"), "Áé_ _");
    }
}
