//! Trabalho que continua com a janela escondida: Game Boost e liberação automática de memória,
//! ícone na bandeja e checagem de atualizações.

use crate::app::App;
use crate::egui;
use crate::sys;
use std::collections::HashSet;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use sysinfo::{ProcessesToUpdate, System};

/// Alertas de memória para a página Memória.
#[derive(Clone, Default)]
pub struct MemAlerts {
    /// Programas cujo uso só cresce: (nome, memória no início, memória agora, minutos observados).
    pub leaks: Vec<(String, u64, u64, u64)>,
    /// RAM acima de 90% há pelo menos 10 minutos seguidos.
    pub always_high: bool,
}

/// Uso de memória de um processo ao longo do tempo (amostra a cada minuto).
struct Track {
    name: String,
    start: u64,
    last: u64,
    since: Instant,
    drops: u32,
}

/// Intervalo mínimo entre duas liberações automáticas de memória.
const AUTO_FREE_COOLDOWN: Duration = Duration::from_secs(5 * 60);

impl App {
    /// Game Boost e liberação automática rodam aqui, a cada 3 s, mesmo com a janela na bandeja
    /// ou minimizada. `paused` só pausa a interface (gráficos e ping), nunca este serviço.
    pub fn start_background_service(&self) {
        let store = self.store.clone();
        let boosted = self.boosted.clone();
        let alerts = self.mem_alerts.clone();
        // Medição "depois": só depois de um reinício posterior ao "Otimizar tudo", e com 2 min
        // de folga para o Windows terminar de carregar.
        {
            let store = self.store.clone();
            std::thread::spawn(move || {
                let pending = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).bench_after_pending;
                let Some(when) = pending else { return };
                if System::boot_time() <= when {
                    return;
                }
                std::thread::sleep(Duration::from_secs(120));
                let depois = crate::bench::run("depois");
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let antes = s.bench.iter().rev().find(|b| b.label == "antes").cloned();
                if let Some(a) = antes {
                    let diff = crate::bench::compare(&a, &depois);
                    s.log(format!("Medição depois de otimizar: nota {} → {}. {}", a.score(), depois.score(), diff.join("; ")), None);
                }
                s.push_bench(depois);
                s.bench_after_pending = None;
                s.save();
            });
        }
        // Notebook: perfil e plano de energia seguem a tomada. Só age quando a tomada muda
        // (não briga com a escolha manual) e nunca durante o Game Boost, que cuida do plano.
        {
            let store = self.store.clone();
            let boosted = self.boosted.clone();
            std::thread::spawn(move || {
                let mut last_ac: Option<bool> = None;
                loop {
                    std::thread::sleep(Duration::from_secs(10));
                    let hw = crate::profile::hw();
                    if !hw.detected || !hw.notebook {
                        continue;
                    }
                    let ac = sys::on_ac_power();
                    let changed = last_ac.is_some_and(|l| l != ac);
                    last_ac = Some(ac);
                    if !changed || !boosted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty() {
                        continue;
                    }
                    if store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).auto_profile == Some(false) {
                        continue;
                    }
                    let p = if ac { crate::profile::Profile::Gaming } else { crate::profile::Profile::Battery };
                    let plan = crate::profile::power_plan(p, &hw).and_then(|g| sys::set_power_plan(g).ok());
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.profile = Some(p.key().to_string());
                    s.log(
                        format!("{}: perfil {}{}", if ac { "Na tomada" } else { "Na bateria" }, p.label(), if plan.is_some() { " e plano de energia trocados" } else { "" }),
                        None,
                    );
                    s.save();
                }
            });
        }
        crate::diag::watch_sessions(self.store.clone(), self.boosted.clone());
        // Ajustes desfeitos por fora (Windows Update): reaplica uma vez, 90 s depois de abrir.
        {
            let store = self.store.clone();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_secs(90));
                crate::engine::reapply_drift(&store);
            });
        }
        // Limpeza semanal dos temporários (mais de 24 h). Confere a cada hora; nunca com jogo aberto.
        {
            let store = self.store.clone();
            let boosted = self.boosted.clone();
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_secs(3600));
                let now = crate::update::now_secs();
                let due = {
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if s.weekly_clean == Some(false) {
                        false
                    } else if let Some(last) = s.last_weekly_clean {
                        now.saturating_sub(last) >= 7 * 24 * 3600
                    } else {
                        s.last_weekly_clean = Some(now);
                        s.save();
                        false
                    }
                };
                if !due || !boosted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_empty() {
                    continue;
                }
                let mut freed = sys::clear_dir_older(&std::env::temp_dir(), Some(sys::TEMP_MIN_AGE));
                freed += sys::clear_dir_older(&sys::env_path("SystemRoot").join("Temp"), Some(sys::TEMP_MIN_AGE));
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.last_weekly_clean = Some(now);
                s.log(format!("Limpeza semanal automática: {} de temporários removidos", sys::fmt_bytes(freed)), None);
                s.save();
            });
        }
        std::thread::spawn(move || {
            // Se o PC desligou com um jogo aberto, devolve serviços e plano de energia agora.
            crate::boost::restore_pending(&store);
            let mut s = System::new();
            let mut last_free: Option<Instant> = None;
            let mut tracks: std::collections::HashMap<u32, Track> = std::collections::HashMap::new();
            let mut last_sample = Instant::now();
            let mut high_since: Option<Instant> = None;
            let mut roots: Vec<String> = Vec::new();
            let mut roots_at: Option<Instant> = None;
            let mut session: Option<crate::boost::Session> = None;
            loop {
                std::thread::sleep(Duration::from_secs(3));
                let (gb, custom, af, th) = {
                    let st = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    (st.game_boost, st.custom_games.iter().map(|g| g.to_lowercase()).collect::<Vec<_>>(), st.auto_free_memory, st.auto_free_threshold)
                };
                if !gb {
                    if let Some(sess) = session.take() {
                        crate::boost::end(&store, sess);
                    }
                }
                if !gb && !af {
                    continue;
                }
                s.refresh_memory();
                s.refresh_processes(ProcessesToUpdate::All, true);
                // Pastas das lojas de jogos: relidas a cada 10 minutos (jogo novo instalado).
                if gb && roots_at.map(|t| t.elapsed() > Duration::from_secs(600)).unwrap_or(true) {
                    roots = crate::boost::game_roots();
                    roots_at = Some(Instant::now());
                }
                let mut games = HashSet::new();
                let mut found: std::collections::HashMap<u32, (String, u64)> = std::collections::HashMap::new();
                for (pid, p) in s.processes() {
                    let name = p.name().to_string_lossy().to_lowercase();
                    let exe = p.exe().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
                    if crate::boost::is_game(&name, &exe, &custom, &roots) {
                        games.insert(pid.as_u32());
                        found.insert(pid.as_u32(), (crate::boost::game_label(&exe, &name, &roots), p.memory()));
                    }
                }
                if gb {
                    for &id in &games {
                        if boosted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(id) {
                            sys::set_priority(id, sys::PRIO_HIGH);
                        }
                    }
                    boosted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|id| games.contains(id));
                    match (&mut session, games.is_empty()) {
                        (None, false) => {
                            let game = crate::boost::main_game(&found).unwrap_or_default();
                            session = Some(crate::boost::start(&store, &s, &games, game));
                        }
                        (Some(sess), false) => {
                            let total = s.total_memory();
                            sess.peak_ram = sess.peak_ram.max(total.saturating_sub(s.available_memory()));
                            if let Some(c) = sys::cpu_usage_native() {
                                sess.cpu_sum += c;
                                sess.cpu_n += 1;
                            }
                        }
                        (Some(_), true) => {
                            if let Some(sess) = session.take() {
                                crate::boost::end(&store, sess);
                            }
                        }
                        (None, true) => {}
                    }
                }
                // Vazamentos e RAM sempre alta: uma amostra por minuto, só com a liberação automática ligada.
                if af && last_sample.elapsed() >= Duration::from_secs(60) {
                    last_sample = Instant::now();
                    let total = s.total_memory().max(1);
                    let used_pct = (total - s.available_memory().min(total)) * 100 / total;
                    high_since = if used_pct >= 90 { high_since.or(Some(Instant::now())) } else { None };
                    let alive: HashSet<u32> = s.processes().keys().map(|p| p.as_u32()).collect();
                    tracks.retain(|pid, _| alive.contains(pid));
                    for (pid, p) in s.processes() {
                        let mem = p.memory();
                        let tr = tracks.entry(pid.as_u32()).or_insert_with(|| Track { name: p.name().to_string_lossy().to_string(), start: mem, last: mem, since: Instant::now(), drops: 0 });
                        if mem + 50 * 1024 * 1024 < tr.last {
                            tr.drops += 1;
                        }
                        tr.last = mem;
                    }
                    // Cresceu mais de 1 GB, pelo menos dobrou, em 20 min ou mais, quase sem cair.
                    let leaks: Vec<(String, u64, u64, u64)> = tracks
                        .values()
                        .filter(|t| t.since.elapsed() >= Duration::from_secs(20 * 60) && t.drops <= 2 && t.last > t.start.saturating_mul(2) && t.last - t.start > 1024 * 1024 * 1024)
                        .map(|t| (t.name.clone(), t.start, t.last, t.since.elapsed().as_secs() / 60))
                        .collect();
                    let mut a = alerts.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    a.leaks = leaks;
                    a.always_high = high_since.map(|t| t.elapsed() >= Duration::from_secs(10 * 60)).unwrap_or(false);
                }
                // Esvaziar a lista em espera não tira nada dos processos, então pode rodar com jogo
                // aberto (é justamente onde evita travadas). Dispara quando a memória realmente livre
                // cai abaixo do que o limite deixa livre e há cache em espera para soltar.
                if af {
                    let total = s.total_memory().max(1);
                    if let Some((free, standby)) = sys::memory_lists() {
                        let free_min = total / 100 * (100 - th.clamp(50, 99)) as u64;
                        let recent = last_free.map(|t| t.elapsed() < AUTO_FREE_COOLDOWN).unwrap_or(false);
                        if free < free_min && standby > 512 * 1024 * 1024 && !recent {
                            last_free = Some(Instant::now());
                            let r = sys::free_memory();
                            if r.purged {
                                let mut st = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                                st.log(format!("Liberação automática (livre: {}): {} a mais", sys::fmt_bytes(free), sys::fmt_bytes(r.freed)), None);
                                st.save();
                            }
                        }
                    }
                }
            }
        });
    }

    /// Ícone na bandeja: abrir, Game Boost, perfil, liberar memória, limpar, sair. Clique abre a janela.
    pub fn start_tray(&mut self, ctx: &egui::Context) {
        use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem, Submenu};
        use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
        let bytes = include_bytes!(concat!(env!("OUT_DIR"), "/icon.png"));
        let Ok(img) = image::load_from_memory(bytes) else { return };
        let small = image::imageops::resize(&img.to_rgba8(), 32, 32, image::imageops::FilterType::Triangle);
        let Ok(icon) = Icon::from_rgba(small.into_raw(), 32, 32) else { return };
        let (gb_on, prof) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (s.game_boost, s.profile.clone())
        };
        let menu = Menu::new();
        let open = MenuItem::new("Abrir PulsoPC", true, None);
        let boost = CheckMenuItem::new("Game Boost", true, gb_on, None);
        let profiles: Vec<(crate::profile::Profile, CheckMenuItem)> = crate::profile::Profile::available(&crate::profile::hw())
            .into_iter()
            .map(|p| {
                let on = crate::profile::Profile::from_key(prof.as_deref()) == p;
                (p, CheckMenuItem::new(p.label(), true, on, None))
            })
            .collect();
        let sub = Submenu::new("Perfil", true);
        for (_, it) in &profiles {
            let _ = sub.append(it);
        }
        let free = MenuItem::new("Liberar memória agora", true, None);
        let clean = MenuItem::new("Limpar temporários (mais de 24 h)", true, None);
        let quit = MenuItem::new("Sair do PulsoPC", true, None);
        let sep = PredefinedMenuItem::separator();
        let sep2 = PredefinedMenuItem::separator();
        let _ = menu.append_items(&[&open, &sep, &boost, &sub, &free, &clean, &sep2, &quit]);
        let (open_id, boost_id, free_id, clean_id, quit_id) = (open.id().clone(), boost.id().clone(), free.id().clone(), clean.id().clone(), quit.id().clone());
        let prof_ids: Vec<(crate::profile::Profile, tray_icon::menu::MenuId)> = profiles.iter().map(|(p, it)| (*p, it.id().clone())).collect();
        let Ok(tray) = TrayIconBuilder::new().with_menu(Box::new(menu)).with_tooltip("PulsoPC — otimizador").with_icon(icon).build() else { return };

        let (hwnd, hidden, quitting, store, c) = (self.hwnd.clone(), self.hidden.clone(), self.quitting.clone(), self.store.clone(), ctx.clone());
        MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
            if e.id == open_id {
                crate::instance::show_window(&hwnd);
                hidden.store(false, Ordering::Relaxed);
                c.request_repaint();
            } else if e.id == boost_id {
                let mut st = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                st.game_boost = !st.game_boost;
                let on = st.game_boost;
                st.log(format!("Game Boost {} (pela bandeja)", if on { "ligado" } else { "desligado" }), None);
                st.save();
                c.request_repaint();
            } else if let Some((p, _)) = prof_ids.iter().find(|(_, id)| *id == e.id) {
                let mut st = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                st.profile = Some(p.key().to_string());
                st.log(format!("Perfil do Otimizar tudo: {} (pela bandeja)", p.label()), None);
                st.save();
                c.request_repaint();
            } else if e.id == free_id {
                let store = store.clone();
                std::thread::spawn(move || {
                    let r = sys::free_memory();
                    let mut st = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    st.log(format!("Memória (pela bandeja): {} de memória livre a mais", sys::fmt_bytes(r.freed)), None);
                    st.save();
                });
            } else if e.id == clean_id {
                let store = store.clone();
                std::thread::spawn(move || {
                    let mut f = sys::clear_dir_older(&std::env::temp_dir(), Some(sys::TEMP_MIN_AGE));
                    if sys::is_admin() {
                        f += sys::clear_dir_older(&sys::env_path("SystemRoot").join("Temp"), Some(sys::TEMP_MIN_AGE));
                    }
                    let mut st = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    st.log(format!("Limpeza (pela bandeja): {} de temporários removidos", sys::fmt_bytes(f)), None);
                    st.save();
                });
            } else if e.id == quit_id {
                quitting.store(true, Ordering::Relaxed);
                crate::instance::close_window(&hwnd);
                c.request_repaint();
            }
        }));
        let (hwnd, hidden, c) = (self.hwnd.clone(), self.hidden.clone(), ctx.clone());
        TrayIconEvent::set_event_handler(Some(move |e: TrayIconEvent| {
            let open = matches!(
                e,
                TrayIconEvent::DoubleClick { button: MouseButton::Left, .. }
                    | TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
            );
            if open {
                crate::instance::show_window(&hwnd);
                hidden.store(false, Ordering::Relaxed);
                c.request_repaint();
            }
        }));
        self.tray = Some(tray);
        // Os itens do menu não podem sair da thread da interface: a marcação é sincronizada em tray_sync().
        self.tray_checks = Some((boost, profiles));
    }

    /// Mantém as marcas do menu da bandeja iguais ao estado (mudado pela janela ou pela bandeja).
    pub fn tray_sync(&self) {
        let Some((boost, profiles)) = &self.tray_checks else { return };
        let (gb, prof) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (s.game_boost, s.profile.clone())
        };
        if boost.is_checked() != gb {
            boost.set_checked(gb);
        }
        let cur = crate::profile::Profile::from_key(prof.as_deref());
        for (p, it) in profiles {
            if it.is_checked() != (*p == cur) {
                it.set_checked(*p == cur);
            }
        }
    }

    /// Confere se há versão nova (uma vez por dia, ou agora se `force`).
    pub fn check_updates(&mut self, ctx: &egui::Context, force: bool) {
        let (repo, last, skip) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (crate::update::repo(), s.last_update_check, s.skip_version.clone())
        };
        let Some(repo) = repo else {
            *self.update_msg.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = "Endereço das versões ainda não configurado.".into();
            return;
        };
        if !force && crate::update::now_secs().saturating_sub(last) < 24 * 3600 {
            return;
        }
        let (avail, msg, store, c) = (self.update_avail.clone(), self.update_msg.clone(), self.store.clone(), ctx.clone());
        *msg.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = "Verificando…".into();
        std::thread::spawn(move || {
            let r = crate::update::check(&repo);
            {
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.last_update_check = crate::update::now_secs();
                s.save();
            }
            *msg.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = match r {
                Ok(Some(rel)) => {
                    let m = format!("Versão {} disponível (você tem a {}).", rel.version, crate::update::VERSION);
                    if force || skip.as_deref() != Some(rel.version.as_str()) {
                        *avail.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(rel);
                    }
                    m
                }
                Ok(None) => format!("Você já tem a versão mais nova ({}).", crate::update::VERSION),
                Err(e) => e,
            };
            c.request_repaint();
        });
    }
}
