//! Medição real: um teste curto (cerca de 10 s) de CPU, memória, disco, tempo em DPC/interrupções
//! e tempo do último boot. Serve para provar se as otimizações mudaram alguma coisa.

use crate::sys;
use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BenchResult {
    pub time: String,
    /// "antes", "depois" ou "manual".
    pub label: String,
    /// Milhões de operações por segundo num núcleo.
    pub cpu_single: f64,
    /// Milhões de operações por segundo em todos os núcleos.
    pub cpu_multi: f64,
    /// Cópia de memória, em GB/s.
    pub ram_gbps: f64,
    /// Escrita sequencial no disco do Windows, em MB/s.
    pub disk_mbps: f64,
    /// Tempo de CPU gasto em DPC + interrupções (%). Alto = travadinhas de driver.
    pub dpc_pct: Option<f64>,
    /// Duração do último boot, em segundos (log de desempenho do Windows).
    pub boot_s: Option<f64>,
}

impl BenchResult {
    /// Nota medida de 0 a 100. As referências são de um PC intermediário atual (nota ~75).
    pub fn score(&self) -> u32 {
        let part = |v: f64, r: f64| (v / r * 75.0).clamp(0.0, 100.0);
        let mut parts = vec![(part(self.cpu_single, 900.0), 2.0), (part(self.cpu_multi, 7000.0), 2.0), (part(self.ram_gbps, 12.0), 1.0), (part(self.disk_mbps, 1200.0), 1.0)];
        if let Some(d) = self.dpc_pct {
            parts.push(((100.0 - d * 20.0).clamp(0.0, 100.0), 2.0));
        }
        if let Some(b) = self.boot_s {
            parts.push(((100.0 - (b - 15.0).max(0.0) * 2.0).clamp(0.0, 100.0), 1.0));
        }
        let (sum, w) = parts.iter().fold((0.0, 0.0), |(s, w), (v, k)| (s + v * k, w + k));
        (sum / w).round() as u32
    }
}

/// Trabalho de CPU sem atalhos para o compilador (xorshift + multiplicação), por `dur`.
fn cpu_work(dur: Duration) -> u64 {
    let start = Instant::now();
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    let mut n = 0u64;
    while start.elapsed() < dur {
        for _ in 0..10_000 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x = x.wrapping_mul(0x2545_F491_4F6C_DD1D);
        }
        n += 10_000;
    }
    std::hint::black_box(x);
    n
}

fn cpu_bench() -> (f64, f64) {
    let dur = Duration::from_millis(1500);
    let single = cpu_work(dur) as f64 / dur.as_secs_f64() / 1e6;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
    let handles: Vec<_> = (0..threads).map(|_| std::thread::spawn(move || cpu_work(dur))).collect();
    let total: u64 = handles.into_iter().map(|h| h.join().unwrap_or(0)).sum();
    (single, total as f64 / dur.as_secs_f64() / 1e6)
}

fn ram_bench() -> f64 {
    const SIZE: usize = 128 * 1024 * 1024;
    let src = vec![7u8; SIZE];
    let mut dst = vec![0u8; SIZE];
    dst.copy_from_slice(&src); // aquece (páginas já mapeadas)
    let rounds = 6;
    let start = Instant::now();
    for _ in 0..rounds {
        dst.copy_from_slice(std::hint::black_box(&src));
    }
    std::hint::black_box(&dst);
    // Cada cópia lê e escreve SIZE bytes.
    (SIZE * 2 * rounds) as f64 / start.elapsed().as_secs_f64() / 1e9
}

fn disk_bench() -> f64 {
    use std::io::Write;
    const SIZE: usize = 256 * 1024 * 1024;
    let path = std::env::temp_dir().join("pulsopc-bench.tmp");
    let chunk = vec![0x5Au8; 4 * 1024 * 1024];
    let start = Instant::now();
    let ok = (|| -> std::io::Result<()> {
        let mut f = std::fs::File::create(&path)?;
        for _ in 0..SIZE / chunk.len() {
            f.write_all(&chunk)?;
        }
        f.sync_all()
    })();
    let secs = start.elapsed().as_secs_f64();
    let _ = std::fs::remove_file(&path);
    if ok.is_ok() {
        SIZE as f64 / secs / 1e6
    } else {
        0.0
    }
}

/// Média de 5 amostras (1 por segundo) do tempo em DPC + interrupções de todos os núcleos.
fn dpc_sample() -> Option<f64> {
    let out = sys::ps(
        "$t = 0; for ($i = 0; $i -lt 5; $i++) { $p = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor -Filter \"Name='_Total'\"; $t += [double]$p.PercentDPCTime + [double]$p.PercentInterruptTime; Start-Sleep -Milliseconds 1000 }; [math]::Round($t / 5, 2).ToString([cultureinfo]::InvariantCulture)",
    )
    .ok()?;
    out.trim().parse().ok()
}

/// Duração do último boot pelo log "Diagnostics-Performance" do Windows (precisa de admin).
pub fn last_boot_seconds() -> Option<f64> {
    let out = sys::ps(
        "$e = Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 100 } -MaxEvents 1 -ErrorAction SilentlyContinue; if ($e) { (([xml]$e.ToXml()).Event.EventData.Data | Where-Object { $_.Name -eq 'BootTime' }).'#text' }",
    )
    .ok()?;
    let ms: f64 = out.trim().parse().ok()?;
    (ms > 0.0).then_some(ms / 1000.0)
}

/// Roda o teste completo. Bloqueia por ~10 s: chame fora da thread da interface.
pub fn run(label: &str) -> BenchResult {
    let dpc = std::thread::spawn(dpc_sample);
    let (cpu_single, cpu_multi) = cpu_bench();
    let ram_gbps = ram_bench();
    let disk_mbps = disk_bench();
    BenchResult {
        time: sys::now_text(),
        label: label.to_string(),
        cpu_single,
        cpu_multi,
        ram_gbps,
        disk_mbps,
        dpc_pct: dpc.join().ok().flatten(),
        boot_s: last_boot_seconds(),
    }
}

/// Texto curto comparando duas medições (só o que mudou de verdade, acima de 3%).
pub fn compare(before: &BenchResult, after: &BenchResult) -> Vec<String> {
    let mut v = Vec::new();
    let pct = |a: f64, b: f64| if a > 0.0 { (b - a) / a * 100.0 } else { 0.0 };
    for (name, a, b, more_is_better) in [
        ("CPU (1 núcleo)", before.cpu_single, after.cpu_single, true),
        ("CPU (todos os núcleos)", before.cpu_multi, after.cpu_multi, true),
        ("Memória", before.ram_gbps, after.ram_gbps, true),
        ("Disco", before.disk_mbps, after.disk_mbps, true),
    ] {
        let p = pct(a, b);
        if p.abs() >= 3.0 {
            let good = (p > 0.0) == more_is_better;
            v.push(format!("{}: {}{:.0}%{}", name, if p > 0.0 { "+" } else { "" }, p, if good { "" } else { " (pior)" }));
        }
    }
    if let (Some(a), Some(b)) = (before.dpc_pct, after.dpc_pct) {
        if (a - b).abs() >= 0.2 {
            v.push(format!("Tempo em DPC/interrupções: {:.1}% → {:.1}%", a, b));
        }
    }
    if let (Some(a), Some(b)) = (before.boot_s, after.boot_s) {
        if (a - b).abs() >= 1.0 {
            v.push(format!("Boot: {:.0} s → {:.0} s", a, b));
        }
    }
    if v.is_empty() {
        v.push("Nenhuma diferença acima da variação normal do teste.".into());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nota_fica_entre_0_e_100() {
        let fraco = BenchResult { cpu_single: 100.0, cpu_multi: 400.0, ram_gbps: 3.0, disk_mbps: 80.0, dpc_pct: Some(4.0), boot_s: Some(90.0), ..Default::default() };
        let forte = BenchResult { cpu_single: 5000.0, cpu_multi: 90000.0, ram_gbps: 80.0, disk_mbps: 9000.0, dpc_pct: Some(0.0), boot_s: Some(8.0), ..Default::default() };
        assert!(fraco.score() < 40);
        assert_eq!(forte.score(), 100);
    }

    #[test]
    fn comparacao_ignora_ruido() {
        let a = BenchResult { cpu_single: 1000.0, cpu_multi: 8000.0, ram_gbps: 10.0, disk_mbps: 1000.0, ..Default::default() };
        let b = BenchResult { cpu_single: 1010.0, cpu_multi: 8100.0, ram_gbps: 10.1, disk_mbps: 1300.0, ..Default::default() };
        let c = compare(&a, &b);
        assert_eq!(c.len(), 1);
        assert!(c[0].starts_with("Disco: +30%"));
    }
}
