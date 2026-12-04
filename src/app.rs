//! Janela principal: navegação, tarefas em segundo plano, nota e Otimização Rápida.

use crate::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};
use crate::engine::{self, Status, Store};
use crate::pages::PageState;
use crate::sys;
use crate::tweaks::{Cat, Kind, Risk, Tweak, TWEAKS};
use crate::ui::{self, Theme};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use sysinfo::{Disks, ProcessesToUpdate, System};

pub type Shared<T> = Arc<Mutex<T>>;

pub fn shared<T>(v: T) -> Shared<T> {
    Arc::new(Mutex::new(v))
}

#[derive(Clone, Default)]
pub struct Job {
    pub running: bool,
    pub progress: f32,
    pub stage: String,
    pub result: Option<Result<String, String>>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Dashboard,
    Tweaks,
    InputLag,
    Games,
    Apps,
    Memory,
    Network,
    Hardware,
    Cleanup,
    Debloat,
    Updates,
    Processes,
    Personalize,
    Settings,
}

impl Page {
    pub fn from_arg(s: &str) -> Option<Page> {
        Some(match s {
            "dashboard" => Page::Dashboard,
            "tweaks" => Page::Tweaks,
            "input-lag" => Page::InputLag,
            "games" => Page::Games,
            "apps" => Page::Apps,
            "memory" => Page::Memory,
            "network" => Page::Network,
            "hardware" => Page::Hardware,
            "cleanup" => Page::Cleanup,
            "debloat" => Page::Debloat,
            "updates" => Page::Updates,
            "processes" => Page::Processes,
            "personalize" => Page::Personalize,
            "settings" => Page::Settings,
            _ => return None,
        })
    }
}

/// (página, ícone, nome) de cada item do menu.
type NavItem = (Page, &'static str, &'static str);
const NAV: &[(Option<&str>, &[NavItem])] = &[
    (None, &[(Page::Dashboard, "🏠", "Dashboard")]),
    (
        Some("OTIMIZAÇÃO"),
        &[
            (Page::Tweaks, "🚀", "FPS Boost"),
            (Page::InputLag, "🖱", "Input Lag"),
            (Page::Games, "🎮", "Game Boost"),
            (Page::Apps, "📦", "Apps"),
            (Page::Memory, "💾", "Memória"),
            (Page::Network, "🌐", "Rede"),
            (Page::Hardware, "🔧", "BIOS"),
        ],
    ),
    (
        Some("SISTEMA"),
        &[
            (Page::Cleanup, "🗑", "Limpeza"),
            (Page::Debloat, "✂", "Debloat"),
            (Page::Updates, "🔄", "Atualizações"),
            (Page::Processes, "📊", "Processos"),
            (Page::Personalize, "🎨", "Personalização"),
        ],
    ),
];

#[derive(Clone, Default)]
pub struct QuickResult {
    pub before: u32,
    pub applied: Vec<&'static str>,
    pub already: usize,
    pub failed: Vec<(&'static str, String)>,
    pub skipped: Vec<(&'static str, &'static str)>,
    pub reboot: usize,
    pub logon: usize,
    pub cleanup: u64,
    pub memory: u64,
    pub memory_skipped: Option<u32>,
    pub plan: String,
    pub restore: String,
    pub ram_used_before: u64,
    pub ram_used_after: u64,
    pub after: u32,
}

/// Pontos dos ajustes (0 a 75): peso dos ajustes de desempenho ligados ÷ peso dos compatíveis.
pub fn tweak_points(st: &HashMap<&'static str, Status>) -> f32 {
    let mut total = 0u32;
    let mut ok = 0u32;
    for t in TWEAKS.iter().filter(|t| t.kind == Kind::Perf && crate::profile::visible(t)) {
        match st.get(t.id) {
            Some(Status::Unsupported) | None | Some(Status::Unknown) => {}
            Some(Status::Applied) => {
                total += t.weight();
                ok += t.weight();
            }
            Some(_) => total += t.weight(),
        }
    }
    if total == 0 {
        75.0
    } else {
        75.0 * ok as f32 / total as f32
    }
}

/// Saúde do momento (cada parte de 0 a 100): RAM em uso, espaço livre, programas de inicialização. Estimado.
pub fn health_from(ram_pct: f32, disk_free_frac: Option<f32>, startup_n: usize) -> (f32, f32, f32) {
    let ram = (100.0 - (ram_pct - 60.0).max(0.0) * 2.5).clamp(0.0, 100.0);
    let disk = disk_free_frac.map(|f| (f * 100.0 * 5.0).min(100.0)).unwrap_or(100.0);
    let startup = (100.0 - (startup_n as f32 - 5.0).max(0.0) * 8.0).clamp(0.0, 100.0);
    (ram, disk, startup)
}

pub fn score_from(tweak_pts: f32, health: f32) -> u32 {
    (tweak_pts + health * 0.25).round().clamp(0.0, 100.0) as u32
}

/// Saúde medida agora, fora da interface (usada dentro da Otimização Rápida).
pub fn health_now() -> (f32, f32) {
    let mut s = System::new();
    s.refresh_memory();
    let total = s.total_memory().max(1) as f32;
    let ram_pct = (total - s.available_memory() as f32) / total * 100.0;
    let sd = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
    let disks = Disks::new_with_refreshed_list();
    let disk = disks
        .list()
        .iter()
        .find(|d| d.mount_point().to_string_lossy().to_uppercase().starts_with(&sd))
        .map(|d| d.available_space() as f32 / d.total_space().max(1) as f32);
    let (a, b, c) = health_from(ram_pct, disk, sys::startup_items().iter().filter(|i| i.enabled).count());
    ((a + b + c) / 3.0, ram_pct)
}

pub struct ScoreGap {
    pub label: String,
    pub pts: f32,
    pub action: GapAction,
}

#[derive(Clone, Copy)]
pub enum GapAction {
    Tweak(&'static Tweak),
    FreeMemory,
    Cleanup,
    Startup,
}

pub const QUICK_STAGES: &[&str] = &[
    "Medindo o desempenho (antes)",
    "Verificando configurações",
    "Identificando melhorias",
    "Criando ponto de restauração",
    "Aplicando otimizações",
    "Limpando arquivos temporários",
    "Liberando memória",
    "Validando resultado",
];

/// "Pouca RAM" no original: RAM total deslocada 33 bits para a direita dá zero (< 8 GiB). Fonte 0x14021cf57.
pub const LOW_RAM_SHIFT: u32 = 33;
/// Ajustes que o original lista junto da regra "hdd" (tabela de ids em 0x140ec4aa8).
pub const HDD_SENSITIVE: &[&str] = &["disable-prefetch", "disable-sysmain", "disable-ntfs-lastaccess"];
/// Ajuste que o original lista junto da regra "low-ram" (mesma tabela).
pub const LOW_RAM_SENSITIVE: &[&str] = &["disable-paging-executive"];

/// Uso de RAM abaixo deste valor: a Otimização Rápida não libera memória (estimado).
pub const QUICK_MEMORY_MIN_PERCENT: u32 = 60;

pub const GAME_EXES: &[&str] = &[
    "cs2.exe", "csgo.exe", "valorant-win64-shipping.exe", "fortniteclient-win64-shipping.exe", "r5apex.exe", "r5apex_dx12.exe",
    "league of legends.exe", "dota2.exe", "overwatch.exe", "gta5.exe", "gta5_enhanced.exe", "rdr2.exe", "robloxplayerbeta.exe",
    "rocketleague.exe", "eldenring.exe", "cod.exe", "bf2042.exe", "tslgame.exe", "rainbowsix.exe", "rainbowsix_vulkan.exe",
    "marvel-win64-shipping.exe", "deadlock.exe", "escapefromtarkov.exe", "warframe.x64.exe", "destiny2.exe", "cyberpunk2077.exe",
    "witcher3.exe", "forzahorizon5.exe", "minecraft.windows.exe", "fc25.exe", "fc26.exe", "eafc25.exe", "pathofexile.exe",
];

pub struct App {
    pub theme: Theme,
    pub page: Page,
    pub store: Shared<Store>,
    pub status: Shared<HashMap<&'static str, Status>>,
    pub scan_pending: Shared<usize>,
    pub busy: Shared<HashSet<&'static str>>,
    pub tweak_err: Shared<HashMap<&'static str, String>>,
    pub jobs: HashMap<String, Shared<Job>>,
    pub sys: System,
    pub disks: Disks,
    pub last_fast: Instant,
    pub last_procs: Instant,
    pub cpu_now: f32,
    pub cpu_hist: Vec<f32>,
    pub ram_hist: Vec<f32>,
    pub ping_hist: Vec<f32>,
    pub ping: Shared<Option<f32>>,
    pub admin: bool,
    pub toast: Option<(String, bool, Instant)>,
    pub quick_open: bool,
    pub quick: Shared<Option<QuickResult>>,
    pub ps: PageState,
    /// Itens marcáveis do menu da bandeja (Game Boost e perfis).
    pub tray_checks: Option<(tray_icon::menu::CheckMenuItem, Vec<(crate::profile::Profile, tray_icon::menu::CheckMenuItem)>)>,
    pub boosted: Shared<HashSet<u32>>,
    /// Alertas de memória vindos do serviço de fundo (vazamentos e RAM sempre alta).
    pub mem_alerts: Shared<crate::service::MemAlerts>,
    /// Janela do app (para mostrar/esconder pela bandeja e por outra cópia).
    pub hwnd: Arc<AtomicIsize>,
    /// Janela escondida na bandeja.
    pub hidden: Arc<AtomicBool>,
    /// Ainda não escondemos a janela na partida (o app sempre abre em segundo plano, na bandeja).
    boot_hidden_pending: bool,
    /// Gráficos e leituras ao vivo parados (janela minimizada ou na bandeja).
    pub paused: Arc<AtomicBool>,
    pub quitting: Arc<AtomicBool>,
    pub tray: Option<tray_icon::TrayIcon>,
    pub update_avail: Shared<Option<crate::update::Release>>,
    pub update_msg: Shared<String>,
    screenshot: Option<PathBuf>,
    frames: u32,
    shot_sent: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, screenshot: Option<PathBuf>, page: Option<String>, inst: Option<crate::instance::Instance>) -> App {
        let store = Store::load();
        let theme = theme_from_store(&store);
        theme.apply(&cc.egui_ctx);
        cc.egui_ctx.set_zoom_factor(store.ui_scale.unwrap_or(1.0).clamp(0.9, 1.3));
        let mut sys = System::new_all();
        sys.refresh_all();
        let mut app = App {
            theme,
            page: page.as_deref().and_then(Page::from_arg).unwrap_or(Page::Dashboard),
            store: shared(store),
            status: shared(HashMap::new()),
            scan_pending: shared(0),
            busy: shared(HashSet::new()),
            tweak_err: shared(HashMap::new()),
            jobs: HashMap::new(),
            sys,
            disks: Disks::new_with_refreshed_list(),
            last_fast: Instant::now() - Duration::from_secs(5),
            last_procs: Instant::now(),
            cpu_now: 0.0,
            cpu_hist: Vec::new(),
            ram_hist: Vec::new(),
            ping_hist: Vec::new(),
            ping: shared(None),
            admin: sys::is_admin(),
            toast: None,
            quick_open: false,
            quick: shared(None),
            ps: PageState::new(),
            boosted: shared(HashSet::new()),
            tray_checks: None,
            mem_alerts: shared(Default::default()),
            hwnd: Arc::new(AtomicIsize::new(0)),
            hidden: Arc::new(AtomicBool::new(false)),
            boot_hidden_pending: screenshot.is_none(),
            paused: Arc::new(AtomicBool::new(false)),
            quitting: Arc::new(AtomicBool::new(false)),
            tray: None,
            update_avail: shared(None),
            update_msg: shared(String::new()),
            screenshot,
            frames: 0,
            shot_sent: false,
        };
        app.scan_all(&cc.egui_ctx);
        // Tipo de PC: leitura rápida agora, placa de vídeo e gabinete em segundo plano.
        crate::profile::detect_quick(app.sys.total_memory(), app.system_disk().map(|d| d.2));
        {
            let c = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                crate::profile::detect_full();
                c.request_repaint();
            });
        }
        let ping = app.ping.clone();
        let ctx = cc.egui_ctx.clone();
        let paused = app.paused.clone();
        let hidden_ping = app.hidden.clone();
        std::thread::spawn(move || loop {
            // Escondido na bandeja ou pausado: não mede nem acorda a interface.
            if !paused.load(Ordering::Relaxed) && !hidden_ping.load(Ordering::Relaxed) {
                let v = sys::tcp_ping("1.1.1.1:443").or_else(|| sys::tcp_ping("8.8.8.8:443"));
                *ping.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = v;
                ctx.request_repaint();
            }
            std::thread::sleep(Duration::from_secs(3));
        });
        app.start_background_service();
        if app.screenshot.is_none() {
            app.start_tray(&cc.egui_ctx);
            if let Some(i) = inst {
                let (hwnd, hidden, c) = (app.hwnd.clone(), app.hidden.clone(), cc.egui_ctx.clone());
                crate::instance::watch(i.event, move || {
                    crate::instance::show_window(&hwnd);
                    hidden.store(false, Ordering::Relaxed);
                    c.request_repaint();
                });
            }
            app.check_updates(&cc.egui_ctx, false);
            crate::pages5::on_start(app.store.clone(), cc.egui_ctx.clone());
        }
        app
    }

    // ------------------------------------------------------------ tarefas

    pub fn spawn<F>(&mut self, name: &str, ctx: &egui::Context, f: F)
    where
        F: FnOnce(&Shared<Job>) -> Result<String, String> + Send + 'static,
    {
        let job = shared(Job { running: true, ..Default::default() });
        self.jobs.insert(name.to_string(), job.clone());
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let r = f(&job);
            let mut j = job.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            j.running = false;
            j.progress = 1.0;
            j.result = Some(r);
            ctx.request_repaint();
        });
    }

    pub fn job(&self, name: &str) -> Option<Job> {
        self.jobs.get(name).map(|j| j.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone())
    }

    /// Se a tarefa terminou, tira da lista e devolve o resultado (para mostrar uma vez só).
    pub fn take_result(&mut self, name: &str) -> Option<Result<String, String>> {
        let done = self.job(name).filter(|j| !j.running)?;
        self.jobs.remove(name);
        done.result
    }

    pub fn running(&self, name: &str) -> bool {
        self.job(name).map(|j| j.running).unwrap_or(false)
    }

    pub fn toast(&mut self, msg: impl Into<String>, ok: bool) {
        self.toast = Some((msg.into(), ok, Instant::now()));
    }

    // ------------------------------------------------------------ ajustes

    /// Lê o estado de todos os ajustes em segundo plano.
    pub fn scan_all(&mut self, ctx: &egui::Context) {
        let list: Vec<&'static Tweak> = TWEAKS.iter().collect();
        *self.scan_pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = list.len();
        let (fast, slow): (Vec<_>, Vec<_>) = list.into_iter().partition(|t| !t.ops.iter().any(|o| matches!(o, crate::tweaks::Op::Cmd { .. })));
        let status = self.status.clone();
        let pending = self.scan_pending.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            for t in fast {
                let s = engine::status(t);
                status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, s);
                *pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner) -= 1;
            }
            c.request_repaint();
        });
        let chunks: Vec<Vec<&'static Tweak>> = slow.chunks(4).map(|c| c.to_vec()).collect();
        for chunk in chunks {
            let status = self.status.clone();
            let pending = self.scan_pending.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                for t in chunk {
                    let s = engine::status(t);
                    status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, s);
                    *pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner) -= 1;
                    c.request_repaint();
                }
            });
        }
    }

    pub fn tweak_status(&self, id: &str) -> Status {
        self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(id).copied().unwrap_or(Status::Unknown)
    }

    pub fn set_tweak(&mut self, t: &'static Tweak, on: bool, ctx: &egui::Context) {
        if t.needs_admin() && !self.admin {
            self.toast("Este ajuste precisa do modo administrador. Use o botão \"Executar como administrador\".", false);
            return;
        }
        // Já está sendo aplicado/desfeito: ignora o segundo clique.
        if !self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id) {
            return;
        }
        self.tweak_err.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(t.id);
        let (store, status, busy, errs, c) = (self.store.clone(), self.status.clone(), self.busy.clone(), self.tweak_err.clone(), ctx.clone());
        if on && self.admin {
            let today = sys::now_text().split(' ').next().unwrap_or("").to_string();
            if self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).last_restore_day.as_deref() != Some(today.as_str()) {
                self.toast("Criando um ponto de restauração antes da primeira mudança de hoje…", true);
            }
        }
        std::thread::spawn(move || {
            let _work = engine::work_lock();
            let r = if on {
                // Sem ponto de restauração (quando ele é possível), nada é mudado.
                engine::ensure_restore_point(&store).and_then(|_| engine::apply(t, &store))
            } else {
                engine::revert(t, &store)
            };
            let st = engine::status(t);
            status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, st);
            if let Err(e) = r {
                errs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, e);
            }
            busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(t.id);
            c.request_repaint();
        });
    }

    /// Aplica vários ajustes em sequência (botão "Aplicar todos").
    pub fn apply_many(&mut self, list: Vec<&'static Tweak>, ctx: &egui::Context) {
        let list: Vec<&'static Tweak> = {
            let busy = self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            list.into_iter().filter(|t| (self.admin || !t.needs_admin()) && !busy.contains(t.id)).collect()
        };
        if list.is_empty() {
            self.toast("Nada a aplicar aqui (alguns ajustes precisam do modo administrador).", false);
            return;
        }
        for t in &list {
            self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id);
        }
        let (store, status, busy, errs, c) = (self.store.clone(), self.status.clone(), self.busy.clone(), self.tweak_err.clone(), ctx.clone());
        std::thread::spawn(move || {
            let _work = engine::work_lock();
            if let Err(e) = engine::ensure_restore_point(&store) {
                for t in &list {
                    errs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, e.clone());
                    busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(t.id);
                }
                c.request_repaint();
                return;
            }
            let mut ok: Vec<&'static str> = Vec::new();
            for t in list {
                let r = engine::apply(t, &store);
                let st = engine::status(t);
                status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, st);
                match r {
                    Ok(_) => ok.push(t.id),
                    Err(e) => {
                        errs.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, e);
                    }
                }
                busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(t.id);
                c.request_repaint();
            }
            // Modo seguro: se o Windows passar a cair depois deste lote, ele é desfeito sozinho.
            crate::backup::arm(&ok);
        });
    }

    /// Ajustes que os botões "Aplicar todos os seguros" / "Aplicar categoria" podem ligar sozinhos:
    /// só risco baixo, e respeitando o perfil (notebook, bateria, HD, pouca RAM) como o "Otimizar tudo".
    pub fn auto_ok(&self, t: &Tweak) -> bool {
        let hw = crate::profile::hw();
        t.risk == Risk::Low
            && crate::profile::quick_allows(self.profile(), &hw, t).is_ok()
            && !(self.has_hdd() && HDD_SENSITIVE.contains(&t.id))
            && !(self.low_ram() && LOW_RAM_SENSITIVE.contains(&t.id))
    }

    pub fn has_hdd(&self) -> bool {
        self.disks.list().iter().any(|d| matches!(d.kind(), sysinfo::DiskKind::HDD))
    }

    pub fn low_ram(&self) -> bool {
        (self.sys.total_memory() >> LOW_RAM_SHIFT) == 0
    }

    // ------------------------------------------------------------ nota

    pub fn ram_percent(&self) -> f32 {
        let total = self.sys.total_memory().max(1) as f32;
        (total - self.sys.available_memory() as f32) / total * 100.0
    }

    pub fn system_disk(&self) -> Option<(u64, u64, bool)> {
        let sd = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        self.disks
            .list()
            .iter()
            .find(|d| d.mount_point().to_string_lossy().to_uppercase().starts_with(&sd.to_uppercase()))
            .or_else(|| self.disks.list().first())
            .map(|d| (d.available_space(), d.total_space(), matches!(d.kind(), sysinfo::DiskKind::SSD)))
    }

    /// Saúde do momento: notas de 0 a 100 para RAM, espaço livre e programas de inicialização. Fórmula estimada.
    pub fn health_parts(&self) -> (f32, f32, f32) {
        let disk = self.system_disk().map(|(free, total, _)| free as f32 / total.max(1) as f32);
        health_from(self.ram_percent(), disk, self.ps.startup_count.unwrap_or(5))
    }

    pub fn health(&self) -> f32 {
        let (a, b, c) = self.health_parts();
        (a + b + c) / 3.0
    }

    /// O que falta para 100: cada ajuste pendente e cada item de saúde, com os pontos que vale.
    pub fn score_gaps(&self) -> Vec<ScoreGap> {
        let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let perf: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| t.kind == Kind::Perf && crate::profile::visible(t)).collect();
        let total: u32 = perf
            .iter()
            .filter(|t| !matches!(st.get(t.id), Some(Status::Unsupported) | Some(Status::Unknown) | None))
            .map(|t| t.weight())
            .sum();
        let mut v = Vec::new();
        if total > 0 {
            for t in perf {
                if matches!(st.get(t.id), Some(Status::NotApplied) | Some(Status::Partial) | Some(Status::NeedsAdmin)) {
                    v.push(ScoreGap { label: t.title.to_string(), pts: 75.0 * t.weight() as f32 / total as f32, action: GapAction::Tweak(t) });
                }
            }
        }
        drop(st);
        let (ram, disk, startup) = self.health_parts();
        let lost = |x: f32| 25.0 / 3.0 * (100.0 - x) / 100.0;
        if lost(ram) > 0.05 {
            v.push(ScoreGap { label: format!("Memória em uso alta ({:.0}%)", self.ram_percent()), pts: lost(ram), action: GapAction::FreeMemory });
        }
        if lost(disk) > 0.05 {
            v.push(ScoreGap { label: "Pouco espaço livre no disco do Windows".into(), pts: lost(disk), action: GapAction::Cleanup });
        }
        if lost(startup) > 0.05 {
            v.push(ScoreGap {
                label: format!("{} programas abrem junto com o Windows (o ideal é até 5)", self.ps.startup_count.unwrap_or(0)),
                pts: lost(startup),
                action: GapAction::Startup,
            });
        }
        v.sort_by(|a, b| b.pts.total_cmp(&a.pts));
        v
    }

    /// Quantos ajustes de desempenho já estavam aplicados antes de o app mexer (sem cópia de segurança nossa).
    pub fn preapplied_count(&self) -> usize {
        let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let store = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        TWEAKS
            .iter()
            .filter(|t| t.kind == Kind::Perf && matches!(st.get(t.id), Some(Status::Applied)) && !store.backups.contains_key(t.id))
            .count()
    }

    /// Nota de desempenho: 75% peso dos ajustes aplicados, 25% saúde do momento (estimado).
    pub fn score(&self) -> Option<u32> {
        // A nota aparece quando os ajustes de registro e serviço já foram lidos;
        // os que dependem de comandos (mais lentos) entram assim que terminam.
        // Só depois de ler TODOS os ajustes: assim a nota é sempre comparável.
        if *self.scan_pending.lock().unwrap_or_else(std::sync::PoisonError::into_inner) > 0 {
            return None;
        }
        let pts = tweak_points(&self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        Some(score_from(pts, self.health()))
    }

    pub fn cat_ratio(&self, cat: Cat) -> f32 {
        let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let list: Vec<_> = TWEAKS.iter().filter(|t| t.cat == cat && t.kind == Kind::Perf && crate::profile::visible(t)).collect();
        let total: u32 = list.iter().filter(|t| !matches!(st.get(t.id), Some(Status::Unsupported))).map(|t| t.weight()).sum();
        let ok: u32 = list.iter().filter(|t| matches!(st.get(t.id), Some(Status::Applied))).map(|t| t.weight()).sum();
        if total == 0 {
            1.0
        } else {
            ok as f32 / total as f32
        }
    }

    // ------------------------------------------------------------ Otimização Rápida

    pub fn start_quick(&mut self, ctx: &egui::Context) {
        let before = self.score().unwrap_or(0);
        *self.quick.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        self.quick_open = true;
        let admin = self.admin;
        let ram_pct = self.ram_percent() as u32;
        // 0x14021cf57: "low-ram" quando a RAM total >> 33 é zero (menos de 8 GiB);
        // "hdd" quando algum disco é de rotação.
        let low_ram = (self.sys.total_memory() >> LOW_RAM_SHIFT) == 0;
        let hdd = self.disks.list().iter().any(|d| matches!(d.kind(), sysinfo::DiskKind::HDD));
        let hw = crate::profile::hw();
        let profile = self.profile();
        let (store, status, quick) = (self.store.clone(), self.status.clone(), self.quick.clone());
        self.spawn("quick", ctx, move |job| {
            let _work = engine::work_lock();
            let stage = |i: usize, p: f32| {
                let mut j = job.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                j.stage = QUICK_STAGES[i].to_string();
                j.progress = p;
            };
            let used_now = || {
                let mut s = System::new();
                s.refresh_memory();
                s.total_memory().saturating_sub(s.available_memory())
            };
            let mut res = QuickResult { before, ram_used_before: used_now(), ..Default::default() };
            stage(0, 0.02);
            // Medição real "antes" (cerca de 10 s). A "depois" roda sozinha depois do próximo
            // reinício, quando os ajustes já valem de verdade.
            let antes = crate::bench::run("antes");
            {
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.push_bench(antes);
                s.bench_after_pending = Some(crate::update::now_secs());
                s.save();
            }
            let mut sts = HashMap::new();
            for (i, t) in TWEAKS.iter().enumerate() {
                if t.kind != Kind::Perf {
                    continue;
                }
                let s = engine::status(t);
                sts.insert(t.id, s);
                status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, s);
                if i % 10 == 0 {
                    stage(if i < TWEAKS.len() / 2 { 0 } else { 1 }, 0.02 + 0.25 * i as f32 / TWEAKS.len() as f32);
                }
            }
            stage(2, 0.3);
            // nota "antes" medida aqui, com todos os ajustes lidos: comparável com a de depois
            let (h0, _) = health_now();
            res.before = score_from(tweak_points(&status.lock().unwrap_or_else(std::sync::PoisonError::into_inner)), h0);
            let mut todo = Vec::new();
            for t in TWEAKS.iter().filter(|t| t.kind == Kind::Perf && crate::profile::visible(t)) {
                match sts.get(t.id) {
                    Some(Status::Applied) => {
                        res.already += 1;
                        continue;
                    }
                    Some(Status::Unsupported) => continue,
                    _ => {}
                }
                if t.risk != Risk::Low {
                    res.skipped.push((t.id, "risco médio/alto"));
                } else if t.needs_admin() && !admin {
                    res.skipped.push((t.id, "precisa do modo administrador"));
                } else if let Err(why) = crate::profile::quick_allows(profile, &hw, t) {
                    res.skipped.push((t.id, why));
                } else if hdd && HDD_SENSITIVE.contains(&t.id) {
                    res.skipped.push((t.id, "disco não é SSD"));
                } else if low_ram && LOW_RAM_SENSITIVE.contains(&t.id) {
                    res.skipped.push((t.id, "pouca RAM"));
                } else {
                    todo.push(t);
                }
            }
            stage(3, 0.35);
            // Sempre antes de mudar qualquer coisa: um ponto de restauração do Windows.
            // Se ele falhar, a otimização para aqui sem mudar nada.
            match engine::ensure_restore_point(&store) {
                Ok(m) => res.restore = m,
                Err(e) => {
                    res.restore = e.clone();
                    res.after = res.before;
                    *quick.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(res);
                    return Err(e);
                }
            }
            // O plano de energia vem ANTES dos ajustes: os de energia (núcleos, EPP, PCIe, USB)
            // valem para o plano ativo, e trocar o plano depois apagaria o efeito deles.
            match crate::profile::power_plan(profile, &hw) {
                Some(plan) => {
                    let before_plan = sys::power_plans().into_iter().find(|p| p.active).map(|p| p.guid);
                    match sys::set_power_plan(plan) {
                        Ok(_) => {
                            let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            if s.prev_power_plan.is_none() {
                                if let Some(g) = before_plan.filter(|g| engine::valid_guid(g) && !g.eq_ignore_ascii_case(plan)) {
                                    s.prev_power_plan = Some(g);
                                    s.save();
                                }
                            }
                            drop(s);
                            res.plan = sys::active_plan_name();
                        }
                        Err(e) => res.plan = format!("não alterado: {}", sys::error_summary(&e, "")),
                    }
                }
                None => res.plan = format!("não alterado ({} no notebook)", profile.label()),
            }
            let n = todo.len().max(1);
            for (i, t) in todo.iter().enumerate() {
                stage(4, 0.4 + 0.35 * i as f32 / n as f32);
                let r = engine::apply(t, &store);
                match r {
                    Ok(_) => {
                        res.applied.push(t.id);
                        match t.restart {
                            crate::tweaks::Restart::Reboot => res.reboot += 1,
                            crate::tweaks::Restart::Logon => res.logon += 1,
                            _ => {}
                        }
                    }
                    Err(e) => res.failed.push((t.id, e)),
                }
            }
            stage(5, 0.8);
            // Só temporários com mais de 24 h: os recentes podem ser de instalações em andamento.
            let mut freed = sys::clear_dir_older(&std::env::temp_dir(), Some(sys::TEMP_MIN_AGE));
            if admin {
                let win = sys::env_path("SystemRoot").join("Temp");
                freed += sys::clear_dir_older(&win, Some(sys::TEMP_MIN_AGE));
            }
            res.cleanup = freed;
            stage(6, 0.88);
            if ram_pct >= QUICK_MEMORY_MIN_PERCENT {
                res.memory = sys::free_memory().freed;
            } else {
                res.memory_skipped = Some(ram_pct);
            }
            stage(7, 0.94);
            crate::backup::arm(&res.applied);
            for t in TWEAKS.iter().filter(|t| res.applied.contains(&t.id)) {
                let st = engine::status(t);
                status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(t.id, st);
            }
            res.ram_used_after = used_now();
            let (h1, _) = health_now();
            res.after = score_from(tweak_points(&status.lock().unwrap_or_else(std::sync::PoisonError::into_inner)), h1);
            {
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.log(format!("Otimização Rápida: {} ajustes aplicados", res.applied.len()), None);
                s.last_run = Some(engine::LastRun {
                    time: sys::now_text(),
                    score_before: res.before,
                    score_after: Some(res.after),
                    applied: res.applied.iter().filter_map(|id| crate::tweaks::find(id)).map(|t| t.title.to_string()).collect(),
                    failed: res.failed.iter().filter_map(|(id, e)| crate::tweaks::find(id).map(|t| format!("{} — {}", t.title, e))).collect(),
                    ram_used_before: res.ram_used_before,
                    ram_used_after: res.ram_used_after,
                    ram_freed: res.memory,
                    memory_note: res.memory_skipped.map(|p| format!("não precisou: RAM em {}%", p)).unwrap_or_default(),
                    cleanup: res.cleanup,
                    plan: res.plan.clone(),
                    restore: res.restore.clone(),
                    reboot: res.reboot,
                    logon: res.logon,
                });
                s.save();
            }
            let msg = format!("{} aplicadas", res.applied.len());
            *quick.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(res);
            Ok(msg)
        });
    }

    // ------------------------------------------------------------ atualização periódica

    fn tick(&mut self, ctx: &egui::Context) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let paused = minimized || self.hidden.load(Ordering::Relaxed);
        self.paused.store(paused, Ordering::Relaxed);
        if paused {
            // Minimizado ou na bandeja: nada de gráficos ao vivo nem leituras.
            return;
        }
        if self.last_fast.elapsed() >= Duration::from_secs(1) {
            self.last_fast = Instant::now();
            self.sys.refresh_cpu_usage();
            self.sys.refresh_memory();
            self.cpu_now = sys::cpu_usage_native().unwrap_or_else(|| self.sys.global_cpu_usage());
            self.cpu_hist.push(self.cpu_now);
            self.ram_hist.push(self.ram_percent());
            if let Some(p) = *self.ping.lock().unwrap_or_else(std::sync::PoisonError::into_inner) {
                self.ping_hist.push(p);
            }
            for h in [&mut self.cpu_hist, &mut self.ram_hist, &mut self.ping_hist] {
                if h.len() > 120 {
                    h.remove(0);
                }
            }
        }
        if self.last_procs.elapsed() >= Duration::from_secs(3) {
            self.last_procs = Instant::now();
            self.sys.refresh_processes(ProcessesToUpdate::All, true);
            self.disks.refresh(true);
        }
        ctx.request_repaint_after(Duration::from_millis(1000));
    }

    pub fn running_games(&self) -> Vec<(u32, String, String)> {
        let custom: Vec<String> = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).custom_games.iter().map(|g| g.to_lowercase()).collect();
        // Jogos achados pelas pastas das lojas aparecem pelo conjunto do Game Boost (o serviço de
        // fundo já fez essa busca), sem reler as pastas aqui a cada quadro.
        let boosted = self.boosted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let mut v = Vec::new();
        for (pid, p) in self.sys.processes() {
            let name = p.name().to_string_lossy().to_string();
            let exe = p.exe().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
            if boosted.contains(&pid.as_u32()) || GAME_EXES.contains(&name.to_lowercase().as_str()) || (!exe.is_empty() && custom.contains(&exe.to_lowercase())) {
                v.push((pid.as_u32(), name, exe));
            }
        }
        v
    }

    pub fn free_memory(&mut self, ctx: &egui::Context) {
        let store = self.store.clone();
        self.spawn("memory", ctx, move |job| {
            job.lock().unwrap_or_else(std::sync::PoisonError::into_inner).stage = "Liberando memória…".into();
            let r = sys::free_memory();
            if !r.purged {
                return Err("Não foi possível esvaziar o cache em espera (precisa do modo administrador).".into());
            }
            let msg = format!("{} de memória livre a mais (cache em espera esvaziado)", sys::fmt_bytes(r.freed));
            let mut st = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            st.log(format!("Memória: {}", msg), None);
            st.save();
            Ok(msg)
        });
    }

    // ------------------------------------------------------------ desenho

    fn sidebar(&mut self, ctx: &egui::Context) {
        let t = self.theme;
        egui::SidePanel::left("nav")
            .exact_width(232.0)
            .resizable(false)
            .frame(egui::Frame::default().fill(t.sidebar).inner_margin(Margin::symmetric(14, 16)).stroke(Stroke::new(1.0f32, t.border)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(34.0), egui::Sense::hover());
                    let p = ui.painter();
                    if t.cyber_mode() {
                        p.rect_filled(rect, CornerRadius::same(2), t.primary_subtle);
                        p.rect_stroke(rect, CornerRadius::same(2), Stroke::new(1.5f32, t.primary), egui::StrokeKind::Inside);
                        ui::glow_rect(p, rect, t.primary, 1.0);
                    } else {
                        p.rect_filled(rect, CornerRadius::same(10), t.primary);
                    }
                    let c = rect.center();
                    let pts = vec![
                        c + Vec2::new(-11.0, 1.0),
                        c + Vec2::new(-5.0, 1.0),
                        c + Vec2::new(-2.0, -8.0),
                        c + Vec2::new(2.0, 9.0),
                        c + Vec2::new(5.0, 1.0),
                        c + Vec2::new(11.0, 1.0),
                    ];
                    if t.cyber_mode() {
                        let off = 1.2 + ui::glitch_level(ui.ctx(), &t) * 4.0;
                        let shifted = |dx: f32| pts.iter().map(|q| *q + Vec2::new(dx, 0.0)).collect::<Vec<_>>();
                        p.add(egui::Shape::line(shifted(-off), Stroke::new(2.0f32, t.accent2.gamma_multiply(0.8))));
                        p.add(egui::Shape::line(pts.clone(), Stroke::new(2.4f32, t.primary)));
                    } else {
                        p.add(egui::Shape::line(pts, Stroke::new(2.4f32, t.on_primary)));
                    }
                    ui.vertical(|ui| {
                        if t.cyber_mode() {
                            ui::glitch_text(ui, &t, "PULSO//PC", 17.0, t.text);
                        } else {
                            ui.label(RichText::new("PulsoPC").size(18.0).strong().color(t.text));
                        }
                        ui.label(RichText::new("Otimizador para Windows").size(11.0).color(t.text3));
                    });
                });
                ui.add_space(14.0);
                let bottom_h = 96.0;
                let nav_h = (ui.available_height() - bottom_h).max(80.0);
                let w = ui.available_width();
                ui.allocate_ui(Vec2::new(w, nav_h), |ui| {
                    egui::ScrollArea::vertical().id_salt("navscroll").max_height(nav_h).show(ui, |ui| {
                        ui.set_width(w);
                        // Menu compacto: as 13 páginas precisam caber em 640 px de altura sem rolagem.
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (label, items) in NAV {
                            if let Some(l) = label {
                                ui.add_space(6.0);
                                ui.label(RichText::new(*l).size(11.0).strong().color(t.text3));
                                ui.add_space(2.0);
                            }
                            for (page, icon, name) in items.iter() {
                                if nav_item(ui, &t, icon, name, self.page == *page) {
                                    self.page = *page;
                                }
                            }
                        }
                    });
                });
                let rest = ui.available_height() - bottom_h;
                if rest > 0.0 {
                    ui.add_space(rest);
                }
                ui.separator();
                if nav_item(ui, &t, "⚙", "Configurações", self.page == Page::Settings) {
                    self.page = Page::Settings;
                }
                ui.add_space(4.0);
                if self.admin {
                    ui.label(RichText::new("🛡 Modo administrador ativo").size(12.0).color(t.success));
                } else if ui
                    .add_sized(
                        [w, 30.0],
                        egui::Button::new(RichText::new("🛡 Abrir como administrador").size(12.5).color(t.warning)).fill(t.warning_subtle).stroke(Stroke::NONE).corner_radius(CornerRadius::same(8)),
                    )
                    .on_hover_text("A maioria dos ajustes do sistema precisa de permissão de administrador.")
                    .clicked()
                    && sys::relaunch_as_admin()
                {
                    self.quitting.store(true, Ordering::Relaxed);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
    }

    fn quick_window(&mut self, ctx: &egui::Context) {
        if !self.quick_open {
            return;
        }
        let t = self.theme;
        let job = self.job("quick").unwrap_or_default();
        let result = self.quick.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let mut close = false;
        // Esc fecha a janela (não cancela uma otimização em andamento).
        if !job.running && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        egui::Area::new(egui::Id::new("quick_dim")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            ui.painter().rect_filled(ctx.screen_rect(), CornerRadius::ZERO, Color32::from_black_alpha(150));
        });
        egui::Window::new("Otimização Rápida")
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(620.0, 0.0))
            .order(egui::Order::Foreground)
            .frame(egui::Frame::default().fill(t.surface).stroke(Stroke::new(1.0f32, t.border)).corner_radius(CornerRadius::same(16)).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                ui.label(RichText::new("⚡ Otimização Rápida").size(22.0).strong());
                if job.running {
                    ui.label(RichText::new("Analisamos o seu PC e aplicamos só o que é compatível e seguro nesta máquina.").color(t.text2));
                    ui.add_space(12.0);
                    let cur = QUICK_STAGES.iter().position(|s| *s == job.stage).unwrap_or(0);
                    for (i, s) in QUICK_STAGES.iter().enumerate() {
                        let (icon, col) = if i < cur {
                            ("✔", t.success)
                        } else if i == cur {
                            ("●", t.primary)
                        } else {
                            ("○", t.text3)
                        };
                        ui.label(RichText::new(format!("{}  {}", icon, s)).color(col));
                    }
                    ui.add_space(8.0);
                    ui::progress(ui, &t, job.progress, t.primary, 8.0);
                    ui.label(RichText::new("Otimizando…").color(t.text3));
                    ctx.request_repaint();
                } else if let Some(r) = result {
                    let after = r.after;
                    {
                        let mut st = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        if let Some(lr) = st.last_run.as_mut() {
                            if lr.score_after.is_none() && self.score().is_some() {
                                lr.score_after = Some(after);
                                st.save();
                            }
                        }
                    }
                    ui.label(RichText::new("Resultado da otimização.").color(t.text2));
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui::score_ring(ui, &t, Some(after), 130.0);
                        ui.vertical(|ui| {
                            ui.add_space(14.0);
                            let gained = after as i32 - r.before as i32;
                            if gained > 0 {
                                ui.label(RichText::new(format!("Seu PC ganhou {} ponto{}", gained, if gained == 1 { "" } else { "s" })).size(18.0).strong().color(t.success));
                            } else {
                                ui.label(RichText::new(format!("Sua nota se manteve em {}", after)).size(18.0).strong());
                            }
                            ui.label(RichText::new(format!("Antes {}  ->  Agora {}", r.before, after)).color(t.text2));
                        });
                    });
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        ui::stat_tile(ui, &t, "otimizações aplicadas", &r.applied.len().to_string(), t.success);
                        ui::stat_tile(ui, &t, "já estavam otimizadas", &r.already.to_string(), t.primary);
                        ui::stat_tile(ui, &t, "falharam", &r.failed.len().to_string(), if r.failed.is_empty() { t.text3 } else { t.danger });
                        ui::stat_tile(ui, &t, "de temporários removidos", &sys::fmt_bytes(r.cleanup), t.text);
                        let mem = match r.memory_skipped {
                            Some(p) => format!("RAM em {}%", p),
                            None => sys::fmt_bytes(r.memory),
                        };
                        ui::stat_tile(ui, &t, "de memória liberada", &mem, t.text);
                    });
                    ui.label(
                        RichText::new(format!(
                            "Memória em uso: {} antes -> {} agora",
                            sys::fmt_bytes(r.ram_used_before),
                            sys::fmt_bytes(r.ram_used_after)
                        ))
                        .color(t.text2),
                    );
                    let rc = if r.restore.starts_with("criado") || r.restore.starts_with("já") { t.success } else { t.warning };
                    ui.label(RichText::new(format!("Ponto de restauração: {}", r.restore)).color(rc));
                    if !r.plan.is_empty() {
                        ui.label(RichText::new(format!("Plano de energia ativo: {}", r.plan)).color(t.text2));
                    }
                    if r.reboot > 0 {
                        ui.label(RichText::new(format!("{} ajuste(s) só valem depois de reiniciar o Windows.", r.reboot)).color(t.warning));
                        self.reboot_controls(ui);
                    }
                    if r.logon > 0 {
                        ui.label(RichText::new(format!("{} ajuste(s) só valem depois de sair da conta e entrar de novo.", r.logon)).color(t.warning));
                    }
                    if r.applied.is_empty() && r.failed.is_empty() {
                        ui.label(RichText::new("Nada a fazer: tudo que é seguro para este PC já está aplicado.").color(t.text2));
                    }
                    egui::CollapsingHeader::new(format!("O que foi feito ({})", r.applied.len())).show(ui, |ui| {
                        egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| {
                            for id in &r.applied {
                                if let Some(tw) = crate::tweaks::find(id) {
                                    ui.label(RichText::new(format!("✔ {}", tw.title)).color(t.text2));
                                }
                            }
                            for (id, e) in &r.failed {
                                if let Some(tw) = crate::tweaks::find(id) {
                                    ui.label(RichText::new(format!("✖ {} — {}", tw.title, crate::explain::failure(e))).color(t.danger));
                                }
                            }
                        });
                    });
                    if !r.skipped.is_empty() {
                        egui::CollapsingHeader::new(format!("Não aplicado neste PC ({})", r.skipped.len())).show(ui, |ui| {
                            egui::ScrollArea::vertical().max_height(140.0).show(ui, |ui| {
                                for (id, why) in &r.skipped {
                                    if let Some(tw) = crate::tweaks::find(id) {
                                        ui.label(RichText::new(format!("• {} — {}", tw.title, why)).color(t.text3));
                                    }
                                }
                            });
                        });
                    }
                    ui.add_space(8.0);
                    if ui::primary_button(ui, &t, "Concluir", true).clicked() {
                        close = true;
                    }
                } else {
                    ui.label("Preparando…");
                }
            });
        if close {
            self.quick_open = false;
        }
    }

    fn toast_area(&mut self, ctx: &egui::Context) {
        let t = self.theme;
        if let Some((msg, ok, at)) = self.toast.clone() {
            if at.elapsed() > Duration::from_secs(5) {
                self.toast = None;
                return;
            }
            egui::Area::new(egui::Id::new("toast"))
                .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-20.0, -20.0))
                .order(egui::Order::Tooltip)
                .show(ctx, |ui| {
                    egui::Frame::default()
                        .fill(t.surface_active)
                        .stroke(Stroke::new(1.0f32, if ok { t.success } else { t.warning }))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            ui.label(RichText::new(msg).color(t.text));
                        });
                });
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn handle_screenshot(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        let Some(path) = self.screenshot.clone() else { return };
        self.frames += 1;
        ctx.request_repaint();
        if self.frames == 1 {
            shot_log(&format!("start, path={}", path.display()));
            if let Some([w, h]) = crate::SHOT_SIZE.get().copied() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
                shot_log(&format!("forced size {}x{}", w, h));
            }
            // Vigia a janela: se o Windows a abrir minimizada, ela é restaurada sem pegar o foco.
            if let Some(hwnd) = window_hwnd(frame) {
                let c = ctx.clone();
                std::thread::spawn(move || {
                    for _ in 0..240 {
                        unsafe {
                            use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindowAsync, SW_SHOWNOACTIVATE};
                            let h = hwnd as windows_sys::Win32::Foundation::HWND;
                            if IsIconic(h) != 0 {
                                ShowWindowAsync(h, SW_SHOWNOACTIVATE);
                                shot_log("window was minimized: restored without focus");
                            }
                        }
                        c.request_repaint();
                        std::thread::sleep(Duration::from_millis(250));
                    }
                });
            }
        }
        let (inner, minimized) = ctx.input(|i| (i.viewport().inner_rect, i.viewport().minimized.unwrap_or(false)));
        let has_size = inner.map(|r| r.width() >= 1.0 && r.height() >= 1.0).unwrap_or(false);
        if (minimized || !has_size) && self.frames.is_multiple_of(30) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            shot_log(&format!("waiting for size (minimized={}, inner={:?})", minimized, inner));
        }
        if self.frames >= 120 && !self.shot_sent && has_size && !minimized {
            self.shot_sent = true;
            shot_log(&format!("requesting screenshot at frame {}", self.frames));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        let events = ctx.input(|i| i.raw.events.clone());
        for e in events {
            if let egui::Event::Screenshot { image, .. } = e {
                let [w, h] = image.size;
                let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
                if let Some(img) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    if let Some(d) = path.parent() {
                        let _ = std::fs::create_dir_all(d);
                    }
                    match img.save_with_format(&path, image::ImageFormat::Png) {
                        Ok(_) => shot_log(&format!("saved {}x{}", w, h)),
                        Err(e) => shot_log(&format!("save failed: {}", e)),
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if self.frames > 2000 {
            shot_log("gave up after 2000 frames");
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

fn shot_log(msg: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("pulsopc-screenshot.log")) {
        let _ = writeln!(f, "{} {}", sys::now_text(), msg);
    }
}

fn window_hwnd(frame: &eframe::Frame) -> Option<isize> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match frame.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Monta o tema a partir das escolhas salvas (estilo, efeitos e cores).
pub fn theme_from_store(s: &Store) -> Theme {
    let style = match (&s.style, s.dark) {
        (Some(k), _) => ui::Style::from_key(k),
        (None, Some(false)) => ui::Style::Light,
        // Padrão: visual limpo (escuro, sem efeitos animados). O Cyber continua nas Configurações.
        _ => ui::Style::Dark,
    };
    Theme::from_style(style, s.fx.unwrap_or(false)).with_colors(s.color_primary, s.color_accent2)
}

fn nav_item(ui: &mut egui::Ui, t: &Theme, icon: &str, name: &str, active: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 26.0), egui::Sense::click());
    // Nome para leitor de tela e contorno visível quando o foco chega pelo Tab.
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, active, name));
    ui::focus_ring(ui, t, &resp, if t.cyber_mode() { CornerRadius::ZERO } else { CornerRadius::same(8) });
    let p = ui.painter();
    if t.cyber_mode() {
        if active {
            p.rect_filled(rect, CornerRadius::ZERO, t.primary_subtle);
            let bar = egui::Rect::from_min_size(rect.left_top(), Vec2::new(3.0, rect.height()));
            p.rect_filled(bar, CornerRadius::ZERO, t.primary);
            ui::glow_rect(p, bar, t.primary, 1.2);
            p.line_segment([rect.right_top(), rect.right_bottom()], Stroke::new(1.0f32, t.accent2.gamma_multiply(0.8)));
        } else if resp.hovered() {
            p.rect_filled(rect, CornerRadius::ZERO, ui::with_a(t.primary, 14));
        }
        let col = if active { t.primary } else if resp.hovered() { t.text } else { t.text2 };
        p.text(rect.left_center() + Vec2::new(14.0, 0.0), egui::Align2::LEFT_CENTER, icon, egui::FontId::proportional(15.0), col);
        p.text(rect.left_center() + Vec2::new(40.0, 0.0), egui::Align2::LEFT_CENTER, name.to_uppercase(), egui::FontId::monospace(12.5), col);
        return resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    }
    let bg = if active {
        t.primary_subtle
    } else if resp.hovered() {
        t.surface_hover
    } else {
        Color32::TRANSPARENT
    };
    p.rect_filled(rect, CornerRadius::same(8), bg);
    let col = if active { t.primary } else { t.text2 };
    p.text(rect.left_center() + Vec2::new(12.0, 0.0), egui::Align2::LEFT_CENTER, icon, egui::FontId::proportional(15.0), col);
    p.text(
        rect.left_center() + Vec2::new(40.0, 0.0),
        egui::Align2::LEFT_CENTER,
        name,
        egui::FontId::proportional(14.0),
        if active { t.text } else { t.text2 },
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.tray_sync();
        if self.hwnd.load(Ordering::Relaxed) == 0 {
            if let Some(h) = window_hwnd(frame) {
                self.hwnd.store(h, Ordering::Relaxed);
            }
        }
        // Abre em segundo plano: a janela vai direto para a bandeja. Sem bandeja, fica visível.
        if self.boot_hidden_pending && self.hwnd.load(Ordering::Relaxed) != 0 {
            self.boot_hidden_pending = false;
            if self.tray.is_some() {
                crate::instance::hide_window(&self.hwnd);
                // O winit mostra a janela depois da primeira pintura: o comando do egui mantém ela escondida.
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                self.hidden.store(true, Ordering::Relaxed);
            }
        }
        if let Some(m) = crate::pages5::take_notice() {
            self.toast(m, false);
        }
        if let Some(e) = crate::engine::take_save_error() {
            self.toast(e, false);
        }
        // Fechar a janela deixa o app na bandeja (Game Boost e liberação automática continuam).
        if ctx.input(|i| i.viewport().close_requested()) && self.screenshot.is_none() && self.tray.is_some() && !self.quitting.load(Ordering::Relaxed) {
            let to_tray = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).tray_on_close.unwrap_or(true);
            if to_tray {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                crate::instance::hide_window(&self.hwnd);
                self.hidden.store(true, Ordering::Relaxed);
                let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                if !s.tray_hint_shown {
                    s.tray_hint_shown = true;
                    s.save();
                }
                return;
            }
        }
        self.tick(ctx);
        let t = self.theme;
        ui::paint_background(ctx, &t);
        self.sidebar(ctx);
        let panel_fill = if t.cyber_mode() { Color32::TRANSPARENT } else { t.bg };
        egui::CentralPanel::default()
            .frame(egui::Frame::default().fill(panel_fill).inner_margin(Margin::symmetric(28, 20)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                    let w = ui.available_width().min(1200.0);
                    ui.set_max_width(w);
                    match self.page {
                        Page::Dashboard => self.page_dashboard(ui, ctx),
                        Page::Tweaks => self.page_tweaks(ui, ctx),
                        Page::InputLag => self.page_input_lag(ui, ctx),
                        Page::Games => self.page_games(ui, ctx),
                        Page::Apps => self.page_apps(ui, ctx),
                        Page::Memory => self.page_memory(ui, ctx),
                        Page::Network => self.page_network(ui, ctx),
                        Page::Hardware => self.page_hardware(ui, ctx),
                        Page::Cleanup => self.page_cleanup(ui, ctx),
                        Page::Debloat => self.page_debloat(ui, ctx),
                        Page::Updates => self.page_updates(ui, ctx),
                        Page::Processes => self.page_processes(ui, ctx),
                        Page::Personalize => self.page_personalize(ui, ctx),
                        Page::Settings => self.page_settings(ui, ctx),
                    }
                    ui.add_space(30.0);
                });
            });
        self.quick_window(ctx);
        self.confirm_window(ctx);
        self.toast_area(ctx);
        ui::paint_overlay(ctx, &t);
        if t.fx && !self.paused.load(Ordering::Relaxed) && ctx.input(|i| i.focused) {
            // animação do glitch e da grade a ~30 quadros por segundo, só com a janela em foco:
            // atrás de outras janelas ela não gasta CPU/GPU.
            ctx.request_repaint_after(std::time::Duration::from_millis(33));
        }
        self.handle_screenshot(ctx, frame);
    }
}
