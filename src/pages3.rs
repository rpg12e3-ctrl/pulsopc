//! Páginas (parte 3): Limpeza, Debloat, Atualizações, Processos, Personalização, Configurações.

use crate::app::App;
use crate::egui::{self, Color32, Margin, RichText, Stroke, Vec2};
use crate::pages_data::*;
use crate::sys;
use crate::tweaks::{Cat, Kind, Tweak, TWEAKS};
use crate::ui;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

fn row_frame(t: &ui::Theme) -> egui::Frame {
    egui::Frame::default()
        .fill(t.surface)
        .stroke(Stroke::new(1.0f32, t.border))
        .corner_radius(t.r(12))
        .inner_margin(Margin::symmetric(16, 10))
}

impl App {
    // ================================================================ Limpeza
    pub fn page_cleanup(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Limpeza", "Analisamos primeiro e mostramos exatamente o que será removido. A remoção é definitiva.");
        ui.horizontal(|ui| {
            for (i, l) in ["Limpeza do sistema", "Pastas vazias", "Espaço em disco", "Componentes", "Dispositivos"].iter().enumerate() {
                if ui.selectable_label(self.ps.cleanup_tab == i, RichText::new(*l).size(15.0)).clicked() {
                    self.ps.cleanup_tab = i;
                }
            }
        });
        ui.add_space(6.0);
        match self.ps.cleanup_tab {
            0 => self.cleanup_system(ui, ctx),
            1 => self.cleanup_empty(ui, ctx),
            2 => self.cleanup_disk(ui, ctx),
            3 => self.cleanup_components(ui, ctx),
            _ => self.cleanup_devices(ui, ctx),
        }
    }

    fn cleanup_components(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let busy = self.running("dism");
        let mut go = false;
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Componentes antigos do Windows");
            ui.label(RichText::new("Versões substituídas do repositório de componentes (WinSxS), limpas pelo próprio Windows. Pode levar vários minutos.").color(t.text2));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui::primary_button(ui, &t, if busy { "Limpando, pode levar vários minutos" } else { "Limpar componentes antigos" }, !busy).clicked() {
                    go = true;
                }
                if busy {
                    ui.add(egui::Spinner::new());
                }
            });
        });
        self.show_job_result(ui, "dism");
        ui.add_space(8.0);
        self.cleanup_old_drivers(ui, ctx);
        ui.add_space(8.0);
        self.cleanup_windows_old(ui, ctx);
        if go {
            if !self.admin {
                self.toast("Precisa do modo administrador.", false);
            } else {
                let store = self.store.clone();
                self.spawn("dism", ctx, move |_| {
                    let before = free_space_c();
                    sys::run("Dism.exe", &["/Online", "/Cleanup-Image", "/StartComponentCleanup"]).map_err(|e| e.trim().lines().last().unwrap_or("falhou").to_string())?;
                    let after = free_space_c();
                    let m = format!("{} liberados", sys::fmt_bytes(after.saturating_sub(before)));
                    store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).log(format!("Componentes do Windows: {}", m), None);
                    Ok(m)
                });
            }
        }
    }

    fn cleanup_old_drivers(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let admin = self.admin;
        let list = self.ps.old_drivers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let scanning = self.running("drvscan");
        let removing = self.running("drvdel");
        // O resultado já vai direto para ps.old_drivers; aqui só tiramos a tarefa da lista.
        let _ = self.take_result("drvscan");
        let mut scan = false;
        let mut remove = false;
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Drivers antigos");
            ui.label(RichText::new("Quando um driver é atualizado, o Windows guarda a versão anterior. Aqui saem só essas cópias antigas: a versão em uso fica, e o Windows recusa remover qualquer uma que algum aparelho ainda use.").color(t.text2));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = if scanning { "Procurando (até 1 minuto)…" } else { "Procurar drivers antigos" };
                if ui::ghost_button(ui, &t, label, admin && !scanning && !removing).on_disabled_hover_text("Precisa do modo administrador").clicked() {
                    scan = true;
                }
                let n = self.ps.old_drv_sel.len();
                if ui::primary_button(ui, &t, &format!("Remover selecionados ({})", n), admin && n > 0 && !removing && !scanning).clicked() {
                    remove = true;
                }
                if scanning || removing {
                    ui.add(egui::Spinner::new());
                }
            });
            match &list {
                Some(Ok(v)) if v.is_empty() => {
                    ui.label(RichText::new("Nenhuma versão antiga guardada.").color(t.text3));
                }
                Some(Ok(v)) => {
                    ui.add_space(4.0);
                    for d in v {
                        let mut on = self.ps.old_drv_sel.contains(&d.inf);
                        ui.push_id(&d.inf, |ui| {
                            if ui.checkbox(&mut on, RichText::new(format!("{} — {}  ·  versão {}  ·  {}", d.class, d.provider, d.version, d.date))).changed() {
                                if on {
                                    self.ps.old_drv_sel.insert(d.inf.clone());
                                } else {
                                    self.ps.old_drv_sel.remove(&d.inf);
                                }
                            }
                        });
                    }
                }
                Some(Err(e)) => {
                    ui.label(RichText::new(format!("Não foi possível listar: {}", e)).color(t.danger));
                }
                None => {}
            }
        });
        self.show_job_result(ui, "drvdel");
        if scan {
            self.ps.old_drv_sel.clear();
            *self.ps.old_drivers.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            let out = self.ps.old_drivers.clone();
            self.spawn("drvscan", ctx, move |_| {
                let r = sys::old_drivers();
                let n = r.as_ref().map(|v| v.len()).unwrap_or(0);
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(r);
                Ok(format!("{} drivers antigos", n))
            });
        }
        if remove {
            let mut v: Vec<String> = self.ps.old_drv_sel.iter().cloned().collect();
            v.sort();
            self.ask_confirm(crate::pages4::Pending::OldDrivers(v));
        }
        if let Some(infs) = self.take_confirmed_drivers() {
            let store = self.store.clone();
            let list = self.ps.old_drivers.clone();
            self.ps.old_drv_sel.clear();
            self.spawn("drvdel", ctx, move |_| {
                let _g = crate::engine::work_lock();
                let mut removed: Vec<&String> = Vec::new();
                let mut skipped = 0;
                for inf in &infs {
                    match sys::delete_driver(inf) {
                        Ok(_) => removed.push(inf),
                        Err(_) => skipped += 1,
                    }
                }
                let ok = removed.len();
                if let Some(Ok(v)) = list.lock().unwrap_or_else(std::sync::PoisonError::into_inner).as_mut() {
                    v.retain(|d| !removed.contains(&&d.inf));
                }
                let m = if skipped > 0 { format!("{} drivers antigos removidos, {} pulados (em uso)", ok, skipped) } else { format!("{} drivers antigos removidos", ok) };
                store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).log(format!("Limpeza: {}", m), None);
                Ok(m)
            });
        }
    }

    fn cleanup_windows_old(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("winold") {
            let out = self.ps.winold_size.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let dir = sys::windows_old();
                let size = if dir.is_dir() { sys::dir_size(&dir, &|| false).0 } else { 0 };
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(size);
                c.request_repaint();
            });
        }
        let size = *self.ps.winold_size.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if size == Some(0) {
            return;
        }
        let busy = self.running("winold");
        let mut go = false;
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Windows anterior (Windows.old)");
            ui.label(RichText::new("Cópia da versão anterior do Windows, deixada por uma atualização grande. Apagar libera o espaço, mas tira a opção de voltar para a versão anterior.").color(t.text2));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let label = match size {
                    Some(s) => format!("Apagar Windows.old ({})", sys::fmt_bytes(s)),
                    None => "Medindo o Windows.old…".into(),
                };
                if ui::danger_button(ui, &t, &label, self.admin && size.is_some() && !busy).on_disabled_hover_text("Precisa do modo administrador").clicked() {
                    go = true;
                }
                if busy {
                    ui.add(egui::Spinner::new());
                }
            });
        });
        self.show_job_result(ui, "winold");
        if go {
            self.ask_confirm(crate::pages4::Pending::WindowsOld);
        }
        if self.take_confirmed(&crate::pages4::Pending::WindowsOld) {
            let store = self.store.clone();
            let out = self.ps.winold_size.clone();
            self.spawn("winold", ctx, move |_| {
                let _g = crate::engine::work_lock();
                let before = free_space_c();
                let r = sys::remove_windows_old();
                let freed = free_space_c().saturating_sub(before);
                if !sys::windows_old().exists() {
                    *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(0);
                }
                let m = format!("Windows.old: {} liberados", sys::fmt_bytes(freed));
                store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).log(m.clone(), None);
                r.map(|_| m)
            });
        }
    }

    fn cleanup_system(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let targets = clean_targets();
        if self.once("cleanscan") {
            self.scan_cleanup(ctx);
        }
        let admin = self.admin;
        for (i, tg) in targets.iter().enumerate() {
            if tg.admin && !admin {
                self.ps.clean_sel[i] = false;
            }
        }
        let sizes = self.ps.clean_sizes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let selected_total: u64 = sizes.as_ref().map(|s| s.iter().zip(&self.ps.clean_sel).filter(|(_, b)| **b).map(|(v, _)| *v).sum()).unwrap_or(0);
        let busy = self.running("cleanup");
        let mut go = false;
        let mut rescan = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let head = match &sizes {
                        Some(_) => format!("{} para liberar", sys::fmt_bytes(selected_total)),
                        None => "Analisando…".into(),
                    };
                    ui.label(RichText::new(head).size(26.0).strong());
                    ui.label(RichText::new("Arquivos em uso são pulados automaticamente.").color(t.text2));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::primary_button(ui, &t, if busy { "Limpando…" } else { "Limpar selecionados" }, sizes.is_some() && selected_total > 0 && !busy).clicked() {
                        go = true;
                    }
                    if ui::ghost_button(ui, &t, "Analisar de novo", sizes.is_some() && !busy).clicked() {
                        rescan = true;
                    }
                });
            });
        });
        self.show_job_result(ui, "cleanup");
        {
            let (mut weekly, last) = {
                let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                (s.weekly_clean != Some(false), s.last_weekly_clean)
            };
            ui.horizontal(|ui| {
                if ui.checkbox(&mut weekly, "Limpar os temporários sozinho uma vez por semana").on_hover_text("Só arquivos temporários com mais de 24 h. Nunca roda com um jogo aberto. Fica registrado no Histórico.").changed() {
                    let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.weekly_clean = Some(weekly);
                    s.save();
                }
                if let (true, Some(l)) = (weekly, last) {
                    let days = crate::update::now_secs().saturating_sub(l) / 86400;
                    ui.label(RichText::new(if days == 0 { "última: hoje".to_string() } else { format!("última: há {} dias", days) }).color(t.text3));
                }
            });
        }
        ui.add_space(6.0);
        for (i, tg) in targets.iter().enumerate() {
            let enabled = !tg.admin || admin;
            let s = sizes.as_ref().and_then(|s| s.get(i).copied());
            let sel = &mut self.ps.clean_sel[i];
            row_frame(&t).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.add_enabled(enabled, egui::Checkbox::without_text(sel));
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tg.name).size(15.0).strong());
                            if tg.admin && !admin {
                                ui::chip(ui, "Admin", t.warning, t.warning_subtle);
                            }
                        });
                        ui.label(RichText::new(tg.desc).size(12.5).color(t.text2));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(RichText::new(s.map(sys::fmt_bytes).unwrap_or_else(|| "…".into())).size(15.0));
                    });
                });
            });
        }
        if rescan {
            self.scan_cleanup(ctx);
        }
        if go {
            self.ask_confirm(crate::pages4::Pending::Cleanup);
        }
        if self.take_confirmed(&crate::pages4::Pending::Cleanup) {
            let sel = self.ps.clean_sel.clone();
            let sizes = self.ps.clean_sizes.clone();
            let store = self.store.clone();
            self.spawn("cleanup", ctx, move |job| {
                let mut freed = 0u64;
                let list = clean_targets();
                for (i, tg) in list.iter().enumerate() {
                    if !sel[i] {
                        continue;
                    }
                    {
                        let mut j = job.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        j.stage = tg.name.to_string();
                        j.progress = i as f32 / list.len() as f32;
                    }
                    if tg.recycle {
                        let before = recycle_size();
                        let _ = sys::ps("Clear-RecycleBin -Force -ErrorAction SilentlyContinue");
                        freed += before.saturating_sub(recycle_size());
                    }
                    // Cache do Windows Update / Otimização de Entrega: os serviços param durante a
                    // limpeza (não apaga nada que uma atualização esteja usando) e voltam depois.
                    let wu = tg.paths.iter().any(|p| p.to_string_lossy().to_lowercase().contains("softwaredistribution"));
                    let mut stopped = Vec::new();
                    if wu {
                        for s in ["wuauserv", "bits", "dosvc"] {
                            let running = sys::run("sc.exe", &["query", s]).map(|o| o.contains("RUNNING")).unwrap_or(false);
                            if running && sys::ps(&format!("Stop-Service -Name {} -Force -ErrorAction Stop", s)).is_ok() {
                                stopped.push(s);
                            }
                        }
                    }
                    let temp = tg.name.starts_with("Temporários");
                    for p in &tg.paths {
                        freed += if temp { sys::clear_dir_older(p, Some(sys::TEMP_MIN_AGE)) } else { sys::clear_dir(p) };
                    }
                    for s in stopped {
                        let _ = sys::ps(&format!("Start-Service -Name {} -ErrorAction SilentlyContinue", s));
                    }
                }
                {
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.log(format!("Limpeza: {} liberados", sys::fmt_bytes(freed)), None);
                    s.save();
                }
                *sizes.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(measure_cleanup());
                Ok(format!("{} liberados", sys::fmt_bytes(freed)))
            });
        }
    }

    fn scan_cleanup(&mut self, ctx: &egui::Context) {
        *self.ps.clean_sizes.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let s = self.ps.clean_sizes.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            *s.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(measure_cleanup());
            c.request_repaint();
        });
    }

    fn cleanup_empty(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let found = self.ps.empty_found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let busy = self.running("empty");
        let mut scan = false;
        let mut delete = false;
        ui::card(ui, &t, |ui| {
            ui.label(RichText::new("Ache pastas vazias nos seus discos. As que você remover são apagadas de vez.").color(t.text2));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.ps.empty_root).desired_width(420.0));
                if ui.small_button("Escolher pasta…").clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.ps.empty_root = p.to_string_lossy().to_string();
                    }
                }
                if ui::primary_button(ui, &t, if busy { "Procurando…" } else { "Procurar" }, !busy).clicked() {
                    scan = true;
                }
            });
            if let Some(f) = &found {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{} pasta(s) vazia(s) encontradas", f.len())).strong());
                    if !f.is_empty() && ui::danger_button(ui, &t, "Apagar todas", true).clicked() {
                        delete = true;
                    }
                });
            }
        });
        if let Some(f) = &found {
            ui::card(ui, &t, |ui| {
                egui::ScrollArea::vertical().id_salt("empty").max_height(420.0).show(ui, |ui| {
                    for p in f.iter().take(1000) {
                        ui.label(RichText::new(p.to_string_lossy()).size(12.5).color(t.text2));
                    }
                });
            });
        }
        if scan && !crate::pages_data::empty_root_allowed(std::path::Path::new(&self.ps.empty_root)) {
            self.toast("Escolha uma pasta sua (Documentos, Downloads, outro disco...). Pastas do Windows, de programas e AppData ficam de fora.", false);
        } else if scan {
            let root = PathBuf::from(self.ps.empty_root.clone());
            let out = self.ps.empty_found.clone();
            *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            self.spawn("empty", ctx, move |_| {
                let v = find_empty_dirs(&root);
                let n = v.len();
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(v);
                Ok(format!("{} encontradas", n))
            });
        }
        if delete {
            self.ask_confirm(crate::pages4::Pending::EmptyDirs);
        }
        if self.take_confirmed(&crate::pages4::Pending::EmptyDirs) {
            let list = found.unwrap_or_default();
            let (out, store) = (self.ps.empty_found.clone(), self.store.clone());
            // Em segundo plano: milhares de pastas não travam a janela.
            self.spawn("empty", ctx, move |_| {
                let mut n = 0;
                for p in &list {
                    // remove_dir só apaga pasta realmente vazia; se algo apareceu nela, fica.
                    if std::fs::remove_dir(p).is_ok() {
                        n += 1;
                    }
                }
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(vec![]);
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.log(format!("Pastas vazias: {} removidas", n), None);
                s.save();
                Ok(format!("{} pasta(s) vazia(s) removidas.", n))
            });
        }
    }

    fn cleanup_disk(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let items = self.ps.disk_items.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let busy = self.running("disk");
        let mut go: Option<PathBuf> = None;
        let root = self.ps.disk_root.clone();
        ui::card(ui, &t, |ui| {
            ui.label(RichText::new("Veja o que está pesando no disco, pasta por pasta. Só leitura: nada é apagado aqui.").color(t.text2));
            ui.horizontal(|ui| {
                ui.label(RichText::new(root.to_string_lossy()).strong());
                if let Some(parent) = root.parent() {
                    if ui.add_enabled(!busy, egui::Button::new("⬆ Subir").small()).clicked() {
                        go = Some(parent.to_path_buf());
                    }
                }
                if ui::primary_button(ui, &t, if busy { "Medindo…" } else { "Analisar disco" }, !busy).clicked() {
                    go = Some(root.clone());
                }
                if busy && ui.small_button("Cancelar").clicked() {
                    self.ps.cancel.store(true, Ordering::Relaxed);
                }
            });
        });
        if let Some(items) = &items {
            let total: u64 = items.iter().map(|i| i.1).sum::<u64>().max(1);
            ui::card(ui, &t, |ui| {
                for (p, size) in items.iter().take(60) {
                    ui.horizontal(|ui| {
                        ui.set_width(ui.available_width());
                        let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.to_string_lossy().to_string());
                        if p.is_dir() {
                            if ui.link(format!("📁 {}", name)).clicked() && !busy {
                                go = Some(p.clone());
                            }
                        } else {
                            ui.label(format!("📄 {}", name));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_sized([80.0, 18.0], egui::Label::new(RichText::new(sys::fmt_bytes(*size)).color(t.text2)));
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(220.0, 8.0), egui::Sense::hover());
                            ui::rect_bar(ui, rect, &t, *size as f32 / total as f32, t.primary);
                        });
                    });
                }
            });
        } else if busy {
            ui.add(egui::Spinner::new());
        }
        if let Some(root) = go {
            if !busy {
                self.ps.disk_root = root.clone();
                self.ps.cancel.store(false, Ordering::Relaxed);
                let out = self.ps.disk_items.clone();
                let cancel = self.ps.cancel.clone();
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                self.spawn("disk", ctx, move |_| {
                    let mut v = Vec::new();
                    if let Ok(rd) = std::fs::read_dir(&root) {
                        for e in rd.flatten() {
                            if cancel.load(Ordering::Relaxed) {
                                break;
                            }
                            let p = e.path();
                            let Ok(ft) = e.file_type() else { continue };
                            if ft.is_symlink() {
                                continue;
                            }
                            let size = if ft.is_dir() { sys::dir_size(&p, &|| cancel.load(Ordering::Relaxed)).0 } else { e.metadata().map(|m| m.len()).unwrap_or(0) };
                            v.push((p, size));
                        }
                    }
                    v.sort_by_key(|x| std::cmp::Reverse(x.1));
                    *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(v);
                    Ok("ok".into())
                });
            }
        }
    }

    fn cleanup_devices(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let ghosts = self.ps.ghosts.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let busy = self.running("ghosts");
        let mut scan = false;
        let mut remove: Option<Vec<String>> = None;
        ui::card(ui, &t, |ui| {
            ui.label(
                RichText::new("Remova dispositivos fantasma: hardware trocado que ainda aparece no Gerenciador de Dispositivos. Se você reconectar o aparelho, o Windows o instala de novo.")
                    .color(t.text2),
            );
            ui.horizontal(|ui| {
                if ui::primary_button(ui, &t, if busy { "Procurando…" } else { "Procurar dispositivos" }, !busy).clicked() {
                    scan = true;
                }
                if let Some(Ok(g)) = &ghosts {
                    if !g.is_empty() && ui::danger_button(ui, &t, &format!("Remover todos ({})", g.len()), !busy).clicked() {
                        remove = Some(g.iter().map(|x| x.instance.clone()).collect());
                    }
                }
            });
        });
        self.show_job_result(ui, "ghosts");
        match &ghosts {
            Some(Ok(g)) => {
                if g.is_empty() {
                    ui.label(RichText::new("Nenhum dispositivo fantasma.").color(t.text3));
                }
                ui::card(ui, &t, |ui| {
                    for d in g.iter().take(300) {
                        ui.horizontal(|ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(&d.name).strong());
                            ui::chip(ui, &d.class, t.text2, t.surface_active);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button("Remover").clicked() {
                                    remove = Some(vec![d.instance.clone()]);
                                }
                            });
                        });
                    }
                });
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(t.danger));
            }
            None => {}
        }
        if scan {
            let out = self.ps.ghosts.clone();
            self.spawn("ghosts", ctx, move |_| {
                let r = sys::ghost_devices();
                let n = r.as_ref().map(|v| v.len()).unwrap_or(0);
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(r);
                Ok(format!("{} encontrado(s)", n))
            });
        }
        if let Some(list) = remove {
            self.ask_confirm(crate::pages4::Pending::Ghosts(list));
        }
        if let Some(list) = self.take_confirmed_ghosts() {
            if !self.admin {
                self.toast("Remover dispositivos precisa do modo administrador.", false);
            } else {
                let out = self.ps.ghosts.clone();
                let store = self.store.clone();
                self.spawn("ghosts", ctx, move |_| {
                    let mut n = 0;
                    for i in &list {
                        if sys::remove_device(i).is_ok() {
                            n += 1;
                        }
                    }
                    {
                        let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        s.log(format!("Dispositivos fantasma: {} removidos", n), None);
                        s.save();
                    }
                    *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sys::ghost_devices());
                    Ok(format!("{} removido(s)", n))
                });
            }
        }
    }

    // ================================================================ Debloat
    pub fn page_debloat(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Debloat", "Tire do Windows os apps que vieram de fábrica e você não usa, e corte propagandas e sugestões.");
        ui.horizontal(|ui| {
            for (i, l) in ["Bloatware", "Anúncios e sugestões"].iter().enumerate() {
                if ui.selectable_label(self.ps.debloat_tab == i, RichText::new(*l).size(15.0)).clicked() {
                    self.ps.debloat_tab = i;
                }
            }
        });
        ui.add_space(6.0);
        if self.ps.debloat_tab == 1 {
            let list: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| t.cat == Cat::Debloat && crate::profile::visible(t)).collect();
            self.tweak_list(ui, ctx, &list);
            return;
        }
        if self.once("appx") {
            let a = self.ps.appx.clone();
            let c = ctx.clone();
            std::thread::spawn(move || {
                *a.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sys::installed_appx());
                c.request_repaint();
            });
        }
        let appx = self.ps.appx.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let busy = self.running("debloat");
        let nsel = self.ps.bloat_sel.len();
        let mut remove = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                let text_w = (ui.available_width() - 240.0).max(160.0);
                ui.allocate_ui_with_layout(egui::vec2(text_w, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.label(RichText::new(format!("{} selecionado(s)", nsel)).size(18.0).strong());
                    ui.label(RichText::new("Remove para este usuário e para contas novas. Dá para reinstalar pela Microsoft Store.").color(t.text2));
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::danger_button(ui, &t, if busy { "Removendo…" } else { "Remover selecionados" }, nsel > 0 && !busy).clicked() {
                        remove = true;
                    }
                });
            });
        });
        self.show_job_result(ui, "debloat");
        ui.add_space(6.0);
        match appx {
            None => {
                ui.add(egui::Spinner::new());
                ui.label(RichText::new("Procurando apps instalados…").color(t.text3));
            }
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(t.danger));
            }
            Some(Ok(installed)) => {
                let lower: HashSet<String> = installed.iter().map(|s| s.to_lowercase()).collect();
                let present: Vec<&sys::Bloat> = sys::BLOAT.iter().filter(|b| lower.contains(&b.package.to_lowercase())).collect();
                if present.is_empty() {
                    ui.label(RichText::new("Nenhum bloatware conhecido instalado. Seu Windows já está limpo.").color(t.success));
                }
                for group in ["Microsoft", "Jogos", "Comunicação", "Mídia", "Utilitários"] {
                    let g: Vec<&&sys::Bloat> = present.iter().filter(|b| b.group == group).collect();
                    if g.is_empty() {
                        continue;
                    }
                    ui.label(RichText::new(group).size(13.0).strong().color(t.text3));
                    // Grade com número de colunas calculado pela largura: cada cartão ocupa 262 px,
                    // então nunca passa da borda (horizontal_wrapped estourava com os cartões de 240 px).
                    let cols = ((ui.available_width() + 8.0) / 268.0).floor().max(1.0) as usize;
                    egui::Grid::new(("bloat_grid", group)).num_columns(cols).spacing([8.0, 8.0]).show(ui, |ui| {
                        for (i, b) in g.into_iter().enumerate() {
                            let mut sel = self.ps.bloat_sel.contains(b.package);
                            egui::Frame::default()
                                .fill(if sel { t.primary_subtle } else { t.surface })
                                .stroke(Stroke::new(1.0f32, if sel { t.primary } else { t.border }))
                                .corner_radius(t.r(10))
                                .inner_margin(Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.set_width(236.0);
                                    if ui.checkbox(&mut sel, RichText::new(b.name).strong()).changed() {
                                        if sel {
                                            self.ps.bloat_sel.insert(b.package);
                                        } else {
                                            self.ps.bloat_sel.remove(b.package);
                                        }
                                    }
                                });
                            if (i + 1) % cols == 0 {
                                ui.end_row();
                            }
                        }
                        ui.end_row();
                    });
                    ui.add_space(4.0);
                }
            }
        }
        if remove {
            self.ask_confirm(crate::pages4::Pending::Debloat);
        }
        if self.take_confirmed(&crate::pages4::Pending::Debloat) {
            let list: Vec<&'static str> = self.ps.bloat_sel.drain().collect();
            let appx = self.ps.appx.clone();
            let store = self.store.clone();
            self.spawn("debloat", ctx, move |job| {
                crate::engine::ensure_restore_point(&store)?;
                let mut ok = 0;
                let mut fail = 0;
                for (i, p) in list.iter().enumerate() {
                    job.lock().unwrap_or_else(std::sync::PoisonError::into_inner).progress = i as f32 / list.len() as f32;
                    match sys::remove_appx(p) {
                        Ok(_) => ok += 1,
                        Err(_) => fail += 1,
                    }
                }
                {
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.log(format!("Debloat: {} app(s) removido(s)", ok), None);
                    s.save();
                }
                *appx.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sys::installed_appx());
                if fail == 0 {
                    Ok(format!("{} app(s) removido(s).", ok))
                } else {
                    Err(format!("{} removido(s), {} não puderam ser removidos.", ok, fail))
                }
            });
        }
    }

    // ================================================================ Atualizações
    pub fn page_updates(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Atualizações", "Programas desatualizados neste PC, atualizados em silêncio pelo Instalador de Aplicativos do Windows (winget).");
        if self.once("upgrades") {
            self.load_upgrades(ctx);
        }
        let ups = self.ps.upgrades.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let busy = self.running("upgrade");
        let job = self.job("upgrade").unwrap_or_default();
        let mut do_ids: Option<Vec<String>> = None;
        let mut reload = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    let txt = match &ups {
                        None => "Procurando atualizações…".to_string(),
                        Some(Ok(v)) if v.is_empty() => "Tudo atualizado".to_string(),
                        Some(Ok(v)) => format!("{} atualização(ões) disponível(is)", v.len()),
                        Some(Err(_)) => "Não foi possível verificar".to_string(),
                    };
                    ui.label(RichText::new(txt).size(22.0).strong());
                    if busy {
                        ui.label(RichText::new(&job.stage).color(t.text2));
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(Ok(v)) = &ups {
                        if ui::primary_button(ui, &t, "Atualizar tudo", !v.is_empty() && !busy).clicked() {
                            do_ids = Some(v.iter().map(|u| u.id.clone()).collect());
                        }
                    }
                    if ui::ghost_button(ui, &t, "Verificar de novo", ups.is_some() && !busy).clicked() {
                        reload = true;
                    }
                });
            });
            if busy {
                ui::progress(ui, &t, job.progress, t.primary, 6.0);
            }
        });
        self.show_job_result(ui, "upgrade");
        ui.add_space(6.0);
        match &ups {
            Some(Err(e)) => {
                ui.label(RichText::new(e).color(t.danger));
            }
            Some(Ok(v)) => {
                for u in v {
                    row_frame(&t).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(&u.name).size(15.0).strong());
                                ui.label(RichText::new(format!("{}  ·  {} -> {}", u.id, u.version, u.available)).size(12.5).color(t.text3));
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui::ghost_button(ui, &t, "Atualizar", !busy).clicked() {
                                    do_ids = Some(vec![u.id.clone()]);
                                }
                            });
                        });
                    });
                }
            }
            None => {
                ui.add(egui::Spinner::new());
            }
        }
        if reload {
            self.load_upgrades(ctx);
        }
        if let Some(ids) = do_ids {
            let ups = self.ps.upgrades.clone();
            let store = self.store.clone();
            self.spawn("upgrade", ctx, move |job| {
                let mut ok = 0;
                let mut fail = 0;
                for (i, id) in ids.iter().enumerate() {
                    {
                        let mut j = job.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        j.stage = format!("Atualizando {} ({} de {})", id, i + 1, ids.len());
                        j.progress = i as f32 / ids.len() as f32;
                    }
                    if sys::winget_upgrade(id).is_ok() {
                        ok += 1;
                    } else {
                        fail += 1;
                    }
                }
                {
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.log(format!("Atualizações: {} programa(s) atualizado(s)", ok), None);
                    s.save();
                }
                *ups.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sys::winget_upgrades());
                if fail == 0 {
                    Ok(format!("{} programa(s) atualizado(s).", ok))
                } else {
                    Err(format!("{} atualizado(s), {} falharam (feche os programas e tente de novo).", ok, fail))
                }
            });
        }
        self.installs_cards(ui, ctx);
    }

    fn load_upgrades(&mut self, ctx: &egui::Context) {
        *self.ps.upgrades.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        let u = self.ps.upgrades.clone();
        let c = ctx.clone();
        std::thread::spawn(move || {
            *u.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(sys::winget_upgrades());
            c.request_repaint();
        });
    }

    // ================================================================ Processos
    pub fn page_processes(&mut self, ui: &mut egui::Ui, _ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Processos", "Tudo que está rodando agora. Encerre o que trava ou mude a prioridade de um programa.");
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.ps.proc_search).hint_text("🔍 Buscar processo…").desired_width(300.0));
            ui.add_space(10.0);
            ui.label("Ordenar por:");
            for (i, l) in ["Memória", "CPU", "Nome"].iter().enumerate() {
                if ui.selectable_label(self.ps.proc_sort == i as u8, *l).clicked() {
                    self.ps.proc_sort = i as u8;
                }
            }
        });
        ui.add_space(6.0);
        let ncpu = self.sys.cpus().len().max(1) as f32;
        let q = self.ps.proc_search.to_lowercase();
        let mut list: Vec<(u32, String, f32, u64)> = self
            .sys
            .processes()
            .iter()
            .map(|(p, pr)| (p.as_u32(), pr.name().to_string_lossy().to_string(), pr.cpu_usage() / ncpu, pr.memory()))
            .filter(|(_, n, _, _)| q.is_empty() || n.to_lowercase().contains(&q))
            .collect();
        // Vazamento: amostra a memória a cada 5 s. Cresce sem parar por 2 min e ganha 300 MB = suspeito.
        let mut leak_suspects: std::collections::HashSet<u32> = std::collections::HashSet::new();
        if self.ps.leak_at.map(|t| t.elapsed() >= std::time::Duration::from_secs(5)).unwrap_or(true) {
            self.ps.leak_at = Some(std::time::Instant::now());
            let live: std::collections::HashSet<u32> = list.iter().map(|x| x.0).collect();
            self.ps.leak.retain(|pid, _| live.contains(pid));
            for (pid, _, _, mem) in &list {
                let w = self.ps.leak.entry(*pid).or_insert(crate::pages::LeakWatch { start_mem: *mem, last_mem: *mem, rises: 0 });
                if *mem > w.last_mem + 1024 * 1024 {
                    w.rises += 1;
                } else if *mem < w.last_mem {
                    // caiu: não é vazamento contínuo; recomeça a contar
                    w.start_mem = *mem;
                    w.rises = 0;
                }
                w.last_mem = *mem;
            }
        }
        for (pid, w) in &self.ps.leak {
            if w.rises >= 24 && w.last_mem.saturating_sub(w.start_mem) >= 300 * 1024 * 1024 {
                leak_suspects.insert(*pid);
            }
        }
        match self.ps.proc_sort {
            0 => list.sort_by_key(|x| std::cmp::Reverse(x.3)),
            1 => list.sort_by(|a, b| b.2.total_cmp(&a.2)),
            _ => list.sort_by_key(|a| a.1.to_lowercase()),
        }
        let count = list.len();
        let mut kill: Option<(u32, String)> = None;
        let mut prio: Option<(u32, u32)> = None;
        ui.label(RichText::new(format!("{} processos", count)).color(t.text3));
        ui::card(ui, &t, |ui| {
            // Rolagem horizontal: em janelas estreitas a coluna "Encerrar" não pode sair da borda.
            egui::ScrollArea::horizontal().id_salt("procs_h").auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("procs").num_columns(5).striped(true).spacing([14.0, 6.0]).min_col_width(60.0).show(ui, |ui| {
                for h in ["Processo", "PID", "CPU", "Memória", ""] {
                    ui.label(RichText::new(h).strong().color(t.text3));
                }
                ui.end_row();
                for (pid, name, cpu, mem) in list.iter().take(150) {
                    // Nome cortado com reticências para a coluna não empurrar "Encerrar" para fora; o nome completo fica na dica.
                    ui.allocate_ui_with_layout(egui::vec2(200.0, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(name).strong()).truncate()).on_hover_text(name.as_str());
                    });
                    ui.label(RichText::new(pid.to_string()).color(t.text3));
                    ui.label(RichText::new(format!("{:.1}%", cpu)).color(if *cpu > 20.0 { t.warning } else { t.text2 }));
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(sys::fmt_bytes(*mem)).color(t.text2));
                        if leak_suspects.contains(pid) {
                            ui.label(RichText::new("⚠ cresce sem parar").color(t.warning).small())
                                .on_hover_text("A memória deste processo subiu sem parar nos últimos minutos. Pode ser vazamento: reinicie o programa se ficar lento.");
                        }
                    });
                    // ID ligado ao processo, não à linha: a lista é reordenada a cada 3 s e o menu
                    // ou o clique não podem passar para outro processo.
                    ui.push_id(*pid, |ui| ui.horizontal(|ui| {
                        ui.menu_button("Prioridade", |ui| {
                            for (l, c) in [("Alta", sys::PRIO_HIGH), ("Acima do normal", sys::PRIO_ABOVE), ("Normal", sys::PRIO_NORMAL), ("Abaixo do normal", sys::PRIO_BELOW), ("Baixa", sys::PRIO_IDLE)] {
                                if ui.button(l).clicked() {
                                    prio = Some((*pid, c));
                                    ui.close_menu();
                                }
                            }
                        });
                        if ui::row_button(ui, &t, "Encerrar", t.danger, !is_protected(name))
                            .on_disabled_hover_text("Processo do sistema: encerrar pode travar o Windows.")
                            .clicked()
                        {
                            kill = Some((*pid, name.clone()));
                        }
                    }));
                    ui.end_row();
                }
            });
            });
        });
        if let Some(k) = kill {
            self.ask_confirm(crate::pages4::Pending::Kill(vec![k]));
        }
        if let Some((pid, c)) = prio {
            let ok = sys::set_priority(pid, c);
            self.toast(if ok { "Prioridade alterada." } else { "Não foi possível alterar a prioridade." }, ok);
        }
    }

    // ================================================================ Personalização
    pub fn page_personalize(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Personalização", "Aparência e preferências do Windows. Não mudam a nota de desempenho, só o seu gosto.");
        let visual: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| t.kind == Kind::Visual && crate::profile::visible(t)).collect();
        let pref: Vec<&'static Tweak> = TWEAKS.iter().filter(|t| t.kind == Kind::Preference && crate::profile::visible(t)).collect();
        ui.label(RichText::new("Visual").size(17.0).strong());
        self.tweak_list(ui, ctx, &visual);
        ui.add_space(8.0);
        ui.label(RichText::new("Preferências").size(17.0).strong());
        self.tweak_list(ui, ctx, &pref);
    }

    // ================================================================ Configurações
    pub fn page_settings(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        ui::page_header(ui, &t, "Configurações", "Aparência do app, permissões e o histórico de tudo que foi alterado.");
        self.appearance_card(ui, ctx);
        ui.add_space(8.0);
        self.tray_update_card(ui, ctx);
        ui.add_space(8.0);
        self.backup_card(ui, ctx);
        ui.add_space(8.0);
        let admin = self.admin;
        let restore_busy = self.running("restore");
        let restore_res = self.job("restore").and_then(|j| j.result);
        let mut restore = false;
        let mut relaunch = false;
        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui::section_title(ui, &t, "Permissões");
                if admin {
                    ui.label(RichText::new("✔ Rodando como administrador: todos os ajustes estão disponíveis.").color(t.success));
                } else {
                    ui.label(RichText::new("Rodando sem administrador: ajustes do sistema (serviços, boot, HKLM) ficam bloqueados.").color(t.warning));
                    if ui::ghost_button(ui, &t, "Reabrir como administrador", true).clicked() {
                        relaunch = true;
                    }
                }
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "Segurança");
                ui.label(RichText::new("Um ponto de restauração permite voltar o Windows inteiro para antes das mudanças.").color(t.text2));
                if ui::ghost_button(ui, &t, "Criar ponto de restauração", !restore_busy).clicked() {
                    restore = true;
                }
                if let Some(r) = &restore_res {
                    match r {
                        Ok(m) => ui.label(RichText::new(format!("✔ {}", m)).color(t.success)),
                        Err(e) => ui.label(RichText::new(e).color(t.danger)),
                    };
                }
                ui.add_space(8.0);
                ui::section_title(ui, &t, "Sobre");
                ui.label(RichText::new(format!("PulsoPC {} — todos os recursos liberados: sem plano pago, sem conta e sem limites.", crate::update::VERSION)).color(t.text2));
            });
        });
        if relaunch && sys::relaunch_as_admin() {
            self.quitting.store(true, std::sync::atomic::Ordering::Relaxed);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if restore {
            self.restore_point(ctx);
        }
        ui.add_space(8.0);
        let (hist, backups, extra) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            (s.history.clone(), s.backups.keys().cloned().collect::<Vec<String>>(), s.prev_power_plan.is_some() || s.dns_backup.is_some())
        };
        let undo_busy = self.running("undo-all");
        let undo_res = self.job("undo-all").and_then(|j| j.result);
        let mut undo: Option<&'static Tweak> = None;
        let mut undo_all = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui::section_title(ui, &t, "Histórico");
                ui.label(RichText::new(format!("{} ajuste(s) podem ser desfeitos", backups.len())).color(t.text3));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::danger_button(ui, &t, "Desfazer tudo", !undo_busy && (!backups.is_empty() || extra)).clicked() {
                        undo_all = true;
                    }
                });
            });
            if undo_busy {
                ui.label(RichText::new("Desfazendo tudo…").color(t.text2));
            } else if let Some(r) = &undo_res {
                match r {
                    Ok(m) => ui.label(RichText::new(format!("✔ {}", m)).color(t.success)),
                    Err(e) => ui.label(RichText::new(e).color(t.danger)),
                };
            }
            if hist.is_empty() {
                ui.label(RichText::new("Nada foi alterado ainda.").color(t.text3));
            }
            egui::ScrollArea::vertical().id_salt("hist").max_height(380.0).show(ui, |ui| {
                for h in hist.iter().rev().take(200) {
                    ui.horizontal(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(&h.time).size(12.0).color(t.text3));
                        ui.label(RichText::new(&h.what).color(if h.undone { t.text3 } else { t.text }));
                        if h.undone {
                            ui::chip(ui, "Desfeito", t.text3, t.surface_active);
                        }
                        if let Some(id) = &h.tweak {
                            if !h.undone && backups.contains(id) {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("Desfazer").clicked() {
                                        undo = crate::tweaks::find(id);
                                    }
                                });
                            }
                        }
                    });
                }
            });
        });
        if let Some(tw) = undo {
            self.set_tweak(tw, false, ctx);
        }
        if undo_all {
            self.ask_confirm(crate::pages4::Pending::UndoAll);
        }
    }

    /// Aparência: estilo, efeitos animados e cores escolhidas pela pessoa.
    fn appearance_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let (mut style, mut fx, mut prim, mut acc) = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let th = crate::app::theme_from_store(&s);
            (th.style, s.fx.unwrap_or(false), th.primary.to_array(), th.accent2.to_array())
        };
        let mut p3 = [prim[0], prim[1], prim[2]];
        let mut a3 = [acc[0], acc[1], acc[2]];
        let mut changed = false;
        let mut reset_colors = false;
        let mut new_scale: Option<f32> = None;
        let cur_scale = ctx.zoom_factor();
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Aparência");
            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Tamanho do texto:").color(t.text2));
                for (sc, label) in [(0.9f32, "Pequeno"), (1.0, "Normal"), (1.15, "Grande"), (1.3, "Muito grande")] {
                    if ui.selectable_label((cur_scale - sc).abs() < 0.01, label).clicked() {
                        new_scale = Some(sc);
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Estilo:").color(t.text2));
                for (st, label) in [(ui::Style::Cyber, "⚡ Cyber (neon)"), (ui::Style::Dark, "🌙 Escuro"), (ui::Style::Light, "☀ Claro")] {
                    if ui.selectable_label(style == st, label).clicked() && style != st {
                        style = st;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_enabled_ui(style == ui::Style::Cyber, |ui| {
                    if ui::toggle(ui, &t, "Efeitos animados", fx && style == ui::Style::Cyber, style != ui::Style::Cyber).clicked() {
                        fx = !fx;
                        changed = true;
                    }
                });
                ui.vertical(|ui| {
                    ui.label(RichText::new("Efeitos animados").strong());
                    ui.label(
                        RichText::new("Glitch, separação de cores, linhas de monitor antigo e grade em movimento. Desligue se incomodar ou para gastar menos do PC (só no estilo Cyber).")
                            .size(12.5)
                            .color(t.text2),
                    );
                });
            });
            ui.add_space(8.0);
            ui.label(RichText::new("Cores").strong());
            ui.horizontal_wrapped(|ui| {
                let presets: [(&str, [u8; 3], [u8; 3]); 6] = [
                    ("Neon", [0, 240, 255], [255, 42, 109]),
                    ("Synthwave", [255, 0, 153], [140, 82, 255]),
                    ("Matrix", [0, 255, 102], [0, 170, 255]),
                    ("Blade", [255, 140, 0], [0, 200, 255]),
                    ("Gelo", [130, 210, 255], [190, 120, 255]),
                    ("Ouro", [249, 220, 40], [255, 42, 109]),
                ];
                for (name, a, b) in presets {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(104.0, 34.0), egui::Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Cores {name}")));
                    let pnt = ui.painter();
                    let sel = p3 == a && a3 == b;
                    pnt.rect_filled(rect, t.r(8), t.surface_hover);
                    pnt.rect_stroke(rect, t.r(8), Stroke::new(if sel { 2.0f32 } else { 1.0f32 }, if sel { Color32::from_rgb(a[0], a[1], a[2]) } else { t.border }), egui::StrokeKind::Inside);
                    let sw = egui::Rect::from_min_size(rect.left_top() + Vec2::new(8.0, 9.0), Vec2::new(16.0, 16.0));
                    pnt.rect_filled(sw, t.r(3), Color32::from_rgb(a[0], a[1], a[2]));
                    pnt.rect_filled(sw.translate(Vec2::new(10.0, 0.0)), t.r(3), Color32::from_rgb(b[0], b[1], b[2]));
                    pnt.text(rect.left_center() + Vec2::new(40.0, 0.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), t.text);
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        p3 = a;
                        a3 = b;
                        changed = true;
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Cor principal").color(t.text2));
                if egui::color_picker::color_edit_button_srgb(ui, &mut p3).changed() {
                    changed = true;
                }
                ui.add_space(12.0);
                ui.label(RichText::new("Cor secundária").color(t.text2));
                if egui::color_picker::color_edit_button_srgb(ui, &mut a3).changed() {
                    changed = true;
                }
                ui.add_space(12.0);
                if ui::ghost_button(ui, &t, "Cores padrão", true).clicked() {
                    reset_colors = true;
                }
            });
        });
        if reset_colors {
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.color_primary = None;
            s.color_accent2 = None;
            s.save();
            self.theme = crate::app::theme_from_store(&s);
            self.theme.apply(ctx);
            return;
        }
        if changed {
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.style = Some(style.key().to_string());
            s.dark = Some(style != ui::Style::Light);
            s.fx = Some(fx);
            s.color_primary = Some(p3);
            s.color_accent2 = Some(a3);
            s.save();
            self.theme = crate::app::theme_from_store(&s);
            self.theme.apply(ctx);
        }
        if let Some(sc) = new_scale {
            ctx.set_zoom_factor(sc);
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.ui_scale = Some(sc);
            s.save();
        }
        let _ = (&mut prim, &mut acc);
    }
}
