//! As páginas do app (parte 5: recursos da v1.4).
//! Rede (ping, bufferbloat, Wi-Fi, apps na rede, reset e QoS), saúde do hardware,
//! componentes de jogos e apps úteis, e cópia/importação da configuração.

use crate::app::{shared, App, Shared};
use crate::egui::{self, RichText};
use crate::hwmon::{BatteryInfo, DiskHealth, DriverAge, Temps};
use crate::net2::{PingStats, WifiInfo};
use crate::runtimes::Runtime;
use crate::ui;
use std::sync::Mutex;

/// Estado das telas novas (fica dentro de `PageState`).
pub struct V14State {
    pub ping: Shared<Option<PingStats>>,
    pub bloat: Shared<Option<(PingStats, PingStats, char)>>,
    pub wifi: Shared<Option<Option<WifiInfo>>>,
    pub net_apps: Shared<Option<Vec<(String, u32)>>>,
    pub reset_armed: bool,
    pub qos_exe: String,
    pub temps: Shared<Option<Temps>>,
    pub disks: Shared<Option<Vec<DiskHealth>>>,
    pub battery: Shared<Option<Option<BatteryInfo>>>,
    pub drivers: Shared<Option<Vec<DriverAge>>>,
    pub runtimes: Shared<Option<Vec<Runtime>>>,
    pub apps_installed: Shared<Option<Vec<String>>>,
    pub gpu_action: Shared<Option<Option<(String, String)>>>,
    pub winget: Shared<Option<bool>>,
    pub import: Option<crate::backup::ImportedSettings>,
}

impl V14State {
    pub fn new() -> Self {
        V14State {
            ping: shared(None),
            bloat: shared(None),
            wifi: shared(None),
            net_apps: shared(None),
            reset_armed: false,
            qos_exe: String::new(),
            temps: shared(None),
            disks: shared(None),
            battery: shared(None),
            drivers: shared(None),
            runtimes: shared(None),
            apps_installed: shared(None),
            gpu_action: shared(None),
            winget: shared(None),
            import: None,
        }
    }
}

/// Aviso do modo seguro para mostrar quando a janela já estiver de pé.
static NOTICE: Mutex<Option<String>> = Mutex::new(None);

pub fn take_notice() -> Option<String> {
    NOTICE.lock().unwrap_or_else(std::sync::PoisonError::into_inner).take()
}

/// Na abertura: confere o modo seguro e corta o Histórico em 90 dias (em segundo plano).
pub fn on_start(store: Shared<crate::engine::Store>, ctx: egui::Context) {
    std::thread::spawn(move || {
        {
            let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = s.history.len();
            crate::backup::prune_history(&mut s, 90);
            if s.history.len() != before {
                s.save();
            }
        }
        if let Some(m) = crate::backup::check_on_start(&store) {
            *NOTICE.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(m);
            ctx.request_repaint();
        }
    });
}

fn get<T: Clone>(s: &Shared<T>) -> T {
    s.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
}

fn put<T>(s: &Shared<T>, v: T) {
    *s.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = v;
}

/// Roda `f` em segundo plano e guarda o resultado em `slot`.
fn load<T: Send + 'static>(slot: &Shared<Option<T>>, ctx: &egui::Context, f: impl FnOnce() -> T + Send + 'static) {
    put(slot, None);
    let (slot, c) = (slot.clone(), ctx.clone());
    std::thread::spawn(move || {
        let v = f();
        put(&slot, Some(v));
        c.request_repaint();
    });
}

/// Abre uma página oficial no navegador padrão (só https).
fn open_https(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new("explorer").arg(url).spawn();
    }
}

fn ms(v: f32) -> String {
    format!("{:.0} ms", v)
}

fn grade_color(t: &ui::Theme, g: char) -> egui::Color32 {
    match g {
        'A' | 'B' => t.success,
        'C' => t.warning,
        _ => t.danger,
    }
}

impl App {
    // ================================================================ Rede
    pub fn network_tools(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("wifi") {
            load(&self.ps.v14.wifi, ctx, crate::net2::wifi);
            load(&self.ps.v14.net_apps, ctx, crate::net2::apps_on_network);
        }
        let ping = get(&self.ps.v14.ping);
        let bloat = get(&self.ps.v14.bloat);
        let wifi = get(&self.ps.v14.wifi);
        let apps = get(&self.ps.v14.net_apps);
        let (ping_busy, bloat_busy, reset_busy, qos_busy) = (self.running("ping"), self.running("bloat"), self.running("netreset"), self.running("qos"));
        let admin = self.admin;
        let (mut do_ping, mut do_bloat, mut do_apps, mut do_reset, mut qos) = (false, false, false, false, None::<bool>);
        let mut reset_armed = self.ps.v14.reset_armed;

        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui::section_title(ui, &t, "Qualidade da conexão");
                ui.label(RichText::new("Ping e jitter medem a estabilidade. O bufferbloat mostra se o ping sobe quando a internet está ocupada (o motivo de travadas quando alguém baixa algo).").size(12.5).color(t.text2));
                ui.add_space(4.0);
                if let Some(p) = &ping {
                    let col = if p.loss_pct > 2.0 || p.jitter_ms > 15.0 { t.warning } else { t.success };
                    ui.label(RichText::new(format!("Ping {} · jitter {} · perda {:.0}%", ms(p.avg_ms), ms(p.jitter_ms), p.loss_pct)).strong().color(col));
                    ui.label(RichText::new(format!("Menor {} · maior {} · {} medições", ms(p.min_ms), ms(p.max_ms), p.samples)).size(12.0).color(t.text3));
                }
                if let Some((idle, load, g)) = &bloat {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Nota {}", g)).size(18.0).strong().color(grade_color(&t, *g)));
                        ui.label(RichText::new(format!("parado {} → ocupado {} (+{})", ms(idle.avg_ms), ms(load.avg_ms), ms((load.avg_ms - idle.avg_ms).max(0.0)))).color(t.text2));
                    });
                    if matches!(g, 'C' | 'D' | 'E' | 'F') {
                        ui.label(RichText::new("Dica: ative o SQM / QoS no roteador ou jogue no cabo.").size(12.0).color(t.text2));
                    }
                }
                self.show_job_result(ui, "bloat");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if ui::primary_button(ui, &t, if ping_busy { "Medindo…" } else { "Testar ping" }, !ping_busy && !bloat_busy).clicked() {
                        do_ping = true;
                    }
                    if ui::ghost_button(ui, &t, if bloat_busy { "Testando (~15 s)…" } else { "Teste de bufferbloat" }, !ping_busy && !bloat_busy)
                        .on_hover_text("Baixa um arquivo grande por ~10 s (até ~100 MB de franquia) e mede o ping enquanto isso.")
                        .clicked()
                    {
                        do_bloat = true;
                    }
                });
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "Wi-Fi");
                match &wifi {
                    None => {
                        ui.label(RichText::new("Lendo…").color(t.text3));
                    }
                    Some(None) => {
                        ui.label(RichText::new("Sem Wi-Fi conectado (cabo ou Wi-Fi desligado).").color(t.text2));
                    }
                    Some(Some(w)) => {
                        let col = if w.signal_pct >= 70 { t.success } else if w.signal_pct >= 45 { t.warning } else { t.danger };
                        ui.label(RichText::new(format!("{} · sinal {}%", w.ssid, w.signal_pct)).strong().color(col));
                        let mut extra = Vec::new();
                        if !w.band.is_empty() {
                            extra.push(w.band.clone());
                        }
                        if let Some(ch) = w.channel {
                            extra.push(format!("canal {}", ch));
                        }
                        if let Some(r) = w.rx_mbps {
                            extra.push(format!("recebe {:.0} Mbps", r));
                        }
                        if let Some(tx) = w.tx_mbps {
                            extra.push(format!("envia {:.0} Mbps", tx));
                        }
                        ui.label(RichText::new(extra.join(" · ")).size(12.5).color(t.text2));
                        if w.signal_pct < 60 {
                            ui.label(RichText::new("Sinal fraco: para jogar, chegue perto do roteador, use 5 GHz ou o cabo.").size(12.0).color(t.warning));
                        } else if w.band.starts_with('2') {
                            ui.label(RichText::new("Você está em 2,4 GHz. Se o roteador tiver 5 GHz, o ping costuma ser menor e mais estável.").size(12.0).color(t.text2));
                        }
                    }
                }
            });
        });

        ui.add_space(8.0);
        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    ui::section_title(ui, &t, "Apps usando a rede");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::row_button(ui, &t, "Atualizar", t.text2, apps.is_some()).clicked() {
                            do_apps = true;
                        }
                    });
                });
                match &apps {
                    None => {
                        ui.label(RichText::new("Lendo conexões…").color(t.text3));
                    }
                    Some(v) if v.is_empty() => {
                        ui.label(RichText::new("Nenhuma conexão ativa encontrada.").color(t.text2));
                    }
                    Some(v) => {
                        for (name, n) in v.iter().take(10) {
                            ui.horizontal(|ui| {
                                ui.set_width(ui.available_width());
                                ui.label(name);
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    ui.label(RichText::new(format!("{} conex{}", n, if *n == 1 { "ão" } else { "ões" })).color(t.text2));
                                });
                            });
                        }
                        ui.label(RichText::new("Conta conexões abertas, não o volume de dados.").size(11.5).color(t.text3));
                    }
                }
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "Consertar a rede");
                ui.label(RichText::new("Limpa o DNS e refaz o Winsock e o TCP/IP. Resolve \"conectado sem internet\". IP e DNS fixos voltam para automático e precisa reiniciar.").size(12.5).color(t.text2));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    if !reset_armed {
                        if ui::danger_button(ui, &t, if reset_busy { "Resetando…" } else { "Resetar a rede" }, admin && !reset_busy)
                            .on_disabled_hover_text("Precisa do PulsoPC como administrador.")
                            .clicked()
                        {
                            reset_armed = true;
                        }
                    } else {
                        if ui::danger_button(ui, &t, "Confirmar o reset", true).clicked() {
                            do_reset = true;
                            reset_armed = false;
                        }
                        if ui::ghost_button(ui, &t, "Cancelar", true).clicked() {
                            reset_armed = false;
                        }
                    }
                });
                self.show_job_result(ui, "netreset");
                ui.add_space(8.0);
                ui::section_title(ui, &t, "Prioridade de rede para um jogo (QoS)");
                ui.label(RichText::new("Marca o tráfego do jogo como prioritário. Só ajuda se o roteador respeitar a marcação (a maioria das redes de casa ignora). Não acelera a internet.").size(12.5).color(t.text2));
                // horizontal_wrapped: campo e botões quebram linha na coluna estreita (a linha larga estourava o cartão).
                ui.horizontal_wrapped(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut self.ps.v14.qos_exe).hint_text("ex.: cs2.exe").desired_width(180.0));
                    let ok = admin && !qos_busy && !self.ps.v14.qos_exe.trim().is_empty();
                    if ui::row_button(ui, &t, "Ligar", t.primary, ok).on_disabled_hover_text("Digite o .exe e abra como administrador.").clicked() {
                        qos = Some(true);
                    }
                    if ui::row_button(ui, &t, "Desligar", t.text2, ok).clicked() {
                        qos = Some(false);
                    }
                });
                self.show_job_result(ui, "qos");
            });
        });
        self.ps.v14.reset_armed = reset_armed;

        if do_ping {
            let slot = self.ps.v14.ping.clone();
            self.spawn("ping", ctx, move |_| {
                let p = crate::net2::ping_test("1.1.1.1", 20);
                put(&slot, Some(p.clone()));
                if p.loss_pct >= 100.0 { Err("Sem resposta: confira a conexão.".into()) } else { Ok(format!("Ping médio {}", ms(p.avg_ms))) }
            });
        }
        if do_bloat {
            let slot = self.ps.v14.bloat.clone();
            self.spawn("bloat", ctx, move |_| {
                let r = crate::net2::bufferbloat_test()?;
                let g = r.2;
                put(&slot, Some(r));
                Ok(format!("Teste concluído: nota {}.", g))
            });
        }
        if do_apps {
            load(&self.ps.v14.net_apps, ctx, crate::net2::apps_on_network);
        }
        if do_reset {
            let store = self.store.clone();
            self.spawn("netreset", ctx, move |_| {
                let _w = crate::engine::work_lock();
                let m = crate::net2::reset_network()?;
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.log("Reset de rede (Winsock, TCP/IP e DNS)", None);
                s.save();
                Ok(m)
            });
        }
        if let Some(on) = qos {
            let exe = self.ps.v14.qos_exe.trim().to_lowercase();
            let store = self.store.clone();
            self.spawn("qos", ctx, move |_| {
                crate::net2::qos_for_game(&exe, on)?;
                let msg = if on { format!("Prioridade de rede ligada para {}", exe) } else { format!("Prioridade de rede desligada para {}", exe) };
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.log(msg.clone(), None);
                s.save();
                Ok(format!("{}.", msg))
            });
        }
    }

    // ================================================================ Hardware
    pub fn hardware_health(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("hwhealth") {
            load(&self.ps.v14.temps, ctx, crate::hwmon::temps);
            load(&self.ps.v14.disks, ctx, crate::hwmon::disk_health);
            load(&self.ps.v14.battery, ctx, crate::hwmon::battery);
            load(&self.ps.v14.drivers, ctx, || crate::hwmon::old_drivers_in_use(3.0));
        }
        let temps = get(&self.ps.v14.temps);
        let disks = get(&self.ps.v14.disks);
        let battery = get(&self.ps.v14.battery);
        let drivers = get(&self.ps.v14.drivers);
        let mut refresh = false;
        ui.add_space(8.0);
        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui.horizontal(|ui| {
                    ui.set_width(ui.available_width());
                    ui::section_title(ui, &t, "Temperaturas");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui::row_button(ui, &t, "Ler de novo", t.text2, temps.is_some()).clicked() {
                            refresh = true;
                        }
                    });
                });
                match &temps {
                    None => {
                        ui.label(RichText::new("Lendo sensores…").color(t.text3));
                    }
                    Some(tp) => {
                        let row = |ui: &mut egui::Ui, label: &str, v: Option<f32>, hot: f32| {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(label).color(t.text2));
                                match v {
                                    Some(c) => ui.label(RichText::new(format!("{:.0} °C", c)).strong().color(if c >= hot { t.danger } else if c >= hot - 10.0 { t.warning } else { t.success })),
                                    None => ui.label(RichText::new("não disponível").color(t.text3)),
                                };
                            });
                        };
                        row(ui, "Zona térmica da placa-mãe (perto da CPU):", tp.cpu_c, 90.0);
                        row(ui, "Placa de vídeo:", tp.gpu_c, 87.0);
                        if !tp.source.is_empty() {
                            ui.label(RichText::new(format!("Fonte: {}", tp.source)).size(11.5).color(t.text3));
                        }
                        ui.label(RichText::new("O Windows não expõe o sensor real da CPU sem um driver; para isso use o HWiNFO (em Atualizações → Apps úteis).").size(11.5).color(t.text3));
                    }
                }
                ui.add_space(8.0);
                ui::section_title(ui, &t, "Bateria");
                match &battery {
                    None => {
                        ui.label(RichText::new("Lendo…").color(t.text3));
                    }
                    Some(None) => {
                        ui.label(RichText::new("Sem bateria (PC de mesa).").color(t.text2));
                    }
                    Some(Some(b)) => {
                        let w = b.wear_pct();
                        let col = if w >= 40.0 { t.danger } else if w >= 20.0 { t.warning } else { t.success };
                        ui.label(RichText::new(format!("Desgaste {:.0}%", w)).strong().color(col));
                        let cyc = b.cycles.map(|c| format!(" · {} ciclos", c)).unwrap_or_default();
                        ui.label(RichText::new(format!("Hoje segura {:.1} Wh de {:.1} Wh de fábrica{}", b.full_mwh as f32 / 1000.0, b.design_mwh as f32 / 1000.0, cyc)).size(12.5).color(t.text2));
                    }
                }
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "Saúde dos discos");
                match &disks {
                    None => {
                        ui.label(RichText::new("Lendo SMART…").color(t.text3));
                    }
                    Some(v) if v.is_empty() => {
                        ui.label(RichText::new("O Windows não informou a saúde dos discos.").color(t.text2));
                    }
                    Some(v) => {
                        for d in v {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&d.name).strong());
                                ui::chip(ui, &d.media, t.text2, t.surface_active);
                                let (fg, bg) = match d.health.as_str() {
                                    crate::hwmon::HEALTH_OK => (t.success, t.success_subtle),
                                    crate::hwmon::HEALTH_WARN => (t.warning, t.warning_subtle),
                                    crate::hwmon::HEALTH_BAD => (t.danger, t.danger_subtle),
                                    _ => (t.text2, t.surface_active),
                                };
                                ui::chip(ui, &d.health, fg, bg);
                            });
                            let mut info = vec![crate::sys::fmt_bytes(d.size_bytes)];
                            if let Some(c) = d.temp_c {
                                info.push(format!("{:.0} °C", c));
                            }
                            if let Some(w) = d.wear_pct {
                                info.push(format!("desgaste {}%", w));
                            }
                            if let Some(h) = d.power_on_hours {
                                info.push(format!("{} h ligado", h));
                            }
                            ui.label(RichText::new(info.join(" · ")).size(12.5).color(t.text2));
                            if let Some(v) = crate::hwmon::disk_verdict(d) {
                                ui.label(RichText::new(v).size(12.5).color(t.warning));
                            }
                            ui.add_space(4.0);
                        }
                    }
                }
            });
        });
        ui.add_space(8.0);
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Drivers antigos em uso");
            match &drivers {
                None => {
                    ui.label(RichText::new("Procurando…").color(t.text3));
                }
                Some(v) if v.is_empty() => {
                    ui.label(RichText::new("✔ Nenhum driver de fabricante com mais de 3 anos.").color(t.success));
                }
                Some(v) => {
                    ui.label(RichText::new("Drivers com mais de 3 anos. Atualize pelo site do fabricante do PC ou da peça (o da placa de vídeo está em Atualizações).").size(12.5).color(t.text2));
                    ui.add_space(4.0);
                    for d in v.iter().take(10) {
                        ui.horizontal(|ui| {
                            ui.set_width(ui.available_width());
                            ui.label(&d.device);
                            ui.label(RichText::new(&d.provider).size(12.0).color(t.text3));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(RichText::new(format!("{} · {:.0} anos", d.date, d.years)).color(t.text2));
                            });
                        });
                    }
                    if v.len() > 10 {
                        ui.label(RichText::new(format!("…e mais {}.", v.len() - 10)).size(12.0).color(t.text3));
                    }
                }
            }
        });
        if refresh {
            load(&self.ps.v14.temps, ctx, crate::hwmon::temps);
        }
    }

    // ================================================================ Componentes e apps
    pub fn installs_cards(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        if self.once("runtimes") {
            load(&self.ps.v14.runtimes, ctx, crate::runtimes::detect_runtimes);
            load(&self.ps.v14.apps_installed, ctx, crate::runtimes::installed_apps_by_id);
            load(&self.ps.v14.gpu_action, ctx, crate::runtimes::gpu_driver_action);
            load(&self.ps.v14.winget, ctx, crate::runtimes::winget_available);
        }
        let rts = get(&self.ps.v14.runtimes);
        let apps = get(&self.ps.v14.apps_installed);
        let gpu = get(&self.ps.v14.gpu_action);
        let winget = get(&self.ps.v14.winget).unwrap_or(true);
        let busy = self.running("install");
        let mut install_rt: Option<Vec<&'static str>> = None;
        let mut install_app: Option<(String, String)> = None;
        let mut open: Option<String> = None;

        ui.add_space(12.0);
        ui::card(ui, &t, |ui| {
            ui.horizontal(|ui| {
                ui.set_width(ui.available_width());
                let text_w = (ui.available_width() - 260.0).max(160.0);
                ui.allocate_ui_with_layout(egui::vec2(text_w, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui::section_title(ui, &t, "Componentes para jogos");
                    ui.label(RichText::new("Visual C++, DirectX e .NET que muitos jogos pedem. Faltando, o jogo fecha sozinho ou nem abre.").size(12.5).color(t.text2));
                });
                if let Some(v) = &rts {
                    let missing: Vec<&'static str> = v.iter().filter(|r| !r.installed).map(|r| r.id).collect();
                    if !missing.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui::primary_button(ui, &t, &format!("Instalar os {} que faltam", missing.len()), !busy && winget).clicked() {
                                install_rt = Some(missing.clone());
                            }
                        });
                    }
                }
            });
            ui.add_space(4.0);
            match &rts {
                None => {
                    ui.label(RichText::new("Conferindo o que está instalado…").color(t.text3));
                }
                Some(v) => {
                    for r in v {
                        ui.horizontal(|ui| {
                            ui.set_width(ui.available_width());
                            ui.label(if r.installed { RichText::new("✔").color(t.success) } else { RichText::new("✖").color(t.warning) });
                            ui.label(r.name).on_hover_text(r.why);
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if r.installed {
                                    ui.label(RichText::new("instalado").size(12.0).color(t.text3));
                                } else if ui::row_button(ui, &t, "Instalar", t.primary, !busy && (winget || r.winget_id.is_empty())).clicked() {
                                    install_rt = Some(vec![r.id]);
                                }
                            });
                        });
                    }
                }
            }
            if !winget {
                ui.label(RichText::new("O Instalador de Aplicativos (winget) não foi encontrado: instale o \"App Installer\" pela Microsoft Store.").size(12.5).color(t.warning));
            }
        });

        ui.add_space(8.0);
        ui.columns(2, |c| {
            ui::card(&mut c[0], &t, |ui| {
                ui::section_title(ui, &t, "Driver da placa de vídeo");
                match &gpu {
                    None => {
                        ui.label(RichText::new("Identificando a placa…").color(t.text3));
                    }
                    Some(None) => {
                        ui.label(RichText::new("Placa não identificada como NVIDIA, AMD ou Intel.").color(t.text2));
                    }
                    Some(Some((label, dest))) => {
                        ui.label(RichText::new("Sempre pela fonte oficial do fabricante.").size(12.5).color(t.text2));
                        ui.add_space(4.0);
                        if dest.starts_with("https://") {
                            if ui::primary_button(ui, &t, &format!("{} ↗", label), true).on_hover_text(dest.as_str()).clicked() {
                                open = Some(dest.clone());
                            }
                        } else if ui::primary_button(ui, &t, label, !busy && winget).clicked() {
                            install_app = Some((dest.clone(), label.clone()));
                        }
                    }
                }
            });
            ui::card(&mut c[1], &t, |ui| {
                ui::section_title(ui, &t, "Apps úteis");
                ui.label(RichText::new("Gratuitos e conhecidos, instalados pelo winget.").size(12.5).color(t.text2));
                ui.add_space(4.0);
                for a in crate::runtimes::USEFUL_APPS {
                    let have = apps.as_ref().map(|v| v.iter().any(|i| i.eq_ignore_ascii_case(a.winget_id)));
                    ui.horizontal(|ui| {
                        ui.set_width(ui.available_width());
                        ui.label(a.name).on_hover_text(a.what);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match have {
                            None => {
                                ui.label(RichText::new("…").color(t.text3));
                            }
                            Some(true) => {
                                ui.label(RichText::new("instalado").size(12.0).color(t.text3));
                            }
                            Some(false) => {
                                if ui::row_button(ui, &t, "Instalar", t.primary, !busy && winget).clicked() {
                                    install_app = Some((a.winget_id.to_string(), a.name.to_string()));
                                }
                            }
                        });
                    });
                }
            });
        });
        if busy {
            if let Some(j) = self.job("install") {
                ui.label(RichText::new(format!("⏳ {}", if j.stage.is_empty() { "Instalando…" } else { &j.stage })).color(t.text2));
            }
        }
        self.show_job_result(ui, "install");

        if let Some(url) = open {
            open_https(&url);
        }
        if let Some(ids) = install_rt {
            let (store, slot, c) = (self.store.clone(), self.ps.v14.runtimes.clone(), ctx.clone());
            self.spawn("install", ctx, move |job| {
                crate::engine::ensure_restore_point(&store)?;
                let mut ok = Vec::new();
                let mut fail = Vec::new();
                for id in &ids {
                    job.lock().unwrap_or_else(std::sync::PoisonError::into_inner).stage = format!("Instalando {}…", id);
                    c.request_repaint();
                    match crate::runtimes::install(id) {
                        Ok(m) => ok.push(m),
                        Err(e) => fail.push(e),
                    }
                }
                put(&slot, Some(crate::runtimes::detect_runtimes()));
                {
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    s.log(format!("Componentes de jogos: {} instalado(s), {} com falha", ok.len(), fail.len()), None);
                    s.save();
                }
                if fail.is_empty() { Ok(format!("{} componente(s) instalado(s).", ok.len())) } else { Err(fail.join(" · ")) }
            });
        } else if let Some((id, name)) = install_app {
            let (store, slot) = (self.store.clone(), self.ps.v14.apps_installed.clone());
            self.spawn("install", ctx, move |job| {
                crate::engine::ensure_restore_point(&store)?;
                job.lock().unwrap_or_else(std::sync::PoisonError::into_inner).stage = format!("Instalando {}…", name);
                let r = crate::runtimes::install_app(&id);
                put(&slot, Some(crate::runtimes::installed_apps_by_id()));
                let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                s.log(format!("Instalação de {}: {}", name, if r.is_ok() { "ok" } else { "falhou" }), None);
                s.save();
                r
            });
        }
    }

    // ================================================================ Configuração
    pub fn backup_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let t = self.theme;
        let has_onedrive = crate::backup::onedrive_dir().is_some();
        let busy = self.running("cfg");
        let (mut export, mut import, mut onedrive, mut diag, mut apply, mut cancel) = (false, false, false, false, false, false);
        let report = {
            let s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            crate::backup::weekly_report(&s, &crate::sys::now_text())
        };
        ui::card(ui, &t, |ui| {
            ui::section_title(ui, &t, "Cópia da configuração");
            ui.label(RichText::new("Leva suas preferências, jogos e ajustes ligados para outro PC ou para depois de formatar. Não inclui o Histórico nem nada pessoal.").size(12.5).color(t.text2));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                if ui::ghost_button(ui, &t, "Exportar…", !busy).clicked() {
                    export = true;
                }
                if ui::ghost_button(ui, &t, "Importar…", !busy).clicked() {
                    import = true;
                }
                if ui::ghost_button(ui, &t, "Copiar para o OneDrive", has_onedrive && !busy).on_disabled_hover_text("OneDrive não encontrado neste PC.").clicked() {
                    onedrive = true;
                }
                if ui::ghost_button(ui, &t, "Gerar diagnóstico", !busy)
                    .on_hover_text("Cria um .txt na Área de Trabalho para pedir ajuda. Fica só no PC; nome de usuário, do computador e e-mails são apagados do texto.")
                    .clicked()
                {
                    diag = true;
                }
            });
            self.show_job_result(ui, "cfg");
            if let Some(imp) = &self.ps.v14.import {
                ui.add_space(6.0);
                egui::Frame::default().fill(t.surface_active).corner_radius(t.r(8)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new("Importar esta configuração?").strong());
                    ui.label(
                        RichText::new(format!(
                            "{} ajuste(s) para ligar · {} jogo(s) · {} programa(s) para fechar ao jogar",
                            imp.tweaks.len(),
                            imp.custom_games.len(),
                            imp.boost_close.len()
                        ))
                        .color(t.text2),
                    );
                    if !imp.skipped.is_empty() {
                        ui.label(RichText::new(format!("Ignorados por segurança: {}", imp.skipped.join(" · "))).size(12.0).color(t.warning));
                    }
                    ui.horizontal(|ui| {
                        if ui::primary_button(ui, &t, "Importar e aplicar", true).clicked() {
                            apply = true;
                        }
                        if ui::ghost_button(ui, &t, "Cancelar", true).clicked() {
                            cancel = true;
                        }
                    });
                });
            }
            ui.add_space(8.0);
            egui::CollapsingHeader::new(RichText::new("Resumo da semana").strong()).id_salt("weekly_report").show(ui, |ui| {
                for l in &report {
                    ui.label(RichText::new(l).color(t.text2));
                }
            });
        });

        if cancel {
            self.ps.v14.import = None;
        }
        if apply {
            if let Some(imp) = self.ps.v14.import.take() {
                let list: Vec<&'static crate::tweaks::Tweak> = imp.tweaks.iter().filter_map(|id| crate::tweaks::find(id)).collect();
                {
                    let mut s = self.store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    crate::backup::apply_imported(&mut s, &imp);
                    s.log(format!("Configuração importada ({} ajustes)", list.len()), None);
                    s.save();
                    self.theme = crate::app::theme_from_store(&s);
                }
                self.theme.apply(ctx);
                let pending: Vec<_> = {
                    let st = self.status.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    list.into_iter().filter(|tw| !matches!(st.get(tw.id), Some(crate::engine::Status::Applied))).collect()
                };
                if !pending.is_empty() {
                    self.apply_many(pending, ctx);
                }
                self.toast("Configuração importada.", true);
            }
        }
        if export {
            if let Some(p) = rfd::FileDialog::new().set_file_name("pulsopc-config.json").add_filter("Configuração do PulsoPC", &["json"]).save_file() {
                let store = self.store.clone();
                self.spawn("cfg", ctx, move |_| {
                    let s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                    crate::backup::export_settings(&s, &p)?;
                    Ok(format!("Salvo em {}", p.display()))
                });
            }
        }
        if import {
            if let Some(p) = rfd::FileDialog::new().add_filter("Configuração do PulsoPC", &["json"]).pick_file() {
                match crate::backup::import_settings(&p) {
                    Ok(imp) => self.ps.v14.import = Some(imp),
                    Err(e) => self.toast(e, false),
                }
            }
        }
        if onedrive {
            let store = self.store.clone();
            self.spawn("cfg", ctx, move |_| {
                let s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                let p = crate::backup::backup_to_onedrive(&s)?;
                Ok(format!("Copiado para {}", p.display()))
            });
        }
        if diag {
            let store = self.store.clone();
            self.spawn("cfg", ctx, move |_| {
                let extra = crate::hwmon::summary_lines(&crate::hwmon::temps(), &crate::hwmon::disk_health(), crate::hwmon::battery().as_ref());
                let s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
                let p = crate::backup::write_diagnostic(&s, &extra)?;
                Ok(format!("Diagnóstico salvo em {}", p.display()))
            });
        }
    }
}
