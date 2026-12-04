#![windows_subsystem = "windows"]

mod app;
mod backup;
mod bench;
mod boost;
mod diag;
mod engine;
mod explain;
mod hwmon;
mod instance;
mod net2;
mod pages;
mod pages2;
mod pages3;
mod pages4;
mod pages5;
mod pages_data;
mod profile;
mod runtimes;
mod service;
mod sys;
mod tweaks;
mod ui;
mod update;
mod verify;

/// Tamanho pedido por --size; a captura força esse tamanho (o Windows pode abrir maximizada).
pub static SHOT_SIZE: std::sync::OnceLock<[f32; 2]> = std::sync::OnceLock::new();

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let mut screenshot: Option<std::path::PathBuf> = None;
    let mut page: Option<String> = None;
    // Só para o --screenshot: tamanho da janela da captura (ex.: --size 1000x640).
    let mut size: Option<[f32; 2]> = None;
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--screenshot" if i + 1 < args.len() => {
                screenshot = Some(args[i + 1].clone().into());
                i += 1;
            }
            "--verify" if i + 1 < args.len() => {
                verify::run(std::path::Path::new(&args[i + 1]));
                return Ok(());
            }
            // Usado pelo desinstalador: desfaz tudo que o PulsoPC mudou, sem abrir janela.
            // Código de saída: 0 = tudo desfeito, 1 = sobrou algo (detalhes no histórico).
            "--undo-all" => {
                let store = std::sync::Mutex::new(engine::Store::load());
                let (n, errs) = engine::undo_all(&store);
                let mut s = store.into_inner().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.log(format!("Desinstalação: {} ajuste(s) desfeito(s), {} falha(s)", n, errs.len()), None);
                s.save();
                std::process::exit(if errs.is_empty() { 0 } else { 1 });
            }
            "--page" if i + 1 < args.len() => {
                page = Some(args[i + 1].clone());
                i += 1;
            }
            "--size" if i + 1 < args.len() => {
                size = parse_size(&args[i + 1]);
                if let Some(sz) = size {
                    let _ = SHOT_SIZE.set(sz);
                }
                i += 1;
            }
            _ => {}
        }
        i += 1;
    }

    let elevated_handoff = args.iter().any(|a| a == "--elevated");
    let mut inst: Option<instance::Instance> = None;
    if screenshot.is_none() {
        // Primeira execução: pede o modo administrador uma vez só.
        let mut store = engine::Store::load();
        if !store.asked_admin && !sys::is_admin() {
            store.asked_admin = true;
            store.save();
            if sys::relaunch_as_admin() {
                return Ok(());
            }
        }
        // Só uma janela: se já existe, ela vem para a frente e esta cópia fecha.
        match instance::acquire(elevated_handoff) {
            Some(i) => inst = Some(i),
            None => return Ok(()),
        }
    }

    let mut viewport = egui::ViewportBuilder::default()
        .with_title("PulsoPC")
        .with_inner_size(size.unwrap_or([1320.0, 840.0]))
        .with_min_inner_size([1000.0, 640.0])
        .with_icon(app_icon());
    if screenshot.is_some() {
        viewport = viewport.with_active(false).with_window_level(egui::WindowLevel::AlwaysOnBottom);
    }
    let options = eframe::NativeOptions {
        viewport,
        persist_window: screenshot.is_none(),
        run_and_return: true,
        ..Default::default()
    };
    eframe::run_native(
        "PulsoPC",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, screenshot, page, inst)))),
    )
}

pub use eframe::egui;

/// "1000x640" -> [1000.0, 640.0]. Recusa valores fora de 200..=4000 ou mal formados.
fn parse_size(s: &str) -> Option<[f32; 2]> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let (w, h) = (w.trim().parse::<f32>().ok()?, h.trim().parse::<f32>().ok()?);
    let ok = |v: f32| (200.0..=4000.0).contains(&v);
    (ok(w) && ok(h)).then_some([w, h])
}

/// Ícone da janela e da barra de tarefas, gerado no build (mesmo desenho do ícone do .exe).
fn app_icon() -> egui::IconData {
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

#[cfg(test)]
mod size_tests {
    use super::parse_size;

    #[test]
    fn parse_size_aceita_so_tamanhos_razoaveis() {
        assert_eq!(parse_size("1000x640"), Some([1000.0, 640.0]));
        assert_eq!(parse_size("1000X640"), Some([1000.0, 640.0]));
        assert_eq!(parse_size("100x640"), None);
        assert_eq!(parse_size("1000"), None);
        assert_eq!(parse_size("abcx10"), None);
    }
}
