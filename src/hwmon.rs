//! Monitoramento de hardware: temperaturas, saúde dos discos, desgaste da bateria e
//! drivers antigos em uso.
//!
//! Tudo aqui é somente leitura e usa apenas fontes do próprio Windows (CIM/WMI,
//! `powercfg`, `nvidia-smi`). **Nenhum driver de kernel é carregado** — isso mantém o
//! PulsoPC seguro para anticheats, mas tem um custo: muitos desktops não expõem a
//! temperatura da CPU por ACPI/WMI e, nesses casos, `Temps::cpu_c` fica `None`.
//!
//! Cada leitura é dividida em um *parser* puro (testado) e uma função de E/S. A saída do
//! Windows é traduzida (pt-BR), então nunca lemos rótulos: o PowerShell emite linhas
//! próprias no formato `TAG|campo|campo`, com números em `InvariantCulture`.


use crate::sys;
use std::path::PathBuf;
use std::time::Duration;

/// Limite para as consultas de CIM/WMI deste módulo.
const HW_TIMEOUT: Duration = Duration::from_secs(25);
/// Faixa aceitável de temperatura; fora disso o sensor está mentindo.
const TEMP_MIN_C: f32 = 10.0;
const TEMP_MAX_C: f32 = 120.0;

// ---------------------------------------------------------------- utilidades

/// Converte texto numérico invariável (ponto decimal). Vazio ou inválido vira `None`.
fn num_f32(s: &str) -> Option<f32> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<f32>().ok().filter(|v| v.is_finite())
}

fn num_u64(s: &str) -> Option<u64> {
    let t = s.trim();
    if t.is_empty() {
        return None;
    }
    t.parse::<u64>().ok().or_else(|| num_f32(t).filter(|v| *v >= 0.0).map(|v| v as u64))
}

fn plausible_temp(c: f32) -> Option<f32> {
    (TEMP_MIN_C..=TEMP_MAX_C).contains(&c).then_some(c)
}

/// Décimos de Kelvin para °C.
fn deci_kelvin_to_c(v: f32) -> f32 {
    v / 10.0 - 273.15
}

/// Número com uma casa decimal e vírgula (pt-BR).
fn fmt1(v: f32) -> String {
    format!("{v:.1}").replace('.', ",")
}

fn max_opt(a: Option<f32>, b: f32) -> Option<f32> {
    Some(a.map_or(b, |x| x.max(b)))
}

// ---------------------------------------------------------------- temperaturas

/// Temperaturas atuais. `source` descreve de onde veio cada leitura.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Temps {
    pub cpu_c: Option<f32>,
    pub gpu_c: Option<f32>,
    pub source: String,
}

/// Lê a saída de `nvidia-smi --query-gpu=temperature.gpu --format=csv,noheader,nounits`.
/// Uma linha por GPU (versões novas usam decimais, ex. `47.63`); devolve a mais quente.
pub fn parse_nvidia_temp(out: &str) -> Option<f32> {
    out.lines().filter_map(num_f32).filter_map(plausible_temp).fold(None, max_opt)
}

/// Origem da temperatura da CPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuTempSource {
    /// `MSAcpi_ThermalZoneTemperature` (root/wmi, exige administrador).
    Acpi,
    /// `Win32_PerfFormattedData_Counters_ThermalZoneInformation`.
    PerfCounter,
}

impl CpuTempSource {
    pub fn label(self) -> &'static str {
        match self {
            CpuTempSource::Acpi => "zona térmica ACPI",
            CpuTempSource::PerfCounter => "contador de zona térmica",
        }
    }
}

/// Lê as linhas emitidas por [`CPU_TEMP_SCRIPT`]:
/// - `A|<décimos de K>` — ACPI;
/// - `P|<nome>|<HighPrecisionTemperature em décimos de K>|<Temperature em K>` — contador.
///
/// ACPI tem prioridade; entre zonas da mesma fonte vale a mais quente. Valores fora de
/// 10–120 °C são descartados (muitas placas devolvem constantes sem sentido).
pub fn parse_cpu_temp(out: &str) -> Option<(f32, CpuTempSource)> {
    let mut acpi: Option<f32> = None;
    let mut perf: Option<f32> = None;
    for line in out.lines() {
        let f: Vec<&str> = line.trim().split('|').collect();
        match f.as_slice() {
            ["A", v, ..] => {
                if let Some(c) = num_f32(v).map(deci_kelvin_to_c).and_then(plausible_temp) {
                    acpi = max_opt(acpi, c);
                }
            }
            ["P", _name, hp, t, ..] => {
                let from_hp = num_f32(hp).filter(|v| *v > 0.0).map(deci_kelvin_to_c).and_then(plausible_temp);
                let from_t = || num_f32(t).filter(|v| *v > 0.0).map(|k| k - 273.15).and_then(plausible_temp);
                if let Some(c) = from_hp.or_else(from_t) {
                    perf = max_opt(perf, c);
                }
            }
            _ => {}
        }
    }
    acpi.map(|c| (c, CpuTempSource::Acpi)).or_else(|| perf.map(|c| (c, CpuTempSource::PerfCounter)))
}

const CPU_TEMP_SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue'
$ic=[cultureinfo]::InvariantCulture
Get-CimInstance -Namespace root/wmi -ClassName MSAcpi_ThermalZoneTemperature -ErrorAction SilentlyContinue | ForEach-Object { [string]::Format($ic,'A|{0}',$_.CurrentTemperature) }
Get-CimInstance -ClassName Win32_PerfFormattedData_Counters_ThermalZoneInformation -ErrorAction SilentlyContinue | ForEach-Object { [string]::Format($ic,'P|{0}|{1}|{2}',($_.Name -replace '\|','/'),$_.HighPrecisionTemperature,$_.Temperature) }
exit 0"#;

/// Caminho do `nvidia-smi`, se o driver NVIDIA o instalou.
fn nvidia_smi_path() -> Option<PathBuf> {
    let windir = std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    [
        windir.join("System32").join("nvidia-smi.exe"),
        PathBuf::from(r"C:\Program Files\NVIDIA Corporation\NVSMI\nvidia-smi.exe"),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

/// Temperatura da GPU NVIDIA via `nvidia-smi`. `None` sem placa/driver NVIDIA.
///
/// Bloqueia: chame fora da thread da interface.
pub fn gpu_temp_nvidia() -> Option<f32> {
    let exe = nvidia_smi_path()?;
    let exe = exe.to_str()?;
    let out = sys::run_timeout(exe, &["--query-gpu=temperature.gpu", "--format=csv,noheader,nounits"], Duration::from_secs(10)).ok()?;
    parse_nvidia_temp(&out)
}

/// Temperatura da CPU por ACPI/contador de zona térmica, sem driver de kernel.
/// Em muitos desktops não há sensor exposto assim e o resultado é `None`; zonas
/// térmicas ACPI medem a placa perto da CPU, não necessariamente o núcleo.
///
/// Bloqueia: chame fora da thread da interface.
pub fn cpu_temp() -> Option<(f32, CpuTempSource)> {
    let out = sys::ps_timeout(CPU_TEMP_SCRIPT, HW_TIMEOUT).ok()?;
    parse_cpu_temp(&out)
}

/// Lê CPU e GPU. Campos sem sensor disponível ficam `None`.
///
/// Bloqueia: chame fora da thread da interface.
pub fn temps() -> Temps {
    let cpu = cpu_temp();
    let gpu = gpu_temp_nvidia();
    let mut parts = Vec::new();
    match cpu {
        Some((_, src)) => parts.push(format!("CPU: {}", src.label())),
        None => parts.push("CPU: sem sensor acessível (nenhum driver de kernel é usado)".to_string()),
    }
    if gpu.is_some() {
        parts.push("GPU: nvidia-smi".to_string());
    }
    Temps { cpu_c: cpu.map(|(c, _)| c), gpu_c: gpu, source: parts.join(" · ") }
}

// ---------------------------------------------------------------- saúde dos discos

/// Saúde de um disco físico (subconjunto do SMART exposto pelo Windows).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskHealth {
    pub name: String,
    /// "SSD", "HDD", "SCM" ou "Desconhecido".
    pub media: String,
    /// "Saudável", "Atenção", "Com defeito" ou "Desconhecido".
    pub health: String,
    pub temp_c: Option<f32>,
    /// Desgaste do SSD em % (0 = novo). Exige administrador na maioria dos casos.
    pub wear_pct: Option<u32>,
    pub read_errors: Option<u64>,
    pub power_on_hours: Option<u64>,
    pub size_bytes: u64,
}

pub const HEALTH_OK: &str = "Saudável";
pub const HEALTH_WARN: &str = "Atenção";
pub const HEALTH_BAD: &str = "Com defeito";
const UNKNOWN: &str = "Desconhecido";

/// `MediaType` chega como número (0/3/4/5) ou como nome do enum, conforme a versão.
fn map_media(v: &str) -> String {
    match v.trim().to_ascii_lowercase().as_str() {
        "3" | "hdd" => "HDD",
        "4" | "ssd" => "SSD",
        "5" | "scm" => "SCM",
        _ => UNKNOWN,
    }
    .to_string()
}

/// `HealthStatus`: 0/Healthy, 1/Warning, 2/Unhealthy.
fn map_health(v: &str) -> String {
    match v.trim().to_ascii_lowercase().as_str() {
        "0" | "healthy" => HEALTH_OK,
        "1" | "warning" => HEALTH_WARN,
        "2" | "unhealthy" => HEALTH_BAD,
        _ => UNKNOWN,
    }
    .to_string()
}

/// Lê linhas `D|nome|MediaType|HealthStatus|Size|Temperature|Wear|ReadErrorsUncorrected|PowerOnHours`
/// emitidas por [`DISK_SCRIPT`]. Campos de confiabilidade vazios (sem admin) viram `None`.
pub fn parse_disks(out: &str) -> Vec<DiskHealth> {
    out.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.trim().split('|').collect();
            if f.len() < 9 || f[0] != "D" {
                return None;
            }
            let name = f[1].trim();
            Some(DiskHealth {
                name: if name.is_empty() { "Disco".to_string() } else { name.to_string() },
                media: map_media(f[2]),
                health: map_health(f[3]),
                size_bytes: num_u64(f[4]).unwrap_or(0),
                // Alguns controladores devolvem 0 quando não medem; trate como ausente.
                temp_c: num_f32(f[5]).and_then(plausible_temp),
                wear_pct: num_u64(f[6]).filter(|w| *w <= 100).map(|w| w as u32),
                read_errors: num_u64(f[7]),
                power_on_hours: num_u64(f[8]),
            })
        })
        .collect()
}

const DISK_SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue'
$ic=[cultureinfo]::InvariantCulture
Get-PhysicalDisk | ForEach-Object {
  $r = $_ | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue
  [string]::Format($ic,'D|{0}|{1}|{2}|{3}|{4}|{5}|{6}|{7}', ($_.FriendlyName -replace '\|','/'), $_.MediaType, $_.HealthStatus, $_.Size, $r.Temperature, $r.Wear, $r.ReadErrorsUncorrected, $r.PowerOnHours)
}
exit 0"#;

/// Saúde dos discos físicos via `Get-PhysicalDisk` + `Get-StorageReliabilityCounter`.
/// Sem administrador, temperatura/desgaste/erros normalmente vêm vazios.
///
/// Bloqueia: chame fora da thread da interface.
pub fn disk_health() -> Vec<DiskHealth> {
    sys::ps_timeout(DISK_SCRIPT, HW_TIMEOUT).map(|o| parse_disks(&o)).unwrap_or_default()
}

/// Aviso em pt-BR quando o disco merece atenção; `None` se nada preocupa.
pub fn disk_verdict(d: &DiskHealth) -> Option<String> {
    let mut issues = Vec::new();
    if d.health == HEALTH_BAD {
        issues.push("o Windows marca o disco como com defeito — faça backup já".to_string());
    } else if d.health == HEALTH_WARN {
        issues.push("o Windows sinaliza alerta de saúde".to_string());
    }
    if let Some(w) = d.wear_pct.filter(|w| *w >= 90) {
        issues.push(format!("desgaste em {w}% — o SSD está perto do fim da vida útil"));
    }
    if let Some(t) = d.temp_c.filter(|t| *t >= 60.0) {
        issues.push(format!("temperatura alta ({} °C)", fmt1(t)));
    }
    if let Some(e) = d.read_errors.filter(|e| *e > 0) {
        issues.push(format!("{e} erro(s) de leitura não corrigidos"));
    }
    if issues.is_empty() {
        None
    } else {
        Some(format!("{}: {}.", d.name, issues.join("; ")))
    }
}

// ---------------------------------------------------------------- bateria

/// Capacidades da bateria (somadas se houver mais de uma), em mWh.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BatteryInfo {
    pub design_mwh: u64,
    pub full_mwh: u64,
    pub cycles: Option<u32>,
}

impl BatteryInfo {
    /// Desgaste em % (0 = como nova). Capacidade atual acima da de projeto conta como 0.
    pub fn wear_pct(&self) -> f32 {
        if self.design_mwh == 0 {
            return 0.0;
        }
        let ratio = self.full_mwh as f64 / self.design_mwh as f64;
        ((1.0 - ratio) * 100.0).clamp(0.0, 100.0) as f32
    }
}

/// Texto entre `<tag>` e `</tag>`, a partir de `from`. Devolve (valor, posição após o fecho).
fn xml_tag<'a>(xml: &'a str, tag: &str, from: usize) -> Option<(&'a str, usize)> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let rest = xml.get(from..)?;
    let s = rest.find(&open)? + open.len();
    let e = rest.get(s..)?.find(&close)? + s;
    Some((rest.get(s..e)?.trim(), from + e + close.len()))
}

/// Lê o XML de `powercfg /batteryreport /xml`. Só olha dentro de cada `<Battery>` (o
/// histórico de capacidade usa os mesmos nomes como atributos, não como tags).
pub fn parse_battery_xml(xml: &str) -> Option<BatteryInfo> {
    let mut info = BatteryInfo::default();
    let mut cycles: Option<u32> = None;
    let mut found = false;
    let mut pos = 0;
    while let Some((block, next)) = xml_tag(xml, "Battery", pos) {
        pos = next;
        let design = xml_tag(block, "DesignCapacity", 0).and_then(|(v, _)| num_u64(v));
        let full = xml_tag(block, "FullChargeCapacity", 0).and_then(|(v, _)| num_u64(v));
        if let (Some(d), Some(f)) = (design, full) {
            if d > 0 {
                found = true;
                info.design_mwh += d;
                info.full_mwh += f;
                if let Some(c) = xml_tag(block, "CycleCount", 0).and_then(|(v, _)| v.parse::<u32>().ok()) {
                    cycles = Some(cycles.map_or(c, |x| x.max(c)));
                }
            }
        }
    }
    if !found {
        return None;
    }
    // Muitas baterias reportam 0 ciclos por não suportarem o contador.
    info.cycles = cycles.filter(|c| *c > 0);
    Some(info)
}

/// Desgaste da bateria via `powercfg /batteryreport /xml`. `None` em desktops ou se o
/// relatório falhar. O arquivo temporário é apagado em seguida.
///
/// Bloqueia: chame fora da thread da interface.
pub fn battery() -> Option<BatteryInfo> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let file = std::env::temp_dir().join(format!("pulsopc_bateria_{}_{nanos}.xml", std::process::id()));
    let path = file.to_str()?.to_string();
    let ran = sys::run_timeout("powercfg.exe", &["/batteryreport", "/xml", "/output", &path], Duration::from_secs(30));
    let xml = std::fs::read(&file).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    let _ = std::fs::remove_file(&file);
    ran.ok()?;
    parse_battery_xml(&xml?)
}

// ---------------------------------------------------------------- drivers antigos

/// Driver de terceiros em uso e sua idade.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DriverAge {
    pub device: String,
    pub class: String,
    pub provider: String,
    pub version: String,
    /// Data do driver, `aaaa-mm-dd`.
    pub date: String,
    pub years: f32,
}

/// Dias desde 1970-01-01 para uma data civil (algoritmo de Howard Hinnant).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = m as i64;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// `aaaa-mm-dd` para dias desde a época Unix.
pub fn parse_ymd_days(s: &str) -> Option<i64> {
    let mut it = s.trim().splitn(3, '-');
    let y: i64 = it.next()?.parse().ok()?;
    let m: u32 = it.next()?.parse().ok()?;
    let d: u32 = it.next()?.get(..2)?.parse().ok()?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || !(1970..=9999).contains(&y) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

/// Anos (com fração) entre a data `aaaa-mm-dd` e `now_secs` (segundos Unix). Nunca negativo.
pub fn years_since(date: &str, now_secs: u64) -> Option<f32> {
    let then = parse_ymd_days(date)?;
    let now = (now_secs / 86_400) as i64;
    Some(((now - then).max(0) as f64 / 365.2425) as f32)
}

/// Lê linhas `V|dispositivo|classe|fornecedor|versão|aaaa-mm-dd` de [`DRIVER_SCRIPT`].
pub fn parse_drivers(out: &str, now_secs: u64) -> Vec<DriverAge> {
    out.lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.trim().split('|').collect();
            if f.len() < 6 || f[0] != "V" {
                return None;
            }
            let date = f[5].trim();
            let years = years_since(date, now_secs)?;
            Some(DriverAge {
                device: f[1].trim().to_string(),
                class: f[2].trim().to_ascii_uppercase(),
                provider: f[3].trim().to_string(),
                version: f[4].trim().to_string(),
                date: date.to_string(),
                years,
            })
        })
        .collect()
}

const DRIVER_SCRIPT: &str = r#"$ErrorActionPreference='SilentlyContinue'
$ic=[cultureinfo]::InvariantCulture
Get-CimInstance -ClassName Win32_PnPSignedDriver -ErrorAction SilentlyContinue | Where-Object {
  $_.DeviceClass -in @('DISPLAY','NET','MEDIA','BLUETOOTH') -and $_.DriverDate -and $_.DeviceName -and
  $_.DriverProviderName -and $_.DriverProviderName -notlike 'Microsoft*'
} | ForEach-Object {
  [string]::Format($ic,'V|{0}|{1}|{2}|{3}|{4}', ($_.DeviceName -replace '\|','/'), $_.DeviceClass, ($_.DriverProviderName -replace '\|','/'), $_.DriverVersion, $_.DriverDate.ToString('yyyy-MM-dd',$ic))
}
exit 0"#;

/// Drivers de vídeo, rede, áudio e Bluetooth de terceiros com pelo menos `min_years`
/// anos, do mais antigo para o mais novo. Drivers da Microsoft são ignorados (a data
/// deles é genérica e não indica desatualização).
///
/// Bloqueia: chame fora da thread da interface.
pub fn old_drivers_in_use(min_years: f32) -> Vec<DriverAge> {
    let Ok(out) = sys::ps_timeout(DRIVER_SCRIPT, HW_TIMEOUT) else {
        return Vec::new();
    };
    filter_old(parse_drivers(&out, crate::update::now_secs()), min_years)
}

fn filter_old(mut v: Vec<DriverAge>, min_years: f32) -> Vec<DriverAge> {
    v.retain(|d| d.years >= min_years);
    v.sort_by(|a, b| b.years.total_cmp(&a.years).then_with(|| a.device.cmp(&b.device)));
    // O mesmo driver aparece uma vez por dispositivo repetido (ex. várias portas).
    v.dedup_by(|a, b| a.device == b.device && a.version == b.version);
    v
}

// ---------------------------------------------------------------- resumo

/// Linhas curtas em pt-BR para o painel ou o arquivo de diagnóstico.
pub fn summary_lines(temps: &Temps, disks: &[DiskHealth], battery: Option<&BatteryInfo>) -> Vec<String> {
    let mut out = Vec::new();
    match temps.cpu_c {
        Some(c) => out.push(format!("Zona térmica (CPU): {} °C", fmt1(c))),
        None => out.push("CPU: temperatura indisponível (sem driver de kernel)".to_string()),
    }
    if let Some(g) = temps.gpu_c {
        out.push(format!("GPU: {} °C", fmt1(g)));
    }
    for d in disks {
        let mut s = format!("Disco {} ({}, {}): {}", d.name, d.media, sys::fmt_bytes(d.size_bytes), d.health);
        if let Some(t) = d.temp_c {
            s.push_str(&format!(", {} °C", fmt1(t)));
        }
        if let Some(w) = d.wear_pct {
            s.push_str(&format!(", desgaste {w}%"));
        }
        if let Some(h) = d.power_on_hours {
            s.push_str(&format!(", {h} h ligado"));
        }
        out.push(s);
        if let Some(v) = disk_verdict(d) {
            out.push(format!("Atenção — {v}"));
        }
    }
    if let Some(b) = battery {
        let mut s = format!("Bateria: desgaste de {}% ({} de {} mWh)", fmt1(b.wear_pct()), b.full_mwh, b.design_mwh);
        if let Some(c) = b.cycles {
            s.push_str(&format!(", {c} ciclos"));
        }
        out.push(s);
    }
    out
}

// ---------------------------------------------------------------- testes

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nvidia_decimal_and_multi_gpu() {
        assert_eq!(parse_nvidia_temp("47.63\r\n"), Some(47.63));
        assert_eq!(parse_nvidia_temp("45\n61\n"), Some(61.0));
        assert_eq!(parse_nvidia_temp("[N/A]\n"), None);
        assert_eq!(parse_nvidia_temp(""), None);
    }

    #[test]
    fn cpu_temp_perf_counter() {
        // Saída real desta máquina: 3412 décimos de K = 68,05 °C.
        let (c, src) = parse_cpu_temp("P|\\_TZ.TZ01|3412|341\r\n").unwrap_or((0.0, CpuTempSource::Acpi));
        assert!((c - 68.05).abs() < 0.01);
        assert_eq!(src, CpuTempSource::PerfCounter);
    }

    #[test]
    fn cpu_temp_falls_back_to_kelvin_field() {
        let (c, _) = parse_cpu_temp("P|\\_TZ.THM0||318\n").unwrap_or((0.0, CpuTempSource::Acpi));
        assert!((c - 44.85).abs() < 0.01);
    }

    #[test]
    fn cpu_temp_acpi_wins_and_bogus_ignored() {
        // 2732 = 0 °C (sensor falso), 3332 = 60,05 °C.
        let out = "A|2732\nA|3332\nP|\\_TZ.TZ01|3412|341\n";
        let (c, src) = parse_cpu_temp(out).unwrap_or((0.0, CpuTempSource::PerfCounter));
        assert_eq!(src, CpuTempSource::Acpi);
        assert!((c - 60.05).abs() < 0.01);
        assert_eq!(parse_cpu_temp("A|2732\nA|5000\n"), None);
        assert_eq!(parse_cpu_temp("lixo\n"), None);
    }

    #[test]
    fn disks_string_enums_without_admin() {
        // Saída real desta máquina, sem administrador.
        let d = parse_disks("D|SAMSUNG MZVL8512HFLU-00BH1|SSD|Healthy|512110190592||||\r\n");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].media, "SSD");
        assert_eq!(d[0].health, HEALTH_OK);
        assert_eq!(d[0].size_bytes, 512_110_190_592);
        assert_eq!((d[0].temp_c, d[0].wear_pct, d[0].read_errors, d[0].power_on_hours), (None, None, None, None));
        assert_eq!(disk_verdict(&d[0]), None);
    }

    #[test]
    fn disks_numeric_enums_with_counters() {
        let out = "D|WDC WD10EZEX|3|1|1000204886016|41|0|12|35120\nD|Kingston A400|4|0|240057409536|0|93|0|8000\nlinha estranha\n";
        let d = parse_disks(out);
        assert_eq!(d.len(), 2);
        assert_eq!((d[0].media.as_str(), d[0].health.as_str()), ("HDD", HEALTH_WARN));
        assert_eq!(d[0].temp_c, Some(41.0));
        assert_eq!(d[0].read_errors, Some(12));
        assert_eq!(d[0].power_on_hours, Some(35120));
        let v = disk_verdict(&d[0]).unwrap_or_default();
        assert!(v.contains("12 erro(s)") && v.contains("alerta"));
        // Temperatura 0 é "não medida".
        assert_eq!(d[1].temp_c, None);
        assert_eq!(d[1].wear_pct, Some(93));
        assert!(disk_verdict(&d[1]).unwrap_or_default().contains("93%"));
    }

    #[test]
    fn disk_verdict_hot_and_unhealthy() {
        let d = DiskHealth { name: "X".into(), health: map_health("Unhealthy"), temp_c: Some(62.0), ..Default::default() };
        let v = disk_verdict(&d).unwrap_or_default();
        assert!(v.contains("com defeito") && v.contains("62,0 °C"));
        assert_eq!(map_media("Unspecified"), UNKNOWN);
        assert_eq!(map_health("5"), UNKNOWN);
    }

    const BATTERY_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<BatteryReport xmlns="http://schemas.microsoft.com/battery/2012">
  <Batteries>
    <Battery>
      <Id>DELL XXXXX</Id>
      <Manufacturer>SMP</Manufacturer>
      <DesignCapacity>70070</DesignCapacity>
      <FullChargeCapacity>65758</FullChargeCapacity>
      <CycleCount>42</CycleCount>
    </Battery>
  </Batteries>
  <History>
    <HistoryEntry StartDate="2026-11-01" FullChargeCapacity="66000" DesignCapacity="70070" CycleCount="40" />
  </History>
</BatteryReport>"#;

    #[test]
    fn battery_report_parse() {
        let b = parse_battery_xml(BATTERY_XML).unwrap_or_default();
        assert_eq!((b.design_mwh, b.full_mwh, b.cycles), (70070, 65758, Some(42)));
        assert!((b.wear_pct() - 6.154).abs() < 0.01);
    }

    #[test]
    fn battery_desktop_and_edge_cases() {
        let desktop = r#"<BatteryReport><Batteries></Batteries></BatteryReport>"#;
        assert_eq!(parse_battery_xml(desktop), None);
        let zero_cycles = "<Batteries><Battery><DesignCapacity>50000</DesignCapacity><FullChargeCapacity>52000</FullChargeCapacity><CycleCount>0</CycleCount></Battery></Batteries>";
        let b = parse_battery_xml(zero_cycles).unwrap_or_default();
        assert_eq!(b.cycles, None);
        assert_eq!(b.wear_pct(), 0.0);
        assert_eq!(BatteryInfo::default().wear_pct(), 0.0);
        let two = "<Battery><DesignCapacity>40000</DesignCapacity><FullChargeCapacity>30000</FullChargeCapacity></Battery><Battery><DesignCapacity>40000</DesignCapacity><FullChargeCapacity>30000</FullChargeCapacity></Battery>";
        let b = parse_battery_xml(two).unwrap_or_default();
        assert_eq!((b.design_mwh, b.full_mwh), (80000, 60000));
        assert!((b.wear_pct() - 25.0).abs() < 0.001);
    }

    #[test]
    fn date_math() {
        assert_eq!(parse_ymd_days("1970-01-01"), Some(0));
        assert_eq!(parse_ymd_days("2000-03-01"), Some(11017));
        assert_eq!(parse_ymd_days("2024-02-29"), Some(19782));
        assert_eq!(parse_ymd_days("2026-12-03"), Some(20790));
        assert_eq!(parse_ymd_days("2024-13-01"), None);
        assert_eq!(parse_ymd_days("12/10/2021"), None);
        let now = 20_790 * 86_400;
        let y = years_since("2021-10-12", now).unwrap_or(0.0);
        assert!((y - 5.14).abs() < 0.01, "{y}");
        assert_eq!(years_since("2030-01-01", now), Some(0.0));
    }

    #[test]
    fn drivers_parse_filter_sort() {
        let now = 20_790 * 86_400;
        let out = "V|Tailscale Tunnel|NET|WireGuard LLC|0.14.0.0|2021-10-12\r\n\
V|Realtek High Definition Audio|MEDIA|Realtek Semiconductor Corp.|6.0.9951.1|2026-02-02\r\n\
V|Placa antiga|display|AMD|8.1.1.1|2015-06-01\r\n\
V|Placa antiga|DISPLAY|AMD|8.1.1.1|2015-06-01\r\n\
V|Sem data|NET|X|1.0||\r\n";
        let all = parse_drivers(out, now);
        assert_eq!(all.len(), 4);
        assert_eq!(all[2].class, "DISPLAY");
        let old = filter_old(all, 3.0);
        assert_eq!(old.len(), 2);
        assert_eq!(old[0].device, "Placa antiga");
        assert_eq!(old[1].provider, "WireGuard LLC");
    }

    #[test]
    fn summary_text() {
        let t = Temps { cpu_c: Some(68.25), gpu_c: Some(47.63), source: String::new() };
        let disks = parse_disks("D|Kingston A400|4|0|240057409536|35|93|0|8000\n");
        let bat = BatteryInfo { design_mwh: 70070, full_mwh: 65758, cycles: Some(42) };
        let lines = summary_lines(&t, &disks, Some(&bat));
        assert!(lines[0].starts_with("Zona térmica (CPU): 68,"), "{}", lines[0]);
        assert_eq!(lines[1], "GPU: 47,6 °C");
        assert!(lines[2].starts_with("Disco Kingston A400 (SSD, ") && lines[2].contains("desgaste 93%"));
        assert!(lines[3].starts_with("Atenção — "));
        assert_eq!(lines[4], "Bateria: desgaste de 6,2% (65758 de 70070 mWh), 42 ciclos");
        let none = summary_lines(&Temps::default(), &[], None);
        assert_eq!(none, vec!["CPU: temperatura indisponível (sem driver de kernel)".to_string()]);
    }
}
