//! Perfis por tipo de PC: detecta notebook/desktop, SSD/HD, RAM, placa de vídeo e Windows 10/11,
//! decide o que o "Otimizar tudo" pode mudar em cada perfil e esconde ajustes que não se aplicam.

use crate::tweaks::{Cat, Tweak};
use std::sync::RwLock;

#[derive(Clone, Debug, Default)]
pub struct Hw {
    /// Tem bateria ou o gabinete é de notebook.
    pub notebook: bool,
    pub on_battery: bool,
    pub battery_pct: Option<u8>,
    /// Disco do Windows é SSD (None = não deu para saber).
    pub ssd: Option<bool>,
    pub ram_gb: u64,
    pub nvidia: bool,
    pub amd: bool,
    pub intel_gpu: bool,
    pub gpus: Vec<String>,
    pub win_build: u32,
    /// Já terminou a detecção completa (placa de vídeo e gabinete).
    pub detected: bool,
}

impl Hw {
    pub fn win11(&self) -> bool {
        self.win_build >= 22000
    }

    pub fn summary(&self) -> String {
        let mut p = vec![if self.notebook { "Notebook".to_string() } else { "Desktop".to_string() }];
        if self.notebook {
            if let Some(b) = self.battery_pct {
                p.push(format!("bateria {}%{}", b, if self.on_battery { " (fora da tomada)" } else { "" }));
            }
        }
        match self.ssd {
            Some(true) => p.push("SSD".into()),
            Some(false) => p.push("HD".into()),
            None => {}
        }
        if self.ram_gb > 0 {
            p.push(format!("{} GB de RAM", self.ram_gb));
        }
        let mut g = Vec::new();
        if self.nvidia {
            g.push("NVIDIA");
        }
        if self.amd {
            g.push("AMD");
        }
        if self.intel_gpu {
            g.push("Intel");
        }
        if !g.is_empty() {
            p.push(format!("vídeo {}", g.join(" + ")));
        } else if !self.detected {
            p.push("lendo a placa de vídeo…".into());
        }
        if self.win_build > 0 {
            p.push(format!("Windows {} (build {})", if self.win11() { 11 } else { 10 }, self.win_build));
        }
        p.join(" · ")
    }
}

static HW: RwLock<Option<Hw>> = RwLock::new(None);

pub fn hw() -> Hw {
    HW.read().unwrap_or_else(std::sync::PoisonError::into_inner).clone().unwrap_or_default()
}

fn battery() -> (bool, bool, Option<u8>) {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return (false, false, None);
    }
    // BatteryFlag 128 = sem bateria; 255 = desconhecido
    let has = s.BatteryFlag != 128 && s.BatteryFlag != 255;
    let pct = (s.BatteryLifePercent <= 100).then_some(s.BatteryLifePercent);
    (has, has && s.ACLineStatus == 0, if has { pct } else { None })
}

/// Leitura rápida (sem PowerShell): bateria, RAM, disco, versão do Windows.
pub fn detect_quick(ram_bytes: u64, ssd: Option<bool>) {
    let (bat, on_bat, pct) = battery();
    let build = match crate::sys::reg_read(crate::tweaks::Root::Lm, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion", "CurrentBuildNumber") {
        Some(crate::engine::RegPrev::Str(s)) => s.trim().parse().unwrap_or(0),
        _ => 0,
    };
    let mut g = HW.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut h = g.clone().unwrap_or_default();
    h.notebook = h.notebook || bat;
    h.on_battery = on_bat;
    h.battery_pct = pct;
    h.ssd = ssd;
    h.ram_gb = (ram_bytes as f64 / 1024.0 / 1024.0 / 1024.0).round() as u64;
    h.win_build = build;
    *g = Some(h);
}

/// Leitura completa (PowerShell): placas de vídeo e tipo de gabinete. Roda em segundo plano.
pub fn detect_full() {
    let out = crate::sys::ps(
        "(Get-CimInstance Win32_VideoController | ForEach-Object { 'GPU=' + $_.Name }); \
         (Get-CimInstance Win32_SystemEnclosure | ForEach-Object { 'CHASSIS=' + ($_.ChassisTypes -join ',') })",
    )
    .unwrap_or_default();
    let mut gpus = Vec::new();
    let mut laptop_chassis = false;
    for l in out.lines() {
        if let Some(g) = l.trim().strip_prefix("GPU=") {
            gpus.push(g.trim().to_string());
        } else if let Some(c) = l.trim().strip_prefix("CHASSIS=") {
            // 8 portátil, 9 laptop, 10 notebook, 14 sub-notebook, 30 tablet, 31 conversível, 32 destacável
            laptop_chassis = c.split(',').filter_map(|x| x.trim().parse::<u32>().ok()).any(|x| [8, 9, 10, 11, 12, 14, 18, 21, 30, 31, 32].contains(&x));
        }
    }
    let mut g = HW.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut h = g.clone().unwrap_or_default();
    let low: Vec<String> = gpus.iter().map(|x| x.to_lowercase()).collect();
    h.nvidia = low.iter().any(|x| x.contains("nvidia"));
    h.amd = low.iter().any(|x| x.contains("amd") || x.contains("radeon"));
    h.intel_gpu = low.iter().any(|x| x.contains("intel"));
    h.gpus = gpus;
    h.notebook = h.notebook || laptop_chassis;
    h.detected = true;
    *g = Some(h);
}

// ------------------------------------------------------------------ perfis

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Profile {
    Balanced,
    Gaming,
    Battery,
}

impl Profile {
    pub fn key(&self) -> &'static str {
        match self {
            Profile::Balanced => "balanced",
            Profile::Gaming => "gaming",
            Profile::Battery => "battery",
        }
    }
    pub fn from_key(k: Option<&str>) -> Profile {
        match k {
            Some("gaming") => Profile::Gaming,
            Some("battery") => Profile::Battery,
            _ => Profile::Balanced,
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            Profile::Balanced => "Equilibrado",
            Profile::Gaming => "Jogos",
            Profile::Battery => "Bateria",
        }
    }
    pub fn describe(&self, h: &Hw) -> &'static str {
        match (self, h.notebook) {
            (Profile::Balanced, true) => "Aplica só ajustes seguros e não mexe em nada de energia: bateria e temperatura ficam como estão.",
            (Profile::Balanced, false) => "Aplica os ajustes seguros, inclusive os de energia, e ativa o plano Alto desempenho.",
            (Profile::Gaming, true) => "Desempenho máximo: plano Alto desempenho e CPU, PCIe e USB sem economia. Gasta mais bateria e esquenta mais.",
            (Profile::Gaming, false) => "Desempenho máximo: plano Alto desempenho e CPU, PCIe e USB sem economia de energia.",
            (Profile::Battery, _) => "Prioriza a bateria: plano Equilibrado e nenhum ajuste que gaste mais energia.",
        }
    }
    /// Perfis que fazem sentido neste PC (Bateria só em notebook).
    pub fn available(h: &Hw) -> Vec<Profile> {
        if h.notebook {
            vec![Profile::Balanced, Profile::Gaming, Profile::Battery]
        } else {
            vec![Profile::Balanced, Profile::Gaming]
        }
    }
}

/// Ajustes que trocam desempenho por consumo de energia (bateria/temperatura no notebook).
pub const ENERGY_IDS: &[&str] = &[
    "disable-hibernation",
    "disable-epp-power-saving",
    "disable-core-parking",
    "disable-pcie-power-saving",
    "disable-usb-selective-suspend",
    "disable-power-throttling",
    "disable-nic-power-saving",
    "disable-modern-standby",
    "disable-nic-eee",
];

pub fn is_energy(t: &Tweak) -> bool {
    t.cat == Cat::Power || ENERGY_IDS.contains(&t.id)
}

/// O "Otimizar tudo" pode ligar este ajuste neste perfil? `Err` traz o motivo.
pub fn quick_allows(p: Profile, h: &Hw, t: &Tweak) -> Result<(), &'static str> {
    // No notebook, a bateria crítica faz o Windows hibernar: sem hibernação, o PC só desliga
    // e o que não foi salvo se perde. Nunca entra sozinho, em nenhum perfil.
    if h.notebook && t.id == "disable-hibernation" {
        return Err("notebook: a hibernação protege o trabalho quando a bateria acaba");
    }
    if !is_energy(t) {
        return Ok(());
    }
    match p {
        Profile::Gaming => Ok(()),
        Profile::Battery => Err("perfil Bateria: não gasta mais energia"),
        Profile::Balanced if h.notebook => Err("notebook no perfil Equilibrado: não mexe em energia"),
        Profile::Balanced => Ok(()),
    }
}

/// Plano de energia que o "Otimizar tudo" ativa (None = não mexe).
pub fn power_plan(p: Profile, h: &Hw) -> Option<&'static str> {
    match p {
        Profile::Gaming => Some(crate::sys::PLAN_HIGH),
        Profile::Battery => Some(crate::sys::PLAN_BALANCED),
        Profile::Balanced if h.notebook => None,
        Profile::Balanced => Some(crate::sys::PLAN_HIGH),
    }
}

/// O ajuste se aplica a este hardware/Windows? Os que não se aplicam ficam ocultos.
pub fn visible(t: &Tweak) -> bool {
    if crate::tweaks::is_retired(t.id) {
        return false;
    }
    let h = hw();
    if !h.detected {
        return true;
    }
    match t.id {
        "amd-disable-ulps" => h.amd,
        "disable-nvidia-telemetry" => h.nvidia,
        "disable-modern-standby" => h.notebook,
        "classic-context-menu" | "taskbar-align-left" | "hide-explorer-home-gallery" | "disable-recall" | "disable-click-to-do"
        | "enable-global-timer-resolution" | "disable-taskbar-chat" | "show-clock-seconds" | "disable-paint-ai" | "hide-settings-home-page"
        | "disable-start-recommendations" => h.win_build == 0 || h.win11(),
        "disable-homegroup" => h.win_build != 0 && !h.win11(),
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tweaks::find;

    #[test]
    fn notebook_equilibrado_nao_mexe_em_energia() {
        let nb = Hw { notebook: true, detected: true, ..Default::default() };
        for id in ["disable-epp-power-saving", "disable-core-parking", "disable-pcie-power-saving", "disable-usb-selective-suspend"] {
            let t = find(id).expect(id);
            assert!(quick_allows(Profile::Balanced, &nb, t).is_err(), "{}", id);
            assert!(quick_allows(Profile::Battery, &nb, t).is_err(), "{}", id);
            assert!(quick_allows(Profile::Gaming, &nb, t).is_ok(), "{}", id);
        }
        // hibernação: nunca sozinha no notebook, nem no perfil Jogos
        let hib = find("disable-hibernation").unwrap();
        for p in [Profile::Balanced, Profile::Battery, Profile::Gaming] {
            assert!(quick_allows(p, &nb, hib).is_err());
        }
        assert_eq!(power_plan(Profile::Balanced, &nb), None);
        assert_eq!(power_plan(Profile::Gaming, &nb), Some(crate::sys::PLAN_HIGH));
    }

    #[test]
    fn desktop_equilibrado_mantem_comportamento() {
        let pc = Hw { notebook: false, detected: true, ..Default::default() };
        assert!(quick_allows(Profile::Balanced, &pc, find("disable-hibernation").unwrap()).is_ok());
        assert_eq!(power_plan(Profile::Balanced, &pc), Some(crate::sys::PLAN_HIGH));
        assert!(!Profile::available(&pc).contains(&Profile::Battery));
    }

    #[test]
    fn ajuste_nao_energetico_sempre_liberado() {
        let nb = Hw { notebook: true, ..Default::default() };
        assert!(quick_allows(Profile::Battery, &nb, find("disable-telemetry").unwrap()).is_ok());
    }
}
