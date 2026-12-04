//! Componentes que jogos precisam (Visual C++, DirectX, .NET), uma lista curta de apps úteis
//! e o caminho oficial para o driver de vídeo — tudo instalado pelo winget ou por recurso do Windows.
//!
//! Antes de qualquer instalação, quem chama deve criar um ponto de restauração
//! (`crate::engine::ensure_restore_point`). Este módulo não cria por conta própria.
//!
//! Segurança: só ids da tabela fixa deste arquivo chegam ao winget; nenhum texto vindo de fora
//! é interpolado em comandos. Drivers de vídeo nunca são baixados de fontes não oficiais: o app
//! só indica a página do fabricante ou o assistente oficial dele publicado no winget.
//!
//! Códigos de saída do winget usados (a saída em texto é traduzida, então só o código vale):
//! - 0                    sucesso
//! - 0x8A15002B UPDATE_NOT_APPLICABLE             → sucesso (já está na versão certa)
//! - 0x8A150061 PACKAGE_ALREADY_INSTALLED         → sucesso (já instalado)
//! - 0x8A15010D INSTALL_ALREADY_INSTALLED         → sucesso (outra versão já instalada)
//! - 0x8A15010E INSTALL_DOWNGRADE                 → sucesso (versão mais nova já instalada)
//! - 0x8A150109 INSTALL_REBOOT_REQUIRED_TO_FINISH → sucesso, pedindo reinício
//! - 0x8A15010B INSTALL_REBOOT_INITIATED          → sucesso, pedindo reinício
//! - 0x8A150014 NO_APPLICATIONS_FOUND             → erro "pacote não encontrado"
//! - 0x8A15010A INSTALL_REBOOT_REQUIRED_FOR_INSTALL → erro "reinicie e tente de novo"
//! - 0x8A15010C INSTALL_CANCELLED_BY_USER         → erro "cancelado"
//!
//! (Conferidos com `winget error <código>` no winget v1.30.)


use crate::sys;
use std::path::{Path, PathBuf};
use std::time::Duration;
use winreg::enums::*;
use winreg::RegKey;

/// Tempo máximo de uma instalação (redistribuíveis grandes e o .NET 3.5 demoram).
const INSTALL_TIMEOUT: Duration = Duration::from_secs(10 * 60);

// ---------------------------------------------------------------- componentes para jogos

#[derive(Clone, Debug)]
pub struct Runtime {
    pub id: &'static str,
    pub name: &'static str,
    /// Vazio quando a instalação não é pelo winget (caso do .NET Framework 3.5).
    pub winget_id: &'static str,
    pub installed: bool,
    pub why: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Arch {
    X64,
    X86,
}

#[derive(Clone, Copy, Debug)]
enum Check {
    /// VC++ 2015-2022: chave `VC\Runtimes\<arch>` com `Installed`=1.
    Vc14(Arch),
    /// VC++ antigos: nome em "Programas e Recursos".
    VcOld(&'static str, Arch),
    /// DirectX de junho/2010: existe `System32\d3dx9_43.dll`.
    DirectX,
    /// .NET Desktop Runtime x64 de uma versão principal.
    DesktopRuntime(&'static str),
    /// .NET Framework 3.5 (recurso opcional NetFx3).
    NetFx3,
}

struct RtDef {
    id: &'static str,
    name: &'static str,
    winget_id: &'static str,
    why: &'static str,
    check: Check,
}

/// Id interno do .NET Framework 3.5, instalado como recurso do Windows e não pelo winget.
const NETFX3_ID: &str = "netfx35";

/// Todos os ids do winget abaixo foram conferidos com `winget show --id <id> --exact` (código 0).
const RUNTIMES: &[RtDef] = &[
    RtDef {
        id: "vc2015-x64",
        name: "Visual C++ 2015-2022 (64 bits)",
        winget_id: "Microsoft.VCRedist.2015+.x64",
        why: "Quase todo jogo e launcher atual precisa; sem ele aparece erro de VCRUNTIME140.dll ou MSVCP140.dll.",
        check: Check::Vc14(Arch::X64),
    },
    RtDef {
        id: "vc2015-x86",
        name: "Visual C++ 2015-2022 (32 bits)",
        winget_id: "Microsoft.VCRedist.2015+.x86",
        why: "Jogos e ferramentas de 32 bits usam esta versão mesmo no Windows de 64 bits.",
        check: Check::Vc14(Arch::X86),
    },
    RtDef {
        id: "vc2013-x64",
        name: "Visual C++ 2013 (64 bits)",
        winget_id: "Microsoft.VCRedist.2013.x64",
        why: "Jogos de 2014 a 2016 (erro de MSVCR120.dll).",
        check: Check::VcOld("2013", Arch::X64),
    },
    RtDef {
        id: "vc2013-x86",
        name: "Visual C++ 2013 (32 bits)",
        winget_id: "Microsoft.VCRedist.2013.x86",
        why: "Jogos de 32 bits da mesma época (erro de MSVCR120.dll).",
        check: Check::VcOld("2013", Arch::X86),
    },
    RtDef {
        id: "vc2012-x64",
        name: "Visual C++ 2012 (64 bits)",
        winget_id: "Microsoft.VCRedist.2012.x64",
        why: "Jogos de 2013 a 2015 (erro de MSVCR110.dll).",
        check: Check::VcOld("2012", Arch::X64),
    },
    RtDef {
        id: "vc2012-x86",
        name: "Visual C++ 2012 (32 bits)",
        winget_id: "Microsoft.VCRedist.2012.x86",
        why: "Jogos de 32 bits da mesma época (erro de MSVCR110.dll).",
        check: Check::VcOld("2012", Arch::X86),
    },
    RtDef {
        id: "vc2010-x64",
        name: "Visual C++ 2010 (64 bits)",
        winget_id: "Microsoft.VCRedist.2010.x64",
        why: "Jogos de 2010 a 2013 (erro de MSVCR100.dll).",
        check: Check::VcOld("2010", Arch::X64),
    },
    RtDef {
        id: "vc2010-x86",
        name: "Visual C++ 2010 (32 bits)",
        winget_id: "Microsoft.VCRedist.2010.x86",
        why: "A maioria dos jogos dessa época é de 32 bits (erro de MSVCR100.dll).",
        check: Check::VcOld("2010", Arch::X86),
    },
    RtDef {
        id: "vc2008-x64",
        name: "Visual C++ 2008 (64 bits)",
        winget_id: "Microsoft.VCRedist.2008.x64",
        why: "Jogos e programas antigos (erro de MSVCR90.dll).",
        check: Check::VcOld("2008", Arch::X64),
    },
    RtDef {
        id: "vc2008-x86",
        name: "Visual C++ 2008 (32 bits)",
        winget_id: "Microsoft.VCRedist.2008.x86",
        why: "Jogos de 2008 a 2011 (erro de MSVCR90.dll).",
        check: Check::VcOld("2008", Arch::X86),
    },
    RtDef {
        id: "vc2005-x64",
        name: "Visual C++ 2005 (64 bits)",
        winget_id: "Microsoft.VCRedist.2005.x64",
        why: "Programas bem antigos de 64 bits (erro de MSVCR80.dll).",
        check: Check::VcOld("2005", Arch::X64),
    },
    RtDef {
        id: "vc2005-x86",
        name: "Visual C++ 2005 (32 bits)",
        winget_id: "Microsoft.VCRedist.2005.x86",
        why: "Jogos de 2005 a 2009 (erro de MSVCR80.dll).",
        check: Check::VcOld("2005", Arch::X86),
    },
    RtDef {
        id: "directx-2010",
        name: "DirectX (junho de 2010)",
        winget_id: "Microsoft.DirectX",
        why: "Jogos com DirectX 9, 10 e 11 antigos pedem d3dx9_43.dll, xinput1_3.dll ou XAudio2; o Windows não traz esses arquivos.",
        check: Check::DirectX,
    },
    RtDef {
        id: "dotnet-desktop-8",
        name: ".NET Desktop Runtime 8 (64 bits)",
        winget_id: "Microsoft.DotNet.DesktopRuntime.8",
        why: "Launchers, mods e ferramentas atuais feitos em .NET (ex.: gerenciadores de mods).",
        check: Check::DesktopRuntime("8"),
    },
    RtDef {
        id: "dotnet-desktop-6",
        name: ".NET Desktop Runtime 6 (64 bits)",
        winget_id: "Microsoft.DotNet.DesktopRuntime.6",
        why: "Ferramentas e launchers um pouco mais antigos ainda pedem a versão 6.",
        check: Check::DesktopRuntime("6"),
    },
    RtDef {
        id: NETFX3_ID,
        name: ".NET Framework 3.5",
        winget_id: "",
        why: "Jogos e programas antigos (até ~2012) param na abertura sem ele. Vem do Windows Update: precisa de internet e administrador.",
        check: Check::NetFx3,
    },
];

/// Detecta quais componentes já estão instalados. Só lê registro e arquivos, mas varre as
/// chaves de desinstalação. Bloqueia: chame fora da thread da interface.
pub fn detect_runtimes() -> Vec<Runtime> {
    let names = uninstall_names();
    RUNTIMES
        .iter()
        .map(|d| Runtime {
            id: d.id,
            name: d.name,
            winget_id: d.winget_id,
            installed: is_installed(d.check, &names),
            why: d.why,
        })
        .collect()
}

fn is_installed(check: Check, names: &[String]) -> bool {
    match check {
        Check::Vc14(arch) => vc14_installed(arch),
        Check::VcOld(year, arch) => names.iter().any(|n| vc_name_matches(n, year, arch)),
        Check::DirectX => sys::env_path("SystemRoot").join(r"System32\d3dx9_43.dll").exists(),
        Check::DesktopRuntime(major) => desktop_runtime_installed(major),
        Check::NetFx3 => netfx3_installed(),
    }
}

fn dword(root: &RegKey, path: &str, name: &str) -> Option<u32> {
    root.open_subkey_with_flags(path, KEY_READ).ok()?.get_value::<u32, _>(name).ok()
}

fn vc14_installed(arch: Arch) -> bool {
    let a = match arch {
        Arch::X64 => "x64",
        Arch::X86 => "x86",
    };
    let lm = RegKey::predef(HKEY_LOCAL_MACHINE);
    [
        format!(r"SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\{}", a),
        format!(r"SOFTWARE\WOW6432Node\Microsoft\VisualStudio\14.0\VC\Runtimes\{}", a),
    ]
    .iter()
    .any(|p| dword(&lm, p, "Installed") == Some(1))
}

/// Confere se um nome de "Programas e Recursos" é o Visual C++ `year` na arquitetura pedida.
/// Os nomes variam por ano: "… 2008 Redistributable - x64 …", "… 2010  x86 Redistributable …",
/// "… 2013 Redistributable (x64) …", e o 2005 de 32 bits nem cita a arquitetura.
fn vc_name_matches(name: &str, year: &str, arch: Arch) -> bool {
    let low = name.to_ascii_lowercase();
    if !low.contains(&format!("microsoft visual c++ {}", year)) {
        return false;
    }
    // Ignora o que não é o redistribuível (ex.: ferramentas de compilação).
    if !(low.contains("redistributable") || low.contains("runtime")) {
        return false;
    }
    name_arch(&low) == arch
}

fn name_arch(low: &str) -> Arch {
    if low.contains("x64") || low.contains("amd64") || low.contains("64-bit") || low.contains("64 bits") {
        Arch::X64
    } else {
        Arch::X86
    }
}

/// Nomes (DisplayName) de tudo o que aparece em "Programas e Recursos": 64 e 32 bits, máquina e usuário.
fn uninstall_names() -> Vec<String> {
    const PATHS: [&str; 2] = [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
    ];
    let mut out = Vec::new();
    for hive in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
        let root = RegKey::predef(hive);
        for p in PATHS {
            let Ok(k) = root.open_subkey_with_flags(p, KEY_READ) else { continue };
            for sub in k.enum_keys().flatten() {
                if let Ok(sk) = k.open_subkey_with_flags(&sub, KEY_READ) {
                    if let Ok(n) = sk.get_value::<String, _>("DisplayName") {
                        if !n.trim().is_empty() {
                            out.push(n);
                        }
                    }
                }
            }
        }
    }
    out
}

fn desktop_runtime_installed(major: &str) -> bool {
    const KEY: &str = r"SOFTWARE\dotnet\Setup\InstalledVersions\x64\sharedfx\Microsoft.WindowsDesktop.App";
    let prefix = format!("{}.", major);
    let lm = RegKey::predef(HKEY_LOCAL_MACHINE);
    // O instalador do .NET grava esta chave na visão de 32 bits (WOW6432Node); confere as duas.
    let in_reg = [KEY_READ | KEY_WOW64_32KEY, KEY_READ | KEY_WOW64_64KEY].iter().any(|&flags| {
        lm.open_subkey_with_flags(KEY, flags)
            .map(|k| k.enum_values().flatten().any(|(n, _)| n.starts_with(&prefix)))
            .unwrap_or(false)
    });
    in_reg || dir_has_prefix(&program_files().join(r"dotnet\shared\Microsoft.WindowsDesktop.App"), &prefix)
}

fn program_files() -> PathBuf {
    std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"))
}

fn dir_has_prefix(dir: &Path, prefix: &str) -> bool {
    std::fs::read_dir(dir)
        .map(|rd| rd.flatten().any(|e| e.path().is_dir() && e.file_name().to_string_lossy().starts_with(prefix)))
        .unwrap_or(false)
}

fn netfx3_installed() -> bool {
    let lm = RegKey::predef(HKEY_LOCAL_MACHINE);
    dword(&lm, r"SOFTWARE\Microsoft\NET Framework Setup\NDP\v3.5", "Install") == Some(1)
}

// ---------------------------------------------------------------- winget

/// O winget (Instalador de Aplicativos) responde neste PC.
/// Bloqueia: chame fora da thread da interface.
pub fn winget_available() -> bool {
    sys::run_timeout("winget.exe", &["--version"], Duration::from_secs(20)).is_ok()
}

const fn hr(code: u32) -> i32 {
    code as i32
}

const UPDATE_NOT_APPLICABLE: i32 = hr(0x8A15_002B);
const PACKAGE_ALREADY_INSTALLED: i32 = hr(0x8A15_0061);
const INSTALL_ALREADY_INSTALLED: i32 = hr(0x8A15_010D);
const INSTALL_DOWNGRADE: i32 = hr(0x8A15_010E);
const REBOOT_REQUIRED_TO_FINISH: i32 = hr(0x8A15_0109);
const REBOOT_INITIATED: i32 = hr(0x8A15_010B);
const NO_APPLICATIONS_FOUND: i32 = hr(0x8A15_0014);
const REBOOT_REQUIRED_FOR_INSTALL: i32 = hr(0x8A15_010A);
const CANCELLED_BY_USER: i32 = hr(0x8A15_010C);

/// Traduz o código de saída do `winget install` numa mensagem para a pessoa.
fn winget_outcome(name: &str, code: i32) -> Result<String, String> {
    match code {
        0 => Ok(format!("{} instalado.", name)),
        PACKAGE_ALREADY_INSTALLED | INSTALL_ALREADY_INSTALLED | INSTALL_DOWNGRADE | UPDATE_NOT_APPLICABLE => {
            Ok(format!("{} já estava instalado.", name))
        }
        REBOOT_REQUIRED_TO_FINISH | REBOOT_INITIATED => Ok(format!("{} instalado. Reinicie o PC para concluir.", name)),
        NO_APPLICATIONS_FOUND => Err(format!("O winget não encontrou o pacote de {}.", name)),
        REBOOT_REQUIRED_FOR_INSTALL => Err(format!("{}: reinicie o PC e tente de novo.", name)),
        CANCELLED_BY_USER => Err(format!("A instalação de {} foi cancelada.", name)),
        c => Err(format!("Falha ao instalar {} (código do winget 0x{:08X}).", name, c as u32)),
    }
}

const EXIT_MARK: &str = "PULSO_EXIT=";

/// Lê o código de saída que o script de PowerShell imprime no fim.
fn parse_exit(out: &str) -> Option<i32> {
    out.lines()
        .rev()
        .find_map(|l| l.trim().strip_prefix(EXIT_MARK))
        .and_then(|v| v.trim().parse::<i64>().ok())
        .map(|v| v as i32)
}

/// Instala um pacote do winget pelo id exato. `id` tem que vir das tabelas fixas deste arquivo.
fn winget_install(id: &str, name: &str) -> Result<String, String> {
    if !winget_available() {
        return Err("O winget (Instalador de Aplicativos) não foi encontrado neste PC. Instale-o pela Microsoft Store.".into());
    }
    // O código de saída do winget só chega inteiro pelo $LASTEXITCODE (o texto é traduzido).
    let script = format!(
        "& winget.exe install --id '{}' --exact --silent --accept-source-agreements --accept-package-agreements --disable-interactivity | Out-Null; \"{}$LASTEXITCODE\"",
        sys::ps_quote(id),
        EXIT_MARK
    );
    let out = sys::ps_timeout(&script, INSTALL_TIMEOUT).map_err(|e| {
        if e.contains("demorou") {
            format!("A instalação de {} passou de {} minutos e foi interrompida.", name, INSTALL_TIMEOUT.as_secs() / 60)
        } else {
            format!("Falha ao instalar {}: {}", name, e)
        }
    })?;
    let code = parse_exit(&out).ok_or_else(|| format!("Não deu para ler o resultado do winget ao instalar {}.", name))?;
    winget_outcome(name, code)
}

/// Instala um componente de [`detect_runtimes`] pelo `id` (ex.: "vc2015-x64").
/// Só aceita ids da tabela fixa. Antes, quem chama deve criar o ponto de restauração
/// (`crate::engine::ensure_restore_point`).
/// Bloqueia (até 10 min): chame fora da thread da interface.
pub fn install(rt_id: &str) -> Result<String, String> {
    let Some(d) = RUNTIMES.iter().find(|d| d.id == rt_id) else {
        return Err(format!("Componente desconhecido: {}", rt_id));
    };
    if d.id == NETFX3_ID {
        return install_netfx3();
    }
    winget_install(d.winget_id, d.name)
}

fn install_netfx3() -> Result<String, String> {
    if !sys::is_admin() {
        return Err("Instalar o .NET Framework 3.5 precisa do PulsoPC aberto como administrador.".into());
    }
    sys::ps_timeout(
        "$r = Enable-WindowsOptionalFeature -Online -FeatureName NetFx3 -All -NoRestart -ErrorAction Stop; if ($r.RestartNeeded) { 'REBOOT' } else { 'OK' }",
        INSTALL_TIMEOUT,
    )
    .map(|out| {
        if out.contains("REBOOT") {
            ".NET Framework 3.5 instalado. Reinicie o PC para concluir.".to_string()
        } else {
            ".NET Framework 3.5 instalado.".to_string()
        }
    })
    .map_err(|e| format!("Falha ao instalar o .NET Framework 3.5 (precisa de internet e do Windows Update): {}", e))
}

// ---------------------------------------------------------------- apps úteis

#[derive(Clone, Copy, Debug)]
pub struct App {
    pub name: &'static str,
    pub winget_id: &'static str,
    pub what: &'static str,
}

/// Lista curta de programas gratuitos e conhecidos. Todos os ids foram conferidos com
/// `winget show --id <id> --exact`. O NVIDIA App não está no winget, então fica de fora
/// (o caminho dele é [`gpu_driver_action`]); o AMD Software também não está.
pub const USEFUL_APPS: &[App] = &[
    App { name: "7-Zip", winget_id: "7zip.7zip", what: "Abre e cria arquivos .zip, .rar e .7z." },
    App { name: "Steam", winget_id: "Valve.Steam", what: "Loja e biblioteca de jogos da Valve." },
    App { name: "Discord", winget_id: "Discord.Discord", what: "Voz e chat para jogar em grupo." },
    App { name: "OBS Studio", winget_id: "OBSProject.OBSStudio", what: "Grava e transmite a tela e os jogos." },
    App {
        name: "MSI Afterburner",
        winget_id: "Guru3D.Afterburner",
        what: "Mostra FPS, temperatura e uso da placa de vídeo durante o jogo.",
    },
    App { name: "HWiNFO", winget_id: "REALiX.HWiNFO", what: "Sensores detalhados de temperatura, clock e consumo." },
    App { name: "CrystalDiskInfo", winget_id: "CrystalDewWorld.CrystalDiskInfo", what: "Saúde e temperatura do SSD e do HD." },
];

/// Assistente oficial da Intel para drivers (conferido no winget).
const INTEL_DSA: &str = "Intel.IntelDriverAndSupportAssistant";

/// Ids do winget de [`USEFUL_APPS`] que já estão instalados.
/// Usa um único `winget export` (bem mais rápido que um `winget list` por app) e completa
/// procurando o nome do app em "Programas e Recursos" (cobre o caso de o winget falhar).
/// Bloqueia: chame fora da thread da interface.
pub fn installed_apps_by_id() -> Vec<String> {
    let exported = winget_export_ids().unwrap_or_default();
    let names: Vec<String> = uninstall_names().iter().map(|n| n.to_lowercase()).collect();
    USEFUL_APPS
        .iter()
        .filter(|a| {
            exported.iter().any(|i| i.eq_ignore_ascii_case(a.winget_id))
                || names.iter().any(|n| n.contains(&a.name.to_lowercase()))
        })
        .map(|a| a.winget_id.to_string())
        .collect()
}

fn winget_export_ids() -> Option<Vec<String>> {
    let path = std::env::temp_dir().join(format!("pulsopc-winget-export-{}.json", std::process::id()));
    let p = path.to_string_lossy().to_string();
    // O export pode sair com erro quando algum pacote não tem origem, mas o arquivo é gravado.
    let _ = sys::run_timeout(
        "winget.exe",
        &["export", "-o", &p, "--source", "winget", "--accept-source-agreements", "--disable-interactivity"],
        Duration::from_secs(120),
    );
    let text = std::fs::read_to_string(&path).ok();
    let _ = std::fs::remove_file(&path);
    text.map(|t| parse_export_ids(&t))
}

/// Lê os `PackageIdentifier` de um arquivo gerado por `winget export`.
fn parse_export_ids(json: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json.trim_start_matches('\u{feff}')) else {
        return Vec::new();
    };
    v.get("Sources")
        .and_then(|s| s.as_array())
        .map(|sources| {
            sources
                .iter()
                .filter_map(|s| s.get("Packages").and_then(|p| p.as_array()))
                .flatten()
                .filter_map(|p| p.get("PackageIdentifier").and_then(|i| i.as_str()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

/// Id aceito por [`install_app`]: um de [`USEFUL_APPS`] ou o assistente de drivers da Intel.
fn allowed_app(winget_id: &str) -> Option<(&'static str, &'static str)> {
    if let Some(a) = USEFUL_APPS.iter().find(|a| a.winget_id == winget_id) {
        return Some((a.winget_id, a.name));
    }
    (winget_id == INTEL_DSA).then_some((INTEL_DSA, "Intel Driver & Support Assistant"))
}

/// Instala um app de [`USEFUL_APPS`] (ou o assistente de drivers da Intel indicado por
/// [`gpu_driver_action`]). Qualquer outro id é recusado. Antes, quem chama deve criar o ponto
/// de restauração (`crate::engine::ensure_restore_point`).
/// Bloqueia (até 10 min): chame fora da thread da interface.
pub fn install_app(winget_id: &str) -> Result<String, String> {
    match allowed_app(winget_id) {
        Some((id, name)) => winget_install(id, name),
        None => Err(format!("App fora da lista do PulsoPC: {}", winget_id)),
    }
}

// ---------------------------------------------------------------- driver de vídeo

/// O que oferecer para atualizar o driver de vídeo: `(rótulo, destino)`.
/// O destino é uma página oficial (começa com `https://`: abra no navegador) ou um id do winget
/// (instale com [`install_app`]). O PulsoPC nunca baixa drivers de fontes não oficiais.
/// Com mais de uma placa, a dedicada vem primeiro: NVIDIA, depois AMD, depois Intel.
/// `None` se a placa ainda não foi detectada ou não é de nenhum dos três.
pub fn gpu_driver_action() -> Option<(String, String)> {
    let h = crate::profile::hw();
    driver_action_for(h.nvidia, h.amd, h.intel_gpu)
}

fn driver_action_for(nvidia: bool, amd: bool, intel: bool) -> Option<(String, String)> {
    if nvidia {
        // O NVIDIA App não está publicado no winget (conferido), então vai para a página oficial.
        Some(("Baixar o driver NVIDIA (site oficial)".into(), "https://www.nvidia.com/pt-br/drivers/".into()))
    } else if amd {
        Some(("Baixar o driver AMD (site oficial)".into(), "https://www.amd.com/pt/support/download/drivers.html".into()))
    } else if intel {
        Some(("Instalar o assistente de drivers da Intel".into(), INTEL_DSA.into()))
    } else {
        None
    }
}

// ---------------------------------------------------------------- testes

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn id_seguro(id: &str) -> bool {
        !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '+' || c == '-')
    }

    #[test]
    fn runtime_ids_unicos() {
        let ids: HashSet<_> = RUNTIMES.iter().map(|d| d.id).collect();
        assert_eq!(ids.len(), RUNTIMES.len());
        let wg: Vec<_> = RUNTIMES.iter().map(|d| d.winget_id).filter(|w| !w.is_empty()).collect();
        let set: HashSet<_> = wg.iter().collect();
        assert_eq!(set.len(), wg.len());
        assert!(wg.iter().all(|w| id_seguro(w)));
        // Só o .NET 3.5 fica fora do winget.
        assert_eq!(RUNTIMES.iter().filter(|d| d.winget_id.is_empty()).count(), 1);
    }

    #[test]
    fn app_ids_unicos() {
        let ids: HashSet<_> = USEFUL_APPS.iter().map(|a| a.winget_id).collect();
        assert_eq!(ids.len(), USEFUL_APPS.len());
        assert!(USEFUL_APPS.iter().all(|a| id_seguro(a.winget_id)));
        assert!(id_seguro(INTEL_DSA));
    }

    #[test]
    fn recusa_ids_desconhecidos() {
        assert!(install("nao-existe").is_err());
        assert!(install("Microsoft.VCRedist.2015+.x64").is_err()); // id do winget não é id interno
        assert!(install_app("Evil.Package").is_err());
        assert!(install_app("7zip.7zip'; Remove-Item C:\\ -Recurse").is_err());
        assert!(allowed_app("7zip.7zip").is_some());
        assert!(allowed_app(INTEL_DSA).is_some());
        assert!(allowed_app("Nvidia.NVIDIAApp").is_none());
    }

    #[test]
    fn le_export_do_winget() {
        let sample = "\u{feff}{\"$schema\":\"https://aka.ms/winget-packages.schema.2.0.json\",\"CreationDate\":\"2026-12-03T10:00:00.000-00:00\",\
            \"Sources\":[{\"Packages\":[{\"PackageIdentifier\":\"7zip.7zip\"},{\"PackageIdentifier\":\"Valve.Steam\"}],\
            \"SourceDetails\":{\"Argument\":\"https://cdn.winget.microsoft.com/cache\",\"Identifier\":\"Microsoft.Winget.Source_8wekyb3d8bbwe\",\"Name\":\"winget\",\"Type\":\"Microsoft.PreIndexed.Package\"}}],\
            \"WinGetVersion\":\"1.30.310\"}";
        assert_eq!(parse_export_ids(sample), vec!["7zip.7zip".to_string(), "Valve.Steam".to_string()]);
        assert!(parse_export_ids("lixo").is_empty());
        assert!(parse_export_ids("{}").is_empty());
    }

    #[test]
    fn nomes_do_visual_cpp() {
        assert!(vc_name_matches("Microsoft Visual C++ 2013 Redistributable (x64) - 12.0.40664", "2013", Arch::X64));
        assert!(!vc_name_matches("Microsoft Visual C++ 2013 Redistributable (x64) - 12.0.40664", "2013", Arch::X86));
        assert!(vc_name_matches("Microsoft Visual C++ 2010  x86 Redistributable - 10.0.40219", "2010", Arch::X86));
        assert!(vc_name_matches("Microsoft Visual C++ 2008 Redistributable - x64 9.0.30729.6161", "2008", Arch::X64));
        assert!(vc_name_matches("Microsoft Visual C++ 2005 Redistributable", "2005", Arch::X86));
        assert!(!vc_name_matches("Microsoft Visual C++ 2005 Redistributable", "2008", Arch::X86));
    }

    #[test]
    fn codigos_do_winget() {
        assert!(winget_outcome("X", 0).is_ok());
        assert!(winget_outcome("X", PACKAGE_ALREADY_INSTALLED).is_ok());
        assert!(winget_outcome("X", UPDATE_NOT_APPLICABLE).is_ok());
        assert!(winget_outcome("X", NO_APPLICATIONS_FOUND).is_err());
        assert!(winget_outcome("X", 1).is_err());
        assert_eq!(parse_exit("algo\r\nPULSO_EXIT=-1978335135\r\n"), Some(PACKAGE_ALREADY_INSTALLED));
        assert_eq!(parse_exit("PULSO_EXIT=0"), Some(0));
        assert_eq!(parse_exit("PULSO_EXIT="), None);
    }

    #[test]
    fn driver_de_video() {
        assert!(driver_action_for(true, false, true).is_some_and(|(_, d)| d.contains("nvidia.com")));
        assert!(driver_action_for(false, true, false).is_some_and(|(_, d)| d.contains("amd.com")));
        assert_eq!(driver_action_for(false, false, true).map(|(_, d)| d), Some(INTEL_DSA.to_string()));
        assert!(driver_action_for(false, false, false).is_none());
    }
}
