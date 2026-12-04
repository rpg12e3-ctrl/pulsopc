#![windows_subsystem = "windows"]
//! Instalador do PulsoPC: um único arquivo que instala o app em Arquivos de Programas
//! (pede administrador), cria atalhos e registra a desinstalação no Windows.
//! O mesmo programa, copiado como "Desinstalar.exe", remove tudo com `--uninstall`.
//!
//! Por que Arquivos de Programas: o PulsoPC roda como administrador. Instalado numa pasta
//! do usuário (como era antes, em %LOCALAPPDATA%\Programs), qualquer programa sem privilégio
//! poderia trocar o PulsoPC.exe e ganhar administrador na próxima vez que ele fosse aberto.

use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

const APP_EXE: &[u8] = include_bytes!("../../target/release/pulso-pc.exe");
const README: &[u8] = include_bytes!("../../dist-files/LEIA-ME.txt");
const VERSION: &str = env!("CARGO_PKG_VERSION");
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\PulsoPC";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn install_dir() -> PathBuf {
    let base = std::env::var("ProgramW6432")
        .or_else(|_| std::env::var("ProgramFiles"))
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(r"C:\Program Files"));
    base.join("PulsoPC")
}

/// Onde as versões até a 1.2 eram instaladas (pasta do usuário, sem proteção).
fn legacy_dir() -> Option<PathBuf> {
    std::env::var("LOCALAPPDATA").ok().map(|b| PathBuf::from(b).join("Programs").join("PulsoPC"))
}

/// Remove a instalação antiga por usuário: arquivos, registro de desinstalação e atalhos.
/// Os dados do app (%APPDATA%\PulsoPC) ficam: histórico e cópias para desfazer continuam valendo.
fn remove_legacy_install() {
    use winreg::enums::*;
    if let Some(old) = legacy_dir() {
        if old.join("PulsoPC.exe").exists() || old.join("Desinstalar.exe").exists() {
            let _ = Command::new("taskkill.exe").args(["/f", "/im", "PulsoPC.exe"]).creation_flags(CREATE_NO_WINDOW).output();
            std::thread::sleep(std::time::Duration::from_millis(500));
            let _ = std::fs::remove_dir_all(&old);
        }
    }
    let _ = winreg::RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL_KEY);
    for f in ["Desktop", "Programs"] {
        if let Some(d) = folder(f) {
            let _ = std::fs::remove_file(d.join("PulsoPC.lnk"));
        }
    }
}

fn ps(script: &str) -> Result<String, String> {
    let out = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).lines().next().unwrap_or("falhou").to_string())
    }
}

fn quote_ps(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// Pastas especiais pelo próprio Windows (respeita área de trabalho no OneDrive).
fn folder(name: &str) -> Option<PathBuf> {
    ps(&format!("[Environment]::GetFolderPath('{}')", name)).ok().filter(|s| !s.is_empty()).map(PathBuf::from)
}

fn make_shortcut(lnk: &Path, target: &Path) -> Result<(), String> {
    let dir = target.parent().unwrap_or(Path::new("."));
    ps(&format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut({}); $s.TargetPath = {}; $s.WorkingDirectory = {}; $s.IconLocation = {}; $s.Description = 'PulsoPC - Otimizador para Windows'; $s.Save()",
        quote_ps(&lnk.to_string_lossy()),
        quote_ps(&target.to_string_lossy()),
        quote_ps(&dir.to_string_lossy()),
        quote_ps(&format!("{},0", target.to_string_lossy()))
    ))
    .map(|_| ())
}

#[derive(Clone, Default)]
struct Progress {
    running: bool,
    step: String,
    frac: f32,
    done: Option<Result<String, String>>,
}

#[derive(Clone, Copy)]
struct Options {
    desktop: bool,
    start_menu: bool,
    launch: bool,
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    match std::fs::write(path, bytes) {
        Ok(_) => Ok(()),
        Err(_) => {
            // O PulsoPC pode estar aberto: fecha e tenta de novo.
            let _ = Command::new("taskkill.exe").args(["/f", "/im", "PulsoPC.exe"]).creation_flags(CREATE_NO_WINDOW).output();
            std::thread::sleep(std::time::Duration::from_millis(800));
            std::fs::write(path, bytes).map_err(|_| "O PulsoPC está aberto e não pôde ser fechado. Feche-o pelo ícone perto do relógio (botão direito > Sair do PulsoPC) e clique em Instalar de novo.".to_string())
        }
    }
}

fn install(opts: Options, p: &Arc<Mutex<Progress>>) -> Result<String, String> {
    let set = |s: &str, f: f32| {
        let mut g = p.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        g.step = s.to_string();
        g.frac = f;
    };
    let dir = install_dir();
    set("Criando a pasta do programa…", 0.1);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{} (o instalador precisa do modo administrador)", e))?;
    let exe = dir.join("PulsoPC.exe");
    set("Copiando o PulsoPC…", 0.3);
    write_file(&exe, APP_EXE)?;
    write_file(&dir.join("LEIA-ME.txt"), README)?;
    set("Preparando o desinstalador…", 0.5);
    let me = std::env::current_exe().map_err(|e| e.to_string())?;
    let uninst = dir.join("Desinstalar.exe");
    if me != uninst {
        std::fs::copy(&me, &uninst).map_err(|e| format!("Desinstalador: {}", e))?;
    }
    set("Criando atalhos…", 0.65);
    // Atalhos para todos os usuários: com o UAC, o instalador pode estar rodando com outra conta.
    if opts.desktop {
        if let Some(d) = folder("CommonDesktopDirectory") {
            make_shortcut(&d.join("PulsoPC.lnk"), &exe)?;
        }
    }
    if opts.start_menu {
        if let Some(d) = folder("CommonPrograms") {
            make_shortcut(&d.join("PulsoPC.lnk"), &exe)?;
        }
    }
    set("Registrando no Windows…", 0.85);
    {
        use winreg::enums::*;
        let (k, _) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).create_subkey(UNINSTALL_KEY).map_err(|e| e.to_string())?;
        let size_kb = ((APP_EXE.len() + README.len()) / 1024) as u32 + std::fs::metadata(&uninst).map(|m| m.len() as u32 / 1024).unwrap_or(0);
        let ex = exe.to_string_lossy().to_string();
        let un = format!("\"{}\" --uninstall", uninst.to_string_lossy());
        let _ = k.set_value("DisplayName", &"PulsoPC".to_string());
        let _ = k.set_value("DisplayVersion", &VERSION.to_string());
        let _ = k.set_value("Publisher", &"PulsoPC".to_string());
        let _ = k.set_value("DisplayIcon", &ex);
        let _ = k.set_value("InstallLocation", &dir.to_string_lossy().to_string());
        let _ = k.set_value("UninstallString", &un);
        let _ = k.set_value("QuietUninstallString", &format!("{} --silent", un));
        let _ = k.set_value("NoModify", &1u32);
        let _ = k.set_value("NoRepair", &1u32);
        let _ = k.set_value("EstimatedSize", &size_kb);
    }
    // Só agora, com a versão nova no lugar, a antiga (por usuário) sai.
    set("Removendo a instalação antiga, se houver…", 0.95);
    remove_legacy_install();
    set("Pronto!", 1.0);
    if opts.launch {
        let _ = Command::new(&exe).current_dir(&dir).spawn();
    }
    Ok(format!("O PulsoPC foi instalado em {}", dir.display()))
}

/// Roda `PulsoPC.exe --undo-all` e espera (no máximo 10 minutos).
/// Devolve `None` se tudo foi desfeito, ou o aviso para mostrar.
fn undo_tweaks(exe: &Path) -> Option<String> {
    if !exe.exists() {
        return Some("o PulsoPC.exe não foi encontrado para desfazer os ajustes".into());
    }
    let mut child = match Command::new(exe).arg("--undo-all").creation_flags(CREATE_NO_WINDOW).spawn() {
        Ok(c) => c,
        Err(e) => return Some(format!("não deu para desfazer os ajustes ({})", e)),
    };
    let start = std::time::Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(st)) if st.success() => return None,
            Ok(Some(_)) => return Some("alguns ajustes não puderam ser desfeitos".into()),
            Ok(None) if start.elapsed() > std::time::Duration::from_secs(600) => {
                let _ = child.kill();
                return Some("desfazer os ajustes demorou demais e foi interrompido".into());
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(300)),
            Err(e) => return Some(e.to_string()),
        }
    }
}

/// Há alguma instalação do PulsoPC neste PC (atual ou a antiga, na pasta do usuário)?
fn is_installed() -> bool {
    use winreg::enums::*;
    install_dir().join("PulsoPC.exe").exists()
        || legacy_dir().map(|d| d.join("PulsoPC.exe").exists()).unwrap_or(false)
        || winreg::RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey(UNINSTALL_KEY).is_ok()
        || winreg::RegKey::predef(HKEY_CURRENT_USER).open_subkey(UNINSTALL_KEY).is_ok()
}

fn uninstall(remove_data: bool, undo: bool, p: &Arc<Mutex<Progress>>) -> Result<String, String> {
    if !is_installed() {
        return Err("O PulsoPC não está instalado neste computador; não há nada para remover.".into());
    }
    let set = |s: &str, f: f32| {
        let mut g = p.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        g.step = s.to_string();
        g.frac = f;
    };
    let dir = install_dir();
    set("Fechando o PulsoPC…", 0.1);
    let _ = Command::new("taskkill.exe").args(["/f", "/im", "PulsoPC.exe"]).creation_flags(CREATE_NO_WINDOW).output();
    std::thread::sleep(std::time::Duration::from_millis(500));
    let mut warn: Option<String> = None;
    if undo {
        set("Desfazendo os ajustes feitos pelo PulsoPC (pode levar alguns minutos)…", 0.15);
        // Só o PulsoPC desta mesma versão (instalado junto com este desinstalador) entende --undo-all.
        warn = undo_tweaks(&dir.join("PulsoPC.exe"));
    }
    // Se algo não foi desfeito, as cópias para desfazer ficam guardadas mesmo que a pessoa peça para apagar os dados.
    let remove_data = remove_data && warn.is_none();
    set("Removendo atalhos…", 0.3);
    for f in ["CommonDesktopDirectory", "CommonPrograms", "Desktop", "Programs"] {
        if let Some(d) = folder(f) {
            let _ = std::fs::remove_file(d.join("PulsoPC.lnk"));
        }
    }
    set("Removendo arquivos…", 0.6);
    let _ = std::fs::remove_file(dir.join("PulsoPC.exe"));
    let _ = std::fs::remove_file(dir.join("LEIA-ME.txt"));
    if remove_data {
        if let Ok(a) = std::env::var("APPDATA") {
            let _ = std::fs::remove_dir_all(PathBuf::from(a).join("PulsoPC"));
        }
    }
    set("Removendo o registro…", 0.85);
    {
        use winreg::enums::*;
        let _ = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).delete_subkey_all(UNINSTALL_KEY);
        let _ = winreg::RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(UNINSTALL_KEY);
        if remove_data {
            // cópia confiável que o app guarda para desfazer ajustes (ver engine.rs)
            let _ = winreg::RegKey::predef(HKEY_LOCAL_MACHINE).delete_subkey_all(r"SOFTWARE\PulsoPC");
        }
    }
    if let Some(old) = legacy_dir() {
        let _ = std::fs::remove_dir_all(old);
    }
    // O desinstalador não consegue apagar a si mesmo enquanto roda: um comando apaga a pasta logo depois.
    // raw_arg: o cmd precisa receber as aspas exatamente como estão.
    let _ = Command::new("cmd.exe")
        .arg("/c")
        .raw_arg(format!("ping 127.0.0.1 -n 3 >nul & rmdir /s /q \"{}\"", dir.display()))
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    set("Pronto!", 1.0);
    match warn {
        None if undo => Ok("Os ajustes foram desfeitos e o PulsoPC foi removido deste computador.".into()),
        None => Ok("O PulsoPC foi removido. Os ajustes que ele fez no Windows continuam aplicados.".into()),
        Some(w) => Ok(format!("O PulsoPC foi removido, mas {}. O histórico e as cópias para desfazer foram mantidos em %APPDATA%\\PulsoPC: reinstale e use \"Desfazer tudo\" no Histórico.", w)),
    }
}

struct Setup {
    uninstall_mode: bool,
    opts: Options,
    remove_data: bool,
    undo: bool,
    progress: Arc<Mutex<Progress>>,
    /// Versão mais nova encontrada na internet (versão, link do instalador).
    online: Arc<Mutex<Option<(String, String)>>>,
    use_online: bool,
    /// Já existe instalação? (lido ao abrir; no modo desinstalar, sem instalação não há botão)
    installed: bool,
}

/// Repositório das versões, embutido no build (`PULSOPC_UPDATE_REPO`).
const REPO: Option<&str> = option_env!("PULSOPC_UPDATE_REPO");

fn ver_parts(v: &str) -> Vec<u32> {
    v.trim().trim_start_matches(['v', 'V']).split('.').map(|p| p.chars().take_while(|c| c.is_ascii_digit()).collect::<String>().parse().unwrap_or(0)).collect()
}

fn is_newer(a: &str, b: &str) -> bool {
    let (x, y) = (ver_parts(a), ver_parts(b));
    for i in 0..x.len().max(y.len()) {
        let (p, q) = (x.get(i).copied().unwrap_or(0), y.get(i).copied().unwrap_or(0));
        if p != q {
            return p > q;
        }
    }
    false
}

/// SHA-256 publicado pelo GitHub para o instalador encontrado por `check_online`.
static ONLINE_SHA256: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// Procura no GitHub uma versão mais nova do que a que vem dentro deste instalador.
/// Só oferece a versão online se o link for do próprio repositório e o GitHub informar o SHA-256.
fn check_online() -> Option<(String, String)> {
    let repo = REPO?;
    if !repo.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c)) || repo.contains("..") {
        return None;
    }
    let out = ps(&format!(
        "$r = Invoke-RestMethod -Uri 'https://api.github.com/repos/{}/releases/latest' -Headers @{{ 'User-Agent' = 'PulsoPC-Setup' }} -TimeoutSec 15; $a = $r.assets | Where-Object {{ $_.name -like '*Setup*.exe' }} | Select-Object -First 1; \"$($r.tag_name)|$($a.browser_download_url)|$($a.digest)\"",
        repo
    ))
    .ok()?;
    let mut it = out.trim().splitn(3, '|');
    let (v, u, d) = (it.next()?, it.next()?.trim(), it.next()?.trim());
    let v: String = v.trim_start_matches(['v', 'V']).chars().filter(|c| c.is_ascii_digit() || *c == '.').collect();
    let sha = d.strip_prefix("sha256:")?.to_ascii_lowercase();
    if sha.len() != 64 || !sha.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    if v.is_empty() || !is_newer(&v, VERSION) || !u.starts_with(&format!("https://github.com/{}/releases/download/", repo)) {
        return None;
    }
    let _ = ONLINE_SHA256.set(sha);
    Some((v, u.to_string()))
}

/// Baixa o instalador mais novo e o roda em modo silencioso (ele instala e abre o app).
fn install_online(version: &str, url: &str, p: &Arc<Mutex<Progress>>) -> Result<String, String> {
    {
        let mut g = p.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        g.step = format!("Baixando a versão {}…", version);
        g.frac = 0.3;
    }
    let dest = std::env::temp_dir().join(format!("PulsoPC-Setup-{}.exe", version));
    ps(&format!(
        "Invoke-WebRequest -Uri {} -OutFile {} -UseBasicParsing -TimeoutSec 300",
        quote_ps(url),
        quote_ps(&dest.to_string_lossy())
    ))
    .map_err(|e| format!("Não deu para baixar ({}). Desmarque a opção para instalar a versão que veio neste arquivo.", e))?;
    // Confere o SHA-256 com o publicado e segura o arquivo (sem escrita) até o instalador começar.
    use std::os::windows::fs::OpenOptionsExt;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(0x1)
        .open(&dest)
        .map_err(|e| format!("Não deu para abrir o arquivo baixado ({}).", e))?;
    let want = ONLINE_SHA256.get().cloned().unwrap_or_default();
    let got = ps(&format!("(Get-FileHash -Algorithm SHA256 -LiteralPath {}).Hash", quote_ps(&dest.to_string_lossy())))
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if want.len() != 64 || got != want {
        drop(lock);
        let _ = std::fs::remove_file(&dest);
        return Err("O arquivo baixado não confere com o publicado (SHA-256). Nada foi instalado; desmarque a opção para instalar a versão que veio neste arquivo.".into());
    }
    {
        let mut g = p.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        g.step = format!("Instalando a versão {}…", version);
        g.frac = 0.7;
    }
    let child = Command::new(&dest).arg("--update").spawn().map_err(|e| e.to_string());
    drop(lock);
    let st = child?.wait().map_err(|e| e.to_string())?;
    if !st.success() {
        return Err("O instalador baixado não terminou.".into());
    }
    p.lock().unwrap_or_else(std::sync::PoisonError::into_inner).frac = 1.0;
    Ok(format!("O PulsoPC {} foi baixado e instalado em {}", version, install_dir().display()))
}

impl Setup {
    fn start(&mut self, ctx: &egui::Context) {
        let p = self.progress.clone();
        *p.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Progress { running: true, ..Default::default() };
        let (opts, un, rd, ud, c) = (self.opts, self.uninstall_mode, self.remove_data, self.undo, ctx.clone());
        let online = if self.use_online { self.online.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() } else { None };
        std::thread::spawn(move || {
            let r = if un {
                uninstall(rd, ud, &p)
            } else if let Some((v, u)) = online {
                install_online(&v, &u, &p)
            } else {
                install(opts, &p)
            };
            let mut g = p.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            g.running = false;
            g.done = Some(r);
            c.request_repaint();
        });
    }
}

impl eframe::App for Setup {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        let bg = Color32::from_rgb(16, 18, 20);
        let surface = Color32::from_rgb(34, 38, 43);
        let border = Color32::from_rgb(45, 50, 57);
        let primary = Color32::from_rgb(74, 140, 245);
        let text2 = Color32::from_rgb(178, 184, 196);
        let green = Color32::from_rgb(56, 201, 120);
        let red = Color32::from_rgb(240, 98, 110);
        let prog = self.progress.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        egui::CentralPanel::default().frame(egui::Frame::default().fill(bg).inner_margin(Margin::same(28))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(52.0), egui::Sense::hover());
                let p = ui.painter();
                p.rect_filled(rect, CornerRadius::same(13), primary);
                let c = rect.center();
                let pts = vec![c + Vec2::new(-17.0, 1.5), c + Vec2::new(-8.0, 1.5), c + Vec2::new(-3.0, -13.0), c + Vec2::new(3.5, 14.0), c + Vec2::new(8.0, 1.5), c + Vec2::new(17.0, 1.5)];
                p.add(egui::Shape::line(pts, Stroke::new(3.0f32, Color32::WHITE)));
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(RichText::new("PulsoPC").size(26.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new(format!("Otimizador para Windows · versão {}", VERSION)).color(text2));
                });
            });
            ui.add_space(18.0);
            egui::Frame::default().fill(surface).stroke(Stroke::new(1.0f32, border)).corner_radius(CornerRadius::same(12)).inner_margin(Margin::same(18)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if let Some(r) = &prog.done {
                    match r {
                        Ok(m) => {
                            ui.label(RichText::new("✔ Concluído").size(20.0).strong().color(green));
                            ui.label(RichText::new(m).color(text2));
                            if !self.uninstall_mode {
                                ui.add_space(6.0);
                                ui.label(RichText::new("Procure \"PulsoPC\" na área de trabalho ou no menu Iniciar.").color(text2));
                            }
                        }
                        Err(e) => {
                            ui.label(RichText::new("Não deu certo").size(20.0).strong().color(red));
                            ui.label(RichText::new(e).color(text2));
                        }
                    }
                } else if prog.running {
                    ui.label(RichText::new(if self.uninstall_mode { "Desinstalando…" } else { "Instalando…" }).size(20.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new(&prog.step).color(text2));
                    ui.add(egui::ProgressBar::new(prog.frac).fill(primary));
                    ctx.request_repaint();
                } else if self.uninstall_mode && !self.installed {
                    ui.label(RichText::new("Nada para remover").size(20.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new("O PulsoPC não está instalado neste computador.").color(text2));
                } else if self.uninstall_mode {
                    ui.label(RichText::new("Remover o PulsoPC").size(20.0).strong().color(Color32::WHITE));
                    ui.add_space(4.0);
                    ui.checkbox(&mut self.undo, "Desfazer os ajustes que o PulsoPC fez no Windows (recomendado)");
                    ui.checkbox(&mut self.remove_data, "Apagar também o histórico e as configurações do app");
                    if self.remove_data && !self.undo {
                        ui.label(RichText::new("Atenção: sem desfazer antes, os ajustes ficam no Windows e as cópias para voltar atrás serão apagadas.").color(red));
                    } else if !self.undo {
                        ui.label(RichText::new("Os ajustes ficam no Windows. Dá para desfazer depois reinstalando o PulsoPC.").color(text2));
                    }
                } else {
                    ui.label(RichText::new("Instalar o PulsoPC").size(20.0).strong().color(Color32::WHITE));
                    ui.label(RichText::new(format!("Será instalado em {} (pasta protegida do Windows).", install_dir().display())).color(text2));
                    ui.label(RichText::new(format!("O PulsoPC {} já vem dentro deste arquivo: instala mesmo sem internet.", VERSION)).color(text2));
                    if let Some((v, _)) = self.online.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
                        ui.checkbox(&mut self.use_online, format!("Baixar e instalar a versão mais nova da internet ({})", v));
                    }
                    ui.add_space(6.0);
                    ui.checkbox(&mut self.opts.desktop, "Criar atalho na área de trabalho");
                    ui.checkbox(&mut self.opts.start_menu, "Criar atalho no menu Iniciar");
                    ui.checkbox(&mut self.opts.launch, "Abrir o PulsoPC ao terminar");
                }
            });
            ui.add_space(14.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let btn = |t: &str, fill: Color32| egui::Button::new(RichText::new(t).size(15.0).strong().color(Color32::WHITE)).fill(fill).corner_radius(CornerRadius::same(10)).min_size(Vec2::new(130.0, 36.0));
                if prog.done.is_some() || (self.uninstall_mode && !self.installed) {
                    if ui.add(btn("Fechar", primary)).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                } else if !prog.running {
                    let label = if self.uninstall_mode { "Desinstalar" } else { "Instalar" };
                    if ui.add(btn(label, if self.uninstall_mode { red } else { primary })).clicked() {
                        self.start(ctx);
                    }
                    if ui.add(btn("Cancelar", surface)).clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            });
        });
    }
}

fn icon() -> egui::IconData {
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
    image::load_from_memory(bytes)
        .map(|i| {
            let r = i.to_rgba8();
            let (w, h) = r.dimensions();
            egui::IconData { rgba: r.into_raw(), width: w, height: h }
        })
        .unwrap_or_default()
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    // Também vira desinstalador quando o arquivo se chama "Desinstalar…" (o do pacote para amigos).
    let named_uninstaller = std::env::current_exe()
        .ok()
        .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().to_lowercase()))
        .map(|s| s.starts_with("desinstalar"))
        .unwrap_or(false);
    let uninstall_mode = named_uninstaller || args.iter().any(|a| a == "--uninstall");
    // --update: chamado pelo próprio PulsoPC para atualizar; instala sem janela e reabre o app.
    let updating = args.iter().any(|a| a == "--update");
    let silent = args.iter().any(|a| a == "--silent") || updating;
    let mut opts = Options { desktop: true, start_menu: true, launch: !silent || updating };
    if updating {
        // Atualização: só recria os atalhos que a pessoa já tinha.
        let has = |pairs: [&str; 2]| pairs.iter().any(|f| folder(f).map(|d| d.join("PulsoPC.lnk").exists()).unwrap_or(false));
        opts.desktop = has(["CommonDesktopDirectory", "Desktop"]);
        opts.start_menu = has(["CommonPrograms", "Programs"]);
    }
    if silent {
        // Instalação/remoção sem janela (útil para testes e para quem usa linha de comando).
        let p = Arc::new(Mutex::new(Progress::default()));
        if updating {
            // dá tempo do app fechar sozinho antes de trocar o arquivo
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        let r = if uninstall_mode { uninstall(false, true, &p) } else { install(opts, &p) };
        std::process::exit(if r.is_ok() { 0 } else { 1 });
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if uninstall_mode { "Desinstalar PulsoPC" } else { "Instalar PulsoPC" })
            .with_inner_size([600.0, 420.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        "PulsoPC Setup",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            cc.egui_ctx.style_mut(|s| s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(14.5)).map(|_| ()).unwrap_or(()));
            let online = Arc::new(Mutex::new(None));
            if !uninstall_mode && REPO.is_some() {
                let (o, c) = (online.clone(), cc.egui_ctx.clone());
                std::thread::spawn(move || {
                    *o.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = check_online();
                    c.request_repaint();
                });
            }
            Ok(Box::new(Setup { uninstall_mode, opts, remove_data: false, undo: true, progress: Arc::new(Mutex::new(Progress::default())), online, use_online: true, installed: is_installed() }))
        }),
    )
}
