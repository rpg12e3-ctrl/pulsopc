//! `--verify <arquivo>`: confere, sem alterar nada, se cada medição e cada ajuste
//! lê dados reais deste PC, e grava um relatório em texto.

use crate::engine::{self, RegPrev, Status};
use crate::sys;
use crate::tweaks::{Op, Val, TWEAKS};
use std::fmt::Write as _;
use std::time::{Duration, Instant};
use sysinfo::{Disks, ProcessesToUpdate, System};

fn show_prev(p: &Option<RegPrev>) -> String {
    match p {
        None => "(não existe)".into(),
        Some(RegPrev::Dword(d)) => format!("{} (DWORD)", d),
        Some(RegPrev::Str(s)) => format!("\"{}\"", s),
        Some(RegPrev::Bin(b)) => b.iter().map(|x| format!("{:02x}", x)).collect::<String>(),
        Some(RegPrev::Raw { vtype, bytes }) => format!("{} (tipo {})", bytes.iter().map(|x| format!("{:02x}", x)).collect::<String>(), vtype),
    }
}

fn show_val(v: &Val) -> String {
    match v {
        Val::D(d) => format!("{}", d),
        Val::S(s) => format!("\"{}\"", s),
        Val::B(b) => b.iter().map(|x| format!("{:02x}", x)).collect::<String>(),
    }
}

pub fn run(path: &std::path::Path) {
    let mut r = String::new();
    let admin = sys::is_admin();
    let _ = writeln!(r, "PulsoPC — verificação ({})", sys::now_text());
    let _ = writeln!(r, "Administrador: {}\n", if admin { "sim" } else { "não" });

    // ------------------------------------------------ medições
    let _ = writeln!(r, "== MEDIÇÕES ==");
    let mut s = System::new_all();
    s.refresh_cpu_usage();
    let _ = sys::cpu_usage_native();
    std::thread::sleep(Duration::from_millis(1100));
    s.refresh_cpu_usage();
    let native = sys::cpu_usage_native().unwrap_or(-1.0);
    s.refresh_memory();
    s.refresh_processes(ProcessesToUpdate::All, true);
    let total = s.total_memory();
    let avail = s.available_memory();
    let per: f32 = s.cpus().iter().map(|c| c.cpu_usage()).sum::<f32>() / s.cpus().len().max(1) as f32;
    let _ = writeln!(r, "CPU: global {:.1}% · média dos núcleos {:.1}% · Windows (GetSystemTimes, usado pelo app) {:.1}% em {} núcleos lógicos", s.global_cpu_usage(), per, native, s.cpus().len());
    let _ = writeln!(r, "RAM: total {} · usada {} · livre {} · {:.1}%", sys::fmt_bytes(total), sys::fmt_bytes(total - avail), sys::fmt_bytes(avail), (total - avail) as f64 / total.max(1) as f64 * 100.0);
    for d in Disks::new_with_refreshed_list().list() {
        let _ = writeln!(r, "Disco {}: {} livres de {} · tipo {:?}", d.mount_point().display(), sys::fmt_bytes(d.available_space()), sys::fmt_bytes(d.total_space()), d.kind());
    }
    let _ = writeln!(r, "Processos rodando: {}", s.processes().len());
    let _ = writeln!(r, "Ping (conexão TCP 1.1.1.1:443): {:?} ms", sys::tcp_ping("1.1.1.1:443"));
    for p in sys::DNS_PROVIDERS.iter().take(4) {
        let _ = writeln!(r, "DNS {} ({}): {:?} ms (consulta UDP real)", p.name, p.primary, sys::dns_latency(p.primary));
    }
    let _ = writeln!(r, "DNS em uso: {}", sys::current_dns());
    let plans = sys::power_plans();
    let _ = writeln!(r, "Planos de energia lidos: {}", plans.iter().map(|p| format!("{}{}", p.name, if p.active { " (ativo)" } else { "" })).collect::<Vec<_>>().join(", "));
    let h = sys::hardware();
    let _ = writeln!(r, "Hardware: CPU {} · {} · GPU {:?} · RAM {} módulo(s) {}/{} MT/s · {} · BIOS {}", h.cpu, h.cores, h.gpus, h.ram_modules, h.ram_configured, h.ram_rated, h.os, h.bios);
    let _ = writeln!(r, "Programas na inicialização (ligados): {}", sys::startup_items().iter().filter(|i| i.enabled).count());
    match sys::installed_appx() {
        Ok(v) => {
            let lower: Vec<String> = v.iter().map(|x| x.to_lowercase()).collect();
            let found: Vec<&str> = sys::BLOAT.iter().filter(|b| lower.contains(&b.package.to_lowercase())).map(|b| b.name).collect();
            let _ = writeln!(r, "Apps da Loja instalados: {} · bloatware conhecido presente: {:?}", v.len(), found);
        }
        Err(e) => {
            let _ = writeln!(r, "Apps da Loja: erro {}", e);
        }
    }
    match sys::winget_upgrades() {
        Ok(v) => {
            let _ = writeln!(r, "Atualizações winget: {} · ex.: {:?}", v.len(), v.iter().take(3).map(|u| format!("{} {}→{}", u.id, u.version, u.available)).collect::<Vec<_>>());
        }
        Err(e) => {
            let _ = writeln!(r, "Atualizações winget: erro {}", e);
        }
    }
    let sizes = crate::pages_data::measure_cleanup();
    for (t, sz) in crate::pages_data::clean_targets().iter().zip(sizes) {
        let _ = writeln!(r, "Limpeza · {}: {}", t.name, sys::fmt_bytes(sz));
    }
    let _ = writeln!(r, "Jogos Steam encontrados: {}", crate::pages_data::steam_games().len());

    // ------------------------------------------------ perfis (simulação: nada é aplicado)
    let sd = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()).to_uppercase();
    let ssd = Disks::new_with_refreshed_list().list().iter().find(|d| d.mount_point().to_string_lossy().to_uppercase().starts_with(&sd)).map(|d| matches!(d.kind(), sysinfo::DiskKind::SSD));
    crate::profile::detect_quick(total, ssd);
    crate::profile::detect_full();
    let h = crate::profile::hw();
    let _ = writeln!(r, "
== PERFIS (simulação do Otimizar tudo, nada é aplicado) ==");
    let _ = writeln!(r, "Este PC: {}", h.summary());
    for p in crate::profile::Profile::available(&h) {
        let energy: Vec<&str> = TWEAKS
            .iter()
            .filter(|t| crate::profile::visible(t) && crate::profile::is_energy(t) && t.risk == crate::tweaks::Risk::Low && crate::profile::quick_allows(p, &h, t).is_ok())
            .map(|t| t.id)
            .collect();
        let plan = match crate::profile::power_plan(p, &h) {
            Some(g) if g == sys::PLAN_HIGH => "Alto desempenho",
            Some(_) => "Equilibrado",
            None => "não mexe",
        };
        let _ = writeln!(r, "Perfil {}: plano de energia = {}; ajustes de energia que ligaria = {:?}", p.label(), plan, energy);
    }
    let hidden: Vec<&str> = TWEAKS.iter().filter(|t| !crate::profile::visible(t)).map(|t| t.id).collect();
    let _ = writeln!(r, "Ocultos (não se aplicam a este PC): {:?}", hidden);

    // ------------------------------------------------ ajustes
    let _ = writeln!(r, "\n== AJUSTES ({}) ==", TWEAKS.len());
    let mut counts = std::collections::BTreeMap::new();
    let t0 = Instant::now();
    for t in TWEAKS {
        let st = engine::status(t);
        *counts.entry(format!("{:?}", st)).or_insert(0) += 1;
        let _ = writeln!(r, "[{:?}] {} — {}", st, t.id, t.title);
        for op in t.ops {
            let line = match op {
                Op::Reg(root, p, n, v) => format!(
                    "    reg {}\\{} [{}] atual={} alvo={}",
                    engine::root_name(*root),
                    p,
                    if n.is_empty() { "(padrão)" } else { n },
                    show_prev(&sys::reg_read(*root, p, n)),
                    show_val(v)
                ),
                Op::Svc(n, want) => match sys::svc_start(n) {
                    Some(c) => format!("    serviço {} início atual={} alvo={}", n, c, want),
                    None => format!("    serviço {} não existe neste PC", n),
                },
                Op::Cmd { check, want, .. } => match sys::ps(check) {
                    Ok(o) => format!("    comando: leitura=\"{}\" alvo=\"{}\"", o.trim(), want),
                    Err(e) => format!("    comando: erro na leitura ({})", e),
                },
            };
            let _ = writeln!(r, "{}", line);
        }
        if st == Status::NeedsAdmin {
            let _ = writeln!(r, "    → só dá para ler com administrador");
        }
    }
    let _ = writeln!(r, "\nResumo: {:?} · {:.1} s", counts, t0.elapsed().as_secs_f32());
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(path, r);
}
