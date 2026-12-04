//! Dashboard (parte 2): boas-vindas, prova do que a última otimização mudou,
//! o que falta para 100 e o que fazer em cada categoria.

use crate::app::{App, GapAction, Page};
use crate::egui::{self, RichText, Vec2};
use crate::engine::Status;
use crate::sys;
use crate::tweaks::{Cat, Kind, Risk, Tweak, TWEAKS};
use crate::ui;

pub const DASH_CATS: [Cat; 10] = [Cat::Gaming, Cat::Cpu, Cat::Gpu, Cat::Performance, Cat::Network, Cat::Input, Cat::Storage, Cat::Services, Cat::Privacy, Cat::Debloat];

impl App {
    pub fn dashboard_extras(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        // ------------------------------------------------ boas-vindas (só até fechar)
        if !self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).welcome_seen {
            let mut close = false;
            ui.add_space(10.0);
            ui::card(ui, &t, |ui| {
                ui::section_title(ui, &t, "Bem-vindo ao PulsoPC");
                ui.label(RichText::new("Todos os recursos são liberados: sem plano pago, sem conta e sem limites.").color(t.text));
                ui.label(
                    RichText::new("Antes da primeira mudança de cada dia o app cria sozinho um ponto de restauração do Windows, e cada ajuste pode ser desfeito no Histórico (Configurações).")
                        .color(t.text2),
                );
                if ui::ghost_button(ui, &t, "Entendi", true).clicked() {
                    close = true;
                }
            });
            if close {
                let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.welcome_seen = true;
                s.save();
            }
        }

        // ------------------------------------------------ última otimização
        let last = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).last_run.clone();
        if let Some(lr) = last {
            ui.add_space(10.0);
            ui::card(ui, &t, |ui| {
                ui.horizontal(|ui| {
                    ui::section_title(ui, &t, "O que a última otimização mudou");
                    ui.label(RichText::new(&lr.time).color(t.text3));
                });
                ui.horizontal_wrapped(|ui| {
                    let nota = match lr.score_after {
                        Some(a) => format!("{} -> {}", lr.score_before, a),
                        None => format!("{} -> …", lr.score_before),
                    };
                    ui::stat_tile(ui, &t, "nota antes -> depois", &nota, t.primary);
                    ui::stat_tile(ui, &t, "ajustes aplicados", &lr.applied.len().to_string(), t.success);
                    ui::stat_tile(ui, &t, "RAM liberada", &(if lr.memory_note.is_empty() { sys::fmt_bytes(lr.ram_freed) } else { lr.memory_note.clone() }), t.text);
                    ui::stat_tile(
                        ui,
                        &t,
                        "memória em uso antes -> depois",
                        &format!("{} -> {}", sys::fmt_bytes(lr.ram_used_before), sys::fmt_bytes(lr.ram_used_after)),
                        t.text,
                    );
                    ui::stat_tile(ui, &t, "arquivos temporários apagados", &sys::fmt_bytes(lr.cleanup), t.text);
                });
                let rc = if lr.restore.starts_with("criado") || lr.restore.starts_with("já") { t.success } else { t.warning };
                ui.label(RichText::new(format!("Ponto de restauração: {}", lr.restore)).color(rc));
                if !lr.plan.is_empty() {
                    ui.label(RichText::new(format!("Plano de energia: {}", lr.plan)).color(t.text2));
                }
                if lr.reboot > 0 {
                    ui.label(RichText::new(format!("{} ajuste(s) só valem depois de reiniciar o Windows.", lr.reboot)).color(t.warning));
                    self.reboot_controls(ui);
                }
                if !lr.applied.is_empty() {
                    egui::CollapsingHeader::new(format!("Ver os {} ajustes ligados", lr.applied.len())).id_salt("lr_applied").show(ui, |ui| {
                        for a in &lr.applied {
                            ui.label(RichText::new(format!("✔ {}", a)).color(t.text2));
                        }
                    });
                }
                if !lr.failed.is_empty() {
                    let n = lr.failed.len();
                    ui.label(RichText::new(if n == 1 { "1 ajuste não foi aplicado:".to_string() } else { format!("{} ajustes não foram aplicados:", n) }).strong().color(t.danger));
                    for a in &lr.failed {
                        let why = match a.split_once(": ") {
                            Some((name, err)) => format!("{}: {}", name, crate::explain::failure(err)),
                            None => crate::explain::failure(a),
                        };
                        ui.label(RichText::new(format!("✖ {}", why)).color(t.danger));
                    }
                    ui.label(RichText::new("A nota é calculada igual antes e depois; ela também muda com a RAM em uso no momento (25% da nota).").size(11.5).color(t.text3));
                }
            });
        }

        // ------------------------------------------------ o que falta para 100
        let Some(score) = self.score() else { return };
        let gaps = self.score_gaps();
        let missing: f32 = gaps.iter().map(|g| g.pts).sum();
        let pre = self.preapplied_count();
        let mut act: Option<GapAction> = None;
        let mut goto_cat: Option<Cat> = None;
        ui.add_space(10.0);
        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui.horizontal(|ui| {
                    ui::section_title(ui, &t, "O que falta para 100");
                    ui.label(RichText::new(format!("{} de 100 · faltam {:.0} pts", score, missing.max((100 - score) as f32))).color(t.text3));
                });
                if pre > 0 && self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).last_run.is_none() {
                    ui.label(
                        RichText::new(format!(
                            "A nota já começa alta porque {} ajustes já estavam ligados neste PC antes do PulsoPC (pelo Windows, por você ou por outro otimizador).",
                            pre
                        ))
                        .size(12.5)
                        .color(t.text2),
                    );
                }
                if gaps.is_empty() {
                    ui.label(RichText::new("Nada pendente: todos os ajustes compatíveis estão ligados e a saúde está em 100.").color(t.success));
                }
                let row = |ui: &mut egui::Ui, g: &crate::app::ScoreGap, act: &mut Option<GapAction>| {
                    ui.horizontal(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new(format!("+{:.1}", g.pts)).family(t.num_family()).strong().color(t.primary));
                        ui.label(RichText::new(&g.label).color(t.text));
                        if let GapAction::Tweak(tw) = g.action {
                            if tw.risk != Risk::Low {
                                ui::chip(ui, tw.risk.label(), t.warning, t.warning_subtle);
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = match g.action {
                                GapAction::Tweak(tw) if tw.risk == Risk::Low => "Aplicar",
                                GapAction::Tweak(_) => "Ver",
                                GapAction::FreeMemory => "Liberar",
                                GapAction::Cleanup => "Limpar",
                                GapAction::Startup => "Revisar",
                            };
                            if ui.small_button(label).clicked() {
                                *act = Some(g.action);
                            }
                        });
                    });
                };
                for g in gaps.iter().take(7) {
                    row(ui, g, &mut act);
                }
                if gaps.len() > 7 {
                    egui::CollapsingHeader::new(format!("Ver todos os {} itens", gaps.len())).id_salt("gaps_all").show(ui, |ui| {
                        for g in gaps.iter().skip(7) {
                            row(ui, g, &mut act);
                        }
                    });
                }
                ui.label(RichText::new("Os ajustes de risco médio ou alto nunca entram no \"Otimizar tudo\": abra cada um e leia antes de ligar.").size(11.5).color(t.text3));
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "O que pesa em cada categoria");
                let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                let weakest = DASH_CATS.iter().copied().min_by(|a, b| self.cat_ratio(*a).total_cmp(&self.cat_ratio(*b))).filter(|c| self.cat_ratio(*c) < 1.0);
                if let Some(w) = weakest {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Ponto mais fraco: {} ({:.0}%)", w.short(), self.cat_ratio(w) * 100.0)).strong().color(t.warning));
                        if ui::primary_button(ui, &t, &format!("Corrigir {}", w.short()), true).clicked() {
                            goto_cat = Some(w);
                        }
                    });
                }
                for cat in DASH_CATS {
                    let list: Vec<&'static Tweak> = TWEAKS.iter().filter(|tw| tw.cat == cat && tw.kind == Kind::Perf && crate::profile::visible(tw)).collect();
                    let pending = list.iter().filter(|tw| matches!(st.get(tw.id), Some(Status::NotApplied) | Some(Status::Partial) | Some(Status::NeedsAdmin))).count();
                    let ratio = self.cat_ratio(cat);
                    ui.horizontal(|ui| {
                        ui.set_width(ui.available_width());
                        ui.add_sized([120.0, 18.0], egui::Label::new(RichText::new(cat.short()).color(t.text)));
                        let (rect, _) = ui.allocate_exact_size(Vec2::new(110.0, 8.0), egui::Sense::hover());
                        ui::rect_bar(ui, rect, &t, ratio, t.band_color((ratio * 100.0) as u32));
                        ui.label(RichText::new(format!("{:.0}%", ratio * 100.0)).family(t.num_family()).color(t.text2));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if pending > 0 {
                                if ui.small_button(format!("Corrigir ({})", pending)).clicked() {
                                    goto_cat = Some(cat);
                                }
                            } else {
                                ui.label(RichText::new("ok").color(t.success));
                            }
                        });
                    });
                }
                ui.label(RichText::new("Cada categoria vale pelo peso dos ajustes dela: seguro = 3, risco médio = 2, risco alto = 1.").size(11.5).color(t.text3));
            });
        });
        match act {
            Some(GapAction::Tweak(tw)) if tw.risk == Risk::Low => self.set_tweak(tw, true, ctx),
            Some(GapAction::Tweak(tw)) => {
                self.ps.search = tw.title.to_string();
                self.ps.filter = 0;
                self.page = Page::Tweaks;
            }
            Some(GapAction::FreeMemory) => self.free_memory(ctx),
            Some(GapAction::Cleanup) => {
                self.ps.cleanup_tab = 0;
                self.page = Page::Cleanup;
            }
            Some(GapAction::Startup) => {
                self.ps.apps_tab = 1;
                self.page = Page::Apps;
            }
            None => {}
        }
        if let Some(cat) = goto_cat {
            self.goto_category(cat);
        }
    }

    /// Aviso de versão nova no topo do Dashboard.
    pub fn update_banner(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let Some(rel) = self.update_avail.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() else { return };
        let busy = self.running("update");
        let mut install = false;
        let mut skip = false;
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("⬆ Nova versão {} disponível", rel.version)).size(16.0).strong().color(t.primary));
                ui.label(RichText::new(format!("(você tem a {})", crate::update::VERSION)).color(t.text3));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui::ghost_button(ui, &t, "Agora não", !busy).clicked() {
                        skip = true;
                    }
                    if ui::primary_button(ui, &t, if busy { "Baixando…" } else { "Atualizar agora" }, !busy).clicked() {
                        install = true;
                    }
                });
            });
            self.show_job_result(ui, "update");
        });
        ui.add_space(8.0);
        if skip {
            *self.update_avail.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = None;
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.skip_version = Some(rel.version.clone());
            s.save();
        }
        if install {
            let (quit, hwnd) = (self.quitting.clone(), self.hwnd.clone());
            self.spawn("update", ctx, move |_| {
                crate::update::download_and_run(&rel)?;
                // o instalador fecha o app, atualiza e abre a versão nova
                quit.store(true, std::sync::atomic::Ordering::Relaxed);
                crate::instance::close_window(&hwnd);
                Ok("Instalando a versão nova…".into())
            });
        }
    }

    /// Configurações: bandeja e atualizações automáticas.
    pub fn tray_update_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let mut to_tray = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).tray_on_close.unwrap_or(true);
        let msg = self.update_msg.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        // Fixo no build: um repositório trocável por configuração permitiria instalar
        // qualquer programa com o nível de administrador do app.
        let built_in = crate::update::repo().unwrap_or_default();
        let mut save = false;
        let mut check = false;
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Bandeja e atualizações");
            ui.horizontal(|ui| {
                if ui::toggle(ui, &t, "Ao fechar, manter na bandeja", to_tray, false).clicked() {
                    to_tray = !to_tray;
                    save = true;
                }
                ui.vertical(|ui| {
                    ui.label(RichText::new("Ao fechar, manter na bandeja").strong());
                    ui.label(
                        RichText::new("O PulsoPC fica perto do relógio (Game Boost e liberação automática continuam). Os gráficos ao vivo param enquanto ele está escondido ou minimizado. Para sair de vez: botão direito no ícone > Sair.")
                            .size(12.5)
                            .color(t.text2),
                    );
                });
            });
            ui.add_space(8.0);
            ui.label(RichText::new(format!("Versão instalada: {}", crate::update::VERSION)).strong());
            ui.label(
                RichText::new("O app confere uma vez por dia se há versão nova na página de versões do GitHub e oferece atualizar com um clique.")
                    .size(12.5)
                    .color(t.text2),
            );
            ui.horizontal(|ui| {
                let origin = if built_in.is_empty() { "não configurado neste build".to_string() } else { format!("github.com/{}", built_in) };
                ui.label(RichText::new(format!("Versões oficiais: {}", origin)).color(t.text2));
                if ui::ghost_button(ui, &t, "Verificar agora", !built_in.is_empty()).clicked() {
                    check = true;
                }
            });
            if !msg.is_empty() {
                ui.label(RichText::new(&msg).size(12.5).color(t.text3));
            }
        });
        if save {
            let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            s.tray_on_close = Some(to_tray);
            s.save();
        }
        if check {
            self.check_updates(ctx, true);
        }
    }

    /// Perfil ativo (Bateria só vale em notebook).
    pub fn profile(&self) -> crate::profile::Profile {
        let p = crate::profile::Profile::from_key(self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).profile.as_deref());
        if p == crate::profile::Profile::Battery && !crate::profile::hw().notebook {
            crate::profile::Profile::Balanced
        } else {
            p
        }
    }

    pub fn set_profile(&mut self, p: crate::profile::Profile) {
        let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        s.profile = Some(p.key().to_string());
        s.log(format!("Perfil do Otimizar tudo: {}", p.label()), None);
        s.save();
    }

    /// Abre o FPS Boost já filtrado na categoria, mostrando só o que falta.
    pub fn goto_category(&mut self, cat: Cat) {
        self.ps.search.clear();
        self.ps.cat = Some(cat);
        self.ps.filter = 2;
        self.page = Page::Tweaks;
    }
}

// -------------------------------------------------------------------- confirmação de ações sem volta

/// Ações que apagam ou removem algo de vez.
#[derive(Clone, PartialEq)]
pub enum Pending {
    Cleanup,
    EmptyDirs,
    Debloat,
    Ghosts(Vec<String>),
    /// "Otimizar tudo" no perfil Jogos em notebook (aviso de bateria e temperatura).
    QuickGaming,
    /// Ligar um ajuste de risco médio ou alto (id do ajuste).
    RiskyTweak(&'static str),
    /// Encerrar processos: (pid, nome no momento do clique). Só encerra se o nome ainda bater.
    Kill(Vec<(u32, String)>),
    /// Desfazer todos os ajustes, o plano de energia e o DNS.
    UndoAll,
    /// Apagar temporários com mais de 24 h (ação rápida do Dashboard).
    CleanTemp,
    /// Remover versões antigas de drivers (nomes oemNN.inf).
    OldDrivers(Vec<String>),
    /// Apagar a pasta Windows.old (instalação anterior).
    WindowsOld,
}

impl Pending {
    /// Pedidos que só avisam (não apagam nada): sem "Simular primeiro".
    fn is_warning(&self) -> bool {
        matches!(self, Pending::QuickGaming | Pending::RiskyTweak(_) | Pending::Kill(_) | Pending::UndoAll | Pending::CleanTemp | Pending::OldDrivers(_) | Pending::WindowsOld)
    }
}

pub struct ConfirmDlg {
    pub pending: Pending,
    pub title: String,
    pub intro: String,
    pub items: Vec<String>,
    pub sim: crate::app::Shared<Option<Vec<String>>>,
    pub sim_started: bool,
}

impl App {
    /// Abre a janela de confirmação com a lista do que será apagado ou removido.
    pub fn ask_confirm(&mut self, pending: Pending) {
        let (title, intro, items): (&str, &str, Vec<String>) = match &pending {
            Pending::Cleanup => {
                let sizes = self.ps.clean_sizes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().unwrap_or_default();
                let items = crate::pages_data::clean_targets()
                    .iter()
                    .enumerate()
                    .filter(|(i, _)| self.ps.clean_sel.get(*i).copied().unwrap_or(false))
                    .map(|(i, tg)| {
                        let place = if tg.recycle { "Lixeira".to_string() } else { tg.paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("  ·  ") };
                        format!("{} — {}\n    {}", tg.name, sys::fmt_bytes(sizes.get(i).copied().unwrap_or(0)), place)
                    })
                    .collect();
                ("Apagar estes arquivos?", "A limpeza apaga os arquivos de vez: eles não vão para a Lixeira e não dá para desfazer. Arquivos em uso são pulados.", items)
            }
            Pending::EmptyDirs => {
                let found = self.ps.empty_found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().unwrap_or_default();
                let mut items: Vec<String> = found.iter().take(300).map(|p| p.display().to_string()).collect();
                if found.len() > 300 {
                    items.push(format!("… e mais {} pastas", found.len() - 300));
                }
                ("Apagar estas pastas vazias?", "As pastas são apagadas de vez. Só pastas sem nenhum arquivo dentro são apagadas.", items)
            }
            Pending::Debloat => {
                let items = crate::sys::BLOAT
                    .iter()
                    .filter(|b| self.ps.bloat_sel.contains(b.package))
                    .map(|b| format!("{}   ({})", b.name, b.package))
                    .collect();
                ("Remover estes apps?", "Os apps são desinstalados deste usuário e das contas novas. Para tê-los de volta é preciso reinstalar pela Microsoft Store.", items)
            }
            Pending::QuickGaming => (
                "Otimizar no perfil Jogos?",
                "Neste notebook o perfil Jogos tira a economia de energia: a bateria dura menos e o PC esquenta mais. Use na tomada. Para voltar, troque o perfil e desfaça pelo Histórico.",
                crate::tweaks::TWEAKS
                    .iter()
                    .filter(|t| crate::profile::is_energy(t) && crate::profile::visible(t) && t.risk == crate::tweaks::Risk::Low)
                    .map(|t| t.title.to_string())
                    .chain(std::iter::once("Plano de energia Alto desempenho".to_string()))
                    .collect(),
            ),
            Pending::RiskyTweak(id) => {
                let tw = crate::tweaks::find(id);
                let title = tw.map(|t| t.title).unwrap_or(id);
                let risk = tw.map(|t| t.risk.label()).unwrap_or("Risco");
                let mut items = vec![format!("{} — {}", title, risk)];
                if let Some(t) = tw {
                    items.push(t.desc.to_string());
                    if let Some(r) = t.restart.label() {
                        items.push(r.to_string());
                    }
                }
                items.push("Dá para desfazer pelo mesmo interruptor ou pelo Histórico.".to_string());
                ("Ligar um ajuste arriscado?", "Este ajuste pode diminuir a segurança ou a estabilidade do Windows. Só ligue se souber por que precisa dele.", items)
            }
            Pending::Kill(procs) => {
                let mut names: Vec<String> = Vec::new();
                for (_, n) in procs {
                    if !names.contains(n) {
                        names.push(n.clone());
                    }
                }
                let items = names.iter().map(|n| format!("{}  ×{}", n, procs.iter().filter(|p| &p.1 == n).count())).collect();
                ("Encerrar estes processos?", "O programa fecha na hora: o que não estiver salvo nele é perdido.", items)
            }
            Pending::UndoAll => {
                let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                let mut items: Vec<String> = s.backups.keys().map(|id| crate::tweaks::find(id).map(|t| t.title.to_string()).unwrap_or_else(|| id.clone())).collect();
                items.sort();
                if s.prev_power_plan.is_some() {
                    items.push("Plano de energia de antes".into());
                }
                if s.dns_backup.is_some() {
                    items.push("DNS de antes".into());
                }
                ("Desfazer tudo?", "Todos os ajustes voltam ao que eram antes. Depois, para tê-los de novo, é preciso aplicar cada um outra vez.", items)
            }
            Pending::CleanTemp => (
                "Apagar arquivos temporários?",
                "Os temporários com mais de 24 h são apagados de vez: não vão para a Lixeira e não dá para desfazer. Arquivos em uso são pulados.",
                {
                    let mut v = vec![std::env::temp_dir().display().to_string()];
                    if self.admin {
                        v.push(sys::env_path("SystemRoot").join("Temp").display().to_string());
                    }
                    v
                },
            ),
            Pending::OldDrivers(infs) => {
                let list = match self.ps.old_drivers.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
                    Some(Ok(v)) => v,
                    _ => vec![],
                };
                let items = infs
                    .iter()
                    .map(|i| list.iter().find(|d| &d.inf == i).map(|d| format!("{} — {} {} ({})  [{}]", d.class, d.provider, d.version, d.date, d.inf)).unwrap_or_else(|| i.clone()))
                    .collect();
                ("Remover estes drivers antigos?", "Só saem versões antigas guardadas; a versão que o aparelho usa agora fica. Se algum estiver em uso, o Windows recusa e ele é pulado.", items)
            }
            Pending::WindowsOld => (
                "Apagar o Windows.old?",
                "Depois disso não dá mais para voltar à versão anterior do Windows pelas Configurações. Seus arquivos atuais não são afetados.",
                vec![sys::windows_old().display().to_string()],
            ),
            Pending::Ghosts(ids) => {
                let ghosts = match self.ps.ghosts.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() {
                    Some(Ok(g)) => g,
                    _ => vec![],
                };
                let items = ids
                    .iter()
                    .map(|id| ghosts.iter().find(|g| &g.instance == id).map(|g| format!("{} ({})", g.name, g.class)).unwrap_or_else(|| id.clone()))
                    .collect();
                ("Remover estes dispositivos?", "Os registros dos aparelhos desconectados saem do Gerenciador de Dispositivos. Se você reconectar um deles, o Windows instala de novo.", items)
            }
        };
        self.ps.confirm = Some(ConfirmDlg { pending, title: title.into(), intro: intro.into(), items, sim: crate::app::shared(None), sim_started: false });
    }

    pub fn take_confirmed(&mut self, p: &Pending) -> bool {
        if self.ps.confirmed.as_ref() == Some(p) {
            self.ps.confirmed = None;
            true
        } else {
            false
        }
    }

    /// Reiniciar agora (com 30 s de aviso) ou agendar para uma hora escolhida; dá para cancelar.
    pub fn reboot_controls(&mut self, ui: &mut egui::Ui) {
        let t = self.theme;
        ui.horizontal_wrapped(|ui| {
            if let Some(at) = self.ps.reboot_at.clone() {
                ui.label(RichText::new(format!("Reinício agendado: {}", at)).color(t.text2));
                if ui::ghost_button(ui, &t, "Cancelar reinício", true).clicked() {
                    match sys::cancel_reboot() {
                        Ok(_) => {
                            self.ps.reboot_at = None;
                            self.toast("Reinício cancelado.", true);
                        }
                        Err(e) => self.toast(crate::explain::failure(&e), false),
                    }
                }
                return;
            }
            if ui::ghost_button(ui, &t, "Reiniciar agora", true).on_hover_text("O Windows avisa e reinicia em 30 segundos").clicked() {
                match sys::schedule_reboot(30) {
                    Ok(_) => self.ps.reboot_at = Some("em 30 segundos".into()),
                    Err(e) => self.toast(crate::explain::failure(&e), false),
                }
            }
            ui.label(RichText::new("ou às").color(t.text2));
            egui::ComboBox::from_id_salt("reboot_hour").width(70.0).selected_text(format!("{:02}:00", self.ps.reboot_hour)).show_ui(ui, |ui| {
                for h in 0..24u8 {
                    ui.selectable_value(&mut self.ps.reboot_hour, h, format!("{:02}:00", h));
                }
            });
            if ui::ghost_button(ui, &t, "Agendar", true).clicked() {
                let h = self.ps.reboot_hour;
                match sys::schedule_reboot(sys::secs_until_hour(h)) {
                    Ok(_) => {
                        self.ps.reboot_at = Some(format!("às {:02}:00", h));
                        self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).log(format!("Reinício agendado para {:02}:00", h), None);
                    }
                    Err(e) => self.toast(crate::explain::failure(&e), false),
                }
            }
        });
    }

    pub fn take_confirmed_drivers(&mut self) -> Option<Vec<String>> {
        if let Some(Pending::OldDrivers(v)) = &self.ps.confirmed {
            let v = v.clone();
            self.ps.confirmed = None;
            Some(v)
        } else {
            None
        }
    }

    pub fn take_confirmed_ghosts(&mut self) -> Option<Vec<String>> {
        if let Some(Pending::Ghosts(v)) = &self.ps.confirmed {
            let v = v.clone();
            self.ps.confirmed = None;
            Some(v)
        } else {
            None
        }
    }

    /// Janela de confirmação (bloqueia o resto da tela até a pessoa escolher).
    pub fn confirm_window(&mut self, ctx: &egui::Context) {
        let t = self.theme;
        let Some(dlg) = self.ps.confirm.as_mut() else { return };
        let mut answer: Option<bool> = None;
        let mut simulate = false;
        let sim = dlg.sim.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let frame = egui::Frame::default()
            .fill(if t.cyber_mode() { egui::Color32::from_rgb(12, 12, 26) } else { t.surface })
            .stroke(egui::Stroke::new(1.0f32, t.danger.gamma_multiply(0.7)))
            .corner_radius(t.r(14))
            .inner_margin(egui::Margin::same(22));
        let modal = egui::Modal::new(egui::Id::new("confirm_modal")).frame(frame).show(ctx, |ui| {
            ui.set_width(640.0);
            ui.label(RichText::new(format!("⚠ {}", dlg.title)).size(20.0).strong().color(t.danger));
            ui.label(RichText::new(&dlg.intro).color(t.text2));
            ui.add_space(6.0);
            ui.label(RichText::new(format!("{} item(ns):", dlg.items.len())).strong());
            egui::ScrollArea::vertical().id_salt("confirm_items").max_height(180.0).show(ui, |ui| {
                for it in &dlg.items {
                    ui.label(RichText::new(it).size(12.5).color(t.text));
                }
            });
            ui.add_space(6.0);
            match &sim {
                None if dlg.sim_started => {
                    ui.horizontal(|ui| {
                        ui.add(egui::Spinner::new());
                        ui.label(RichText::new("Simulando: nada é apagado…").color(t.text2));
                    });
                }
                None if dlg.pending.is_warning() => {}
                None => {
                    if ui::ghost_button(ui, &t, "Simular primeiro (não apaga nada)", true).clicked() {
                        simulate = true;
                    }
                }
                Some(lines) => {
                    ui.label(RichText::new("Resultado da simulação (nada foi apagado):").strong().color(t.primary));
                    egui::ScrollArea::vertical().id_salt("confirm_sim").max_height(200.0).show(ui, |ui| {
                        for l in lines {
                            ui.label(RichText::new(l).size(12.0).family(egui::FontFamily::Monospace).color(t.text2));
                        }
                    });
                }
            }
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                let ok_label = match dlg.pending {
                    Pending::QuickGaming => "Continuar no perfil Jogos",
                    Pending::RiskyTweak(_) => "Ligar mesmo assim",
                    Pending::Kill(_) => "Encerrar",
                    Pending::UndoAll => "Desfazer tudo",
                    _ => "Confirmar — não tem volta",
                };
                if ui::danger_button(ui, &t, ok_label, true).clicked() {
                    answer = Some(true);
                }
                if ui::ghost_button(ui, &t, "Cancelar", true).clicked() {
                    answer = Some(false);
                }
            });
        });
        // Esc ou clique fora da janela = Cancelar (nunca confirma).
        if answer.is_none() && modal.should_close() {
            answer = Some(false);
        }
        if simulate {
            dlg.sim_started = true;
            let out = dlg.sim.clone();
            let pending = dlg.pending.clone();
            let sel = self.ps.clean_sel.clone();
            let bloat: Vec<&'static str> = self.ps.bloat_sel.iter().copied().collect();
            let dirs = self.ps.empty_found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone().unwrap_or_default();
            let c = ctx.clone();
            std::thread::spawn(move || {
                let lines = simulate_pending(&pending, &sel, &bloat, &dirs);
                *out.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(lines);
                c.request_repaint();
            });
        }
        match answer {
            Some(true) => {
                match self.ps.confirm.take().map(|d| d.pending) {
                    // Ajuste arriscado: liga na hora, não precisa passar por uma página.
                    Some(Pending::RiskyTweak(id)) => {
                        if let Some(t) = crate::tweaks::find(id) {
                            self.set_tweak(t, true, ctx);
                        }
                    }
                    Some(Pending::Kill(procs)) => self.kill_now(&procs),
                    Some(Pending::UndoAll) => self.undo_all_now(ctx),
                    Some(Pending::CleanTemp) => self.clean_temp_now(ctx),
                    p => self.ps.confirmed = p,
                }
            }
            Some(false) => self.ps.confirm = None,
            None => {}
        }
    }
}

impl App {
    /// Encerra os processos confirmados, pulando os que já fecharam ou cujo PID agora é de
    /// outro programa.
    fn kill_now(&mut self, procs: &[(u32, String)]) {
        let mut n = 0;
        for (pid, name) in procs {
            if let Some(p) = self.sys.process(sysinfo::Pid::from_u32(*pid)) {
                if p.name().to_string_lossy() == name.as_str() && p.kill() {
                    n += 1;
                }
            }
        }
        if n > 0 {
            self.toast(format!("{} processo(s) encerrado(s).", n), true);
        } else {
            self.toast("Não foi possível encerrar (já fechou ou precisa de administrador?).", false);
        }
    }

    /// Desfaz ajustes, plano de energia e DNS de uma vez, em segundo plano.
    fn undo_all_now(&mut self, ctx: &egui::Context) {
        if self.running("undo-all") {
            return;
        }
        let ids: Vec<String> = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).backups.keys().cloned().collect();
        let list: Vec<&'static crate::tweaks::Tweak> = ids.iter().filter_map(|id| crate::tweaks::find(id)).collect();
        let (store, status) = (self.store.clone(), self.status.clone());
        self.spawn("undo-all", ctx, move |_job| {
            let _work = crate::engine::work_lock();
            let (n, errs) = crate::engine::undo_all(&store);
            for tw in list {
                let st = crate::engine::status(tw);
                status.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(tw.id, st);
            }
            if errs.is_empty() {
                Ok(format!("{} ajuste(s) desfeito(s).", n))
            } else {
                Err(format!("{} desfeito(s). Não deu para desfazer: {}", n, errs.join("; ")))
            }
        });
    }

    /// Apaga temporários com mais de 24 h (do usuário e, como administrador, do Windows).
    fn clean_temp_now(&mut self, ctx: &egui::Context) {
        if self.running("clean") {
            return;
        }
        let admin = self.admin;
        self.spawn("clean", ctx, move |_| {
            let mut f = sys::clear_dir_older(&std::env::temp_dir(), Some(sys::TEMP_MIN_AGE));
            if admin {
                f += sys::clear_dir_older(&sys::env_path("SystemRoot").join("Temp"), Some(sys::TEMP_MIN_AGE));
            }
            Ok(format!("{} de temporários com mais de 24 h removidos", sys::fmt_bytes(f)))
        })
    }
}

/// Simulação: lista exatamente o que seria apagado ou removido, sem apagar nada.
fn simulate_pending(p: &Pending, sel: &[bool], bloat: &[&'static str], dirs: &[std::path::PathBuf]) -> Vec<String> {
    let mut out = Vec::new();
    match p {
        Pending::Cleanup => {
            let mut total_files = 0u64;
            let mut total_bytes = 0u64;
            for (i, tg) in crate::pages_data::clean_targets().iter().enumerate() {
                if !sel.get(i).copied().unwrap_or(false) {
                    continue;
                }
                if tg.recycle {
                    let names = sys::ps("(New-Object -ComObject Shell.Application).NameSpace(10).Items() | Select-Object -First 30 | ForEach-Object { $_.Name }").unwrap_or_default();
                    out.push(format!("[{}]", tg.name));
                    for n in names.lines().filter(|l| !l.trim().is_empty()) {
                        out.push(format!("  {}", n.trim()));
                    }
                    continue;
                }
                let mut files = Vec::new();
                for root in &tg.paths {
                    let mut stack = vec![root.clone()];
                    while let Some(d) = stack.pop() {
                        let Ok(rd) = std::fs::read_dir(&d) else { continue };
                        for e in rd.flatten() {
                            let Ok(ft) = e.file_type() else { continue };
                            if ft.is_symlink() {
                                continue;
                            }
                            if ft.is_dir() {
                                stack.push(e.path());
                            } else {
                                files.push((e.path(), e.metadata().map(|m| m.len()).unwrap_or(0)));
                            }
                        }
                    }
                }
                let bytes: u64 = files.iter().map(|f| f.1).sum();
                total_files += files.len() as u64;
                total_bytes += bytes;
                out.push(format!("[{}] {} arquivos, {}", tg.name, files.len(), sys::fmt_bytes(bytes)));
                files.sort_by_key(|x| std::cmp::Reverse(x.1));
                for (f, sz) in files.iter().take(25) {
                    out.push(format!("  {}  ({})", f.display(), sys::fmt_bytes(*sz)));
                }
                if files.len() > 25 {
                    out.push(format!("  … e mais {} arquivos", files.len() - 25));
                }
            }
            out.insert(0, format!("Total: {} arquivos, {} (os maiores aparecem primeiro)", total_files, sys::fmt_bytes(total_bytes)));
        }
        Pending::EmptyDirs => {
            let still = dirs.iter().filter(|d| std::fs::read_dir(d).map(|mut r| r.next().is_none()).unwrap_or(false)).count();
            out.push(format!("{} de {} pastas continuam vazias e seriam apagadas.", still, dirs.len()));
            for d in dirs.iter().take(200) {
                out.push(format!("  {}", d.display()));
            }
        }
        Pending::Debloat => {
            for b in bloat {
                let full = sys::ps(&format!("Get-AppxPackage -Name '{}' | ForEach-Object {{ $_.PackageFullName }}", b)).unwrap_or_default();
                let prov = sys::ps(&format!(
                    "Get-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Where-Object {{ $_.DisplayName -eq '{}' }} | ForEach-Object {{ $_.PackageName }}",
                    b
                ))
                .unwrap_or_default();
                if full.trim().is_empty() {
                    out.push(format!("{}: não encontrado (nada a remover)", b));
                } else {
                    for l in full.lines().filter(|l| !l.trim().is_empty()) {
                        out.push(format!("Removeria: {}", l.trim()));
                    }
                }
                for l in prov.lines().filter(|l| !l.trim().is_empty()) {
                    out.push(format!("  e para contas novas: {}", l.trim()));
                }
            }
        }
        Pending::QuickGaming | Pending::RiskyTweak(_) | Pending::Kill(_) | Pending::UndoAll | Pending::CleanTemp | Pending::OldDrivers(_) | Pending::WindowsOld => {}
        Pending::Ghosts(ids) => {
            for id in ids {
                out.push(format!("pnputil /remove-device \"{}\"", id));
            }
        }
    }
    out
}
