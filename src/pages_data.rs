//! Listas e funções de apoio das páginas (limpeza, cache de apps, jogos).

use crate::sys;
use crate::tweaks::Root;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub struct CleanTarget {
    pub name: &'static str,
    pub desc: &'static str,
    pub paths: Vec<PathBuf>,
    pub admin: bool,
    pub recycle: bool,
}

pub struct AppCache {
    pub name: &'static str,
    pub section: &'static str,
    pub process: &'static str,
    pub dirs: Vec<PathBuf>,
}

#[derive(Clone)]
pub struct GameEntry {
    pub name: String,
    pub exe: String,
    pub source: &'static str,
}

pub fn clean_targets() -> Vec<CleanTarget> {
    let la = sys::env_path("LOCALAPPDATA");
    let win = sys::env_path("SystemRoot");
    let wer = sys::env_path("ProgramData").join("Microsoft").join("Windows").join("WER");
    vec![
        CleanTarget { name: "Temporários do usuário", desc: "Arquivos que programas deixaram para trás na sua pasta Temp (só os com mais de 24 h).", paths: vec![std::env::temp_dir()], admin: false, recycle: false },
        CleanTarget { name: "Temporários do Windows", desc: "A pasta Temp do próprio Windows (só os com mais de 24 h).", paths: vec![win.join("Temp")], admin: true, recycle: false },
        CleanTarget { name: "Cache do Windows Update", desc: "Instaladores de atualizações que já foram aplicadas.", paths: vec![win.join("SoftwareDistribution").join("Download")], admin: true, recycle: false },
        CleanTarget { name: "Otimização de Entrega", desc: "Pedaços de atualizações guardados para outros PCs.", paths: vec![win.join("SoftwareDistribution").join("DeliveryOptimization")], admin: true, recycle: false },
        CleanTarget {
            name: "Cache de shaders (DirectX/GPU)",
            desc: "O jogo recompila os shaders na primeira vez que abrir.",
            paths: vec![la.join("D3DSCache"), la.join("NVIDIA").join("DXCache"), la.join("NVIDIA").join("GLCache"), la.join("AMD").join("DxCache"), la.join("AMD").join("DxcCache")],
            admin: false,
            recycle: false,
        },
        CleanTarget { name: "Despejos de memória", desc: "Arquivos de travamento que só servem para diagnóstico.", paths: vec![win.join("Minidump"), la.join("CrashDumps")], admin: true, recycle: false },
        CleanTarget { name: "Relatórios de erro", desc: "Relatórios do Windows Error Reporting.", paths: vec![wer.join("ReportArchive"), wer.join("ReportQueue")], admin: true, recycle: false },
        CleanTarget { name: "Logs do Windows", desc: "Registros antigos de instalação e manutenção.", paths: vec![win.join("Logs").join("CBS"), win.join("Logs").join("DISM")], admin: true, recycle: false },
        CleanTarget { name: "Lixeira", desc: "Tudo o que está na Lixeira.", paths: vec![], admin: false, recycle: true },
    ]
}

pub fn app_caches() -> Vec<AppCache> {
    let la = sys::env_path("LOCALAPPDATA");
    let ra = sys::env_path("APPDATA");
    let chromium = |base: PathBuf| {
        vec![base.join("Default").join("Cache"), base.join("Default").join("Code Cache"), base.join("Default").join("GPUCache"), base.join("ShaderCache"), base.join("GrShaderCache")]
    };
    let electron = |base: PathBuf| vec![base.join("Cache"), base.join("Code Cache"), base.join("GPUCache")];
    let mut firefox = Vec::new();
    if let Ok(rd) = std::fs::read_dir(la.join("Mozilla").join("Firefox").join("Profiles")) {
        for e in rd.flatten() {
            firefox.push(e.path().join("cache2"));
        }
    }
    let epic = la.join("EpicGamesLauncher").join("Saved");
    vec![
        AppCache { name: "Google Chrome", section: "Navegadores", process: "chrome.exe", dirs: chromium(la.join("Google").join("Chrome").join("User Data")) },
        AppCache { name: "Microsoft Edge", section: "Navegadores", process: "msedge.exe", dirs: chromium(la.join("Microsoft").join("Edge").join("User Data")) },
        AppCache { name: "Brave", section: "Navegadores", process: "brave.exe", dirs: chromium(la.join("BraveSoftware").join("Brave-Browser").join("User Data")) },
        AppCache { name: "Opera GX", section: "Navegadores", process: "opera.exe", dirs: vec![la.join("Opera Software").join("Opera GX Stable").join("Cache")] },
        AppCache { name: "Firefox", section: "Navegadores", process: "firefox.exe", dirs: firefox },
        AppCache { name: "Discord", section: "Comunicação", process: "discord.exe", dirs: electron(ra.join("discord")) },
        AppCache { name: "Microsoft Teams", section: "Comunicação", process: "ms-teams.exe", dirs: electron(ra.join("Microsoft").join("Teams")) },
        AppCache { name: "Spotify", section: "Mídia e ferramentas", process: "spotify.exe", dirs: vec![la.join("Spotify").join("Data"), la.join("Spotify").join("Browser")] },
        AppCache { name: "VS Code", section: "Mídia e ferramentas", process: "code.exe", dirs: electron(ra.join("Code")) },
        AppCache { name: "Steam", section: "Lançadores de jogos", process: "steam.exe", dirs: vec![la.join("Steam").join("htmlcache")] },
        AppCache { name: "Epic Games Launcher", section: "Lançadores de jogos", process: "epicgameslauncher.exe", dirs: vec![epic.join("webcache"), epic.join("webcache_4147"), epic.join("webcache_4430")] },
        AppCache { name: "Battle.net", section: "Lançadores de jogos", process: "battle.net.exe", dirs: vec![la.join("Battle.net").join("BrowserCaches"), la.join("Blizzard Entertainment").join("Battle.net").join("Cache")] },
        AppCache { name: "EA app", section: "Lançadores de jogos", process: "eadesktop.exe", dirs: vec![la.join("Electronic Arts").join("EA Desktop").join("CEF")] },
    ]
}

pub fn steam_games() -> Vec<GameEntry> {
    let mut out = Vec::new();
    let steam = sys::reg_read(Root::Cu, r"Software\Valve\Steam", "SteamPath").and_then(|v| match v {
        crate::engine::RegPrev::Str(s) => Some(PathBuf::from(s)),
        _ => None,
    });
    let Some(steam) = steam else { return out };
    let mut libs = vec![steam.clone()];
    if let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
        for l in vdf.lines() {
            let l = l.trim();
            if l.starts_with("\"path\"") {
                if let Some(p) = l.split('"').nth(3) {
                    libs.push(PathBuf::from(p.replace("\\\\", "\\")));
                }
            }
        }
    }
    let mut seen = HashSet::new();
    for lib in libs {
        let Ok(rd) = std::fs::read_dir(lib.join("steamapps").join("common")) else { continue };
        for e in rd.flatten() {
            let dir = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with("Steamworks") || name.contains("Redist") || !seen.insert(name.clone()) {
                continue;
            }
            if let Some(exe) = biggest_exe(&dir, 2) {
                out.push(GameEntry { name, exe: exe.to_string_lossy().to_string(), source: "Steam" });
            }
        }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}

fn biggest_exe(dir: &Path, depth: u32) -> Option<PathBuf> {
    let mut best: Option<(u64, PathBuf)> = None;
    let mut stack = vec![(dir.to_path_buf(), 0u32)];
    while let Some((d, lvl)) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if lvl < depth {
                    stack.push((p, lvl + 1));
                }
                continue;
            }
            let n = e.file_name().to_string_lossy().to_lowercase();
            if !n.ends_with(".exe") || ["unins", "crash", "setup", "redist", "vc_", "dxsetup", "report", "helper", "launcher"].iter().any(|b| n.contains(b)) {
                continue;
            }
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            if best.as_ref().map(|b| len > b.0).unwrap_or(true) {
                best = Some((len, p));
            }
        }
    }
    best.map(|b| b.1)
}

pub const GPU_PREF: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";
pub const LAYERS: &str = r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers";

pub fn game_optimized(exe: &str) -> bool {
    matches!(sys::reg_read(Root::Cu, GPU_PREF, exe), Some(crate::engine::RegPrev::Str(s)) if s.contains("GpuPreference=2"))
}

pub fn is_protected(name: &str) -> bool {
    let n = name.to_lowercase();
    [
        "system", "registry", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe", "lsass.exe", "svchost.exe", "dwm.exe",
        "memory compression", "secure system", "idle", "system idle process", "pulso-pc.exe", "fontdrvhost.exe",
    ]
    .iter()
    .any(|p| n == *p)
}

pub fn measure_cleanup() -> Vec<u64> {
    clean_targets()
        .iter()
        .map(|tg| if tg.recycle { recycle_size() } else { tg.paths.iter().map(|p| sys::dir_size(p, &|| false).0).sum() })
        .collect()
}

pub fn recycle_size() -> u64 {
    sys::ps("$s = 0; (New-Object -ComObject Shell.Application).NameSpace(10).Items() | ForEach-Object { $s += $_.Size }; $s")
        .ok()
        .and_then(|s| s.trim().parse::<f64>().ok())
        .map(|v| v as u64)
        .unwrap_or(0)
}

pub fn free_space_c() -> u64 {
    let d = sysinfo::Disks::new_with_refreshed_list();
    let sd = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
    d.list().iter().find(|x| x.mount_point().to_string_lossy().to_uppercase().starts_with(&sd)).map(|x| x.available_space()).unwrap_or(0)
}

/// A pasta escolhida para procurar pastas vazias pode ser usada? Recusa caminhos relativos e
/// qualquer coisa dentro do Windows, de Arquivos de Programas, de ProgramData ou de AppData
/// (programas e o próprio Windows contam com pastas vazias ali).
pub fn empty_root_allowed(root: &Path) -> bool {
    if !root.is_absolute() || !root.is_dir() {
        return false;
    }
    let me = root.to_string_lossy().to_lowercase().replace('/', "\\");
    let me = me.trim_end_matches('\\').to_string() + "\\";
    let inside = |var: &str| {
        std::env::var(var)
            .ok()
            .filter(|v| !v.is_empty())
            .map(|v| {
                let b = v.to_lowercase().trim_end_matches('\\').to_string() + "\\";
                me.starts_with(&b)
            })
            .unwrap_or(false)
    };
    let protected = ["SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "ProgramData", "APPDATA", "LOCALAPPDATA"];
    !protected.iter().any(|v| inside(v)) && !me.contains("\\appdata\\") && !me.contains("\\windows\\") && !me.contains("\\program files")
}

/// Pastas sem nenhum arquivo dentro (nem nas subpastas). Pula pastas do sistema e ocultas.
/// A lista sai das mais fundas para as de cima, para apagar de dentro para fora.
pub fn find_empty_dirs(root: &Path) -> Vec<PathBuf> {
    fn walk(d: &Path, out: &mut Vec<PathBuf>, depth: u32) -> bool {
        if depth > 40 {
            return false;
        }
        let Ok(rd) = std::fs::read_dir(d) else { return false };
        let mut empty = true;
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else {
                empty = false;
                continue;
            };
            if ft.is_symlink() {
                empty = false;
                continue;
            }
            if ft.is_dir() {
                let name = e.file_name().to_string_lossy().to_lowercase();
                let skip = name.starts_with('.')
                    || ["appdata", "windows", "program files", "program files (x86)", "programdata", "$recycle.bin", "system volume information", "node_modules", "onedrive"].contains(&name.as_str());
                if skip {
                    empty = false;
                    continue;
                }
                if !walk(&e.path(), out, depth + 1) {
                    empty = false;
                }
            } else {
                empty = false;
            }
        }
        if empty && depth > 0 {
            out.push(d.to_path_buf());
        }
        empty
    }
    let mut out = Vec::new();
    walk(root, &mut out, 0);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasta_vazia_so_fora_do_sistema() {
        assert!(!empty_root_allowed(Path::new("relativo")));
        assert!(!empty_root_allowed(Path::new("C:\\Windows")));
        assert!(!empty_root_allowed(Path::new("C:\\Windows\\System32")));
        assert!(!empty_root_allowed(Path::new("C:\\Program Files")));
        if let Ok(a) = std::env::var("APPDATA") {
            assert!(!empty_root_allowed(Path::new(&a)));
        }
        if let Ok(a) = std::env::var("ProgramData") {
            assert!(!empty_root_allowed(Path::new(&a)));
        }
        assert!(!empty_root_allowed(Path::new("C:\\pasta-que-nao-existe-pulsopc")));
        assert!(empty_root_allowed(Path::new(env!("CARGO_MANIFEST_DIR"))));
    }
}
