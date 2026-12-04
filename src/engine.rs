//! Aplica, verifica e desfaz ajustes, guardando o estado anterior em disco.

use crate::sys;
use crate::tweaks::{Op, Root, Tweak, Val};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum RegPrev {
    Dword(u32),
    Str(String),
    Bin(Vec<u8>),
    /// Qualquer outro tipo (REG_EXPAND_SZ, REG_QWORD, REG_MULTI_SZ...): tipo e bytes exatos.
    Raw { vtype: u32, bytes: Vec<u8> },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum Prev {
    Reg(Option<RegPrev>),
    Svc(Option<u32>),
    Cmd(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistEntry {
    pub time: String,
    pub what: String,
    pub tweak: Option<String>,
    pub undone: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StartupBackup {
    pub root: String,
    pub name: String,
    pub command: String,
}

/// Resumo da última Otimização Rápida, mostrado no Dashboard como prova do que mudou.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LastRun {
    pub time: String,
    pub score_before: u32,
    pub score_after: Option<u32>,
    pub applied: Vec<String>,
    pub failed: Vec<String>,
    pub ram_used_before: u64,
    pub ram_used_after: u64,
    pub ram_freed: u64,
    /// Por que a memória não foi liberada (quando não foi).
    pub memory_note: String,
    pub cleanup: u64,
    pub plan: String,
    pub restore: String,
    pub reboot: usize,
    pub logon: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub backups: HashMap<String, Vec<Prev>>,
    pub history: Vec<HistEntry>,
    pub custom_games: Vec<String>,
    pub game_boost: bool,
    /// Medições reais (as 20 mais recentes).
    pub bench: Vec<crate::bench::BenchResult>,
    /// Hora (segundos Unix) do último "Otimizar tudo" que ainda espera a medição "depois",
    /// feita sozinha depois do próximo reinício.
    pub bench_after_pending: Option<u64>,
    /// Programas (nome do .exe) que o Game Boost fecha quando um jogo abre.
    pub boost_close: Vec<String>,
    /// O que o Game Boost ainda precisa desfazer (serviços e plano de energia).
    pub boost_restore: Option<crate::boost::BoostRestore>,
    pub disabled_startup: Vec<StartupBackup>,
    /// Itens de inicialização que abrem atrasados por uma tarefa agendada (\PulsoPC\Atrasado - nome).
    pub delayed_startup: Vec<StartupBackup>,
    /// O que mais limitou o desempenho na última sessão de jogo ("Cpu", "Ram", "Vram", "Disk", "Gpu").
    pub last_bottleneck: Option<String>,
    /// Um jogo já foi visto rodando de um HD.
    pub game_on_hdd: bool,
    /// Notebook: troca sozinho para Jogos na tomada e Bateria fora dela (padrão: ligado).
    pub auto_profile: Option<bool>,
    /// Limpeza automática semanal dos temporários (padrão: ligada).
    pub weekly_clean: Option<bool>,
    /// Segundos Unix da última limpeza automática.
    pub last_weekly_clean: Option<u64>,
    pub dark: Option<bool>,
    /// Estilo visual: "cyber", "dark" ou "light".
    pub style: Option<String>,
    /// Efeitos animados do modo Cyber (glitch, scanlines, grade).
    pub fx: Option<bool>,
    /// Escala do texto e da interface (0.9 a 1.3). Padrão 1.0.
    pub ui_scale: Option<f32>,
    /// Cores escolhidas pela pessoa (destaque principal e secundário).
    pub color_primary: Option<[u8; 3]>,
    pub color_accent2: Option<[u8; 3]>,
    pub last_run: Option<LastRun>,
    /// Já pedimos o modo administrador na primeira execução.
    pub asked_admin: bool,
    /// A mensagem de boas-vindas já foi fechada.
    pub welcome_seen: bool,
    /// Dia (dd/mm/aaaa) do último ponto de restauração automático.
    pub last_restore_day: Option<String>,
    /// Fechar a janela deixa o app na bandeja (padrão: sim).
    pub tray_on_close: Option<bool>,
    pub tray_hint_shown: bool,
    /// Não é mais usado: o repositório das versões é fixo no build (ver update.rs).
    /// Fica aqui só para ler arquivos antigos sem erro.
    pub update_repo: Option<String>,
    /// Última checagem de versão (segundos desde 1970).
    pub last_update_check: u64,
    pub skip_version: Option<String>,
    /// Perfil do "Otimizar tudo": "balanced", "gaming" ou "battery".
    pub profile: Option<String>,
    pub auto_free_memory: bool,
    pub auto_free_threshold: u32,
    /// Plano de energia ativo antes do primeiro "Otimizar tudo" (GUID), para o "Desfazer tudo".
    pub prev_power_plan: Option<String>,
    /// DNS de cada placa antes da primeira troca pelo app (None = o app não trocou o DNS).
    pub dns_backup: Option<Vec<sys::DnsBackup>>,
}

fn store_path() -> PathBuf {
    let base = std::env::var("APPDATA").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    base.join("PulsoPC").join("state.json")
}

/// GUID de plano de energia (só hexadecimal e hífens, 36 caracteres).
pub fn valid_guid(g: &str) -> bool {
    g.len() == 36
        && g.char_indices().all(|(i, c)| if matches!(i, 8 | 13 | 18 | 23) { c == '-' } else { c.is_ascii_hexdigit() })
}

/// Lê o estado de um arquivo; se ele estiver corrompido, usa a cópia `.bak` da gravação anterior.
fn load_from(p: &std::path::Path) -> (Store, bool) {
    let parse = |p: &std::path::Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Store>(&t).ok());
    if let Some(s) = parse(p) {
        return (s, false);
    }
    let bak = p.with_extension("json.bak");
    match parse(&bak) {
        Some(s) => (s, p.exists()),
        None => {
            // Nenhum dos dois abre: guarda o arquivo de lado em vez de deixar o próximo
            // salvamento apagar o histórico e as cópias de desfazer sem ninguém saber.
            if p.exists() {
                let _ = std::fs::rename(p, p.with_extension("json.corrupt"));
                set_save_error(format!("O arquivo de estado não pôde ser lido e foi guardado como {}.", p.with_extension("json.corrupt").display()));
            }
            (Store::default(), false)
        }
    }
}

/// Uma mudança no sistema por vez: dois cliques rápidos não aplicam o mesmo ajuste em duas
/// threads (o que poderia guardar como "valor de antes" o valor já alterado) nem criam dois
/// pontos de restauração.
static WORK: Mutex<()> = Mutex::new(());

pub fn work_lock() -> std::sync::MutexGuard<'static, ()> {
    WORK.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Último erro ao gravar o estado, para a interface mostrar (e não falhar em silêncio).
static SAVE_ERROR: Mutex<Option<String>> = Mutex::new(None);

fn set_save_error(e: String) {
    *SAVE_ERROR.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(e);
}

/// Devolve (e limpa) o último erro de gravação, se houver.
pub fn take_save_error() -> Option<String> {
    SAVE_ERROR.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

/// Grava sem nunca deixar um arquivo pela metade: escreve num temporário ao lado, guarda a
/// versão anterior como `.bak` e só então troca o arquivo (troca atômica no mesmo disco).
fn save_to(p: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    let tmp = p.with_extension("json.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()?;
    }
    if p.exists() {
        let _ = std::fs::copy(p, p.with_extension("json.bak"));
    }
    std::fs::rename(&tmp, p)
}

// ---------------------------------------------------------------- cópia confiável
// O state.json fica em %APPDATA%, onde qualquer programa do usuário (sem administrador)
// pode escrever. Os valores guardados para desfazer ajustes e os itens de inicialização de
// "todos os usuários" voltam ao sistema COM administrador, então não podem vir dali.
// Por isso, quando o app roda como administrador, ele também grava uma cópia deles em
// HKLM\SOFTWARE\PulsoPC (só administradores conseguem escrever lá) e, ao abrir, usa
// essa cópia para tudo o que precisa de administrador.

const TRUSTED_KEY: &str = r"SOFTWARE\PulsoPC";
const TRUSTED_BACKUPS: &str = "Backups";
const TRUSTED_STARTUP: &str = "DisabledStartup";

fn trusted_read<T: serde::de::DeserializeOwned>(name: &str) -> Option<T> {
    match sys::reg_read(Root::Lm, TRUSTED_KEY, name)? {
        RegPrev::Str(s) => serde_json::from_str(&s).ok(),
        _ => None,
    }
}

/// Ajuste desconhecido conta como "precisa de administrador" (só a cópia confiável vale).
fn id_needs_admin(id: &str) -> bool {
    crate::tweaks::TWEAKS.iter().find(|t| t.id == id).map(|t| t.needs_admin()).unwrap_or(true)
}

/// O valor guardado de um ajuste por comando entra num script PowerShell rodado como
/// administrador. Só aceita o formato que os `check` produzem (números, palavras e
/// listas com vírgula): nunca aspas, espaços, `;`, `$` ou quebras de linha.
pub fn safe_saved_value(v: &str) -> bool {
    v.len() <= 64 && v.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, ',' | '.' | '-' | '_'))
}

impl Store {
    pub fn load() -> Store {
        let (mut s, recovered) = load_from(&store_path());
        if recovered {
            s.log("O arquivo de estado estava danificado; a cópia da gravação anterior foi usada.", None);
        }
        if s.auto_free_threshold == 0 {
            // uso 80% = memória livre abaixo de 20%: o gatilho aprovado.
            s.auto_free_threshold = 80;
        }
        s.use_trusted_copy();
        s
    }

    /// Troca as partes sensíveis pela cópia em HKLM, se ela existir.
    /// Sem cópia ainda (instalações antigas), o state.json é aceito uma vez e a cópia
    /// confiável passa a existir na próxima gravação feita como administrador.
    fn use_trusted_copy(&mut self) {
        if let Some(trusted) = trusted_read::<HashMap<String, Vec<Prev>>>(TRUSTED_BACKUPS) {
            let mut merged: HashMap<String, Vec<Prev>> = self.backups.drain().filter(|(id, _)| !id_needs_admin(id)).collect();
            for (id, prevs) in trusted {
                if id_needs_admin(&id) {
                    merged.insert(id, prevs);
                }
            }
            self.backups = merged;
        }
        if let Some(trusted) = trusted_read::<Vec<StartupBackup>>(TRUSTED_STARTUP) {
            let mut list: Vec<StartupBackup> = self.disabled_startup.drain(..).filter(|d| d.root != "HKLM").collect();
            list.extend(trusted.into_iter().filter(|d| d.root == "HKLM"));
            self.disabled_startup = list;
        }
    }

    /// Guarda uma medição (mantém as 20 mais recentes).
    pub fn push_bench(&mut self, r: crate::bench::BenchResult) {
        self.bench.push(r);
        let n = self.bench.len();
        if n > 20 {
            self.bench.drain(..n - 20);
        }
    }

    /// Grava o estado. Se falhar, o erro fica guardado para a interface avisar.
    pub fn save(&self) {
        if let Err(e) = self.try_save() {
            set_save_error(e);
        }
    }

    /// Grava o estado e diz se deu certo (usado onde a falha muda o resultado, como ao aplicar).
    pub fn try_save(&self) -> Result<(), String> {
        let t = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        save_to(&store_path(), &t).map_err(|e| format!("Não foi possível salvar o estado em {}: {}", store_path().display(), e))?;
        if sys::is_admin() {
            let b = serde_json::to_string(&self.backups).map_err(|e| e.to_string())?;
            sys::reg_write_string(Root::Lm, TRUSTED_KEY, TRUSTED_BACKUPS, &b).map_err(|e| format!("Não foi possível salvar a cópia protegida: {}", e))?;
            let d = serde_json::to_string(&self.disabled_startup).map_err(|e| e.to_string())?;
            sys::reg_write_string(Root::Lm, TRUSTED_KEY, TRUSTED_STARTUP, &d).map_err(|e| format!("Não foi possível salvar a cópia protegida: {}", e))?;
        }
        Ok(())
    }
    pub fn log(&mut self, what: impl Into<String>, tweak: Option<&str>) {
        self.history.push(HistEntry { time: sys::now_text(), what: what.into(), tweak: tweak.map(|s| s.to_string()), undone: false });
        if self.history.len() > 500 {
            self.history.remove(0);
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Status {
    Unknown,
    Applied,
    Partial,
    NotApplied,
    Unsupported,
    /// A leitura falhou por falta de permissão de administrador.
    NeedsAdmin,
}

impl Status {
    pub fn is_applied(&self) -> bool {
        *self == Status::Applied
    }
}

fn val_matches(cur: &Option<RegPrev>, want: &Val) -> bool {
    match (cur, want) {
        (Some(RegPrev::Dword(a)), Val::D(b)) => a == b,
        (Some(RegPrev::Str(a)), Val::S(b)) => a == b,
        (Some(RegPrev::Str(a)), Val::D(b)) => a.trim() == b.to_string(),
        (Some(RegPrev::Bin(a)), Val::B(b)) => a.as_slice() == *b,
        _ => false,
    }
}

/// Conferência do efeito real de alguns ajustes, além do valor no registro.
/// Ex.: a Integridade de Memória pode estar travada pela BIOS/política e seguir ligada
/// mesmo com o valor do registro em 0. O script imprime "on" quando a proteção ainda roda.
fn effective_check(id: &str) -> Option<&'static str> {
    match id {
        "disable-hvci" => Some(
            "$g = Get-CimInstance -Namespace root\\Microsoft\\Windows\\DeviceGuard -ClassName Win32_DeviceGuard -ErrorAction SilentlyContinue; if ($g -and ($g.SecurityServicesRunning -contains 2)) { 'on' } else { 'off' }",
        ),
        _ => None,
    }
}

/// Estado atual de um ajuste (pode rodar PowerShell; chame fora da interface).
pub fn status(t: &Tweak) -> Status {
    let mut ok = 0;
    let mut total = 0;
    let mut need_admin = false;
    for op in t.ops {
        total += 1;
        match op {
            Op::Reg(root, path, name, v) => {
                if val_matches(&sys::reg_read(*root, path, name), v) {
                    ok += 1;
                }
            }
            Op::Svc(name, start) => match sys::svc_start(name) {
                None => total -= 1,
                Some(s) if s == *start => ok += 1,
                _ => {}
            },
            Op::Cmd { check, want, .. } => match sys::ps(check) {
                Ok(out) => {
                    let o = out.trim();
                    if o == "none" || o == "nogpu" || o == "nomsi" {
                        total -= 1;
                    } else if o.eq_ignore_ascii_case(want) {
                        ok += 1;
                    }
                }
                Err(_) => {
                    total -= 1;
                    if !sys::is_admin() {
                        need_admin = true;
                    }
                }
            },
        }
    }
    let st = if need_admin && ok == 0 {
        Status::NeedsAdmin
    } else if total <= 0 {
        Status::Unsupported
    } else if ok == total {
        Status::Applied
    } else if ok == 0 {
        Status::NotApplied
    } else {
        Status::Partial
    };
    // Registro certo mas o efeito ainda não vale (falta reiniciar ou está travado): "Parcial".
    if st == Status::Applied {
        if let Some(chk) = effective_check(t.id) {
            if sys::ps(chk).map(|o| o.trim() == "on").unwrap_or(false) {
                return Status::Partial;
            }
        }
    }
    st
}

/// Lê o estado de antes de cada operação. Se um comando de leitura falhar, nada é aplicado:
/// sem saber o valor anterior não daria para desfazer.
fn read_prevs(t: &Tweak) -> Result<Vec<Prev>, String> {
    let mut prevs = Vec::new();
    for op in t.ops {
        prevs.push(match op {
            Op::Reg(root, path, name, _) => Prev::Reg(sys::reg_read(*root, path, name)),
            Op::Svc(name, _) => Prev::Svc(sys::svc_start(name)),
            Op::Cmd { check, .. } => {
                let v = sys::ps(check).map_err(|e| format!("Não deu para ler o estado atual (nada foi mudado): {}", e))?.trim().to_string();
                Prev::Cmd(v)
            }
        });
    }
    Ok(prevs)
}

fn run_ops(t: &Tweak) -> Vec<String> {
    let mut errors = Vec::new();
    for op in t.ops {
        let r = match op {
            Op::Reg(root, path, name, v) => sys::reg_write(*root, path, name, v),
            Op::Svc(name, start) => {
                if sys::svc_start(name).is_none() {
                    Ok(())
                } else {
                    sys::svc_set_start(name, *start)
                }
            }
            Op::Cmd { apply, .. } => sys::ps(apply).map(|_| ()),
        };
        if let Err(e) = r {
            errors.push(e);
        }
    }
    errors
}

fn lock(store: &Mutex<Store>) -> std::sync::MutexGuard<'_, Store> {
    store.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Aplica o ajuste, guardando o que havia antes (só na primeira vez).
/// Os comandos (que podem demorar) rodam sem segurar o estado: a interface não congela.
pub fn apply(t: &Tweak, store: &Mutex<Store>) -> Result<(), String> {
    let have_backup = lock(store).backups.contains_key(t.id);
    let prevs = if have_backup { None } else { Some(read_prevs(t)?) };
    let mut errors = run_ops(t);
    {
        let mut s = lock(store);
        if let Some(p) = prevs {
            s.backups.entry(t.id.to_string()).or_insert(p);
        }
        s.log(format!("Aplicado: {}", t.title), Some(t.id));
        if let Err(e) = s.try_save() {
            errors.push(format!("o ajuste foi feito, mas a cópia para desfazer não foi salva ({}). Desfaça agora, antes de reiniciar", e));
        }
    }
    if errors.is_empty() {
        if t.restart == crate::tweaks::Restart::Explorer {
            sys::restart_explorer();
        }
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

fn revert_op(op: &Op, prev: &Prev) -> Result<(), String> {
    match (op, prev) {
        (Op::Reg(root, path, name, _), Prev::Reg(p)) => match p {
            None => sys::reg_delete(*root, path, name),
            Some(RegPrev::Dword(d)) => sys::reg_write(*root, path, name, &Val::D(*d)),
            Some(RegPrev::Str(s)) => sys::reg_write_string(*root, path, name, s),
            Some(RegPrev::Bin(b)) => sys::reg_write_binary(*root, path, name, b),
            Some(RegPrev::Raw { vtype, bytes }) => sys::reg_write_raw(*root, path, name, *vtype, bytes),
        },
        (Op::Svc(name, _), Prev::Svc(Some(s))) => {
            if *s <= 4 {
                sys::svc_set_start(name, *s)
            } else {
                Err(format!("Valor guardado inválido para o serviço {}: {}", name, s))
            }
        }
        (Op::Svc(..), Prev::Svc(None)) => Ok(()),
        (Op::Cmd { revert, .. }, Prev::Cmd(v)) => {
            if revert.is_empty() {
                Ok(())
            } else if !safe_saved_value(v) {
                Err(format!("Valor guardado inválido (\"{}\"): por segurança, não foi usado.", v.chars().take(40).collect::<String>()))
            } else {
                sys::ps(&revert.replace("{value}", v)).map(|_| ())
            }
        }
        _ => Ok(()),
    }
}

/// Desfaz o ajuste usando o estado guardado. Se alguma parte falhar, a cópia do valor
/// original continua guardada para tentar de novo.
pub fn revert(t: &Tweak, store: &Mutex<Store>) -> Result<(), String> {
    let Some(prevs) = lock(store).backups.get(t.id).cloned() else {
        return Err("Sem cópia do valor anterior: este ajuste já estava assim antes do app.".into());
    };
    // Voltar uma parte que já voltou não muda nada; por isso, se algo falhar, a cópia
    // inteira fica guardada e a próxima tentativa repete tudo com segurança.
    let errors: Vec<String> = t.ops.iter().zip(prevs.iter()).filter_map(|(op, prev)| revert_op(op, prev).err()).collect();
    {
        let mut s = lock(store);
        if !errors.is_empty() {
            s.log(format!("Desfazer incompleto: {} (a cópia do valor original continua guardada)", t.title), None);
        } else {
            s.backups.remove(t.id);
            for h in s.history.iter_mut().rev() {
                if h.tweak.as_deref() == Some(t.id) && !h.undone {
                    h.undone = true;
                    break;
                }
            }
            s.log(format!("Desfeito: {}", t.title), None);
        }
        s.save();
    }
    if t.restart == crate::tweaks::Restart::Explorer {
        sys::restart_explorer();
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Cria um ponto de restauração antes da primeira mudança do dia (precisa de administrador).
/// `Ok` traz o que aconteceu, para mostrar à pessoa; `Err` quer dizer que NÃO há ponto de
/// restauração de hoje e quem chamou não deve mudar nada no sistema.
pub fn ensure_restore_point(store: &Mutex<Store>) -> Result<String, String> {
    if !sys::is_admin() {
        return Ok("não criado: sem modo administrador (só ajustes deste usuário)".into());
    }
    let today = sys::now_text().split(' ').next().unwrap_or("").to_string();
    if lock(store).last_restore_day.as_deref() == Some(today.as_str()) {
        return Ok("já existe um de hoje".into());
    }
    match sys::create_restore_point() {
        Ok(turned_on) => {
            let mut s = lock(store);
            s.last_restore_day = Some(today);
            if turned_on {
                s.log("A Proteção do Sistema estava desligada no disco do Windows e foi ligada para criar o ponto de restauração", None);
            }
            s.log("Ponto de restauração criado automaticamente", None);
            s.save();
            Ok(if turned_on { "criado (a Proteção do Sistema foi ligada)".into() } else { "criado".into() })
        }
        Err(e) => Err(format!("Não foi possível criar o ponto de restauração ({}). Por segurança, nada foi mudado.", e)),
    }
}

/// Ajustes que a pessoa ligou, mas que algo (normalmente o Windows Update) desfez por fora.
/// Liga de novo cada um e registra no Histórico. Devolve os títulos reaplicados.
pub fn reapply_drift(store: &Mutex<Store>) -> Vec<String> {
    let ids: Vec<String> = lock(store).backups.keys().cloned().collect();
    let admin = sys::is_admin();
    let mut done = Vec::new();
    for id in ids {
        let Some(t) = crate::tweaks::find(&id) else { continue };
        if crate::tweaks::is_retired(t.id) || !crate::profile::visible(t) || (t.needs_admin() && !admin) {
            continue;
        }
        if !matches!(status(t), Status::NotApplied | Status::Partial) {
            continue;
        }
        let _g = work_lock();
        match apply(t, store) {
            // Se nem reaplicando fica "aplicado" (parte não existe neste PC), não registra de novo
            // a cada abertura.
            Ok(_) if status(t) != Status::Applied => {}
            Ok(_) => {
                let mut s = lock(store);
                s.log(format!("Reaplicado sozinho (o Windows tinha desfeito): {}", t.title), Some(t.id));
                s.save();
                done.push(t.title.to_string());
            }
            Err(e) => {
                let mut s = lock(store);
                s.log(format!("Não foi possível reaplicar {}: {}", t.title, crate::explain::failure(&e)), Some(t.id));
                s.save();
            }
        }
    }
    done
}

/// "Desfazer tudo": volta cada ajuste guardado, o plano de energia e o DNS de antes.
/// Devolve (quantos voltaram, erros).
pub fn undo_all(store: &Mutex<Store>) -> (usize, Vec<String>) {
    let ids: Vec<String> = lock(store).backups.keys().cloned().collect();
    let mut n = 0;
    let mut errs = Vec::new();
    for id in ids {
        let Some(t) = crate::tweaks::find(&id) else { continue };
        if t.needs_admin() && !sys::is_admin() {
            errs.push(format!("{}: precisa do modo administrador", t.title));
            continue;
        }
        match revert(t, store) {
            Ok(_) => n += 1,
            Err(e) => errs.push(format!("{}: {}", t.title, e)),
        }
    }
    let plan = lock(store).prev_power_plan.clone();
    if let Some(g) = plan {
        if valid_guid(&g) {
            match sys::run("powercfg.exe", &["/setactive", &g]) {
                Ok(_) => {
                    let mut s = lock(store);
                    s.prev_power_plan = None;
                    s.log("Plano de energia de antes restaurado", None);
                    s.save();
                    n += 1;
                }
                Err(e) => errs.push(format!("Plano de energia: {}", sys::error_summary(&e, ""))),
            }
        }
    }
    let dns = lock(store).dns_backup.clone();
    if let Some(d) = dns {
        if sys::is_admin() {
            match sys::restore_dns(Some(&d)) {
                Ok(_) => {
                    let mut s = lock(store);
                    s.dns_backup = None;
                    s.log("DNS de antes restaurado", None);
                    s.save();
                    n += 1;
                }
                Err(e) => errs.push(format!("DNS: {}", e)),
            }
        } else {
            errs.push("DNS: precisa do modo administrador".into());
        }
    }
    (n, errs)
}

pub fn root_name(r: Root) -> &'static str {
    match r {
        Root::Cu => "HKCU",
        Root::Lm => "HKLM",
    }
}

#[cfg(test)]
mod security_tests {
    use super::safe_saved_value;

    #[test]
    fn aceita_valores_reais_dos_checks() {
        for v in ["", "1", "absent", "on", "off", "Enterpriseclient", "4", "0,1", "True", "Disabled", "x", "none"] {
            assert!(safe_saved_value(v), "{v}");
        }
    }

    #[test]
    fn recusa_valores_que_injetam_comando() {
        for v in ["x') { calc }; if ('a", "on'; Start-Process cmd; '", "$(calc)", "1;calc", "a b", "on\ncalc", "`calc`"] {
            assert!(!safe_saved_value(v), "{v}");
        }
    }
}

#[cfg(test)]
mod store_tests {
    use super::*;

    fn tmp_dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("pulsopc-test-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn grava_e_le_estado() {
        let d = tmp_dir("ok");
        let p = d.join("state.json");
        let mut s = Store::default();
        s.log("primeiro", None);
        s.prev_power_plan = Some("381b4222-f694-41f0-9685-ff5bb260df2e".into());
        save_to(&p, &serde_json::to_string(&s).unwrap()).unwrap();
        let (r, recovered) = load_from(&p);
        assert!(!recovered);
        assert_eq!(r.history.len(), 1);
        assert_eq!(r.prev_power_plan, s.prev_power_plan);
        assert!(!p.with_extension("json.tmp").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn arquivo_corrompido_volta_da_copia_bak() {
        let d = tmp_dir("bak");
        let p = d.join("state.json");
        let mut a = Store::default();
        a.log("versão A", None);
        save_to(&p, &serde_json::to_string(&a).unwrap()).unwrap();
        let mut b = a.clone();
        b.log("versão B", None);
        save_to(&p, &serde_json::to_string(&b).unwrap()).unwrap();
        std::fs::write(&p, "{ quebrado").unwrap();
        let (r, recovered) = load_from(&p);
        assert!(recovered);
        assert_eq!(r.history.len(), 1, "deve voltar para a gravação anterior (A)");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn sem_arquivo_comeca_vazio() {
        let d = tmp_dir("none");
        let (r, recovered) = load_from(&d.join("state.json"));
        assert!(!recovered);
        assert!(r.history.is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn guid_de_plano_de_energia() {
        assert!(valid_guid("381b4222-f694-41f0-9685-ff5bb260df2e"));
        assert!(!valid_guid("381b4222-f694-41f0-9685-ff5bb260df2"));
        assert!(!valid_guid("381b4222-f694-41f0-9685-ff5bb260df2e & calc"));
        assert!(!valid_guid("381b4222f69441f09685ff5bb260df2e----"));
    }
}
