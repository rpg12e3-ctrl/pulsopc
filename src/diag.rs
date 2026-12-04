//! Diagnóstico de travadinhas durante o jogo (gargalo de CPU, GPU, RAM, VRAM ou disco, jogo em HD)
//! e a lista de recomendações em ordem do que mais ajuda neste PC.
//! Só lê contadores do Windows (CIM, nomes não traduzidos): nada é injetado no jogo.

use crate::engine::Store;
use crate::sys;
use std::sync::Mutex;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    /// Uso 3D somado da placa de vídeo (%).
    pub gpu: f32,
    pub cpu_total: f32,
    /// Núcleo mais ocupado (%): jogo preso num thread aparece aqui.
    pub cpu_max_core: f32,
    pub ram_pct: f32,
    /// VRAM dedicada em uso / total (%). None se não deu para ler.
    pub vram_pct: Option<f32>,
    /// Tempo ocupado do disco (%).
    pub disk_busy: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Limit {
    Gpu,
    Cpu,
    Ram,
    Vram,
    Disk,
}

impl Limit {
    pub fn label(&self) -> &'static str {
        match self {
            Limit::Gpu => "placa de vídeo",
            Limit::Cpu => "processador",
            Limit::Ram => "memória RAM",
            Limit::Vram => "memória de vídeo (VRAM)",
            Limit::Disk => "disco",
        }
    }
    pub fn advice(&self) -> &'static str {
        match self {
            Limit::Gpu => "Normal em jogos pesados: a placa de vídeo está dando tudo. Para mais FPS, baixe resolução, sombras ou use DLSS/FSR.",
            Limit::Cpu => "O processador segura a placa de vídeo. Feche programas em segundo plano, ative o plano PulsoPC e reduza opções que pesam na CPU (multidão, distância de visão, física).",
            Limit::Ram => "A RAM acabou e o Windows foi para o disco: é a causa clássica de travadinhas. Feche o navegador durante o jogo ou aumente a RAM (16 GB ou mais).",
            Limit::Vram => "A memória de vídeo lotou: o jogo troca texturas pela RAM e engasga. Baixe a qualidade das texturas um nível.",
            Limit::Disk => "O disco ficou 100% ocupado: o jogo espera os arquivos carregarem. Instale o jogo num SSD.",
        }
    }
}

/// O que segurou o desempenho nesta amostra (pode ser mais de um).
pub fn limits(s: &Sample) -> Vec<Limit> {
    let mut v = Vec::new();
    if s.ram_pct >= 92.0 {
        v.push(Limit::Ram);
    }
    if s.vram_pct.is_some_and(|p| p >= 95.0) {
        v.push(Limit::Vram);
    }
    if s.disk_busy >= 90.0 {
        v.push(Limit::Disk);
    }
    if s.gpu >= 95.0 {
        v.push(Limit::Gpu);
    } else if s.gpu < 80.0 && (s.cpu_max_core >= 95.0 || s.cpu_total >= 90.0) {
        v.push(Limit::Cpu);
    }
    v
}

/// Resumo da sessão: o limite que apareceu em pelo menos 25% das amostras, do mais frequente
/// ao menos. Problemas (RAM, VRAM, disco) entram com 10%, porque cada ocorrência já é uma travada.
pub fn verdict(samples: &[Sample]) -> Vec<(Limit, f32)> {
    if samples.is_empty() {
        return Vec::new();
    }
    let n = samples.len() as f32;
    let mut out: Vec<(Limit, f32)> = [Limit::Ram, Limit::Vram, Limit::Disk, Limit::Cpu, Limit::Gpu]
        .iter()
        .map(|l| (*l, samples.iter().filter(|s| limits(s).contains(l)).count() as f32 / n))
        .filter(|(l, f)| *f >= if matches!(l, Limit::Gpu | Limit::Cpu) { 0.25 } else { 0.10 })
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1));
    out
}

/// Uma leitura dos contadores (~1 s de PowerShell).
pub fn sample() -> Option<Sample> {
    let out = sys::ps(
        "$ic = [cultureinfo]::InvariantCulture; \
         $g = (Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUEngine -ErrorAction SilentlyContinue | Where-Object { $_.Name -like '*engtype_3D*' } | Measure-Object -Property UtilizationPercentage -Sum).Sum; \
         $vu = (Get-CimInstance Win32_PerfFormattedData_GPUPerformanceCounters_GPUAdapterMemory -ErrorAction SilentlyContinue | Measure-Object -Property DedicatedUsage -Maximum).Maximum; \
         $vt = (Get-ItemProperty 'HKLM:\\SYSTEM\\ControlSet001\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}\\0*' -Name 'HardwareInformation.qwMemorySize' -ErrorAction SilentlyContinue | ForEach-Object { $_.'HardwareInformation.qwMemorySize' } | Measure-Object -Maximum).Maximum; \
         $p = Get-CimInstance Win32_PerfFormattedData_PerfOS_Processor; \
         $ct = ($p | Where-Object Name -eq '_Total').PercentProcessorTime; \
         $cm = ($p | Where-Object Name -ne '_Total' | Measure-Object -Property PercentProcessorTime -Maximum).Maximum; \
         $d = (Get-CimInstance Win32_PerfFormattedData_PerfDisk_PhysicalDisk -Filter \"Name='_Total'\").PercentIdleTime; \
         $o = Get-CimInstance Win32_OperatingSystem; $r = 100 - ($o.FreePhysicalMemory / $o.TotalVisibleMemorySize * 100); \
         ('{0}|{1}|{2}|{3}|{4}|{5}|{6}' -f [double]$g, [double]$vu, [double]$vt, [double]$ct, [double]$cm, [double]$d, [double]$r).Replace(',', '.')",
    )
    .ok()?;
    parse_sample(out.trim())
}

fn parse_sample(line: &str) -> Option<Sample> {
    let v: Vec<f32> = line.split('|').map(|x| x.trim().parse::<f32>().unwrap_or(0.0)).collect();
    if v.len() != 7 {
        return None;
    }
    Some(Sample {
        gpu: v[0].min(100.0),
        vram_pct: (v[2] > 0.0).then(|| (v[1] / v[2] * 100.0).min(100.0)),
        cpu_total: v[3],
        cpu_max_core: v[4],
        disk_busy: (100.0 - v[5]).clamp(0.0, 100.0),
        ram_pct: v[6],
    })
}

/// Acompanha a sessão de jogo (Game Boost ligado e jogo aberto): uma amostra por minuto.
/// No fim registra no Histórico o que limitou o desempenho e guarda para as recomendações.
pub fn watch_sessions(store: std::sync::Arc<Mutex<Store>>, boosted: std::sync::Arc<Mutex<std::collections::HashSet<u32>>>) {
    std::thread::spawn(move || {
        let mut samples: Vec<Sample> = Vec::new();
        let mut hdd_checked = false;
        loop {
            std::thread::sleep(Duration::from_secs(60));
            let pids: Vec<u32> = boosted.lock().unwrap_or_else(std::sync::PoisonError::into_inner).iter().copied().collect();
            if pids.is_empty() {
                if samples.len() >= 3 {
                    let v = verdict(&samples);
                    let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                    if let Some((l, _)) = v.first() {
                        s.log(format!("Diagnóstico da sessão: o limite foi {}. {}", l.label(), l.advice()), None);
                        s.last_bottleneck = Some(format!("{:?}", l));
                    } else {
                        s.log("Diagnóstico da sessão: nenhum gargalo claro (tudo com folga).", None);
                        s.last_bottleneck = None;
                    }
                    s.save();
                }
                samples.clear();
                hdd_checked = false;
                continue;
            }
            if !hdd_checked {
                hdd_checked = true;
                if let Some(drive) = pids.iter().find_map(|p| game_drive(*p)) {
                    if drive_is_hdd(&drive) {
                        let mut s = store.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                        s.log(format!("O jogo está num HD ({}): é o que mais causa travadinhas ao carregar. Mova-o para um SSD pela própria loja (Steam: Propriedades > Arquivos instalados > Mover).", drive), None);
                        s.game_on_hdd = true;
                        s.save();
                    }
                }
            }
            if let Some(smp) = sample() {
                samples.push(smp);
            }
        }
    });
}

/// Letra da unidade (ex.: "D:") de onde o processo roda.
fn game_drive(pid: u32) -> Option<String> {
    use sysinfo::{Pid, ProcessesToUpdate, System};
    let mut sys = System::new();
    let p = Pid::from_u32(pid);
    sys.refresh_processes(ProcessesToUpdate::Some(&[p]), true);
    let path = sys.process(p)?.exe()?.to_string_lossy().to_string();
    (path.len() >= 2 && path.as_bytes()[1] == b':').then(|| path[..2].to_uppercase())
}

fn drive_is_hdd(drive: &str) -> bool {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .any(|d| d.mount_point().to_string_lossy().to_uppercase().starts_with(drive) && matches!(d.kind(), sysinfo::DiskKind::HDD))
}

// ------------------------------------------------------------------ recomendações

/// O que o app sabe sobre o PC para montar as recomendações.
#[derive(Clone, Debug, Default)]
pub struct PcFacts {
    pub notebook: bool,
    pub ram_gb: u64,
    pub system_ssd: Option<bool>,
    pub free_pct: Option<f32>,
    /// Ajustes seguros de desempenho que ainda faltam.
    pub safe_missing: usize,
    pub ram_rated: u32,
    pub ram_configured: u32,
    pub vbs_on: bool,
    pub startup_on: usize,
    pub plan_is_fast: bool,
    pub last_bottleneck: Option<String>,
    pub game_on_hdd: bool,
    pub drivers_old: bool,
}

/// (peso, título, o que fazer). Maior peso primeiro.
pub fn recommendations(f: &PcFacts) -> Vec<(u32, String, String)> {
    let mut v: Vec<(u32, String, String)> = Vec::new();
    if f.system_ssd == Some(false) {
        v.push((100, "Windows instalado num HD".into(), "Trocar para um SSD é a melhoria que mais pesa: boot, jogos e programas ficam várias vezes mais rápidos.".into()));
    }
    if f.game_on_hdd {
        v.push((90, "Jogo rodando de um HD".into(), "Mova o jogo para um SSD pela própria loja (Steam: Propriedades > Arquivos instalados > Mover).".into()));
    }
    if f.ram_rated > 0 && f.ram_configured > 0 && f.ram_configured + 200 < f.ram_rated {
        v.push((
            85,
            format!("RAM rodando a {} MT/s, mas aguenta {}", f.ram_configured, f.ram_rated),
            "Ative o XMP (Intel) ou EXPO (AMD) na BIOS. É grátis e dá FPS de verdade em jogos que dependem de CPU.".into(),
        ));
    }
    if let Some(b) = &f.last_bottleneck {
        let l = match b.as_str() {
            "Ram" => Some(Limit::Ram),
            "Vram" => Some(Limit::Vram),
            "Disk" => Some(Limit::Disk),
            "Cpu" => Some(Limit::Cpu),
            _ => None,
        };
        if let Some(l) = l {
            v.push((80, format!("No último jogo o limite foi a {}", l.label()), l.advice().into()));
        }
    }
    if f.safe_missing > 0 {
        let what = if f.safe_missing == 1 { "1 ajuste seguro ainda não aplicado".to_string() } else { format!("{} ajustes seguros ainda não aplicados", f.safe_missing) };
        v.push((75, what, "Use \"Otimizar tudo\": ele cria um ponto de restauração e mede o PC antes e depois.".into()));
    }
    if f.ram_gb > 0 && f.ram_gb < 16 {
        v.push((70, format!("{} GB de RAM", f.ram_gb), "Para jogos pesados atuais, 16 GB é o mínimo confortável. Até lá, feche o navegador antes de jogar.".into()));
    }
    if let Some(p) = f.free_pct {
        if p < 15.0 {
            v.push((65, format!("Só {:.0}% livre no disco do Windows", p), "Com menos de 15% livre o Windows e os jogos ficam lentos. Use a Limpeza (inclusive drivers antigos e Windows.old).".into()));
        }
    }
    if !f.notebook && !f.plan_is_fast {
        v.push((55, "Plano de energia econômico".into(), "Ative o plano PulsoPC na aba Hardware: CPU, PCIe e USB sem economia na tomada.".into()));
    }
    if f.vbs_on {
        v.push((50, "Segurança baseada em virtualização (VBS) ligada".into(), "Custa de 5% a 15% de FPS em vários jogos. Desligar reduz a proteção: veja o aviso do ajuste antes.".into()));
    }
    if f.startup_on > 8 {
        v.push((40, format!("{} programas abrem com o Windows", f.startup_on), "Atrase ou desligue os que você não usa logo de cara (aba Inicialização).".into()));
    }
    if f.drivers_old {
        v.push((30, "Drivers antigos guardados".into(), "Remova as versões antigas na Limpeza > Componentes.".into()));
    }
    v.sort_by_key(|x| std::cmp::Reverse(x.0));
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detecta_gargalos() {
        let cpu = Sample { gpu: 60.0, cpu_total: 50.0, cpu_max_core: 99.0, ram_pct: 60.0, vram_pct: Some(50.0), disk_busy: 5.0 };
        assert_eq!(limits(&cpu), vec![Limit::Cpu]);
        let gpu = Sample { gpu: 99.0, cpu_max_core: 99.0, ..cpu };
        assert_eq!(limits(&gpu), vec![Limit::Gpu]);
        let ram = Sample { ram_pct: 95.0, vram_pct: Some(99.0), disk_busy: 100.0, ..gpu };
        assert_eq!(limits(&ram), vec![Limit::Ram, Limit::Vram, Limit::Disk, Limit::Gpu]);
        let v = verdict(&[cpu, cpu, cpu, gpu]);
        assert_eq!(v.first().map(|x| x.0), Some(Limit::Cpu));
        assert!(verdict(&[]).is_empty());
    }

    #[test]
    fn le_amostra() {
        let s = parse_sample("97.5|3000000000|8000000000|40|88|20|70.5").unwrap();
        assert_eq!(s.gpu, 97.5);
        assert_eq!(s.vram_pct.map(|v| v.round()), Some(38.0));
        assert_eq!(s.disk_busy, 80.0);
        assert!(parse_sample("1|2").is_none());
    }

    #[test]
    fn recomendacoes_em_ordem() {
        let f = PcFacts { system_ssd: Some(false), ram_gb: 8, safe_missing: 3, ram_rated: 3200, ram_configured: 2133, ..Default::default() };
        let r = recommendations(&f);
        assert!(r[0].1.contains("HD"));
        assert!(r[1].1.contains("MT/s"));
        assert!(r.windows(2).all(|w| w[0].0 >= w[1].0));
    }
}
