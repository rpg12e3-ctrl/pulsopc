//! As páginas do app (parte 1: estado, Dashboard, FPS Boost, Input Lag).

use crate::app::{shared, App, Page, Shared};
use crate::egui::{self, Margin, RichText, Stroke, Vec2};
use crate::engine::Status;
use crate::sys::{self, Ghost, Hardware, PowerPlan, StartupItem, Upgrade};
use crate::tweaks::{Cat, Kind, Tweak, TWEAKS};
use crate::ui;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::Arc;

pub use crate::pages_data::*;

pub struct PageState {
    pub search: String,
    pub filter: u8,
    pub cat: Option<Cat>,
    pub startup_count: Option<usize>,
    pub startup: Shared<Option<Vec<StartupItem>>>,
    /// Programas que o Windows marcou como "deixou o boot lento" (arquivo, ms).
    pub startup_slow: Shared<Vec<(String, u32)>>,
    pub old_drivers: Shared<Option<Result<Vec<sys::OldDriver>, String>>>,
    pub old_drv_sel: HashSet<String>,
    pub winold_size: Shared<Option<u64>>,
    pub caches: Shared<Option<Vec<u64>>>,
    pub dns: Shared<Vec<Option<Option<f32>>>>,
    pub current_dns: Shared<String>,
    pub dns_flush: bool,
    pub hardware: Shared<Option<Hardware>>,
    pub plans: Shared<Vec<PowerPlan>>,
    /// Campo de texto "Fechar ao jogar" (Game Boost).
    pub boost_close_input: String,
    /// Hora escolhida para o reinício agendado e o texto do agendamento ativo.
    pub reboot_hour: u8,
    pub reboot_at: Option<String>,
    pub clean_sizes: Shared<Option<Vec<u64>>>,
    pub clean_sel: Vec<bool>,
    pub cleanup_tab: usize,
    pub empty_root: String,
    pub empty_found: Shared<Option<Vec<PathBuf>>>,
    pub disk_root: PathBuf,
    pub disk_items: Shared<Option<Vec<(PathBuf, u64)>>>,
    pub ghosts: Shared<Option<Result<Vec<Ghost>, String>>>,
    pub appx: Shared<Option<Result<Vec<String>, String>>>,
    pub bloat_sel: HashSet<&'static str>,
    pub debloat_tab: usize,
    pub upgrades: Shared<Option<Result<Vec<Upgrade>, String>>>,
    pub proc_search: String,
    pub proc_sort: u8,
    /// Memória de cada processo enquanto a página Processos está aberta (detecção de vazamento).
    pub leak: std::collections::HashMap<u32, LeakWatch>,
    pub leak_at: Option<std::time::Instant>,
    pub games: Shared<Option<Vec<GameEntry>>>,
    pub apps_tab: usize,
    pub loaded: HashSet<&'static str>,
    pub cancel: Arc<AtomicBool>,
    pub confirm: Option<crate::pages4::ConfirmDlg>,
    pub confirmed: Option<crate::pages4::Pending>,
    /// Telas da v1.4 (rede, saúde do hardware, instalações, cópia da configuração).
    pub v14: crate::pages5::V14State,
}

/// Histórico de memória de um processo: quantas amostras seguidas ele cresceu e de quanto.
pub struct LeakWatch {
    pub start_mem: u64,
    pub last_mem: u64,
    pub rises: u32,
}

impl PageState {
    pub fn new() -> Self {
        PageState {
            search: String::new(),
            filter: 0,
            cat: None,
            startup_count: None,
            startup: shared(None),
            startup_slow: shared(Vec::new()),
            old_drivers: shared(None),
            old_drv_sel: HashSet::new(),
            winold_size: shared(None),
            caches: shared(None),
            dns: shared(vec![None; sys::DNS_PROVIDERS.len()]),
            current_dns: shared(String::new()),
            dns_flush: true,
            hardware: shared(None),
            plans: shared(Vec::new()),
            boost_close_input: String::new(),
            reboot_hour: 3,
            reboot_at: None,
            clean_sizes: shared(None),
            clean_sel: vec![true; clean_targets().len()],
            cleanup_tab: 0,
            empty_root: std::env::var("USERPROFILE").unwrap_or_else(|_| "C:\\".into()),
            empty_found: shared(None),
            disk_root: PathBuf::from(std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\"),
            disk_items: shared(None),
            ghosts: shared(None),
            appx: shared(None),
            bloat_sel: HashSet::new(),
            debloat_tab: 0,
            upgrades: shared(None),
            proc_search: String::new(),
            proc_sort: 0,
            leak: std::collections::HashMap::new(),
            leak_at: None,
            games: shared(None),
            apps_tab: 0,
            loaded: HashSet::new(),
            cancel: Arc::new(AtomicBool::new(false)),
            confirm: None,
            confirmed: None,
            v14: crate::pages5::V14State::new(),
        }
    }
}

impl App {
    pub fn once(&mut self, key: &'static str) -> bool {
        self.ps.loaded.insert(key)
    }

    pub fn show_job_result(&self, ui: &mut egui::Ui, key: &str) {
        let t = self.theme;
        if let Some(j) = self.job(key) {
            if let Some(r) = j.result {
                match r {
                    Ok(m) => ui.label(RichText::new(format!("✔ {}", m)).size(12.5).color(t.success)),
                    Err(e) => ui.label(RichText::new(format!("✖ {}", e)).size(12.5).color(t.danger)),
                };
            }
        }
    }

    /// Segunda nota: a medida de verdade (CPU, memória, disco, DPC e boot), e o antes/depois.
    /// Recomendações: o que mais vai ajudar neste PC, em ordem.
    fn reco_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("hw") {
            let h = self.ps.hardware.clone();
            let p = self.ps.plans.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                *p.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = sys::power_plans();
                c.request_repaint();
                *h.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sys::hardware());
                c.request_repaint();
            });
        }
        let hw = crate::profile::hw();
        let hard = self.ps.hardware.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let plans = self.ps.plans.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let plan_is_fast = plans.is_empty()
            || [sys::PLAN_PULSO, sys::PLAN_HIGH, sys::PLAN_ULTIMATE].iter().any(|g| sys::plan_for(&plans, g).is_some_and(|p| p.active));
        // Só conta depois que todos os ajustes foram lidos (a nota aparece), senão o número pula.
        let safe_missing = if self.score().is_none() {
            0
        } else {
            TWEAKS
            .iter()
            .filter(|tw| tw.kind == Kind::Perf && crate::profile::visible(tw) && self.auto_ok(tw) && matches!(self.tweak_status(tw.id), Status::NotApplied | Status::Partial))
            .count()
        };
        let (last_bottleneck, game_on_hdd) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (s.last_bottleneck.clone(), s.game_on_hdd)
        };
        let facts = crate::diag::PcFacts {
            notebook: hw.notebook,
            ram_gb: hw.ram_gb,
            system_ssd: self.system_disk().map(|d| d.2),
            free_pct: self.system_disk().map(|(f, total, _)| f as f32 / total.max(1) as f32 * 100.0),
            safe_missing,
            ram_rated: hard.as_ref().map(|h| h.ram_rated).unwrap_or(0),
            ram_configured: hard.as_ref().map(|h| h.ram_configured).unwrap_or(0),
            vbs_on: crate::tweaks::find("disable-vbs").is_some_and(|tw| crate::profile::visible(tw) && self.tweak_status(tw.id) == Status::NotApplied),
            startup_on: self.ps.startup_count.unwrap_or(0),
            plan_is_fast,
            last_bottleneck,
            game_on_hdd,
            drivers_old: matches!(&*self.ps.old_drivers.lock().unwrap_or_else(std::sync::PoisonError::into_inner), Some(Ok(v)) if !v.is_empty()),
        };
        let recs = crate::diag::recommendations(&facts);
        ui.add_space(8.0);
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Recomendações para este PC");
            if recs.is_empty() {
                ui.label(RichText::new("Nada importante a mudar agora.").color(t.text2));
                return;
            }
            ui.label(RichText::new("Em ordem do que mais ajuda. Nada aqui é aplicado sozinho.").size(12.0).color(t.text3));
            ui.add_space(4.0);
            for (i, (_, title, what)) in recs.iter().take(6).enumerate() {
                ui.label(RichText::new(format!("{}. {}", i + 1, title)).strong());
                ui.label(RichText::new(what).size(12.5).color(t.text2));
                ui.add_space(3.0);
            }
        });
    }

    fn bench_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let (last, pair, pending) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let last = s.bench.last().cloned();
            let after = s.bench.iter().rposition(|b| b.label == "depois");
            let pair = after.and_then(|i| s.bench[..i].iter().rev().find(|b| b.label == "antes").cloned().map(|a| (a, s.bench[i].clone())));
            (last, pair, s.bench_after_pending.is_some())
        };
        let busy = self.running("bench");
        let mut go = false;
        ui.add_space(8.0);
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Nota medida").size(13.0).color(t.text3));
                    match &last {
                        Some(b) => {
                            ui.label(RichText::new(format!("{} / 100", b.score())).size(22.0).strong().color(t.band_color(b.score())));
                            let mut parts = vec![
                                format!("CPU {:.0}/{:.0} Mops", b.cpu_single, b.cpu_multi),
                                format!("RAM {:.1} GB/s", b.ram_gbps),
                                format!("Disco {:.0} MB/s", b.disk_mbps),
                            ];
                            if let Some(d) = b.dpc_pct {
                                parts.push(format!("DPC {:.1}%", d));
                            }
                            if let Some(s) = b.boot_s {
                                parts.push(format!("Boot {:.0} s", s));
                            }
                            ui.label(RichText::new(parts.join("  ·  ")).color(t.text2));
                            ui.label(RichText::new(format!("Medido em {} ({})", b.time, b.label)).size(11.5).color(t.text3));
                        }
                        None => {
                            ui.label(RichText::new("Ainda não medido").size(18.0).strong());
                            ui.label(RichText::new("Um teste de ~10 s de CPU, memória, disco, travadinhas de driver (DPC) e tempo de boot.").color(t.text2));
                        }
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let label = if busy { "Medindo…" } else { "Medir agora" };
                    if ui::ghost_button(ui, &t, label, !busy).on_disabled_hover_text("Aguarde a medição terminar.").clicked() {
                        go = true;
                    }
                });
            });
            if let Some((a, d)) = &pair {
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Antes × depois do Otimizar tudo: {} → {}", a.score(), d.score())).strong());
                for l in crate::bench::compare(a, d) {
                    ui.label(RichText::new(l).color(t.text2));
                }
            } else if pending {
                ui.add_space(6.0);
                ui.label(RichText::new("A medição \"depois\" roda sozinha 2 minutos após o próximo reinício, quando os ajustes já valem.").color(t.text3));
            }
        });
        if go {
            let store = self.store.clone();
            self.spawn("bench", ctx, move |_| {
                let r = crate::bench::run("manual");
                let score = r.score();
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.push_bench(r);
                s.save();
                Ok(format!("Nota medida: {}", score))
            });
        }
    }

    // ================================================================ Dashboard
    pub fn page_dashboard(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("startup") {
            self.load_startup(ctx);
        }
        if let Some(v) = self.ps.startup.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_ref() {
            self.ps.startup_count = Some(v.iter().filter(|i| i.enabled).count());
        }
        ui::page_header(ui, &t, "Dashboard", "Tudo o que importa sobre o seu PC agora: a nota, o que está acontecendo e o que dá para melhorar.");
        self.update_banner(ui, ctx);
        let score = self.score();
        let mut go_quick = false;
        let profile = self.profile();
        let mut new_profile: Option<crate::profile::Profile> = None;
        let mut rescan = false;
        let quick_busy = self.running("quick");
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui::score_ring(ui, &t, score, 170.0);
                ui.add_space(18.0);
                ui.vertical(|ui| {
                    ui.add_space(16.0);
                    ui.label(RichText::new("Pontuação de desempenho").size(13.0).color(t.text3));
                    match score {
                        None => {
                            ui.label(RichText::new("Analisando o computador…").size(22.0).strong());
                            ui.label(RichText::new("Lendo ajustes, serviços, inicialização e energia deste PC.").color(t.text2));
                            ui.add(egui::Spinner::new());
                        }
                        Some(s) => {
                            let (title, hint) = verdict(s);
                            ui.label(RichText::new(title).size(24.0).strong().color(t.band_color(s)));
                            ui.label(RichText::new(hint).color(t.text2));
                            ui.label(RichText::new("Calculada com os ajustes lidos neste PC (75%) e o uso de RAM, disco e inicialização agora (25%).").size(11.5).color(t.text3));
                        }
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ui::primary_button(ui, &t, "⚡ Otimizar tudo", score.is_some() && !quick_busy).clicked() {
                            go_quick = true;
                        }
                        if ui::ghost_button(ui, &t, "Analisar de novo", score.is_some()).clicked() {
                            rescan = true;
                        }
                    });
                    ui.add_space(6.0);
                    let hw = crate::profile::hw();
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new("Perfil do Otimizar tudo:").color(t.text2));
                        for p in crate::profile::Profile::available(&hw) {
                            if ui.selectable_label(profile == p, p.label()).clicked() && profile != p {
                                new_profile = Some(p);
                            }
                        }
                    });
                    ui.label(RichText::new(profile.describe(&hw)).size(12.5).color(if profile == crate::profile::Profile::Gaming && hw.notebook { t.warning } else { t.text2 }));
                    if hw.notebook {
                        let mut auto = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).auto_profile != Some(false);
                        if ui.checkbox(&mut auto, "Trocar sozinho: Jogos na tomada, Bateria fora dela").changed() {
                            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            s.auto_profile = Some(auto);
                            s.save();
                        }
                    }
                    ui.label(RichText::new(format!("Este PC: {}", hw.summary())).size(11.5).color(t.text3));
                });
            });
        });
        if let Some(p) = new_profile {
            self.set_profile(p);
        }
        if go_quick {
            if self.profile() == crate::profile::Profile::Gaming && crate::profile::hw().notebook {
                self.ask_confirm(crate::pages4::Pending::QuickGaming);
            } else {
                self.start_quick(ctx);
            }
        }
        if self.take_confirmed(&crate::pages4::Pending::QuickGaming) {
            self.start_quick(ctx);
        }
        if rescan {
            self.scan_all(ctx);
        }
        self.reco_card(ui, ctx);
        self.bench_card(ui, ctx);
        self.dashboard_extras(ui, ctx);
        ui.add_space(10.0);
        ui.label(RichText::new("AO VIVO").size(11.0).strong().color(t.text3));
        let cpu = self.cpu_now;
        let ram = self.ram_percent();
        let ping = *self.ping.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let disk = self.system_disk();
        let total_ram = self.sys.total_memory();
        let ncpu = self.sys.cpus().len();
        let cpu_h = self.cpu_hist.clone();
        let ram_h = self.ram_hist.clone();
        let ping_h = self.ping_hist.clone();
        ui.columns(4, |c| {
            live_card(&mut c[0], &t, "CPU", &format!("{:.0}%", cpu), &format!("{} núcleos lógicos", ncpu), &cpu_h, 100.0);
            live_card(&mut c[1], &t, "Memória", &format!("{:.0}%", ram), &format!("{} de RAM", sys::fmt_bytes(total_ram)), &ram_h, 100.0);
            let (dv, ds) = match disk {
                Some((free, total, ssd)) => (
                    format!("{:.0}%", (1.0 - free as f32 / total.max(1) as f32) * 100.0),
                    format!("{} livres de {}{}", sys::fmt_bytes(free), sys::fmt_bytes(total), if ssd { " · SSD" } else { "" }),
                ),
                None => ("—".into(), String::new()),
            };
            live_card(&mut c[2], &t, "Disco", &dv, &ds, &[], 100.0);
            let pv = ping.map(|p| format!("{:.0} ms", p)).unwrap_or_else(|| "—".into());
            let psub = if ping.is_some() { "conexão real até 1.1.1.1" } else { "sem resposta" };
            let maxp = ping_h.iter().cloned().fold(50.0f32, f32::max);
            live_card(&mut c[3], &t, "Ping", &pv, psub, &ping_h, maxp);
        });
        ui.add_space(10.0);
        let mut action: Option<&str> = None;
        let mut weak_click: Option<Cat> = None;
        let cats: Vec<(&str, f32)> = [Cat::Gaming, Cat::Cpu, Cat::Gpu, Cat::Performance, Cat::Network, Cat::Input, Cat::Storage, Cat::Services, Cat::Privacy, Cat::Debloat]
            .iter()
            .map(|c| (c.short(), self.cat_ratio(*c)))
            .collect();
        let busy: Vec<bool> = ["memory", "clean", "net", "restore", "x"].iter().map(|k| self.running(k)).collect();
        let results: Vec<Option<Result<String, String>>> = ["memory", "clean", "net", "restore"].iter().map(|k| self.job(k).and_then(|j| j.result)).collect();
        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui::section_title(ui, &t, "Perfil da pontuação");
                if let Some((i, (name, v))) = cats.iter().enumerate().min_by(|a, b| a.1 .1.total_cmp(&b.1 .1)) {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Mais fraco: {} ({:.0}%)", name, v * 100.0)).color(t.text3));
                        if *v < 1.0 && ui.small_button("O que fazer ->").clicked() {
                            weak_click = Some(crate::pages4::DASH_CATS[i]);
                        }
                    });
                }
                ui::radar(ui, &t, &cats, 260.0);
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "Ações rápidas");
                ui.add_space(4.0);
                for (i, (key, icon, title, hint)) in [
                    ("memory", "💾", "Liberar memória", "Enxuga a RAM dos programas e o cache em espera"),
                    ("clean", "🗑", "Limpar temporários", "Apaga arquivos temporários do usuário e do Windows"),
                    ("net", "🌐", "Limpar cache de rede", "Esvazia o cache DNS e a tabela ARP"),
                    ("restore", "🛡", "Criar ponto de restauração", "Uma cópia de segurança do Windows antes de mexer"),
                    ("tweaks", "🚀", "Ver todos os ajustes", "Abra o FPS Boost e escolha um por um"),
                ]
                .iter()
                .enumerate()
                {
                    if action_row(ui, &t, icon, title, hint, busy[i]) {
                        action = Some(key);
                    }
                }
                for r in results.iter().flatten() {
                    let (m, c) = match r {
                        Ok(m) => (format!("✔ {}", m), t.success),
                        Err(e) => (format!("✖ {}", e), t.danger),
                    };
                    ui.label(RichText::new(m).size(12.5).color(c));
                }
            });
        });
        if let Some(c) = weak_click {
            self.goto_category(c);
        }
        match action {
            Some("memory") => self.free_memory(ctx),
            // Apagar é sem volta: passa pela confirmação antes.
            Some("clean") => self.ask_confirm(crate::pages4::Pending::CleanTemp),
            Some("net") => self.flush_net(ctx),
            Some("restore") => self.restore_point(ctx),
            Some("tweaks") => self.page = Page::Tweaks,
            _ => {}
        }
    }

    pub fn flush_net(&mut self, ctx: &egui::Context) {
        self.spawn("net", ctx, |_| {
            let (d, a) = sys::flush_network_cache();
            match (d, a) {
                (true, true) => Ok(format!("Cache DNS e tabela ARP esvaziados às {}", sys::clock_text())),
                (true, false) => Ok("Cache DNS esvaziado (a tabela ARP precisa de administrador)".into()),
                (false, true) => Ok("Tabela ARP esvaziada".into()),
                _ => Err("Não foi possível limpar o cache DNS nem a tabela ARP.".into()),
            }
        });
    }

    pub fn restore_point(&mut self, ctx: &egui::Context) {
        if !self.admin {
            self.toast("Criar ponto de restauração precisa do modo administrador.", false);
        } else {
            self.spawn("restore", ctx, |_| sys::create_restore_point().map(|_| "Ponto de restauração criado".to_string()));
        }
    }

    pub fn load_startup(&mut self, ctx: &egui::Context) {
        let s = self.ps.startup.clone();
        let slow = self.ps.startup_slow.clone();
        let first = !self.ps.loaded.contains("startup_slow");
        self.ps.loaded.insert("startup_slow");
        let c = ctx.clone();
        std::thread::spawn(move || {
            *s.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sys::startup_items());
            c.request_repaint();
            if first {
                *slow.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = sys::slow_boot_apps();
                c.request_repaint();
            }
        });
    }

    // ================================================================ Linha de ajuste
    pub fn tweak_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, tw: &'static Tweak) {
        let t = self.theme;
        let st = self.tweak_status(tw.id);
        let busy = self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(tw.id);
        let err = self.tweak_err.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(tw.id).cloned();
        let admin = self.admin;
        let mut toggle_to: Option<bool> = None;
        egui::Frame::default()
            .fill(t.surface)
            .stroke(Stroke::new(1.0f32, if st.is_applied() { t.success.gamma_multiply(0.35) } else { t.border }))
            .corner_radius(t.r(12))
            .inner_margin(Margin::symmetric(16, 12))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let text_w = (ui.available_width() - 72.0).max(100.0);
                    ui.allocate_ui_with_layout(egui::vec2(text_w, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.add(egui::Label::new(RichText::new(tw.title).size(14.5).strong()).wrap());
                        ui.horizontal_wrapped(|ui| {
                            let (rf, rb) = match tw.risk {
                                crate::tweaks::Risk::Low => (t.success, t.success_subtle),
                                crate::tweaks::Risk::Medium => (t.warning, t.warning_subtle),
                                crate::tweaks::Risk::High => (t.danger, t.danger_subtle),
                            };
                            ui::chip(ui, tw.risk.label(), rf, rb);
                            if let Some(r) = tw.restart.label() {
                                ui::chip(ui, r, t.text2, t.surface_active);
                            }
                            if tw.needs_admin() && !admin {
                                ui::chip(ui, "Admin", t.warning, t.warning_subtle);
                            }
                            match st {
                                Status::Applied => ui::chip(ui, "Aplicado", t.success, t.success_subtle),
                                Status::Partial => ui::chip(ui, "Parcial", t.warning, t.warning_subtle),
                                Status::Unsupported => ui::chip(ui, "Indisponível neste PC", t.text3, t.surface_active),
                                Status::NeedsAdmin => ui::chip(ui, "Abra como admin para ler", t.warning, t.warning_subtle),
                                _ => {}
                            }
                        });
                        ui.label(RichText::new(tw.desc).size(13.0).color(t.text2));
                        if let Some(e) = &err {
                            ui.label(RichText::new(format!("⚠ {}", crate::explain::failure(e))).size(12.0).color(t.danger));
                        }
                        egui::CollapsingHeader::new(RichText::new("Saiba mais").size(12.0).color(t.text3)).id_salt(("learn", tw.id)).show(ui, |ui| {
                            for line in crate::explain::learn_more(tw) {
                                ui.label(RichText::new(line).size(12.0).color(t.text2));
                            }
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let on = st.is_applied();
                        let dis = busy || st == Status::Unknown || st == Status::Unsupported;
                        if busy || st == Status::Unknown {
                            ui.add(egui::Spinner::new().size(14.0));
                        }
                        if ui::toggle(ui, &t, tw.title, on, dis).clicked() {
                            toggle_to = Some(!on);
                        }
                    });
                });
            });
        if let Some(on) = toggle_to {
            if on && tw.risk != crate::tweaks::Risk::Low {
                self.ask_confirm(crate::pages4::Pending::RiskyTweak(tw.id));
            } else {
                self.set_tweak(tw, on, ctx);
            }
        }
    }

    pub fn tweak_list(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, list: &[&'static Tweak]) {
        for tw in list {
            self.tweak_row(ui, ctx, tw);
        }
    }

    pub fn applied_count(&self, list: &[&'static Tweak]) -> (usize, usize) {
        let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let total = list.iter().filter(|t| !matches!(st.get(t.id), Some(Status::Unsupported))).count();
        let ok = list.iter().filter(|t| matches!(st.get(t.id), Some(Status::Applied))).count();
        (ok, total)
    }

    // ================================================================ FPS Boost
    pub fn page_tweaks(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "FPS Boost", "Ajustes do Windows para mais FPS e menos travadas. Todos podem ser desfeitos, um por um ou de uma vez no Histórico.");
        let perf: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| t.kind == Kind::Perf && crate::profile::visible(t)).collect();
        let (ok, total) = self.applied_count(&perf);
        let mut apply_all = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui::stat_tile(ui, &t, "aplicados", &ok.to_string(), t.success);
                ui::stat_tile(ui, &t, "disponíveis", &(total.saturating_sub(ok)).to_string(), t.primary);
                ui::stat_tile(ui, &t, "categorias", &Cat::ALL.len().to_string(), t.text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::primary_button(ui, &t, "Aplicar todos os seguros", true).clicked() {
                        apply_all = true;
                    }
                });
            });
            ui.add_space(6.0);
            ui::progress(ui, &t, ok as f32 / total.max(1) as f32, t.success, 6.0);
        });
        if apply_all {
            let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            let list: Vec<&'static Tweak> = perf
                .iter()
                .copied()
                .filter(|t| self.auto_ok(t) && matches!(st.get(t.id), Some(Status::NotApplied) | Some(Status::Partial)))
                .collect();
            self.apply_many(list, ctx);
        }
        // Ajustes aposentados (mitos ou risco maior que o ganho) que ainda estão aplicados aqui.
        let retired: Vec<&'static Tweak> = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::tweaks::RETIRED.iter().filter(|id| s.backups.contains_key(**id)).filter_map(|id| crate::tweaks::find(id)).collect()
        };
        if !retired.is_empty() {
            let mut undo: Option<&'static Tweak> = None;
            let mut undo_all = false;
            ui.add_space(8.0);
            let any_busy = {
                let b = self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                retired.iter().any(|tw| b.contains(tw.id))
            };
            ui::card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("⚠ {} ajuste{} que não ajuda{} mais", retired.len(), if retired.len() > 1 { "s" } else { "" }, if retired.len() > 1 { "m" } else { "" })).strong().color(t.warning));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let label = if any_busy { "Desfazendo…" } else if retired.len() > 1 { "Desfazer todos" } else { "Desfazer" };
                        if ui::primary_button(ui, &t, label, !any_busy).clicked() {
                            undo_all = true;
                        }
                    });
                });
                ui.label(
                    RichText::new("Aplicados por uma versão antiga. Não têm efeito comprovado no Windows atual ou trazem mais risco que ganho.")
                        .size(12.5)
                        .color(t.text2),
                );
                egui::CollapsingHeader::new(RichText::new("Ver quais são").color(t.text2))
                    .id_salt("retired_list")
                    .default_open(false)
                    .show(ui, |ui| {
                        for tw in &retired {
                            let busy = self.busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(tw.id);
                            ui.horizontal(|ui| {
                                ui.set_width(ui.available_width());
                                ui.label(tw.title);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui::row_button(ui, &t, if busy { "Desfazendo…" } else { "Desfazer" }, t.text2, !busy).clicked() {
                                        undo = Some(tw);
                                    }
                                });
                            });
                        }
                    });
            });
            if undo_all {
                for tw in &retired {
                    self.set_tweak(tw, false, ctx);
                }
            } else if let Some(tw) = undo {
                self.set_tweak(tw, false, ctx);
            }
        }
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.ps.search).hint_text("🔍 Buscar ajuste…").desired_width(320.0));
            let limpar = ui.small_button("✖");
            limpar.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Limpar busca"));
            if !self.ps.search.is_empty() && limpar.clicked() {
                self.ps.search.clear();
            }
            ui.add_space(10.0);
            for (i, l) in ["Todos", "Aplicados", "Disponíveis"].iter().enumerate() {
                if ui.selectable_label(self.ps.filter == i as u8, *l).clicked() {
                    self.ps.filter = i as u8;
                }
            }
        });
        ui.add_space(6.0);
        let q = self.ps.search.to_lowercase();
        let filter = self.ps.filter;
        let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let keep = |tw: &&'static Tweak| -> bool {
            let s = st.get(tw.id).copied().unwrap_or(Status::Unknown);
            let f = match filter {
                1 => s == Status::Applied,
                2 => s != Status::Applied && s != Status::Unsupported,
                _ => true,
            };
            f && (q.is_empty() || tw.title.to_lowercase().contains(&q) || tw.desc.to_lowercase().contains(&q))
        };
        let cat_counts: Vec<(Cat, usize, usize)> = Cat::ALL
            .iter()
            .map(|c| {
                let list: Vec<&'static Tweak> = perf.iter().copied().filter(|t| t.cat == *c).collect();
                let (a, n) = self.applied_count(&list);
                (*c, a, n)
            })
            .filter(|(_, _, n)| *n > 0)
            .collect();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(240.0);
                if ui.selectable_label(self.ps.cat.is_none(), format!("Todas as categorias ({})", perf.len())).clicked() {
                    self.ps.cat = None;
                }
                for (c, a, n) in &cat_counts {
                    let txt = format!("{}   {}/{}", c.label(), a, n);
                    let rt = if a == n { RichText::new(txt).color(t.success) } else { RichText::new(txt) };
                    if ui.selectable_label(self.ps.cat == Some(*c), rt).clicked() {
                        self.ps.cat = Some(*c);
                    }
                }
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                let cats: Vec<Cat> = match self.ps.cat {
                    Some(c) if q.is_empty() => vec![c],
                    _ => Cat::ALL.to_vec(),
                };
                let mut any = false;
                for c in cats {
                    let list: Vec<&'static Tweak> = perf.iter().copied().filter(|t| t.cat == c).filter(keep).collect();
                    if list.is_empty() {
                        continue;
                    }
                    any = true;
                    let (a, n) = self.applied_count(&list);
                    let mut cat_all = false;
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(c.label()).size(17.0).strong());
                        ui.label(RichText::new(format!("{} de {} aplicados", a, n)).color(t.text3));
                        if a < n && ui.small_button("Aplicar os seguros da categoria").clicked() {
                            cat_all = true;
                        }
                    });
                    if cat_all {
                        let l: Vec<&'static Tweak> = list.iter().copied().filter(|t| self.auto_ok(t) && !matches!(st.get(t.id), Some(Status::Applied) | Some(Status::Unsupported))).collect();
                        self.apply_many(l, ctx);
                    }
                    self.tweak_list(ui, ctx, &list);
                    ui.add_space(10.0);
                }
                if !any {
                    ui.label(RichText::new("Nenhum ajuste encontrado.").color(t.text3));
                }
            });
        });
    }

    // ================================================================ Input Lag
    pub fn page_input_lag(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Input Lag", "Tudo que encurta o caminho entre o seu clique e a tela: mouse, teclado, timer do sistema, GPU e rede.");
        let list: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| t.input_lag && crate::profile::visible(t)).collect();
        let (ok, total) = self.applied_count(&list);
        let mut all = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new(format!("{} de {} ajustes de latência aplicados", ok, total)).size(18.0).strong());
                    ui.label(RichText::new("Os ajustes de risco médio só são aplicados um por um, por você.").color(t.text2));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::primary_button(ui, &t, "Aplicar os seguros", ok < total).clicked() {
                        all = true;
                    }
                });
            });
            ui::progress(ui, &t, ok as f32 / total.max(1) as f32, t.primary, 6.0);
        });
        if all {
            let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            let l = list
                .iter()
                .copied()
                .filter(|t| self.auto_ok(t) && !matches!(st.get(t.id), Some(Status::Applied) | Some(Status::Unsupported)))
                .collect();
            self.apply_many(l, ctx);
        }
        ui.add_space(8.0);
        for (title, cats) in [
            ("Mouse e teclado", vec![Cat::Input]),
            ("Timer e CPU", vec![Cat::Cpu]),
            ("Placa de vídeo e jogos", vec![Cat::Gpu, Cat::Gaming]),
            ("Rede", vec![Cat::Network]),
            ("Energia", vec![Cat::Power]),
        ] {
            let l: Vec<&'static Tweak> = list.iter().copied().filter(|t| cats.contains(&t.cat)).collect();
            if l.is_empty() {
                continue;
            }
            ui.label(RichText::new(title).size(17.0).strong());
            self.tweak_list(ui, ctx, &l);
            ui.add_space(8.0);
        }
    }
}

pub fn verdict(s: u32) -> (&'static str, &'static str) {
    if s >= 92 {
        ("PC afiado", "Faltam poucos pontos para 100: a lista abaixo mostra exatamente quais.")
    } else if s >= 80 {
        ("Tudo em ordem", "O desempenho está saudável. A lista abaixo mostra os ajustes que ainda rendem pontos.")
    } else if s >= 55 {
        ("Dá para melhorar", "Algumas coisas estão segurando o seu PC. Rode a Otimização Rápida ou veja o FPS Boost.")
    } else {
        ("Precisa de atenção", "Vários pontos estão custando desempenho. A Otimização Rápida resolve os principais de uma vez.")
    }
}

fn live_card(ui: &mut egui::Ui, t: &ui::Theme, label: &str, value: &str, sub: &str, hist: &[f32], max: f32) {
    ui::card(ui, t, |ui| {
        ui.label(RichText::new(label).size(13.0).color(t.text3));
        ui.label(RichText::new(value).size(26.0).strong().family(t.num_family()).color(t.text));
        ui.label(RichText::new(sub).size(12.0).color(t.text2));
        if !hist.is_empty() {
            ui::sparkline(ui, t, hist, max, t.primary, 36.0);
        } else {
            ui.add_space(36.0);
        }
    });
}

fn action_row(ui: &mut egui::Ui, t: &ui::Theme, icon: &str, title: &str, hint: &str, busy: bool) -> bool {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 46.0), if busy { egui::Sense::hover() } else { egui::Sense::click() });
    let p = ui.painter();
    p.rect_filled(rect, t.r(10), if resp.hovered() { t.surface_active } else { t.surface_hover });
    p.text(rect.left_center() + Vec2::new(14.0, 0.0), egui::Align2::LEFT_CENTER, icon, egui::FontId::proportional(18.0), t.primary);
    p.text(rect.left_top() + Vec2::new(46.0, 7.0), egui::Align2::LEFT_TOP, title, egui::FontId::proportional(14.0), t.text);
    p.text(rect.left_top() + Vec2::new(46.0, 26.0), egui::Align2::LEFT_TOP, hint, egui::FontId::proportional(11.5), t.text3);
    p.text(rect.right_center() - Vec2::new(14.0, 0.0), egui::Align2::RIGHT_CENTER, if busy { "…" } else { "›" }, egui::FontId::proportional(18.0), t.text3);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}
