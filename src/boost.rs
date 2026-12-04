//! Game Boost 2.0: o que muda enquanto um jogo está aberto e volta sozinho quando ele fecha.
//!
//! Tudo aqui usa só APIs documentadas do Windows (prioridade, plano de energia, serviços,
//! resolução do timer): nada é injetado no jogo, para não conflitar com anti-cheat.

use crate::engine::Store;
use crate::sys;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;
use sysinfo::System;

/// Programas que o Game Boost nunca fecha nem rebaixa (voz, gravação e música).
pub const NEVER_TOUCH: &[&str] = &["discord.exe", "discordptb.exe", "discordcanary.exe", "obs64.exe", "obs32.exe", "obs.exe", "spotify.exe"];

/// Lançadores e auxiliares que ficam dentro das pastas de jogos mas não são o jogo.
const NOT_GAMES: &[&str] = &[
    "steam.exe",
    "steamwebhelper.exe",
    "epicgameslauncher.exe",
    "epicwebhelper.exe",
    "riotclientservices.exe",
    "riotclientux.exe",
    "riotclientuxrender.exe",
    "riotclientcrashhandler.exe",
    "battle.net.exe",
    "agent.exe",
    "eadesktop.exe",
    "eabackgroundservice.exe",
    "unitycrashhandler64.exe",
    "unitycrashhandler32.exe",
    "crashreportclient.exe",
    "easyanticheat.exe",
    "easyanticheat_eos.exe",
    "beservice.exe",
    "vgtray.exe",
];

/// Serviços pausados durante o jogo: Windows Update, entrega de atualizações e indexação.
const PAUSE_SERVICES: &[&str] = &["wuauserv", "UsoSvc", "WSearch"];

/// O que precisa ser desfeito ao fechar o jogo. Fica salvo no estado: se o PC desligar com o
/// jogo aberto, a próxima abertura do app desfaz.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BoostRestore {
    pub plan: Option<String>,
    pub services: Vec<String>,
}

/// Uma sessão de jogo em andamento.
pub struct Session {
    pub game: String,
    pub start: Instant,
    pub lowered: Vec<u32>,
    pub peak_ram: u64,
    pub cpu_sum: f32,
    pub cpu_n: u32,
}

/// Pastas onde as lojas instalam jogos (em minúsculas). Um processo que roda de dentro delas é
/// tratado como jogo.
pub fn game_roots() -> Vec<String> {
    let mut roots: Vec<PathBuf> = Vec::new();
    // Steam: todas as bibliotecas.
    if let Some(crate::engine::RegPrev::Str(s)) = sys::reg_read(crate::tweaks::Root::Cu, r"Software\Valve\Steam", "SteamPath") {
        let steam = PathBuf::from(s);
        roots.push(steam.join("steamapps").join("common"));
        if let Ok(vdf) = std::fs::read_to_string(steam.join("steamapps").join("libraryfolders.vdf")) {
            for l in vdf.lines().map(str::trim).filter(|l| l.starts_with("\"path\"")) {
                if let Some(p) = l.split('"').nth(3) {
                    roots.push(PathBuf::from(p.replace("\\\\", "\\")).join("steamapps").join("common"));
                }
            }
        }
    }
    // Epic: um manifesto por jogo, com a pasta de instalação.
    let pd = std::env::var("ProgramData").unwrap_or_else(|_| r"C:\ProgramData".into());
    if let Ok(rd) = std::fs::read_dir(PathBuf::from(&pd).join(r"Epic\EpicGamesLauncher\Data\Manifests")) {
        for e in rd.flatten() {
            if let Ok(t) = std::fs::read_to_string(e.path()) {
                if let Ok(v) = serde_json::from_str::<serde_json::Value>(&t) {
                    if let Some(p) = v.get("InstallLocation").and_then(|x| x.as_str()) {
                        roots.push(PathBuf::from(p));
                    }
                }
            }
        }
    }
    // Xbox / Game Pass e Riot: pastas padrão em cada disco.
    for letter in b'C'..=b'Z' {
        let d = format!("{}:\\", letter as char);
        for sub in ["XboxGames", "Riot Games", "Games"] {
            let p = PathBuf::from(&d).join(sub);
            if p.is_dir() {
                roots.push(p);
            }
        }
    }
    // Battle.net, EA, Ubisoft e GOG: pasta de instalação registrada no Windows.
    roots.extend(uninstall_locations(&["Blizzard", "Electronic Arts", "Ubisoft", "GOG", "Riot Games"]));
    let mut out: Vec<String> = roots.into_iter().filter(|p| p.is_dir()).map(|p| p.to_string_lossy().to_lowercase().trim_end_matches('\\').to_string() + "\\").collect();
    out.sort();
    out.dedup();
    out
}

fn uninstall_locations(publishers: &[&str]) -> Vec<PathBuf> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;
    let mut out = Vec::new();
    let keys = [
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (HKEY_CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (hive, path) in keys {
        let Ok(k) = RegKey::predef(hive).open_subkey(path) else { continue };
        for name in k.enum_keys().flatten() {
            let Ok(sub) = k.open_subkey(&name) else { continue };
            let publisher: String = sub.get_value("Publisher").unwrap_or_default();
            if !publishers.iter().any(|p| publisher.contains(p)) {
                continue;
            }
            let loc: String = sub.get_value("InstallLocation").unwrap_or_default();
            let loc = loc.trim().trim_matches('"');
            // A pasta do próprio lançador não conta: só a de um jogo.
            if !loc.is_empty() && !loc.to_lowercase().contains("launcher") && !loc.to_lowercase().ends_with("battle.net") {
                out.push(PathBuf::from(loc));
            }
        }
    }
    out
}

/// Este processo é um jogo? Pelo nome conhecido, pela lista manual ou por rodar de dentro da
/// pasta de uma loja de jogos.
pub fn is_game(name: &str, exe: &str, custom: &[String], roots: &[String]) -> bool {
    if NOT_GAMES.contains(&name) {
        return false;
    }
    crate::app::GAME_EXES.contains(&name) || (!exe.is_empty() && (custom.iter().any(|c| c == exe) || roots.iter().any(|r| exe.starts_with(r.as_str()))))
}

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
    fn timeEndPeriod(ms: u32) -> u32;
}

/// Começa a sessão: pausa serviços, troca o plano de energia, sobe a resolução do timer,
/// rebaixa os programas de fundo e fecha os da lista escolhida.
pub fn start(store: &Mutex<Store>, sys_info: &System, game_pids: &HashSet<u32>, game: String) -> Session {
    let (close_list, already) = {
        let s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        (s.boost_close.clone(), s.boost_restore.is_some())
    };
    let mut restore = BoostRestore::default();
    if !already {
        for svc in PAUSE_SERVICES {
            if sys::ps(&format!("(Get-Service -Name '{}' -ErrorAction SilentlyContinue).Status", svc)).map(|o| o.trim() == "Running").unwrap_or(false)
                && sys::ps(&format!("Stop-Service -Name '{}' -Force -ErrorAction Stop", svc)).is_ok()
            {
                restore.services.push(svc.to_string());
            }
        }
        // Plano de alto desempenho só na tomada: na bateria o jogo esquentaria e drenaria tudo.
        if sys::on_ac_power() {
            let plans = sys::power_plans();
            let fast_active = [sys::PLAN_ULTIMATE, sys::PLAN_HIGH].iter().any(|g| sys::plan_for(&plans, g).map(|p| p.active).unwrap_or(false));
            if let Some(active) = plans.iter().find(|p| p.active) {
                if !fast_active && crate::engine::valid_guid(&active.guid) && sys::set_power_plan(sys::PLAN_HIGH).is_ok() {
                    restore.plan = Some(active.guid.clone());
                }
            }
        }
        let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.boost_restore = Some(restore);
        s.save();
    }
    unsafe {
        timeBeginPeriod(1);
    }
    // Fecha os programas escolhidos pela pessoa (fechamento normal, como clicar no X).
    let close: Vec<String> = close_list.iter().map(|c| c.to_lowercase()).filter(|c| !NEVER_TOUCH.contains(&c.as_str())).collect();
    let mut closed = Vec::new();
    for c in &close {
        if sys_info.processes().values().any(|p| p.name().to_string_lossy().to_lowercase() == *c) && sys::run("taskkill.exe", &["/IM", c]).is_ok() {
            closed.push(c.clone());
        }
    }
    // Rebaixa o resto que está em prioridade normal (menos sistema, jogo e a lista protegida).
    let windir = sys::env_path("SystemRoot").to_string_lossy().to_lowercase();
    let me = std::process::id();
    let mut lowered = Vec::new();
    for (pid, p) in sys_info.processes() {
        let id = pid.as_u32();
        let name = p.name().to_string_lossy().to_lowercase();
        let exe = p.exe().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if id == me || game_pids.contains(&id) || exe.is_empty() || exe.starts_with(&windir) || NEVER_TOUCH.contains(&name.as_str()) || crate::pages_data::is_protected(&name) {
            continue;
        }
        if sys::get_priority(id) == Some(sys::PRIO_NORMAL) && sys::set_priority(id, sys::PRIO_BELOW) {
            lowered.push(id);
        }
    }
    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let extra = if closed.is_empty() { String::new() } else { format!(", fechados: {}", closed.join(", ")) };
    s.log(format!("Game Boost: sessão de {} começou ({} programas de fundo rebaixados{})", game, lowered.len(), extra), None);
    s.save();
    Session { game, start: Instant::now(), lowered, peak_ram: 0, cpu_sum: 0.0, cpu_n: 0 }
}

/// Fecha a sessão: devolve tudo como estava e grava o resumo no Histórico.
pub fn end(store: &Mutex<Store>, sess: Session) {
    for pid in &sess.lowered {
        if sys::get_priority(*pid) == Some(sys::PRIO_BELOW) {
            sys::set_priority(*pid, sys::PRIO_NORMAL);
        }
    }
    unsafe {
        timeEndPeriod(1);
    }
    restore_pending(store);
    let mins = sess.start.elapsed().as_secs() / 60;
    let cpu = if sess.cpu_n > 0 { sess.cpu_sum / sess.cpu_n as f32 } else { 0.0 };
    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    s.log(
        format!("Sessão de jogo: {}, {} min, CPU média {:.0}%, pico de RAM {}. Tudo voltou ao normal.", sess.game, mins, cpu, sys::fmt_bytes(sess.peak_ram)),
        None,
    );
    s.save();
}

/// Desfaz o que ficou pendente (serviços e plano). Chamado ao fim da sessão e ao abrir o app,
/// caso o PC tenha desligado com um jogo aberto.
pub fn restore_pending(store: &Mutex<Store>) {
    let pending = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).boost_restore.clone();
    let Some(r) = pending else { return };
    if let Some(g) = &r.plan {
        if crate::engine::valid_guid(g) {
            let _ = sys::set_power_plan(g);
        }
    }
    for svc in &r.services {
        if PAUSE_SERVICES.contains(&svc.as_str()) {
            let _ = sys::ps(&format!("Start-Service -Name '{}' -ErrorAction SilentlyContinue", svc));
        }
    }
    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    s.boost_restore = None;
    s.save();
}

/// Nome mais apresentável para o jogo (nome da pasta da loja, ou do .exe).
pub fn game_label(exe: &str, name: &str, roots: &[String]) -> String {
    for r in roots {
        if let Some(rest) = exe.strip_prefix(r.as_str()) {
            if let Some(first) = rest.split('\\').next().filter(|s| !s.is_empty() && !s.ends_with(".exe")) {
                return first.to_string();
            }
        }
    }
    name.trim_end_matches(".exe").to_string()
}

/// Contagem simples de quantos processos de cada jogo estão abertos (para escolher o principal).
pub fn main_game(found: &HashMap<u32, (String, u64)>) -> Option<String> {
    found.values().max_by_key(|(_, mem)| *mem).map(|(n, _)| n.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_jogo_pela_pasta_da_loja() {
        let roots = vec![r"d:\steamlibrary\steamapps\common\".to_string()];
        assert!(is_game("eldenring.exe", r"d:\steamlibrary\steamapps\common\elden ring\game\eldenring.exe", &[], &roots));
        assert!(!is_game("steam.exe", r"d:\steamlibrary\steamapps\common\x\steam.exe", &[], &roots));
        assert!(!is_game("chrome.exe", r"c:\program files\google\chrome\chrome.exe", &[], &roots));
        assert_eq!(game_label(r"d:\steamlibrary\steamapps\common\elden ring\game\eldenring.exe", "eldenring.exe", &roots), "elden ring");
    }

    #[test]
    fn nunca_fecha_voz_gravacao_musica() {
        for n in ["discord.exe", "obs64.exe", "spotify.exe"] {
            assert!(NEVER_TOUCH.contains(&n));
        }
    }
}
