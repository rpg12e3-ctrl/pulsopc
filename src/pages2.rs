//! Páginas (parte 2): Game Boost, Apps, Memória, Rede, BIOS.

use crate::app::App;
use crate::egui::{self, Margin, RichText, Stroke, Vec2};
use crate::engine::StartupBackup;
use crate::pages_data::*;
use crate::sys::{self, StartupItem};
use crate::tweaks::{Cat, Root, Tweak, TWEAKS};
use crate::ui;
use std::collections::HashSet;
use std::path::PathBuf;

fn row_frame(t: &ui::Theme) -> egui::Frame {
    egui::Frame::default()
        .fill(t.surface)
        .stroke(Stroke::new(1.0f32, t.border))
        .corner_radius(t.r(12))
        .inner_margin(Margin::symmetric(16, 10))
}

impl App {
    // ================================================================ Game Boost
    pub fn page_games(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("games") {
            let g = self.ps.games.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                *g.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(steam_games());
                c.request_repaint();
            });
        }
        ui::page_header(ui, &t, "Game Boost", "Enquanto um jogo roda, o PC trabalha só para ele. Tudo volta ao normal quando o jogo fecha.");
        let mut boost = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).game_boost;
        let running = self.running_games();
        let boosted = self.boosted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let mut flip = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                let text_w = (ui.available_width() - 80.0).max(120.0);
                ui.allocate_ui_with_layout(egui::vec2(text_w, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.label(RichText::new("Game Boost automático").size(17.0).strong());
                    ui.label(
                        RichText::new("Detecta jogos da Steam, Epic, Xbox, Riot, Battle.net, EA, Ubisoft e GOG. Com o jogo aberto: prioridade alta, Windows Update e indexação pausados, plano de alto desempenho (na tomada), timer mais preciso e programas de fundo com prioridade menor.")
                            .color(t.text2),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::toggle(ui, &t, "Game Boost automático", boost, false).clicked() {
                        flip = true;
                    }
                });
            });
            ui.add_space(6.0);
            if running.is_empty() {
                ui.label(RichText::new("Nenhum jogo aberto agora.").color(t.text3));
            } else {
                for (pid, name, _) in &running {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("🎮 {}  (PID {})", name, pid)).strong());
                        if boosted.contains(pid) {
                            ui::chip(ui, "Prioridade alta", t.success, t.success_subtle);
                        }
                    });
                }
            }
        });
        if flip {
            boost = !boost;
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.game_boost = boost;
            s.log(if boost { "Game Boost automático ligado" } else { "Game Boost automático desligado" }, None);
            s.save();
        }
        // Programas que o Game Boost fecha quando um jogo abre (lista da pessoa).
        ui.add_space(8.0);
        let mut close_list = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).boost_close.clone();
        let mut close_changed = false;
        ui::card(ui, &t, |ui| {
            ui.label(RichText::new("Fechar ao jogar").size(16.0).strong());
            ui.label(
                RichText::new("Estes programas são fechados (como clicar no X) quando um jogo abre. Discord, OBS e Spotify nunca são fechados.")
                    .color(t.text2),
            );
            ui.add_space(4.0);
            let mut del: Option<usize> = None;
            for (i, name) in close_list.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(name);
                    if ui.small_button("Remover").clicked() {
                        del = Some(i);
                    }
                });
            }
            if let Some(i) = del {
                close_list.remove(i);
                close_changed = true;
            }
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.ps.boost_close_input).hint_text("ex.: chrome.exe").desired_width(220.0));
                let name = self.ps.boost_close_input.trim().to_lowercase();
                let blocked = crate::boost::NEVER_TOUCH.contains(&name.as_str()) || crate::pages_data::is_protected(&name);
                let valid = name.ends_with(".exe") && name.len() > 4 && !blocked && !close_list.contains(&name);
                let r = ui.add_enabled(valid, egui::Button::new("Adicionar"));
                let r = if blocked { r.on_disabled_hover_text("Este programa nunca é fechado pelo Game Boost.") } else { r.on_disabled_hover_text("Digite o nome do programa terminando em .exe") };
                if r.clicked() {
                    close_list.push(name);
                    self.ps.boost_close_input.clear();
                    close_changed = true;
                }
            });
        });
        if close_changed {
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.boost_close = close_list;
            s.save();
        }
        ui.add_space(8.0);
        let mut add: Option<String> = None;
        let mut remove: Option<String> = None;
        let mut opt: Option<(String, bool)> = None;
        ui.horizontal(|ui| {
            ui::section_title(ui, &t, "Biblioteca");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui::ghost_button(ui, &t, "＋ Adicionar jogo", true).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("Programa", &["exe"]).pick_file() {
                        add = Some(p.to_string_lossy().to_string());
                    }
                }
            });
        });
        let mut games: Vec<GameEntry> = self
            .store
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .custom_games
            .iter()
            .map(|e| GameEntry { name: PathBuf::from(e).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), exe: e.clone(), source: "Manual" })
            .collect();
        let scanned = self.ps.games.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        match scanned {
            Some(g) => games.extend(g),
            None => {
                ui.add(egui::Spinner::new());
            }
        }
        if games.is_empty() {
            ui.label(RichText::new("Nenhum jogo encontrado. Use \"Adicionar jogo\" para escolher o .exe de um jogo.").color(t.text3));
        }
        for g in &games {
            let optimized = game_optimized(&g.exe);
            row_frame(&t).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 220.0).max(100.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&g.name).size(15.0).strong());
                            ui::chip(ui, g.source, t.text2, t.surface_active);
                            if optimized {
                                ui::chip(ui, "Otimizado", t.success, t.success_subtle);
                            }
                        });
                        ui.label(RichText::new(g.exe.replace('/', "\\")).size(11.5).color(t.text3));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if g.source == "Manual" && ui.small_button("Remover").clicked() {
                            remove = Some(g.exe.clone());
                        }
                        if optimized {
                            if ui::ghost_button(ui, &t, "Desfazer", true).clicked() {
                                opt = Some((g.exe.clone(), false));
                            }
                        } else if ui::row_button(ui, &t, "Otimizar", t.primary, true).clicked() {
                            opt = Some((g.exe.clone(), true));
                        }
                    });
                });
            });
        }
        if let Some(a) = add {
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            if !s.custom_games.contains(&a) {
                s.custom_games.push(a);
                s.save();
            }
        }
        if let Some(r) = remove {
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.custom_games.retain(|g| g != &r);
            s.save();
        }
        if let Some((exe, on)) = opt {
            let r = if on {
                sys::reg_write_string(Root::Cu, GPU_PREF, &exe, "GpuPreference=2;").and_then(|_| sys::reg_write_string(Root::Cu, LAYERS, &exe, "~ DISABLEDXMAXIMIZEDWINDOWEDMODE"))
            } else {
                sys::reg_delete(Root::Cu, GPU_PREF, &exe).and_then(|_| sys::reg_delete(Root::Cu, LAYERS, &exe))
            };
            match r {
                Ok(_) => {
                    {
                        let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        s.log(format!("Game Boost: {} {}", if on { "otimizado" } else { "desfeito" }, exe), None);
                        s.save();
                    }
                    self.toast(
                        if on { "Jogo otimizado: GPU de alto desempenho e tela cheia exclusiva. Reinicie o jogo para valer." } else { "Ajustes do jogo desfeitos." },
                        true,
                    );
                }
                Err(e) => self.toast(e, false),
            }
        }
        ui.add_space(8.0);
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "O que \"Otimizar\" faz em cada jogo");
            ui.label(RichText::new("• Escolhe a placa de vídeo de alto desempenho para o .exe (notebooks com duas GPUs).").color(t.text2));
            ui.label(RichText::new("• Desliga as otimizações de tela cheia só para esse jogo.").color(t.text2));
            ui.label(RichText::new("• Com o Game Boost automático ligado, o jogo roda com prioridade alta de CPU.").color(t.text2));
        });
    }

    // ================================================================ Apps
    pub fn page_apps(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Apps", "Cache dos seus programas e o que abre junto com o Windows, em um só lugar.");
        ui.horizontal(|ui| {
            for (i, l) in ["Cache dos apps", "Inicialização"].iter().enumerate() {
                if ui.selectable_label(self.ps.apps_tab == i, RichText::new(*l).size(15.0)).clicked() {
                    self.ps.apps_tab = i;
                }
            }
        });
        ui.add_space(6.0);
        if self.ps.apps_tab == 1 {
            self.startup_tab(ui, ctx);
            return;
        }
        let caches = app_caches();
        if self.once("caches") {
            self.scan_caches(ctx);
        }
        let sizes = self.ps.caches.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let running: HashSet<String> = self.sys.processes().values().map(|p| p.name().to_string_lossy().to_lowercase()).collect();
        let installed: Vec<usize> = caches
            .iter()
            .enumerate()
            .filter(|(_, a)| a.dirs.iter().any(|d| d.parent().map(|p| p.exists()).unwrap_or(false)))
            .map(|(i, _)| i)
            .collect();
        let total: u64 = sizes.as_ref().map(|s| s.iter().sum()).unwrap_or(0);
        let busy = self.running("cache");
        let mut clean: Option<Vec<usize>> = None;
        let mut rescan = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui::stat_tile(ui, &t, "apps encontrados", &installed.len().to_string(), t.text);
                ui::stat_tile(ui, &t, "em cache", &sys::fmt_bytes(total), t.primary);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::primary_button(ui, &t, "Limpar cache de todos", total > 0 && !busy).clicked() {
                        clean = Some(installed.clone());
                    }
                    if ui::ghost_button(ui, &t, "Medir de novo", !busy).clicked() {
                        rescan = true;
                    }
                });
            });
        });
        self.show_job_result(ui, "cache");
        ui.add_space(6.0);
        if installed.is_empty() {
            ui.label(RichText::new("Nenhum aplicativo compatível foi detectado neste PC.").color(t.text3));
        }
        let mut section = "";
        for i in &installed {
            let a = &caches[*i];
            if a.section != section {
                section = a.section;
                ui.add_space(4.0);
                ui.label(RichText::new(section).size(13.0).strong().color(t.text3));
            }
            let size = sizes.as_ref().and_then(|s| s.get(*i).copied());
            let is_running = running.contains(a.process);
            row_frame(&t).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(a.name).size(15.0).strong());
                    if is_running {
                        ui::chip(ui, "Em execução", t.warning, t.warning_subtle);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::ghost_button(ui, &t, "Limpar cache", size.unwrap_or(0) > 0 && !is_running && !busy).on_hover_text("Feche o app antes de limpar.").clicked() {
                            clean = Some(vec![*i]);
                        }
                        let txt = size.map(|s| if s == 0 { "Vazio".to_string() } else { sys::fmt_bytes(s) }).unwrap_or_else(|| "medindo…".into());
                        ui.label(RichText::new(txt).color(t.text2));
                    });
                });
            });
        }
        if rescan {
            self.scan_caches(ctx);
        }
        if let Some(list) = clean {
            let open: Vec<usize> = list.iter().copied().filter(|i| running.contains(caches[*i].process)).collect();
            let todo: Vec<usize> = list.iter().copied().filter(|i| !open.contains(i)).collect();
            let dirs: Vec<PathBuf> = todo.iter().flat_map(|i| caches[*i].dirs.clone()).collect();
            let n = todo.len();
            let skipped = open.len();
            let sizes = self.ps.caches.clone();
            let store = self.store.clone();
            self.spawn("cache", ctx, move |_| {
                let mut f = 0;
                for d in dirs {
                    f += sys::clear_dir(&d);
                }
                let v: Vec<u64> = app_caches().iter().map(|a| a.dirs.iter().map(|d| sys::dir_size(d, &|| false).0).sum()).collect();
                *sizes.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(v);
                let mut m = format!("{} de cache liberados em {} app(s).", sys::fmt_bytes(f), n);
                if skipped > 0 {
                    m += &format!(" {} app(s) abertos ficaram de fora. Feche e tente de novo.", skipped);
                }
                store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).log(format!("Cache dos apps: {}", m), None);
                Ok(m)
            });
        }
    }

    fn scan_caches(&mut self, ctx: &egui::Context) {
        *self.ps.caches.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let s = self.ps.caches.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            let v: Vec<u64> = app_caches().iter().map(|a| a.dirs.iter().map(|d| sys::dir_size(d, &|| false).0).sum()).collect();
            *s.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(v);
            c.request_repaint();
        });
    }

    fn startup_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("startup") {
            self.load_startup(ctx);
        }
        let items = self.ps.startup.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let (disabled, delayed) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (s.disabled_startup.clone(), s.delayed_startup.clone())
        };
        let slow = self.ps.startup_slow.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if let Some(r) = self.take_result("delay") {
            match r {
                Ok(m) => self.toast(m, true),
                Err(e) => self.toast(e, false),
            }
            self.load_startup(ctx);
        }
        let delay_busy = self.running("delay");
        ui.label(RichText::new("Programas que abrem sozinhos quando você entra no Windows. Desligar não desinstala nada e pode ser religado aqui. \"Atrasar\" mantém o programa, mas ele só abre 1 minuto depois do Windows, deixando a entrada mais rápida.").color(t.text2));
        ui.add_space(6.0);
        let mut flip: Option<(StartupItem, bool)> = None;
        let mut on: Option<StartupBackup> = None;
        let mut delay: Option<StartupItem> = None;
        let mut undelay: Option<StartupItem> = None;
        let Some(items) = items else {
            ui.add(egui::Spinner::new());
            return;
        };
        let root_name = |r: Root| if r == Root::Lm { "HKLM" } else { "HKCU" };
        for it in &items {
            let is_delayed = delayed.iter().any(|d| d.name == it.name && d.root == root_name(it.root));
            let cmd_lower = it.command.to_ascii_lowercase();
            let slow_ms = slow.iter().filter(|(f, _)| !f.is_empty() && cmd_lower.contains(f.as_str())).map(|(_, m)| *m).max();
            row_frame(&t).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 70.0).max(100.0));
                        ui.horizontal(|ui| {
                            let name = RichText::new(&it.name).size(15.0).strong();
                            ui.label(if it.enabled { name } else { name.color(t.text2) });
                            ui::chip(ui, if it.root == Root::Cu { "Este usuário" } else { "Todos os usuários" }, t.text2, t.surface_active);
                            match it.source {
                                sys::StartupSource::Run32 => ui::chip(ui, "32 bits", t.text3, t.surface_active),
                                sys::StartupSource::Folder => ui::chip(ui, "Pasta Inicializar", t.text3, t.surface_active),
                                sys::StartupSource::Run => {}
                            }
                            if is_delayed {
                                ui::chip(ui, "Atrasado 1 min", t.primary, t.primary_subtle);
                            } else if !it.enabled {
                                ui::chip(ui, "Desligado", t.text3, t.surface_active);
                            }
                            if let Some(ms) = slow_ms {
                                ui::chip(ui, &format!("Deixou o boot {:.1} s mais lento", ms as f32 / 1000.0), t.warning, t.warning_subtle);
                            }
                        });
                        ui.label(RichText::new(&it.command).size(11.5).color(t.text3));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let on_now = it.enabled || is_delayed;
                        if ui::toggle(ui, &t, &it.name, on_now, false).clicked() {
                            if is_delayed {
                                undelay = Some(it.clone());
                            } else {
                                flip = Some((it.clone(), !it.enabled));
                            }
                        }
                        if it.enabled && !is_delayed {
                            if ui::ghost_button(ui, &t, "Atrasar", !delay_busy)
                                .on_hover_text("Abre este programa 1 minuto depois de entrar no Windows")
                                .on_disabled_hover_text("Aguarde: outro item está sendo atrasado")
                                .clicked()
                            {
                                delay = Some(it.clone());
                            }
                        } else if is_delayed
                            && ui::ghost_button(ui, &t, "Não atrasar", !delay_busy).on_hover_text("Volta a abrir junto com o Windows").clicked()
                        {
                            undelay = Some(it.clone());
                        }
                    });
                });
            });
        }
        for d in &disabled {
            row_frame(&t).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width((ui.available_width() - 70.0).max(100.0));
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&d.name).size(15.0).strong().color(t.text2));
                            ui::chip(ui, "Desligado", t.text3, t.surface_active);
                        });
                        ui.label(RichText::new(&d.command).size(11.5).color(t.text3));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::toggle(ui, &t, &d.name, false, false).clicked() {
                            on = Some(d.clone());
                        }
                    });
                });
            });
        }
        if items.is_empty() && disabled.is_empty() {
            ui.label(RichText::new("Nada abre junto com o Windows.").color(t.text3));
        }
        if let Some((it, turn_on)) = flip {
            if it.root == Root::Lm && !self.admin {
                self.toast("Itens de todos os usuários precisam do modo administrador.", false);
            } else {
                match sys::set_startup_enabled(&it, turn_on) {
                    Ok(_) => {
                        {
                            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            s.log(format!("Inicialização: {} {}", if turn_on { "religado" } else { "desligado" }, it.name), None);
                            s.save();
                        }
                        self.load_startup(ctx);
                    }
                    Err(e) => self.toast(format!("Não foi possível mudar \"{}\": {}", it.name, e), false),
                }
            }
        }
        let admin = self.admin;
        if let Some(it) = delay.or(undelay.clone()) {
            let undo = undelay.is_some();
            if !admin {
                self.toast("Atrasar programas precisa do modo administrador (cria uma tarefa agendada).", false);
            } else {
                let store = self.store.clone();
                self.spawn("delay", ctx, move |_| {
                    let _g = crate::engine::work_lock();
                    let root = if it.root == Root::Lm { "HKLM" } else { "HKCU" }.to_string();
                    if undo {
                        sys::undelay_task(&it.name)?;
                        sys::set_startup_enabled(&it, true)?;
                    } else {
                        sys::delay_startup(&it, 60)?;
                    }
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.delayed_startup.retain(|d| !(d.name == it.name && d.root == root));
                    if !undo {
                        s.delayed_startup.push(StartupBackup { root, name: it.name.clone(), command: it.command.clone() });
                    }
                    s.log(format!("Inicialização: {} {}", if undo { "voltou ao normal" } else { "atrasado 1 min" }, it.name), None);
                    s.save();
                    Ok(if undo { format!("\"{}\" volta a abrir junto com o Windows", it.name) } else { format!("\"{}\" vai abrir 1 minuto depois do Windows", it.name) })
                });
            }
        }
        // Itens que versões antigas do app tiravam do registro: religar recria a entrada.
        if let Some(d) = on {
            let root = if d.root == "HKLM" { Root::Lm } else { Root::Cu };
            if root == Root::Lm && !self.admin {
                self.toast("Itens de todos os usuários precisam do modo administrador.", false);
            } else if sys::reg_write_string(root, sys::RUN_KEY, &d.name, &d.command).is_ok() {
                {
                    let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.disabled_startup.retain(|x| !(x.name == d.name && x.root == d.root));
                    s.log(format!("Inicialização: religado {}", d.name), None);
                    s.save();
                }
                self.load_startup(ctx);
            } else {
                self.toast("Não foi possível religar (precisa do modo administrador?).", false);
            }
        }
    }

    // ================================================================ Memória
    pub fn page_memory(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Memória", "Veja quem está ocupando a RAM e libere memória quando o PC ficar pesado.");
        let total = self.sys.total_memory();
        let avail = self.sys.available_memory();
        let used = total.saturating_sub(avail);
        let pct = self.ram_percent();
        let busy = self.running("memory");
        let hist = self.ram_hist.clone();
        let admin = self.admin;
        let mut free = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let col = if pct > 85.0 { t.danger } else if pct > 70.0 { t.warning } else { t.success };
                    ui.label(RichText::new(format!("{:.0}% em uso", pct)).size(30.0).strong().color(col));
                    ui.label(RichText::new(format!("{} usados de {} · {} livres", sys::fmt_bytes(used), sys::fmt_bytes(total), sys::fmt_bytes(avail))).color(t.text2));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::primary_button(ui, &t, if busy { "Liberando…" } else { "💾 Liberar memória" }, !busy).clicked() {
                        free = true;
                    }
                });
            });
            ui::progress(ui, &t, pct / 100.0, t.primary, 10.0);
            ui.add_space(4.0);
            ui::sparkline(ui, &t, &hist, 100.0, t.primary, 60.0);
            if !admin {
                ui.label(RichText::new("Sem administrador só dá para enxugar os seus próprios programas; o cache em espera do Windows fica como está.").size(12.0).color(t.warning));
            }
        });
        self.show_job_result(ui, "memory");
        if free {
            self.free_memory(ctx);
        }
        ui.add_space(8.0);
        ui::card(ui, &t, |ui| {
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let mut changed = false;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(RichText::new("Liberação automática").size(16.0).strong());
                    ui.label(RichText::new("Esvazia o cache em espera quando a memória livre fica baixa (no máximo a cada 5 minutos). Não tira memória dos programas, então funciona até com jogo aberto e evita travadas.").color(t.text2));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::toggle(ui, &t, "Liberação automática", s.auto_free_memory, false).clicked() {
                        s.auto_free_memory = !s.auto_free_memory;
                        changed = true;
                    }
                });
            });
            // Ao arrastar, o valor muda na hora mas só é gravado ao soltar (não a cada quadro).
            let r = ui.add(egui::Slider::new(&mut s.auto_free_threshold, 60..=95).text("Limite de uso").suffix("%"));
            if (r.changed() && !r.dragged()) || r.drag_stopped() {
                changed = true;
            }
            if changed {
                s.save();
            }
        });
        let alerts = self.mem_alerts.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        if alerts.always_high || !alerts.leaks.is_empty() {
            ui.add_space(8.0);
            ui::card(ui, &t, |ui| {
                if alerts.always_high {
                    ui.label(RichText::new("⚠ A RAM está acima de 90% há mais de 10 minutos").strong().color(t.warning));
                    ui.label(
                        RichText::new("Feche programas que não está usando. Se isso acontece sempre que você joga, este PC se beneficiaria de mais memória RAM.")
                            .color(t.text2),
                    );
                }
                if !alerts.leaks.is_empty() {
                    if alerts.always_high {
                        ui.add_space(6.0);
                    }
                    ui.label(RichText::new("⚠ Programas que só aumentam o uso de memória").strong().color(t.warning));
                    ui.label(RichText::new("Isso costuma ser um vazamento: reiniciar o programa devolve a memória.").color(t.text2));
                    for (name, start, now, min) in &alerts.leaks {
                        ui.label(format!("{}: {} → {} em {} min", name, sys::fmt_bytes(*start), sys::fmt_bytes(*now), min));
                    }
                }
            });
        }
        ui.add_space(8.0);
        ui::section_title(ui, &t, "Quem mais usa memória");
        let mut grouped: Vec<(String, u64, Vec<u32>)> = Vec::new();
        for (pid, pr) in self.sys.processes() {
            let name = pr.name().to_string_lossy().to_string();
            if let Some(g) = grouped.iter_mut().find(|g| g.0 == name) {
                g.1 += pr.memory();
                g.2.push(pid.as_u32());
            } else {
                grouped.push((name, pr.memory(), vec![pid.as_u32()]));
            }
        }
        grouped.sort_by_key(|x| std::cmp::Reverse(x.1));
        let mut kill: Option<Vec<(u32, String)>> = None;
        ui::card(ui, &t, |ui| {
            for (name, mem, pids) in grouped.iter().take(12) {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    let label = if pids.len() > 1 { format!("{}  ×{}", name, pids.len()) } else { name.clone() };
                    ui.label(RichText::new(label).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::row_button(ui, &t, "Encerrar", t.danger, !is_protected(name)).on_disabled_hover_text("Processo do sistema: encerrar pode travar o Windows.").clicked() {
                            kill = Some(pids.iter().map(|p| (*p, name.clone())).collect());
                        }
                        // Largura fixa: as barras ficam alinhadas qualquer que seja o tamanho do número.
                        ui.add_sized([72.0, 20.0], egui::Label::new(RichText::new(sys::fmt_bytes(*mem)).color(t.text2)));
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(180.0, 8.0), egui::Sense::hover());
                        ui::rect_bar(ui, rect, &t, *mem as f32 / total.max(1) as f32 * 4.0, t.primary);
                    });
                });
            }
        });
        if let Some(k) = kill {
            self.ask_confirm(crate::pages4::Pending::Kill(k));
        }
    }

    // ================================================================ Rede
    pub fn page_network(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("dns") {
            let cd = self.ps.current_dns.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                *cd.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = sys::current_dns();
                c.request_repaint();
            });
        }
        ui::page_header(ui, &t, "Rede", "Qualidade da conexão, Wi-Fi, apps que usam a internet e o DNS mais rápido (troca reversível).");
        self.network_tools(ui, ctx);
        ui.add_space(8.0);
        let current = self.ps.current_dns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let results = self.ps.dns.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let measured = results.iter().filter(|r| r.is_some()).count();
        let running = self.running("dnsbench");
        let dnsset_busy = self.running("dnsset");
        let net_busy = self.running("net");
        let ping = *self.ping.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let ping_h = self.ping_hist.clone();
        let mut run = false;
        let mut choose: Option<usize> = None;
        let mut restore = false;
        let mut flush = false;
        let in_use = sys::DNS_PROVIDERS.iter().position(|p| !current.is_empty() && current.split(", ").next() == Some(p.primary));
        let best = results.iter().enumerate().filter_map(|(i, r)| r.flatten().map(|v| (i, v))).min_by(|a, b| a.1.total_cmp(&b.1));
        let mut flush_opt = self.ps.dns_flush;
        let dnsset_res = self.job("dnsset").and_then(|j| j.result);
        let net_res = self.job("net").and_then(|j| j.result);
        // Duas colunas quando cabem; em janelas estreitas, um cartão embaixo do outro.
        let mut dns_card = |ui: &mut egui::Ui| {
            ui::card(ui, &t, |ui| {
                ui.label(RichText::new("DNS em uso").size(13.0).color(t.text3));
                let name = in_use.map(|i| sys::DNS_PROVIDERS[i].name.to_string()).unwrap_or_else(|| "Automático (do provedor)".into());
                ui.label(RichText::new(name).size(22.0).strong());
                ui.label(RichText::new(if current.is_empty() { "—".to_string() } else { current.clone() }).color(t.text2));
                if let Some((i, v)) = best {
                    ui.label(RichText::new(format!("Mais rápido: {} — {:.0} ms", sys::DNS_PROVIDERS[i].name, v)).color(t.success));
                } else {
                    ui.label(RichText::new("Rode a análise para comparar com outros DNS.").color(t.text3));
                }
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui::primary_button(ui, &t, if running { "Analisando…" } else { "Analisar DNS" }, !running).clicked() {
                        run = true;
                    }
                    if ui::ghost_button(ui, &t, "Restaurar DNS automático", !dnsset_busy).clicked() {
                        restore = true;
                    }
                });
                ui.checkbox(&mut flush_opt, "Limpar DNS após aplicar (recomendado)");
                if let Some(r) = &dnsset_res {
                    match r {
                        Ok(m) => ui.label(RichText::new(format!("✔ {}", m)).color(t.success)),
                        Err(e) => ui.label(RichText::new(format!("✖ {}", e)).color(t.danger)),
                    };
                }
            });
        };
        let mut net_card = |ui: &mut egui::Ui| {
            ui::card(ui, &t, |ui| {
                ui.label(RichText::new("Limpar cache de rede").size(17.0).strong());
                ui.label(RichText::new("Use quando um site não abre ou um jogo não conecta.").color(t.text2));
                ui.add_space(6.0);
                if ui::ghost_button(ui, &t, "Limpar agora", !net_busy).clicked() {
                    flush = true;
                }
                if let Some(r) = &net_res {
                    match r {
                        Ok(m) => ui.label(RichText::new(format!("✔ {}", m)).color(t.success)),
                        Err(e) => ui.label(RichText::new(e).color(t.danger)),
                    };
                }
                ui.add_space(6.0);
                ui.label(RichText::new(format!("Ping até 1.1.1.1: {}", ping.map(|v| format!("{:.0} ms", v)).unwrap_or("sem resposta".into()))).color(t.text2));
                let maxp = ping_h.iter().cloned().fold(50.0f32, f32::max);
                ui::sparkline(ui, &t, &ping_h, maxp, t.success, 50.0);
            });
        };
        if ui.available_width() >= 880.0 {
            ui.columns(2, |c| {
                dns_card(&mut c[0]);
                net_card(&mut c[1]);
            });
        } else {
            dns_card(ui);
            ui.add_space(8.0);
            net_card(ui);
        }
        self.ps.dns_flush = flush_opt;
        ui.add_space(8.0);
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui::section_title(ui, &t, "Benchmark DNS");
                ui.label(RichText::new(format!("{} de {} provedores medidos", measured, results.len())).color(t.text3));
            });
            ui.label(RichText::new("Tempo de resposta de uma consulta real a cada servidor (melhor de 3). Menor é melhor.").size(12.5).color(t.text3));
            ui.add_space(4.0);
            let mut order: Vec<usize> = (0..sys::DNS_PROVIDERS.len()).collect();
            order.sort_by(|a, b| {
                let va = results[*a].flatten().unwrap_or(f32::MAX);
                let vb = results[*b].flatten().unwrap_or(f32::MAX);
                va.total_cmp(&vb)
            });
            let maxv = results.iter().filter_map(|r| r.flatten()).fold(1.0f32, f32::max);
            for (rank, i) in order.iter().enumerate() {
                let p = &sys::DNS_PROVIDERS[*i];
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(p.name).strong());
                    ui.label(RichText::new(format!("{} · {}", p.primary, p.secondary)).size(12.0).color(t.text3));
                    if rank == 0 && results[*i].flatten().is_some() {
                        ui::chip(ui, "Mais rápido", t.success, t.success_subtle);
                    }
                    if Some(*i) == in_use {
                        ui::chip(ui, "Em uso", t.primary, t.primary_subtle);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add_enabled(!dnsset_busy, egui::Button::new("Escolher").small()).clicked() {
                            choose = Some(*i);
                        }
                        let txt = match results[*i] {
                            None => {
                                if running {
                                    "testando…".to_string()
                                } else {
                                    "—".to_string()
                                }
                            }
                            Some(None) => "sem resposta".to_string(),
                            Some(Some(v)) => format!("{:.0} ms", v),
                        };
                        ui.add_sized([80.0, 18.0], egui::Label::new(RichText::new(txt).color(t.text2)));
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(160.0, 6.0), egui::Sense::hover());
                        if let Some(Some(v)) = results[*i] {
                            ui::rect_bar(ui, rect, &t, v / maxv, if rank < 3 { t.success } else { t.primary });
                        }
                    });
                });
            }
        });
        ui.add_space(8.0);
        let net: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| t.cat == Cat::Network && crate::profile::visible(t)).collect();
        let (a, n) = self.applied_count(&net);
        ui.horizontal(|ui| {
            ui::section_title(ui, &t, "Tweaks de rede");
            ui.label(RichText::new(format!("{} de {} aplicados", a, n)).color(t.text3));
        });
        self.tweak_list(ui, ctx, &net);

        if run {
            *self.ps.dns.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = vec![None; sys::DNS_PROVIDERS.len()];
            let res = self.ps.dns.clone();
            let c = ctx.clone();
            self.spawn("dnsbench", ctx, move |_| {
                let idx: Vec<usize> = (0..sys::DNS_PROVIDERS.len()).collect();
                for chunk in idx.chunks(4) {
                    let hs: Vec<_> = chunk
                        .iter()
                        .map(|&i| {
                            let res = res.clone();
                            let c = c.clone();
                            std::thread::spawn(move || {
                                let v = sys::dns_latency(sys::DNS_PROVIDERS[i].primary);
                                res.lock().unwrap_or_else(std::sync::PoisonError::into_inner)[i] = Some(v);
                                c.request_repaint();
                            })
                        })
                        .collect();
                    for h in hs {
                        let _ = h.join();
                    }
                }
                Ok("ok".into())
            });
        }
        if let Some(i) = choose {
            if !self.admin {
                self.toast("Trocar o DNS precisa do modo administrador.", false);
            } else {
                let fl = self.ps.dns_flush;
                let cd = self.ps.current_dns.clone();
                let store = self.store.clone();
                self.spawn("dnsset", ctx, move |_| {
                    let p = &sys::DNS_PROVIDERS[i];
                    // Guarda o DNS de antes só na primeira troca: trocas seguidas não apagam o original.
                    let need_backup = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).dns_backup.is_none();
                    if need_backup {
                        let snap = sys::dns_snapshot().map_err(|e| format!("Não deu para ler o DNS atual, nada foi trocado: {}", e))?;
                        let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        s.dns_backup = Some(snap);
                        s.save();
                    }
                    sys::apply_dns(p, fl)?;
                    *cd.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = sys::current_dns();
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.log(format!("DNS alterado para {}", p.name), None);
                    s.save();
                    Ok(format!("DNS alterado para {}.", p.name))
                });
            }
        }
        if restore {
            if !self.admin {
                self.toast("Restaurar o DNS precisa do modo administrador.", false);
            } else {
                let cd = self.ps.current_dns.clone();
                let store = self.store.clone();
                self.spawn("dnsset", ctx, move |_| {
                    let saved = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).dns_backup.clone();
                    sys::restore_dns(saved.as_deref())?;
                    *cd.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = sys::current_dns();
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    let msg = if saved.is_some() { "DNS de antes restaurado" } else { "DNS restaurado para automático (DHCP)" };
                    s.dns_backup = None;
                    s.log(msg, None);
                    s.save();
                    Ok(format!("{}.", msg))
                });
            }
        }
        if flush {
            self.flush_net(ctx);
        }
    }

    // ================================================================ BIOS / Hardware
    pub fn page_hardware(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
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
        ui::page_header(ui, &t, "BIOS e Hardware", "O que tem dentro do seu PC, o plano de energia e o que vale a pena ligar na BIOS.");
        let hw = self.ps.hardware.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let plans = self.ps.plans.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let total_ram = self.sys.total_memory();
        let mut set_plan: Option<String> = None;
        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui::section_title(ui, &t, "Seu hardware");
                match &hw {
                    None => {
                        ui.add(egui::Spinner::new());
                        ui.label(RichText::new("Lendo o hardware…").color(t.text3));
                    }
                    Some(h) => {
                        egui::Grid::new("hw").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                            for (k, v) in [
                                ("Processador", h.cpu.clone()),
                                ("Núcleos", h.cores.clone()),
                                ("Placa de vídeo", h.gpus.join("\n")),
                                ("Memória", format!("{} · {} módulo(s) · {} MT/s", sys::fmt_bytes(total_ram), h.ram_modules, h.ram_configured)),
                                ("Placa-mãe", h.board.clone()),
                                ("BIOS", h.bios.clone()),
                                ("Sistema", h.os.clone()),
                            ] {
                                ui.label(RichText::new(k).color(t.text3));
                                ui.label(RichText::new(v).strong());
                                ui.end_row();
                            }
                        });
                    }
                }
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "Plano de energia");
                ui.label(RichText::new("PulsoPC: Alto desempenho sem economia de USB/PCIe e com boost agressivo na tomada (feito para jogos). Desempenho Máximo segura a CPU no topo; Equilibrado economiza energia.").color(t.text2));
                ui.add_space(4.0);
                // Só os 4 planos principais. Cópias repetidas ("Alto desempenho" várias vezes) e
                // planos de outros programas ficam fora da lista.
                let mut any_main_active = false;
                for (g, n) in sys::MAIN_PLANS {
                    let active = sys::plan_for(&plans, g).map(|p| p.active).unwrap_or(false);
                    any_main_active |= active;
                    ui.horizontal(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(n).strong());
                        if active {
                            ui::chip(ui, "Ativo", t.success, t.success_subtle);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if !active && ui.small_button("Ativar").clicked() {
                                set_plan = Some(g.to_string());
                            }
                        });
                    });
                }
                if !any_main_active {
                    if let Some(p) = plans.iter().find(|p| p.active) {
                        ui.add_space(4.0);
                        ui.label(RichText::new(format!("Em uso agora: {} (de fora desta lista)", p.name)).color(t.text2).small());
                    }
                }
            });
        });
        // powercfg roda várias vezes: fora da thread da interface para a janela não congelar.
        if let Some(g) = set_plan {
            if !self.running("plan") {
                let (store, plans) = (self.store.clone(), self.ps.plans.clone());
                self.spawn("plan", ctx, move |_job| {
                    sys::set_power_plan(&g).map_err(|e| format!("Não foi possível trocar o plano: {}", e.trim()))?;
                    let list = sys::power_plans();
                    let name = list.iter().find(|p| p.active).map(|p| p.name.clone()).unwrap_or_default();
                    *plans.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = list;
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.log(format!("Plano de energia: {}", name), None);
                    s.save();
                    Ok(format!("Plano de energia: {}", name))
                });
            }
        }
        if let Some(r) = self.take_result("plan") {
            match r {
                Ok(m) => self.toast(m, true),
                Err(e) => self.toast(e, false),
            }
        }
        ui.add_space(8.0);
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Guia da BIOS");
            ui.label(RichText::new("Ajustes que só existem na BIOS da placa-mãe. Entre nela apertando Del ou F2 logo ao ligar o PC.").color(t.text2));
            ui.add_space(6.0);
            let xmp = hw.as_ref().map(|h| (h.ram_rated, h.ram_configured));
            let virt = hw.as_ref().map(|h| h.virtualization.clone());
            let items: Vec<(&str, &str, Option<bool>)> = vec![
                ("XMP / EXPO (perfil da memória)", "Faz a RAM rodar na velocidade da caixa. Sem ele, a memória fica no modo lento padrão.", xmp.and_then(|(r, c)| if r > 0 && c > 0 { Some(c >= r) } else { None })),
                ("Resizable BAR / Smart Access Memory", "Deixa a CPU acessar toda a memória da placa de vídeo. Ganho de FPS em jogos recentes.", None),
                ("Above 4G Decoding", "Requisito do Resizable BAR. Ligue junto.", None),
                ("Virtualização (SVM / VT-x)", "Só precisa ligada se você usa máquinas virtuais, WSL ou emuladores Android.", virt.and_then(|v| if v.is_empty() { None } else { Some(v.eq_ignore_ascii_case("true")) })),
                ("C-States / Global C-State", "Desligar reduz latência, mas aumenta o consumo parado. Opcional.", None),
                ("UEFI com CSM desligado", "Necessário para Resizable BAR e Inicialização Segura.", None),
            ];
            for (title, hint, ok) in items {
                ui.horizontal(|ui| {
                    let (icon, col) = match ok {
                        Some(true) => ("✔", t.success),
                        Some(false) => ("⚠", t.warning),
                        None => ("•", t.text3),
                    };
                    ui.label(RichText::new(icon).size(16.0).color(col));
                    ui.vertical(|ui| {
                        ui.label(RichText::new(title).strong());
                        ui.label(RichText::new(hint).size(12.5).color(t.text2));
                        if title.starts_with("XMP") {
                            if let Some((r, c)) = xmp {
                                if r > 0 && c > 0 && c < r {
                                    ui.label(RichText::new(format!("Sua memória está a {} MT/s, mas aguenta {} MT/s. Ative o XMP/EXPO.", c, r)).size(12.5).color(t.warning));
                                } else if r > 0 && c > 0 {
                                    ui.label(RichText::new(format!("Memória rodando a {} MT/s.", c)).size(12.5).color(t.success));
                                }
                            }
                        }
                    });
                });
                ui.add_space(2.0);
            }
        });
        self.hardware_health(ui, ctx);
    }
}
