#![windows_subsystem = "windows"]
//! Baixador do PulsoPC: arquivo pequeno para mandar aos amigos. Pergunta ao GitHub qual é a
//! última versão publicada, baixa o instalador oficial, confere o SHA-256 que o GitHub publica
//! para aquele arquivo e só então abre o instalador (que pede administrador por conta própria).
//!
//! Segurança: o repositório é fixo no build, o link precisa ser do próprio repositório e o
//! arquivo fica travado contra escrita entre a conferência e a abertura.

use eframe::egui;
use std::sync::{Arc, Mutex, PoisonError};

const REPO: &str = env!("PULSOPC_REPO");
const ASSET_PREFIX: &str = "PulsoPC-Setup";

// ------------------------------------------------------------------ rede (WinINet do Windows)

mod net {
    use std::ffi::c_void;
    use windows_sys::Win32::Networking::WinInet::*;

    pub fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { InternetCloseHandle(self.0) };
            }
        }
    }

    /// Abre a URL (segue redirecionamentos HTTPS) e devolve a sessão e a requisição.
    fn open(url: &str) -> Result<(Handle, Handle), String> {
        let agent = wide("PulsoPC-Baixador");
        let session = Handle(unsafe { InternetOpenW(agent.as_ptr(), INTERNET_OPEN_TYPE_PRECONFIG, std::ptr::null(), std::ptr::null(), 0) });
        if session.0.is_null() {
            return Err("O Windows não conseguiu iniciar a conexão com a internet.".into());
        }
        for opt in [INTERNET_OPTION_CONNECT_TIMEOUT, INTERNET_OPTION_RECEIVE_TIMEOUT, INTERNET_OPTION_SEND_TIMEOUT] {
            let ms: u32 = 30_000;
            unsafe { InternetSetOptionW(session.0, opt, &ms as *const u32 as *const c_void, 4) };
        }
        let headers = wide("Accept: application/vnd.github+json, application/octet-stream\r\n");
        let flags = INTERNET_FLAG_RELOAD | INTERNET_FLAG_NO_CACHE_WRITE | INTERNET_FLAG_NO_UI | INTERNET_FLAG_NO_COOKIES;
        let req = Handle(unsafe { InternetOpenUrlW(session.0, wide(url).as_ptr(), headers.as_ptr(), u32::MAX, flags, 0) });
        if req.0.is_null() {
            let code = unsafe { windows_sys::Win32::Foundation::GetLastError() };
            return Err(format!("Sem conexão com o GitHub (erro {}). Confira a internet e tente de novo.", code));
        }
        let mut status: u32 = 0;
        let mut len: u32 = 4;
        let ok = unsafe { HttpQueryInfoW(req.0, HTTP_QUERY_STATUS_CODE | HTTP_QUERY_FLAG_NUMBER, &mut status as *mut u32 as *mut c_void, &mut len, std::ptr::null_mut()) };
        if ok == 0 {
            return Err("O GitHub respondeu de um jeito inesperado.".into());
        }
        match status {
            200 => Ok((session, req)),
            404 => Err("NAO_ENCONTRADO".into()),
            403 | 429 => Err("O GitHub limitou as consultas por agora. Espere alguns minutos e tente de novo.".into()),
            s => Err(format!("O GitHub respondeu com o código {}.", s)),
        }
    }

    /// Lê tudo e chama `progress(baixado)` a cada pedaço.
    fn read_all(req: &Handle, mut sink: impl FnMut(&[u8]) -> Result<(), String>) -> Result<(), String> {
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let mut got: u32 = 0;
            let ok = unsafe { InternetReadFile(req.0, buf.as_mut_ptr() as *mut c_void, buf.len() as u32, &mut got) };
            if ok == 0 {
                return Err("A conexão caiu no meio do download. Tente de novo.".into());
            }
            if got == 0 {
                return Ok(());
            }
            sink(&buf[..got as usize])?;
        }
    }

    pub fn get_text(url: &str) -> Result<String, String> {
        let (_s, req) = open(url)?;
        let mut body = Vec::new();
        read_all(&req, |c| {
            body.extend_from_slice(c);
            if body.len() > 8 * 1024 * 1024 {
                return Err("Resposta grande demais.".into());
            }
            Ok(())
        })?;
        String::from_utf8(body).map_err(|_| "Resposta inválida do GitHub.".into())
    }

    pub fn download(url: &str, dest: &std::path::Path, mut progress: impl FnMut(u64)) -> Result<(), String> {
        use std::io::Write;
        let (_s, req) = open(url)?;
        let mut file = std::fs::File::create(dest).map_err(|e| format!("Não foi possível criar o arquivo: {}", e))?;
        let mut total = 0u64;
        read_all(&req, |c| {
            file.write_all(c).map_err(|e| format!("Falha ao gravar: {}", e))?;
            total += c.len() as u64;
            progress(total);
            Ok(())
        })?;
        file.sync_all().map_err(|e| format!("Falha ao gravar: {}", e))
    }
}

// ------------------------------------------------------------------ versão publicada

#[derive(Clone, Debug, PartialEq)]
struct Release {
    version: String,
    name: String,
    url: String,
    sha256: String,
    size: u64,
}

fn is_sha256_hex(s: &str) -> bool {
    s.len() == 64 && s.chars().all(|c| c.is_ascii_hexdigit())
}

/// Lê a resposta de `releases/latest` e escolhe o instalador.
fn parse_release(json: &str, repo: &str, prefix: &str) -> Result<Release, String> {
    let v: serde_json::Value = serde_json::from_str(json).map_err(|_| "Resposta inválida do GitHub.".to_string())?;
    let tag = v["tag_name"].as_str().unwrap_or("");
    let version: String = tag.trim_start_matches(['v', 'V']).to_string();
    let assets = v["assets"].as_array().ok_or("A versão publicada não tem arquivos.")?;
    let asset = assets
        .iter()
        .find(|a| a["name"].as_str().map(|n| n.starts_with(prefix) && n.to_ascii_lowercase().ends_with(".exe")).unwrap_or(false))
        .ok_or("A versão publicada não tem o instalador do PulsoPC.")?;
    let url = asset["browser_download_url"].as_str().unwrap_or("").to_string();
    let wanted = format!("https://github.com/{}/releases/download/", repo);
    if !url.starts_with(&wanted) {
        return Err("O link do instalador não é do repositório oficial; nada foi baixado.".into());
    }
    let sha256 = asset["digest"].as_str().unwrap_or("").strip_prefix("sha256:").unwrap_or("").to_ascii_lowercase();
    if !is_sha256_hex(&sha256) {
        return Err("A versão publicada não informa o SHA-256 do instalador; por segurança, nada foi baixado.".into());
    }
    Ok(Release {
        version: if version.is_empty() { "?".into() } else { version },
        name: asset["name"].as_str().unwrap_or("PulsoPC-Setup.exe").to_string(),
        url,
        sha256,
        size: asset["size"].as_u64().unwrap_or(0),
    })
}

fn latest(repo: &str, prefix: &str) -> Result<Release, String> {
    match net::get_text(&format!("https://api.github.com/repos/{}/releases/latest", repo)) {
        Ok(body) => parse_release(&body, repo, prefix),
        Err(e) if e == "NAO_ENCONTRADO" => Err(format!("Ainda não há versão publicada em github.com/{}.", repo)),
        Err(e) => Err(e),
    }
}

fn sha256_hex(data: &[u8]) -> Result<String, String> {
    use windows_sys::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    let st = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, std::ptr::null(), 0, data.as_ptr(), data.len() as u32, out.as_mut_ptr(), 32) };
    if st != 0 {
        return Err("O Windows não conseguiu conferir o arquivo.".into());
    }
    Ok(out.iter().map(|b| format!("{:02x}", b)).collect())
}

fn safe_name(name: &str) -> String {
    let n: String = name.chars().filter(|c| c.is_ascii_alphanumeric() || "-_.".contains(*c)).collect();
    if n.to_ascii_lowercase().ends_with(".exe") && !n.starts_with('.') { n } else { "PulsoPC-Setup.exe".into() }
}

/// Baixa e confere. Devolve o caminho e o arquivo aberto só para leitura (ninguém consegue trocá-lo
/// enquanto este handle existir).
fn fetch_verified(rel: &Release, progress: impl FnMut(u64)) -> Result<(std::path::PathBuf, std::fs::File), String> {
    use std::io::Read;
    use std::os::windows::fs::OpenOptionsExt;
    let dir = std::env::temp_dir().join("PulsoPC-Baixador");
    std::fs::create_dir_all(&dir).map_err(|e| format!("Não foi possível criar a pasta temporária: {}", e))?;
    let dest = dir.join(safe_name(&rel.name));
    let _ = std::fs::remove_file(&dest);
    net::download(&rel.url, &dest, progress)?;

    const FILE_SHARE_READ: u32 = 0x1;
    let mut lock = std::fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .open(&dest)
        .map_err(|e| format!("Não foi possível abrir o instalador baixado: {}", e))?;
    let mut data = Vec::new();
    lock.read_to_end(&mut data).map_err(|e| format!("Não foi possível ler o instalador baixado: {}", e))?;
    if rel.size > 0 && data.len() as u64 != rel.size {
        drop(lock);
        let _ = std::fs::remove_file(&dest);
        return Err("O download veio incompleto. Tente de novo.".into());
    }
    if sha256_hex(&data)? != rel.sha256 {
        drop(lock);
        let _ = std::fs::remove_file(&dest);
        return Err("O arquivo baixado não confere com o publicado (SHA-256 diferente); ele foi apagado e nada foi instalado.".into());
    }
    Ok((dest, lock))
}

fn shell_open(target: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), net::wide("open").as_ptr(), net::wide(target).as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
    match r as isize {
        n if n > 32 => Ok(()),
        5 => Err("O instalador não recebeu permissão de administrador. Clique em Tentar de novo e escolha Sim.".into()),
        n => Err(format!("O Windows não conseguiu abrir o instalador (código {}).", n)),
    }
}

fn fmt_mb(b: u64) -> String {
    format!("{:.1} MB", b as f64 / 1_048_576.0)
}

// ------------------------------------------------------------------ janela

#[derive(Clone)]
enum State {
    Checking,
    Ready(Release),
    Downloading { rel: Release, got: u64 },
    Launched(String),
    Error(String),
}

struct App {
    state: Arc<Mutex<State>>,
}

impl App {
    fn set(state: &Arc<Mutex<State>>, s: State, ctx: &egui::Context) {
        *state.lock().unwrap_or_else(PoisonError::into_inner) = s;
        ctx.request_repaint();
    }

    fn check(&self, ctx: &egui::Context) {
        let (st, c) = (self.state.clone(), ctx.clone());
        Self::set(&st, State::Checking, ctx);
        std::thread::spawn(move || {
            let s = match latest(REPO, ASSET_PREFIX) {
                Ok(r) => State::Ready(r),
                Err(e) => State::Error(e),
            };
            Self::set(&st, s, &c);
        });
    }

    fn install(&self, rel: Release, ctx: &egui::Context) {
        let (st, c) = (self.state.clone(), ctx.clone());
        Self::set(&st, State::Downloading { rel: rel.clone(), got: 0 }, ctx);
        std::thread::spawn(move || {
            let mut last = 0u64;
            let r = fetch_verified(&rel, |got| {
                if got - last >= 256 * 1024 {
                    last = got;
                    Self::set(&st, State::Downloading { rel: rel.clone(), got }, &c);
                }
            });
            let s = match r {
                Ok((path, lock)) => {
                    let opened = shell_open(&path.to_string_lossy());
                    drop(lock);
                    match opened {
                        Ok(()) => State::Launched(rel.version.clone()),
                        Err(e) => State::Error(e),
                    }
                }
                Err(e) => State::Error(e),
            };
            Self::set(&st, s, &c);
        });
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let state = self.state.lock().unwrap_or_else(PoisonError::into_inner).clone();
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(14.0);
            ui.heading(egui::RichText::new("PulsoPC").size(28.0).strong());
            ui.label("Otimizador de PC para Windows");
            ui.add_space(10.0);
            ui.label(format!("Este programa baixa a versão mais nova do PulsoPC da página oficial (github.com/{}), confere se o arquivo chegou inteiro e abre o instalador.", REPO));
            ui.add_space(18.0);
            match state {
                State::Checking => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("Procurando a versão mais nova…");
                    });
                }
                State::Ready(rel) => {
                    ui.label(egui::RichText::new(format!("Versão {} · {}", rel.version, fmt_mb(rel.size))).strong());
                    ui.add_space(10.0);
                    let btn = egui::Button::new(egui::RichText::new("Baixar e instalar").size(17.0)).min_size(egui::vec2(220.0, 42.0));
                    if ui.add(btn).clicked() {
                        self.install(rel, ctx);
                    }
                    ui.add_space(8.0);
                    ui.small("O Windows vai pedir permissão de administrador para instalar.");
                }
                State::Downloading { rel, got } => {
                    let frac = if rel.size > 0 { got as f32 / rel.size as f32 } else { 0.0 };
                    let text = if rel.size > 0 && got >= rel.size { "Conferindo o arquivo…".to_string() } else { format!("Baixando {} de {}", fmt_mb(got), fmt_mb(rel.size)) };
                    ui.add(egui::ProgressBar::new(frac.min(1.0)).text(text).animate(true));
                }
                State::Launched(v) => {
                    ui.label(egui::RichText::new(format!("Pronto: o instalador do PulsoPC {} abriu.", v)).strong());
                    ui.label("Siga as etapas nele. Esta janela já pode ser fechada.");
                    ui.add_space(10.0);
                    if ui.button("Fechar").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
                State::Error(e) => {
                    ui.colored_label(egui::Color32::from_rgb(255, 120, 110), e);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui.button("Tentar de novo").clicked() {
                            self.check(ctx);
                        }
                        if ui.button("Abrir a página de versões").clicked() {
                            let _ = shell_open(&format!("https://github.com/{}/releases/latest", REPO));
                        }
                    });
                }
            }
        });
    }
}

fn icon() -> egui::IconData {
    let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
    match image::load_from_memory(bytes) {
        Ok(img) => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            egui::IconData { rgba: rgba.into_raw(), width: w, height: h }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// `--teste <relatório> [repositório] [prefixo]`: consulta, baixa e confere, mas não abre nada.
fn self_test(args: &[String]) {
    let out = std::path::PathBuf::from(&args[0]);
    let repo = args.get(1).map(String::as_str).unwrap_or(REPO);
    let prefix = args.get(2).map(String::as_str).unwrap_or(ASSET_PREFIX);
    let report = match latest(repo, prefix) {
        Err(e) => format!("consulta: ERRO {}", e),
        Ok(rel) => {
            let head = format!("consulta: ok versão={} arquivo={} tamanho={} sha256={}", rel.version, rel.name, rel.size, rel.sha256);
            match fetch_verified(&rel, |_| {}) {
                Ok((p, lock)) => {
                    drop(lock);
                    let _ = std::fs::remove_file(&p);
                    format!("{}\ndownload: ok, SHA-256 confere (arquivo apagado; nada foi executado)", head)
                }
                Err(e) => format!("{}\ndownload: ERRO {}", head, e),
            }
        }
    };
    let _ = std::fs::write(out, report);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() >= 3 && args[1] == "--teste" {
        self_test(&args[2..]);
        return Ok(());
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Baixar o PulsoPC")
            .with_inner_size([520.0, 330.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native(
        "PulsoPC Baixador",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            let app = App { state: Arc::new(Mutex::new(State::Checking)) };
            app.check(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"tag_name":"v1.2.1","assets":[
        {"name":"PulsoPC-1.2.1-Windows.zip","browser_download_url":"https://github.com/eu/pulsopc/releases/download/v1.2.1/PulsoPC-1.2.1-Windows.zip","digest":"sha256:aa","size":1},
        {"name":"PulsoPC-Setup-1.2.1.exe","browser_download_url":"https://github.com/eu/pulsopc/releases/download/v1.2.1/PulsoPC-Setup-1.2.1.exe","digest":"sha256:CF0E1B5CC8662B4F4DBC9A9041C59AC5A64FCEDCF54900C9860760F62FA407D3","size":10500000}]}"#;

    #[test]
    fn picks_setup_asset() {
        let r = parse_release(SAMPLE, "eu/pulsopc", ASSET_PREFIX).unwrap();
        assert_eq!(r.version, "1.2.1");
        assert_eq!(r.name, "PulsoPC-Setup-1.2.1.exe");
        assert_eq!(r.size, 10_500_000);
        assert_eq!(r.sha256, "cf0e1b5cc8662b4f4dbc9a9041c59ac5a64fcedcf54900c9860760f62fa407d3");
    }

    #[test]
    fn rejects_other_repo_and_missing_digest() {
        assert!(parse_release(SAMPLE, "outro/repo", ASSET_PREFIX).is_err());
        let no_digest = SAMPLE.replace("sha256:CF0E", "CF0E");
        assert!(parse_release(&no_digest, "eu/pulsopc", ASSET_PREFIX).is_err());
    }

    #[test]
    fn hash_and_names() {
        assert_eq!(sha256_hex(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(safe_name("PulsoPC-Setup-1.2.1.exe"), "PulsoPC-Setup-1.2.1.exe");
        assert_eq!(safe_name("..\\..\\x.bat"), "PulsoPC-Setup.exe");
    }
}
