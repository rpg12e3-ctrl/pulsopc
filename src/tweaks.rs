//! Catálogo de ajustes reversíveis ("tweaks").
//! Cada ajuste é uma lista de operações: valor de registro, tipo de início de
//! serviço ou um par de comandos (ler estado / aplicar / desfazer).
//! O estado anterior é guardado antes de aplicar, para poder desfazer.

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Cat {
    Privacy,
    Gaming,
    Cpu,
    Gpu,
    Performance,
    Network,
    Storage,
    Services,
    Input,
    Explorer,
    Debloat,
    Power,
}

impl Cat {
    pub const ALL: [Cat; 12] = [
        Cat::Gaming,
        Cat::Cpu,
        Cat::Gpu,
        Cat::Performance,
        Cat::Network,
        Cat::Input,
        Cat::Storage,
        Cat::Power,
        Cat::Services,
        Cat::Privacy,
        Cat::Explorer,
        Cat::Debloat,
    ];
    pub fn label(&self) -> &'static str {
        match self {
            Cat::Privacy => "Privacidade e Telemetria",
            Cat::Gaming => "Jogos",
            Cat::Cpu => "CPU e Kernel",
            Cat::Gpu => "GPU",
            Cat::Performance => "Desempenho e Interface",
            Cat::Network => "Rede",
            Cat::Storage => "Armazenamento / SSD",
            Cat::Services => "Serviços",
            Cat::Input => "Mouse e Teclado",
            Cat::Explorer => "Explorer e Barra de Tarefas",
            Cat::Debloat => "Debloat",
            Cat::Power => "Energia",
        }
    }
    pub fn short(&self) -> &'static str {
        match self {
            Cat::Privacy => "Privacidade",
            Cat::Gaming => "Jogos",
            Cat::Cpu => "CPU",
            Cat::Gpu => "GPU",
            Cat::Performance => "Sistema",
            Cat::Network => "Rede",
            Cat::Storage => "Disco",
            Cat::Services => "Serviços",
            Cat::Input => "Entrada",
            Cat::Explorer => "Explorer",
            Cat::Debloat => "Bloatware",
            Cat::Power => "Energia",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Root {
    Cu,
    Lm,
}

#[derive(Clone, Copy, Debug)]
pub enum Val {
    D(u32),
    S(&'static str),
    /// Valor binário (REG_BINARY).
    B(&'static [u8]),
}

#[derive(Clone, Copy, Debug)]
pub enum Op {
    /// Grava um valor de registro.
    Reg(Root, &'static str, &'static str, Val),
    /// Muda o tipo de início de um serviço (4 = desativado, 3 = manual).
    Svc(&'static str, u32),
    /// PowerShell: `check` imprime o estado atual; aplicado quando é igual a `want`.
    /// `revert` recebe o estado guardado em `{value}`.
    Cmd {
        check: &'static str,
        want: &'static str,
        apply: &'static str,
        revert: &'static str,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Risk {
    Low,
    Medium,
    High,
}

impl Risk {
    pub fn label(&self) -> &'static str {
        match self {
            Risk::Low => "Seguro",
            Risk::Medium => "Risco médio",
            Risk::High => "Risco alto",
        }
    }
    /// Peso na nota de desempenho (estimado).
    pub fn weight(&self) -> u32 {
        match self {
            Risk::Low => 3,
            Risk::Medium => 2,
            Risk::High => 1,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Restart {
    None,
    Explorer,
    Logon,
    Reboot,
}

impl Restart {
    pub fn label(&self) -> Option<&'static str> {
        match self {
            Restart::None => None,
            Restart::Explorer => Some("Reinicia o Explorer"),
            Restart::Logon => Some("Vale após sair e entrar"),
            Restart::Reboot => Some("Vale após reiniciar"),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Otimização de desempenho, entra na Otimização Rápida se for segura.
    Perf,
    /// Muda só a aparência (página Personalização).
    Visual,
    /// Gosto pessoal (página Personalização).
    Preference,
}

pub struct Tweak {
    pub id: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
    pub cat: Cat,
    pub risk: Risk,
    pub restart: Restart,
    pub kind: Kind,
    /// Aparece também na página Input Lag.
    pub input_lag: bool,
    pub ops: &'static [Op],
}

impl Tweak {
    pub fn needs_admin(&self) -> bool {
        self.ops.iter().any(|o| match o {
            Op::Reg(r, ..) => *r == Root::Lm,
            _ => true,
        })
    }
    pub fn weight(&self) -> u32 {
        self.risk.weight()
    }
}

use Op::*;
use Root::*;
use Val::*;

const CDM: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";
const ADV: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const MM: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
const FS: &str = r"SYSTEM\CurrentControlSet\Control\FileSystem";
const GAMES: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games";
const SYSPROF: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile";
const PERS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Themes\Personalize";

macro_rules! tw {
    ($id:expr, $title:expr, $desc:expr, $cat:ident, $risk:ident, $restart:ident, $kind:ident, $il:expr, [$($op:expr),* $(,)?]) => {
        Tweak { id: $id, title: $title, desc: $desc, cat: Cat::$cat, risk: Risk::$risk, restart: Restart::$restart, kind: Kind::$kind, input_lag: $il, ops: &[$($op),*] }
    };
}

/// Desativa tarefas agendadas do Windows (lista de caminhos completos, entre aspas simples).
/// Lido: "Disabled" quando todas as que existem estão desativadas; "none" quando nenhuma existe.
macro_rules! tasks_op {
    ($list:expr) => {
        Cmd {
            check: concat!(
                "$ts = @(", $list, ") | ForEach-Object { Get-ScheduledTask -TaskPath ((Split-Path $_ -Parent) + '\\') -TaskName (Split-Path $_ -Leaf) -ErrorAction SilentlyContinue }; ",
                "if (-not $ts) { 'none' } elseif (@($ts | Where-Object { $_.State -ne 'Disabled' }).Count -eq 0) { 'Disabled' } else { 'Enabled' }"
            ),
            want: "Disabled",
            apply: concat!("@(", $list, ") | ForEach-Object { Disable-ScheduledTask -TaskPath ((Split-Path $_ -Parent) + '\\') -TaskName (Split-Path $_ -Leaf) -ErrorAction SilentlyContinue | Out-Null }"),
            revert: concat!(
                "if ('{value}' -eq 'Enabled') { @(", $list, ") | ForEach-Object { Enable-ScheduledTask -TaskPath ((Split-Path $_ -Parent) + '\\') -TaskName (Split-Path $_ -Leaf) -ErrorAction SilentlyContinue | Out-Null } }"
            ),
        }
    };
}

/// Começo dos comandos de placa de rede: a placa física conectada (ou "none").
macro_rules! nic_prefix {
    () => {
        "$a = Get-NetAdapter -Physical -ErrorAction SilentlyContinue | Where-Object { $_.Status -eq 'Up' } | Select-Object -First 1; if (-not $a) { 'none'; exit }; $Adapter = $a.Name; "
    };
}

/// Propriedade avançada da placa de rede pela palavra-chave padrão (não depende do idioma).
macro_rules! nic_adv_op {
    ($kw:expr, $val:expr) => {
        Cmd {
            check: concat!(nic_prefix!(), "$p = Get-NetAdapterAdvancedProperty -Name $Adapter -RegistryKeyword '", $kw, "' -ErrorAction SilentlyContinue; if (-not $p) { 'none' } else { ($p.RegistryValue -join '') }"),
            want: $val,
            apply: concat!(nic_prefix!(), "Set-NetAdapterAdvancedProperty -Name $Adapter -RegistryKeyword '", $kw, "' -RegistryValue '", $val, "' -NoRestart -ErrorAction Stop"),
            revert: concat!(nic_prefix!(), "if ('{value}' -match '^\\d+$') { Set-NetAdapterAdvancedProperty -Name $Adapter -RegistryKeyword '", $kw, "' -RegistryValue '{value}' -NoRestart }"),
        }
    };
}

const APPCOMPAT: &str = r"SOFTWARE\Policies\Microsoft\Windows\AppCompat";
const APPPRIV: &str = r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy";

pub static TWEAKS: &[Tweak] = &[
    // ---------------- Jogos ----------------
    tw!("enable-game-mode", "Ativar o Modo de Jogo", "Deixa o Windows dar prioridade ao jogo aberto e segurar tarefas de fundo enquanto você joga.", Gaming, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\GameBar", "AutoGameModeEnabled", D(1)),
        Reg(Cu, r"SOFTWARE\Microsoft\GameBar", "AllowAutoGameMode", D(1)),
    ]),
    tw!("disable-game-dvr", "Desativar gravação em segundo plano (Game DVR)", "Para a captura contínua de vídeo do Xbox Game Bar, que consome GPU e disco durante o jogo.", Gaming, Low, Logon, Perf, true, [
        Reg(Cu, r"System\GameConfigStore", "GameDVR_Enabled", D(0)),
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\GameDVR", "AppCaptureEnabled", D(0)),
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\GameDVR", "AllowGameDVR", D(0)),
    ]),
    tw!("disable-gamebar-startup-panel", "Esconder o painel inicial da Game Bar", "Evita que o painel da Game Bar apareça ao abrir jogos.", Gaming, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\GameBar", "ShowStartupPanel", D(0)),
    ]),
    tw!("enable-hags", "Agendamento de GPU acelerado por hardware", "Deixa a placa de vídeo gerenciar a própria fila de trabalho, reduzindo a latência de quadros.", Gaming, Medium, Reboot, Perf, true, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "HwSchMode", D(2)),
    ]),
    tw!("optimize-games-scheduling", "Prioridade máxima para jogos no agendador", "Coloca a tarefa multimídia \"Games\" com prioridade de GPU 8, prioridade 6 e categoria Alta.", Gaming, Low, Reboot, Perf, true, [
        Reg(Lm, GAMES, "GPU Priority", D(8)),
        Reg(Lm, GAMES, "Priority", D(6)),
        Reg(Lm, GAMES, "Scheduling Category", S("High")),
        Reg(Lm, GAMES, "SFIO Priority", S("High")),
        Reg(Lm, SYSPROF, "SystemResponsiveness", D(10)),
    ]),
    tw!("enable-windowed-game-optimizations", "Otimizações para jogos em janela", "Ativa o modo de apresentação moderno do DirectX para jogos em janela e sem borda.", Gaming, Low, None, Perf, true, [
        Reg(Cu, r"SOFTWARE\Microsoft\DirectX\UserGpuPreferences", "DirectXUserGlobalSettings", S("SwapEffectUpgradeEnable=1;")),
    ]),
    tw!("disable-fullscreen-optimizations", "Desativar otimizações de tela cheia", "Faz jogos em tela cheia usarem o modo exclusivo de verdade, com menos atraso de imagem.", Gaming, Low, Logon, Perf, true, [
        Reg(Cu, r"System\GameConfigStore", "GameDVR_FSEBehaviorMode", D(2)),
        Reg(Cu, r"System\GameConfigStore", "GameDVR_HonorUserFSEBehaviorMode", D(1)),
        Reg(Cu, r"System\GameConfigStore", "GameDVR_FSEBehavior", D(2)),
        Reg(Cu, r"System\GameConfigStore", "GameDVR_DXGIHonorFSEWindowsCompatible", D(1)),
    ]),
    tw!("disable-xbox-game-services", "Desativar serviços Xbox", "Desliga os serviços de conta e salvamento do Xbox. Não use se joga títulos do Game Pass.", Gaming, Medium, Reboot, Perf, false, [
        Svc("XblAuthManager", 4), Svc("XblGameSave", 4), Svc("XboxNetApiSvc", 4), Svc("XboxGipSvc", 4),
    ]),
    tw!("disable-toast-notifications", "Silenciar notificações pop-up", "Desliga os avisos que surgem no canto da tela e roubam o foco do jogo.", Gaming, Low, Logon, Preference, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\PushNotifications", "ToastEnabled", D(0)),
    ]),
    // ---------------- CPU e Kernel ----------------
    tw!("disable-power-throttling", "Desativar Power Throttling", "Impede o Windows de reduzir a CPU de programas que ele considera em segundo plano.", Cpu, Low, Reboot, Perf, true, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\Power\PowerThrottling", "PowerThrottlingOff", D(1)),
    ]),
    tw!("prioritize-foreground-app", "Priorizar o programa em primeiro plano", "Dá fatias de tempo maiores de CPU para a janela que você está usando.", Cpu, Low, None, Perf, true, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\PriorityControl", "Win32PrioritySeparation", D(38)),
    ]),
    tw!("disable-core-parking", "Desativar estacionamento de núcleos", "Mantém todos os núcleos da CPU acordados no plano de energia atual.", Cpu, Low, None, Perf, true, [
        Cmd {
            check: "$o = powercfg /qh scheme_current sub_processor CPMINCORES | Out-String; $m = [regex]::Matches($o, '0x([0-9a-fA-F]{8})'); if ($m.Count -ge 2) { [Convert]::ToInt32($m[$m.Count - 2].Groups[1].Value, 16) } else { 'x' }",
            want: "100",
            apply: "powercfg -setacvalueindex scheme_current sub_processor CPMINCORES 100; powercfg -setactive scheme_current",
            revert: "if ('{value}' -ne 'x') { powercfg -setacvalueindex scheme_current sub_processor CPMINCORES {value}; powercfg -setactive scheme_current }",
        },
    ]),
    tw!("disable-dynamic-tick", "Desativar tick dinâmico", "Mantém o relógio do kernel batendo em ritmo fixo, o que deixa os tempos de quadro mais estáveis.", Cpu, Medium, Reboot, Perf, true, [
        Cmd {
            check: "$o = (bcdedit /enum '{current}' | Out-String); if ($LASTEXITCODE -ne 0) { throw 'bcdedit precisa de administrador' }; if ($o -match '(?im)^\\s*disabledynamictick\\s+(\\S+)') { if ($matches[1] -match '(?i)^(yes|sim|true|1)$') { 'yes' } else { 'no' } } else { 'absent' }",
            want: "yes",
            apply: "bcdedit /set disabledynamictick yes | Out-Null",
            revert: "if ('{value}' -eq 'absent') { bcdedit /deletevalue disabledynamictick | Out-Null } else { bcdedit /set disabledynamictick {value} | Out-Null }",
        },
    ]),
    tw!("remove-forced-hpet", "Remover o HPET forçado no boot", "Apaga o \"useplatformclock\" da entrada de boot e devolve ao Windows a escolha do relógio.", Cpu, Low, Reboot, Perf, true, [
        Cmd {
            check: "$o = (bcdedit /enum '{current}' | Out-String); if ($LASTEXITCODE -ne 0) { throw 'bcdedit precisa de administrador' }; if ($o -match '(?im)^\\s*useplatformclock\\s+(\\S+)') { if ($matches[1] -match '(?i)^(yes|sim|true|1)$') { 'yes' } else { 'no' } } else { 'absent' }",
            want: "absent",
            apply: "bcdedit /deletevalue useplatformclock | Out-Null",
            revert: "if ('{value}' -eq 'yes') { bcdedit /set useplatformclock true | Out-Null } elseif ('{value}' -eq 'no') { bcdedit /set useplatformclock false | Out-Null }",
        },
    ]),
    tw!("enable-global-timer-resolution", "Resolução de timer global", "Permite que um jogo peça timer de alta precisão para todo o sistema (Windows 11).", Cpu, Low, Reboot, Perf, true, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\Session Manager\kernel", "GlobalTimerResolutionRequests", D(1)),
    ]),
    tw!("disable-paging-executive", "Manter o kernel na RAM", "Impede que partes do kernel e dos drivers sejam enviadas para o arquivo de paginação.", Cpu, Low, Reboot, Perf, false, [
        Reg(Lm, MM, "DisablePagingExecutive", D(1)),
    ]),
    tw!("disable-memory-compression", "Desativar compressão de memória", "Evita gastar CPU comprimindo a RAM. Bom com 16 GB ou mais.", Cpu, Medium, Reboot, Perf, false, [
        Cmd {
            check: "$a = Get-MMAgent -ErrorAction Stop; if ($a.MemoryCompression) { 'on' } else { 'off' }",
            want: "off",
            apply: "Disable-MMAgent -MemoryCompression",
            revert: "if ('{value}' -eq 'on') { Enable-MMAgent -MemoryCompression }",
        },
    ]),
    tw!("disable-cpu-mitigations", "Desativar mitigações Spectre/Meltdown", "Ganha desempenho em CPUs antigas, mas reduz a proteção contra essas falhas.", Cpu, High, Reboot, Perf, false, [
        Reg(Lm, MM, "FeatureSettingsOverride", D(3)),
        Reg(Lm, MM, "FeatureSettingsOverrideMask", D(3)),
    ]),
    tw!("disable-vbs", "Desativar Segurança Baseada em Virtualização (VBS)", "Desliga a virtualização que o Windows usa para isolar partes do sistema. Em muitos PCs devolve FPS, mas reduz a proteção contra malware e alguns anti-cheats podem exigir ela ligada.", Cpu, High, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\DeviceGuard", "EnableVirtualizationBasedSecurity", D(0)),
    ]),
    tw!("disable-hvci", "Desativar Integridade de Memória (HVCI)", "Tira a camada de virtualização que verifica drivers. Ganha FPS, mas alguns anti-cheats exigem ela ligada.", Cpu, High, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity", "Enabled", D(0)),
    ]),
    // ---------------- GPU ----------------
    tw!("disable-mpo", "Desativar Multiplane Overlay (MPO)", "Corrige cintilação e travadinhas em alguns monitores e placas.", Gpu, Medium, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Microsoft\Windows\Dwm", "OverlayTestMode", D(5)),
    ]),
    tw!("increase-tdr-delay", "Aumentar tempo de recuperação da GPU", "Dá 10 segundos para a placa responder antes do Windows reiniciar o driver.", Gpu, Low, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers", "TdrDelay", D(10)),
    ]),
    tw!("gpu-msi-mode", "Interrupções MSI na placa de vídeo", "Faz a GPU usar interrupções por mensagem, com menos atraso que as de linha.", Gpu, Medium, Reboot, Perf, true, [
        Cmd {
            check: "$g = Get-CimInstance Win32_VideoController | Where-Object { $_.PNPDeviceID -like 'PCI*' } | Sort-Object AdapterRAM -Descending | Select-Object -First 1; if (-not $g) { 'nogpu'; exit }; $p = \"HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\$($g.PNPDeviceID)\\Device Parameters\\Interrupt Management\\MessageSignaledInterruptProperties\"; if (-not (Test-Path -LiteralPath $p)) { 'nomsi'; exit }; $v = (Get-ItemProperty -LiteralPath $p -Name MSISupported -ErrorAction SilentlyContinue).MSISupported; if ($null -ne $v) { \"$v\" } else { 'absent' }",
            want: "1",
            apply: "$g = Get-CimInstance Win32_VideoController | Where-Object { $_.PNPDeviceID -like 'PCI*' } | Sort-Object AdapterRAM -Descending | Select-Object -First 1; $p = \"HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\$($g.PNPDeviceID)\\Device Parameters\\Interrupt Management\\MessageSignaledInterruptProperties\"; if (Test-Path -LiteralPath $p) { Set-ItemProperty -LiteralPath $p -Name MSISupported -Value 1 -Type DWord } else { throw 'sem suporte a MSI' }",
            revert: "$g = Get-CimInstance Win32_VideoController | Where-Object { $_.PNPDeviceID -like 'PCI*' } | Sort-Object AdapterRAM -Descending | Select-Object -First 1; $p = \"HKLM:\\SYSTEM\\CurrentControlSet\\Enum\\$($g.PNPDeviceID)\\Device Parameters\\Interrupt Management\\MessageSignaledInterruptProperties\"; if ('{value}' -eq 'absent') { Remove-ItemProperty -LiteralPath $p -Name MSISupported -ErrorAction SilentlyContinue } elseif ('{value}' -match '^\\d+$') { Set-ItemProperty -LiteralPath $p -Name MSISupported -Value ([int]'{value}') -Type DWord }",
        },
    ]),
    tw!("amd-disable-ulps", "AMD: desativar ULPS", "Impede placas AMD de entrar em sono profundo, o que causa engasgos ao acordar.", Gpu, Medium, Reboot, Perf, false, [
        Cmd {
            check: "$k = Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}' -ErrorAction SilentlyContinue | Where-Object { $null -ne (Get-ItemProperty $_.PSPath -Name EnableUlps -ErrorAction SilentlyContinue) }; if (-not $k) { 'none'; exit }; ($k | ForEach-Object { (Get-ItemProperty $_.PSPath -Name EnableUlps).EnableUlps }) -join ','",
            want: "0",
            apply: "Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}' | Where-Object { $null -ne (Get-ItemProperty $_.PSPath -Name EnableUlps -ErrorAction SilentlyContinue) } | ForEach-Object { Set-ItemProperty $_.PSPath -Name EnableUlps -Value 0 -Type DWord }",
            revert: "$v = '{value}'.Split(',')[0]; if ($v -match '^\\d+$') { Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}' | Where-Object { $null -ne (Get-ItemProperty $_.PSPath -Name EnableUlps -ErrorAction SilentlyContinue) } | ForEach-Object { Set-ItemProperty $_.PSPath -Name EnableUlps -Value ([int]$v) -Type DWord } }",
        },
    ]),
    // ---------------- Desempenho e Interface ----------------
    tw!("disable-startup-delay", "Remover atraso de inicialização", "Os programas de inicialização abrem logo após o login, sem a espera de 10 segundos.", Performance, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Serialize", "StartupDelayInMSec", D(0)),
    ]),
    tw!("reduce-menu-delay", "Menus mais rápidos", "Zera a espera antes de abrir submenus.", Performance, Low, Logon, Perf, false, [
        Reg(Cu, r"Control Panel\Desktop", "MenuShowDelay", S("0")),
    ]),
    tw!("disable-background-apps", "Bloquear apps em segundo plano", "Impede apps da Loja de rodarem escondidos quando estão fechados.", Performance, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications", "GlobalUserDisabled", D(1)),
    ]),
    tw!("visual-effects-performance", "Efeitos visuais para desempenho", "Desliga sombras e animações do Windows, priorizando velocidade.", Performance, Low, Logon, Visual, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects", "VisualFXSetting", D(3)),
        Reg(Cu, r"Control Panel\Desktop", "UserPreferencesMask", B(&[0x9c, 0x32, 0x07, 0x80, 0x12, 0x00, 0x00, 0x00])),
        Reg(Cu, r"Control Panel\Desktop", "FontSmoothing", S("2")),
    ]),
    tw!("disable-transparency", "Desativar transparência", "Remove o efeito de vidro da barra de tarefas e do menu Iniciar.", Performance, Low, None, Visual, false, [
        Reg(Cu, PERS, "EnableTransparency", D(0)),
    ]),
    tw!("disable-window-animations", "Desativar animação de janelas", "Janelas minimizam e maximizam na hora.", Performance, Low, Logon, Visual, false, [
        Reg(Cu, r"Control Panel\Desktop\WindowMetrics", "MinAnimate", S("0")),
    ]),
    tw!("disable-automatic-updates", "Pausar atualizações automáticas", "O Windows só avisa sobre atualizações e não baixa nada sozinho. Lembre de atualizar manualmente.", Performance, High, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU", "NoAutoUpdate", D(1)),
    ]),
    tw!("exclude-driver-updates", "Não instalar drivers pelo Windows Update", "Evita que o Windows troque o driver de vídeo que você escolheu.", Performance, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate", "ExcludeWUDriversInQualityUpdate", D(1)),
    ]),
    // ---------------- Rede ----------------
    tw!("disable-network-throttling", "Desativar limitação de rede", "Remove o limite que o Windows impõe ao tráfego enquanto toca mídia.", Network, Low, Reboot, Perf, true, [
        Reg(Lm, SYSPROF, "NetworkThrottlingIndex", D(0xffff_ffff)),
    ]),
    tw!("disable-nagle", "Desativar algoritmo de Nagle", "Envia pacotes pequenos na hora, em vez de agrupá-los. Menos atraso em jogos online.", Network, Low, Reboot, Perf, true, [
        Cmd {
            check: "$i = Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces' | Where-Object { (Get-ItemProperty $_.PSPath).DhcpIPAddress -or (Get-ItemProperty $_.PSPath).IPAddress }; if (-not $i) { 'none'; exit }; $ok = $true; foreach ($k in $i) { $p = Get-ItemProperty $k.PSPath; if ($p.TcpAckFrequency -ne 1 -or $p.TCPNoDelay -ne 1) { $ok = $false } }; if ($ok) { 'on' } else { 'off' }",
            want: "on",
            apply: "Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces' | Where-Object { (Get-ItemProperty $_.PSPath).DhcpIPAddress -or (Get-ItemProperty $_.PSPath).IPAddress } | ForEach-Object { Set-ItemProperty $_.PSPath -Name TcpAckFrequency -Value 1 -Type DWord; Set-ItemProperty $_.PSPath -Name TCPNoDelay -Value 1 -Type DWord }",
            revert: "if ('{value}' -ne 'on') { Get-ChildItem 'HKLM:\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces' | ForEach-Object { Remove-ItemProperty $_.PSPath -Name TcpAckFrequency -ErrorAction SilentlyContinue; Remove-ItemProperty $_.PSPath -Name TCPNoDelay -ErrorAction SilentlyContinue } }",
        },
    ]),
    tw!("disable-wu-p2p", "Desativar compartilhamento de atualizações P2P", "O Windows para de usar sua internet para enviar atualizações a outros PCs.", Network, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", D(0)),
    ]),
    tw!("optimize-tcp-autotuning", "Ajuste automático de janela TCP normal", "Deixa o TCP crescer a janela de recepção normalmente, sem limites que derrubam o download.", Network, Low, None, Perf, false, [
        Cmd {
            check: "(Get-NetTCPSetting -SettingName Internet -ErrorAction Stop).AutoTuningLevelLocal.ToString()",
            want: "Normal",
            apply: "netsh int tcp set global autotuninglevel=normal | Out-Null",
            revert: "",
        },
    ]),
    tw!("disable-teredo", "Desativar Teredo", "Desliga o túnel IPv6 antigo, que pode atrapalhar a conexão em alguns jogos.", Network, Medium, None, Perf, false, [
        Cmd {
            check: "(Get-NetTeredoConfiguration).Type",
            want: "Disabled",
            apply: "netsh interface teredo set state disabled | Out-Null",
            revert: "if ('{value}' -ne 'Disabled') { netsh interface teredo set state default | Out-Null }",
        },
    ]),
    tw!("disable-ipv6", "Preferir IPv4 em vez de IPv6", "Faz o Windows usar IPv4 primeiro, evitando rotas IPv6 mais lentas.", Network, Medium, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Services\Tcpip6\Parameters", "DisabledComponents", D(0x20)),
    ]),
    // ---------------- Mouse e Teclado ----------------
    tw!("disable-mouse-acceleration", "Desativar aceleração do mouse", "Movimento 1:1: a mira anda sempre a mesma distância para o mesmo gesto.", Input, Low, Logon, Perf, true, [
        Reg(Cu, r"Control Panel\Mouse", "MouseSpeed", S("0")),
        Reg(Cu, r"Control Panel\Mouse", "MouseThreshold1", S("0")),
        Reg(Cu, r"Control Panel\Mouse", "MouseThreshold2", S("0")),
    ]),
    tw!("optimize-keyboard-response", "Teclado com resposta mais rápida", "Menor espera e repetição mais rápida ao segurar uma tecla.", Input, Low, Logon, Perf, true, [
        Reg(Cu, r"Control Panel\Keyboard", "KeyboardDelay", S("0")),
        Reg(Cu, r"Control Panel\Keyboard", "KeyboardSpeed", S("31")),
    ]),
    tw!("disable-sticky-keys", "Desativar atalho de Teclas de Aderência", "Apertar Shift cinco vezes não abre mais a janela no meio do jogo.", Input, Low, Logon, Perf, true, [
        Reg(Cu, r"Control Panel\Accessibility\StickyKeys", "Flags", S("506")),
    ]),
    tw!("disable-filter-keys", "Desativar atalho de Teclas de Filtragem", "Segurar Shift direito não liga mais as Teclas de Filtragem.", Input, Low, Logon, Perf, true, [
        Reg(Cu, r"Control Panel\Accessibility\Keyboard Response", "Flags", S("122")),
    ]),
    tw!("reduce-input-queue-delay", "Fila de entrada menor", "Reduz o buffer de eventos do mouse e teclado para 20 entradas.", Input, Medium, Reboot, Perf, true, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Services\mouclass\Parameters", "MouseDataQueueSize", D(20)),
        Reg(Lm, r"SYSTEM\CurrentControlSet\Services\kbdclass\Parameters", "KeyboardDataQueueSize", D(20)),
    ]),
    tw!("numlock-on-startup", "Num Lock ligado ao entrar", "O teclado numérico já começa ativo.", Input, Low, Logon, Preference, false, [
        Reg(Cu, r"Control Panel\Keyboard", "InitialKeyboardIndicators", S("2")),
    ]),
    // ---------------- Armazenamento ----------------
    tw!("disable-ntfs-lastaccess", "Não gravar data de último acesso", "Cada leitura de arquivo deixa de gerar uma escrita extra no disco.", Storage, Low, Reboot, Perf, false, [
        Reg(Lm, FS, "NtfsDisableLastAccessUpdate", D(0x8000_0001)),
    ]),
    tw!("disable-8dot3-names", "Desativar nomes curtos 8.3", "Para de criar nomes de arquivo antigos do DOS, acelerando pastas grandes.", Storage, Low, Reboot, Perf, false, [
        Reg(Lm, FS, "NtfsDisable8dot3NameCreation", D(1)),
    ]),
    tw!("optimize-ntfs-memory", "Mais memória para o NTFS", "Aumenta o cache do sistema de arquivos. Bom com 16 GB de RAM ou mais.", Storage, Low, Reboot, Perf, false, [
        Reg(Lm, FS, "NtfsMemoryUsage", D(2)),
    ]),
    tw!("enable-ssd-trim", "Garantir TRIM ligado", "Mantém o SSD informado sobre blocos livres, preservando velocidade e vida útil.", Storage, Low, None, Perf, false, [
        Reg(Lm, FS, "DisableDeleteNotification", D(0)),
    ]),
    tw!("enable-long-paths", "Permitir caminhos longos", "Libera caminhos de arquivo com mais de 260 caracteres.", Storage, Low, None, Perf, false, [
        Reg(Lm, FS, "LongPathsEnabled", D(1)),
    ]),
    tw!("disable-sysmain", "Desativar SysMain (Superfetch)", "Para o pré-carregamento de programas, que pesa no disco. Melhor em SSD.", Storage, Medium, Reboot, Perf, false, [
        Svc("SysMain", 4),
    ]),
    tw!("disable-prefetch", "Desativar Prefetch", "Desliga o registro de arquivos de boot. Só vale a pena em SSD rápido.", Storage, Medium, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters", "EnablePrefetcher", D(0)),
    ]),
    tw!("storage-sense-disable", "Desativar Sensor de Armazenamento", "O Windows para de apagar arquivos sozinho em segundo plano.", Storage, Low, None, Preference, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\StorageSense\Parameters\StoragePolicy", "01", D(0)),
    ]),
    // ---------------- Energia ----------------
    tw!("pagefile-auto", "Arquivo de paginação gerenciado pelo Windows", "Volta o arquivo de paginação para o tamanho automático. Tamanho fixo pequeno ou desligado causa travadas e fechamento de jogos quando a RAM enche.", Storage, Low, Reboot, Perf, false, [
        Cmd {
            check: "if ((Get-CimInstance Win32_ComputerSystem).AutomaticManagedPagefile) { 'auto' } else { 'manual' }",
            want: "auto",
            apply: "Get-CimInstance Win32_ComputerSystem | Set-CimInstance -Property @{ AutomaticManagedPagefile = $true }",
            revert: "if ('{value}' -eq 'manual') { Get-CimInstance Win32_ComputerSystem | Set-CimInstance -Property @{ AutomaticManagedPagefile = $false } }",
        },
    ]),
    tw!("disable-hibernation", "Desativar hibernação", "Apaga o hiberfil.sys (vários GB) e desliga a inicialização rápida.", Power, Low, None, Perf, false, [
        Cmd {
            check: "$v = (Get-ItemProperty 'HKLM:\\SYSTEM\\CurrentControlSet\\Control\\Power' -Name HibernateEnabled -ErrorAction SilentlyContinue).HibernateEnabled; if ($v -eq 0) { 'off' } else { 'on' }",
            want: "off",
            apply: "powercfg /h off",
            revert: "if ('{value}' -eq 'on') { powercfg /h on }",
        },
    ]),
    tw!("disable-usb-selective-suspend", "Desativar suspensão seletiva de USB", "Mouse, teclado e headset USB nunca são desligados para economizar energia.", Power, Low, None, Perf, true, [
        Cmd {
            check: "$o = powercfg /qh scheme_current 2a737441-1930-4402-8d77-b2bebba308a3 48e6b7a6-50f5-4782-a5d4-53bb8f07e226 | Out-String; $m = [regex]::Matches($o, '0x([0-9a-fA-F]{8})'); if ($m.Count -ge 2) { [Convert]::ToInt32($m[$m.Count - 2].Groups[1].Value, 16) } else { 'x' }",
            want: "0",
            apply: "powercfg -setacvalueindex scheme_current 2a737441-1930-4402-8d77-b2bebba308a3 48e6b7a6-50f5-4782-a5d4-53bb8f07e226 0; powercfg -setactive scheme_current",
            revert: "if ('{value}' -ne 'x') { powercfg -setacvalueindex scheme_current 2a737441-1930-4402-8d77-b2bebba308a3 48e6b7a6-50f5-4782-a5d4-53bb8f07e226 {value}; powercfg -setactive scheme_current }",
        },
    ]),
    tw!("disable-pcie-power-saving", "Desativar economia de energia PCIe", "A placa de vídeo e o SSD NVMe não entram em modo de economia no meio do jogo.", Power, Low, None, Perf, true, [
        Cmd {
            check: "$o = powercfg /qh scheme_current sub_pciexpress ASPM | Out-String; $m = [regex]::Matches($o, '0x([0-9a-fA-F]{8})'); if ($m.Count -ge 2) { [Convert]::ToInt32($m[$m.Count - 2].Groups[1].Value, 16) } else { 'x' }",
            want: "0",
            apply: "powercfg -setacvalueindex scheme_current sub_pciexpress ASPM 0; powercfg -setactive scheme_current",
            revert: "if ('{value}' -ne 'x') { powercfg -setacvalueindex scheme_current sub_pciexpress ASPM {value}; powercfg -setactive scheme_current }",
        },
    ]),
    // ---------------- Serviços ----------------
    tw!("disable-diagtrack", "Desativar serviço de telemetria", "Para o Experiências do Usuário Conectado (DiagTrack), que envia dados de uso.", Services, Low, Reboot, Perf, false, [
        Svc("DiagTrack", 4),
    ]),
    tw!("disable-wap-push", "Desativar roteamento de mensagens WAP", "Serviço auxiliar da telemetria, sem uso no PC doméstico.", Services, Low, Reboot, Perf, false, [
        Svc("dmwappushservice", 4),
    ]),
    tw!("disable-print-spooler", "Desativar spooler de impressão", "Só use se você não tem impressora.", Services, Medium, Reboot, Perf, false, [
        Svc("Spooler", 4),
    ]),
    tw!("disable-fax-service", "Desativar serviço de fax", "Ninguém mais manda fax pelo PC.", Services, Low, Reboot, Perf, false, [
        Svc("Fax", 4),
    ]),
    tw!("disable-retail-demo", "Desativar modo demonstração de loja", "Serviço usado só em PCs de vitrine.", Services, Low, Reboot, Perf, false, [
        Svc("RetailDemo", 4),
    ]),
    tw!("disable-maps-broker", "Desativar gerenciador de mapas baixados", "Para o serviço que atualiza mapas offline.", Services, Low, Reboot, Perf, false, [
        Svc("MapsBroker", 4),
    ]),
    tw!("disable-geolocation-service", "Desativar serviço de geolocalização", "Apps deixam de saber onde o PC está.", Services, Medium, Reboot, Perf, false, [
        Svc("lfsvc", 4),
    ]),
    tw!("disable-smartcard-service", "Desativar serviço de cartão inteligente", "Só necessário com leitor de smart card.", Services, Low, Reboot, Perf, false, [
        Svc("SCardSvr", 4),
    ]),
    tw!("disable-remote-registry", "Desativar Registro Remoto", "Ninguém na rede consegue mexer no registro deste PC.", Services, Low, Reboot, Perf, false, [
        Svc("RemoteRegistry", 4),
    ]),
    tw!("disable-insider-service", "Desativar serviço Windows Insider", "Só é usado por quem testa versões prévias do Windows.", Services, Low, Reboot, Perf, false, [
        Svc("wisvc", 4),
    ]),
    tw!("disable-netbios-helper", "Desativar auxiliar NetBIOS", "Protocolo de rede antigo que quase ninguém usa.", Services, Medium, Reboot, Perf, false, [
        Svc("lmhosts", 4),
    ]),
    tw!("disable-sensor-services", "Desativar serviços de sensores", "Desliga sensores de rotação e luz, inúteis em desktop.", Services, Medium, Reboot, Perf, false, [
        Svc("SensorService", 4), Svc("SensrSvc", 4), Svc("SensorDataService", 4),
    ]),
    tw!("disable-edge-updater", "Desativar atualizador do Edge", "O Edge para de rodar o atualizador em segundo plano.", Services, Medium, Reboot, Perf, false, [
        Svc("edgeupdate", 4), Svc("edgeupdatem", 4),
    ]),
    tw!("disable-wsearch", "Desativar indexação de pesquisa", "Para o indexador que lê o disco o tempo todo. A busca do Iniciar fica mais lenta.", Services, Medium, Reboot, Perf, false, [
        Svc("WSearch", 4),
    ]),
    tw!("disable-smbv1", "Desativar SMBv1", "Protocolo de compartilhamento antigo e inseguro.", Services, Low, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Services\LanmanServer\Parameters", "SMB1", D(0)),
    ]),
    // ---------------- Privacidade ----------------
    tw!("disable-telemetry", "Telemetria no mínimo", "Pede ao Windows que envie só os dados de diagnóstico obrigatórios.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry", D(0)),
    ]),
    tw!("disable-advertising-id", "Desativar ID de publicidade", "Apps deixam de usar um identificador para anúncios personalizados.", Privacy, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", D(0)),
    ]),
    tw!("disable-tailored-experiences", "Desativar experiências personalizadas", "A Microsoft para de usar seus dados de diagnóstico para sugestões.", Privacy, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", D(0)),
    ]),
    tw!("disable-activity-history", "Desativar histórico de atividades", "O Windows para de registrar os programas e arquivos que você abre.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableActivityFeed", D(0)),
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\System", "PublishUserActivities", D(0)),
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\System", "UploadUserActivities", D(0)),
    ]),
    tw!("disable-typing-voice-collection", "Não coletar digitação e voz", "Para o envio de amostras de escrita e fala.", Privacy, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\InputPersonalization", "RestrictImplicitTextCollection", D(1)),
        Reg(Cu, r"SOFTWARE\Microsoft\InputPersonalization", "RestrictImplicitInkCollection", D(1)),
        Reg(Cu, r"SOFTWARE\Microsoft\InputPersonalization\TrainedDataStore", "HarvestContacts", D(0)),
    ]),
    tw!("disable-feedback", "Desativar pedidos de feedback", "O Windows para de perguntar sua opinião.", Privacy, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Siuf\Rules", "NumberOfSIUFInPeriod", D(0)),
    ]),
    tw!("disable-error-reporting", "Desativar relatório de erros", "Travamentos deixam de ser enviados à Microsoft.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Microsoft\Windows\Windows Error Reporting", "Disabled", D(1)),
    ]),
    tw!("disable-location", "Desativar localização", "Desliga a localização para todo o sistema.", Privacy, Medium, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\LocationAndSensors", "DisableLocation", D(1)),
    ]),
    tw!("disable-copilot", "Desativar Copilot", "Remove o assistente de IA do Windows e o botão da barra.", Privacy, Low, Logon, Perf, false, [
        Reg(Cu, r"SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot", "TurnOffWindowsCopilot", D(1)),
        Reg(Cu, ADV, "ShowCopilotButton", D(0)),
    ]),
    tw!("disable-recall", "Desativar Recall", "Impede o Windows de tirar capturas periódicas da tela para a IA.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", "DisableAIDataAnalysis", D(1)),
    ]),
    tw!("disable-cloud-clipboard", "Desativar área de transferência na nuvem", "O que você copia não sai mais deste PC.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\System", "AllowCrossDeviceClipboard", D(0)),
    ]),
    tw!("disable-search-history", "Desativar histórico de busca", "O Windows não guarda o que você pesquisa no Iniciar.", Privacy, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\SearchSettings", "IsDeviceSearchHistoryEnabled", D(0)),
    ]),
    tw!("disable-office-telemetry", "Desativar telemetria do Office", "O Office para de enviar dados de uso.", Privacy, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Policies\Microsoft\Office\Common\ClientTelemetry", "DisableTelemetry", D(1)),
    ]),
    tw!("disable-vs-telemetry", "Desativar telemetria do Visual Studio", "Para o programa de melhoria do Visual Studio.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\VisualStudio\SQM", "OptIn", D(0)),
        Reg(Cu, r"SOFTWARE\Microsoft\VisualStudio\Telemetry", "TurnOffSwitch", D(1)),
    ]),
    tw!("disable-edge-telemetry", "Desativar telemetria do Edge", "O Edge envia só o mínimo de diagnóstico.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Edge", "DiagnosticData", D(0)),
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Edge", "PersonalizationReportingEnabled", D(0)),
    ]),
    tw!("disable-chrome-telemetry", "Desativar telemetria do Chrome", "O Chrome para de enviar relatórios de uso.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Google\Chrome", "MetricsReportingEnabled", D(0)),
    ]),
    tw!("disable-firefox-telemetry", "Desativar telemetria do Firefox", "O Firefox para de enviar dados de uso.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Mozilla\Firefox", "DisableTelemetry", D(1)),
    ]),
    tw!("disable-powershell-telemetry", "Desativar telemetria do PowerShell", "O PowerShell 7 para de enviar dados de uso.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "POWERSHELL_TELEMETRY_OPTOUT", S("1")),
    ]),
    // ---------------- Explorer e Barra de Tarefas ----------------
    tw!("classic-context-menu", "Menu de contexto clássico", "O botão direito abre o menu completo, sem o \"Mostrar mais opções\".", Explorer, Low, Explorer, Preference, false, [
        Reg(Cu, r"Software\Classes\CLSID\{86ca1aa0-34aa-4e8b-a509-50c905bae2a2}\InprocServer32", "", S("")),
    ]),
    tw!("show-file-extensions", "Mostrar extensões de arquivo", "Exibe .exe, .pdf, .jpg nos nomes. Ajuda a evitar arquivos falsos.", Explorer, Low, Explorer, Preference, false, [
        Reg(Cu, ADV, "HideFileExt", D(0)),
    ]),
    tw!("show-hidden-files", "Mostrar arquivos ocultos", "Arquivos e pastas ocultos aparecem no Explorer.", Explorer, Low, Explorer, Preference, false, [
        Reg(Cu, ADV, "Hidden", D(1)),
    ]),
    tw!("taskbar-align-left", "Barra de tarefas à esquerda", "Os ícones voltam para o canto esquerdo, como no Windows 10.", Explorer, Low, Explorer, Visual, false, [
        Reg(Cu, ADV, "TaskbarAl", D(0)),
    ]),
    tw!("hide-taskbar-search", "Esconder a busca da barra", "Remove a caixa de pesquisa da barra de tarefas.", Explorer, Low, Explorer, Visual, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Search", "SearchboxTaskbarMode", D(0)),
    ]),
    tw!("hide-taskview-button", "Esconder Visão de Tarefas", "Remove o botão de áreas de trabalho da barra.", Explorer, Low, Explorer, Visual, false, [
        Reg(Cu, ADV, "ShowTaskViewButton", D(0)),
    ]),
    tw!("disable-taskbar-widgets", "Desativar Widgets", "Remove notícias e clima da barra e o processo que os carrega.", Explorer, Low, Logon, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Dsh", "AllowNewsAndInterests", D(0)),
    ]),
    tw!("disable-onedrive", "Desativar o OneDrive", "Impede o OneDrive de abrir e sincronizar (nada é apagado; os arquivos na nuvem continuam lá). Não use se você guarda arquivos ou o backup do PulsoPC no OneDrive.", Explorer, Medium, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\OneDrive", "DisableFileSyncNGSC", D(1)),
    ]),
    tw!("disable-gamebar", "Desativar o Xbox Game Bar", "O Win+G e o botão do controle deixam de abrir a Game Bar. Atenção: jogos do Xbox/Game Pass e alguns outros usam a Game Bar para capturas, conquistas e chat.", Gaming, Medium, Logon, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\GameBar", "UseNexusForGameBarEnabled", D(0)),
    ]),
    tw!("disable-taskbar-chat", "Esconder Chat da barra", "Remove o botão do Teams pessoal.", Explorer, Low, Explorer, Visual, false, [
        Reg(Cu, ADV, "TaskbarMn", D(0)),
    ]),
    tw!("show-clock-seconds", "Segundos no relógio", "O relógio da barra mostra os segundos.", Explorer, Low, Explorer, Preference, false, [
        Reg(Cu, ADV, "ShowSecondsInSystemClock", D(1)),
    ]),
    tw!("enable-taskbar-end-task", "\"Finalizar tarefa\" na barra", "Clique direito num app da barra para encerrá-lo na hora.", Explorer, Low, Explorer, Preference, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings", "TaskbarEndTask", D(1)),
    ]),
    tw!("compact-explorer", "Explorer compacto", "Menos espaço entre os itens das pastas.", Explorer, Low, Explorer, Visual, false, [
        Reg(Cu, ADV, "UseCompactMode", D(1)),
    ]),
    tw!("disable-web-search", "Tirar a web da busca do Iniciar", "A busca do Iniciar procura só no PC, sem Bing.", Explorer, Low, Logon, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Search", "BingSearchEnabled", D(0)),
        Reg(Cu, r"SOFTWARE\Policies\Microsoft\Windows\Explorer", "DisableSearchBoxSuggestions", D(1)),
    ]),
    tw!("disable-quick-access-history", "Acesso rápido sem histórico", "O Explorer não lista arquivos recentes e pastas frequentes.", Explorer, Low, Explorer, Preference, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer", "ShowRecent", D(0)),
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer", "ShowFrequent", D(0)),
    ]),
    tw!("disable-snap-suggestions", "Desativar sugestões de ajuste", "Ao encaixar uma janela, o Windows não sugere as outras.", Explorer, Low, None, Preference, false, [
        Reg(Cu, ADV, "SnapAssist", D(0)),
    ]),
    tw!("disable-autoplay", "Desativar Reprodução Automática", "Pendrives e discos não abrem nada sozinhos ao conectar.", Explorer, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\AutoplayHandlers", "DisableAutoplay", D(1)),
    ]),
    tw!("always-show-scrollbars", "Barras de rolagem sempre visíveis", "As barras de rolagem não somem mais.", Explorer, Low, None, Preference, false, [
        Reg(Cu, r"Control Panel\Accessibility", "DynamicScrollbars", D(0)),
    ]),
    tw!("dark-mode-apps", "Modo escuro nos apps", "Apps do Windows usam o tema escuro.", Explorer, Low, None, Visual, false, [
        Reg(Cu, PERS, "AppsUseLightTheme", D(0)),
    ]),
    tw!("dark-mode-system", "Modo escuro no sistema", "Barra de tarefas e menu Iniciar escuros.", Explorer, Low, None, Visual, false, [
        Reg(Cu, PERS, "SystemUsesLightTheme", D(0)),
    ]),
    tw!("accent-color-titlebars", "Cor de destaque nas barras de título", "As janelas usam sua cor de destaque no topo.", Explorer, Low, None, Visual, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\DWM", "ColorPrevalence", D(1)),
    ]),
    // ---------------- Debloat ----------------
    tw!("disable-consumer-features", "Bloquear apps patrocinados", "O Windows para de instalar jogos e apps de parceiros sozinho.", Debloat, Low, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\CloudContent", "DisableWindowsConsumerFeatures", D(1)),
    ]),
    tw!("disable-silent-app-install", "Bloquear instalação silenciosa de apps", "Impede downloads de apps sugeridos sem perguntar.", Debloat, Low, None, Perf, false, [
        Reg(Cu, CDM, "SilentInstalledAppsEnabled", D(0)),
    ]),
    tw!("disable-start-suggestions", "Sem sugestões no Iniciar", "Tira os apps sugeridos do menu Iniciar.", Debloat, Low, None, Perf, false, [
        Reg(Cu, CDM, "SystemPaneSuggestionsEnabled", D(0)),
        Reg(Cu, CDM, "SubscribedContent-338388Enabled", D(0)),
    ]),
    tw!("disable-start-recommendations", "Esconder Recomendados do Iniciar", "Remove a seção de arquivos recomendados.", Debloat, Low, Logon, Preference, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\Explorer", "HideRecommendedSection", D(1)),
    ]),
    tw!("disable-lockscreen-ads", "Sem anúncios na tela de bloqueio", "Tira dicas e propagandas do fundo da tela de bloqueio.", Debloat, Low, None, Perf, false, [
        Reg(Cu, CDM, "RotatingLockScreenOverlayEnabled", D(0)),
        Reg(Cu, CDM, "SubscribedContent-338387Enabled", D(0)),
    ]),
    tw!("disable-windows-tips", "Sem dicas do Windows", "O Windows para de mostrar dicas e truques.", Debloat, Low, None, Perf, false, [
        Reg(Cu, CDM, "SubscribedContent-338389Enabled", D(0)),
        Reg(Cu, CDM, "SoftLandingEnabled", D(0)),
    ]),
    tw!("disable-settings-suggestions", "Sem sugestões em Configurações", "Tira conteúdo sugerido da janela de Configurações.", Debloat, Low, None, Perf, false, [
        Reg(Cu, CDM, "SubscribedContent-338393Enabled", D(0)),
        Reg(Cu, CDM, "SubscribedContent-353694Enabled", D(0)),
        Reg(Cu, CDM, "SubscribedContent-353696Enabled", D(0)),
    ]),
    tw!("disable-explorer-ads", "Sem anúncios no Explorer", "Tira avisos de provedores de nuvem do Explorer.", Debloat, Low, Explorer, Perf, false, [
        Reg(Cu, ADV, "ShowSyncProviderNotifications", D(0)),
    ]),
    tw!("disable-finish-setup-nag", "Sem \"Vamos terminar de configurar\"", "Para a tela que insiste em contas e serviços após atualizações.", Debloat, Low, None, Perf, false, [
        Reg(Cu, r"SOFTWARE\Microsoft\Windows\CurrentVersion\UserProfileEngagement", "ScoobeSystemSettingEnabled", D(0)),
    ]),
    tw!("disable-cortana", "Desativar Cortana", "Desliga a assistente antiga do Windows.", Debloat, Low, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\Windows Search", "AllowCortana", D(0)),
    ]),
    tw!("disable-edge-discover", "Desativar barra lateral do Edge", "Remove o painel Descobrir/Copilot do Edge.", Debloat, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Edge", "HubsSidebarEnabled", D(0)),
    ]),
    tw!("disable-store-auto-updates", "Loja sem atualização automática", "Apps da Loja só atualizam quando você pedir.", Debloat, Medium, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\WindowsStore", "AutoDownload", D(2)),
    ]),
    // ======== ajustes adicionados depois de estudar a tabela interna do original ========
    // ---------------- Rede (placa de rede) ----------------
    tw!("enable-nic-rss", "Ativar Receive Side Scaling (RSS)", "Divide o tráfego de rede entre vários núcleos da CPU em vez de sobrecarregar um só.", Network, Low, None, Perf, true, [
        Cmd {
            check: concat!(nic_prefix!(), "$r = Get-NetAdapterRss -Name $Adapter -ErrorAction SilentlyContinue; if (-not $r) { 'none' } else { $r.Enabled.ToString() }"),
            want: "True",
            apply: concat!(nic_prefix!(), "Set-NetAdapterRss -Name $Adapter -Enabled $true -ErrorAction Stop"),
            revert: concat!(nic_prefix!(), "if ('{value}' -eq 'False') { Set-NetAdapterRss -Name $Adapter -Enabled $false }"),
        },
    ]),
    tw!("enable-nic-offloads", "Ativar Network Offloads (Checksum/LSO)", "A própria placa de rede monta e confere os pacotes, tirando esse trabalho da CPU.", Network, Low, None, Perf, false, [
        Cmd {
            check: concat!(nic_prefix!(), "$r = Get-NetAdapterLso -Name $Adapter -ErrorAction SilentlyContinue; if (-not $r) { 'none' } else { $r.IPv4Enabled.ToString() }"),
            want: "True",
            apply: concat!(nic_prefix!(), "Set-NetAdapterLso -Name $Adapter -IPv4Enabled $true -ErrorAction Stop; Set-NetAdapterChecksumOffload -Name $Adapter -TcpIPv4 RxTxEnabled -ErrorAction SilentlyContinue"),
            revert: concat!(nic_prefix!(), "if ('{value}' -eq 'False') { Set-NetAdapterLso -Name $Adapter -IPv4Enabled $false }"),
        },
    ]),
    tw!("enable-nic-rsc", "Ativar Receive Segment Coalescing (RSC)", "Junta pacotes pequenos que chegam em sequência, poupando CPU em downloads.", Network, Low, None, Perf, false, [
        Cmd {
            check: concat!(nic_prefix!(), "$r = Get-NetAdapterRsc -Name $Adapter -ErrorAction SilentlyContinue; if (-not $r) { 'none' } else { $r.IPv4Enabled.ToString() }"),
            want: "True",
            apply: concat!(nic_prefix!(), "Set-NetAdapterRsc -Name $Adapter -IPv4Enabled $true -ErrorAction Stop"),
            revert: concat!(nic_prefix!(), "if ('{value}' -eq 'False') { Set-NetAdapterRsc -Name $Adapter -IPv4Enabled $false }"),
        },
    ]),
    tw!("optimize-nic-receive-buffers", "Otimizar buffers de recebimento da placa de rede", "Usa o maior buffer de recebimento que a placa aceita, evitando perda de pacotes em picos.", Network, Low, Reboot, Perf, false, [
        Cmd {
            check: concat!(nic_prefix!(), "$p = Get-NetAdapterAdvancedProperty -Name $Adapter -RegistryKeyword '*ReceiveBuffers' -ErrorAction SilentlyContinue; if (-not $p -or -not $p.NumericParameterMaxValue) { 'none' } elseif ([int]($p.RegistryValue -join '') -ge [int]$p.NumericParameterMaxValue) { 'max' } else { ($p.RegistryValue -join '') }"),
            want: "max",
            apply: concat!(nic_prefix!(), "$p = Get-NetAdapterAdvancedProperty -Name $Adapter -RegistryKeyword '*ReceiveBuffers' -ErrorAction Stop; Set-NetAdapterAdvancedProperty -Name $Adapter -RegistryKeyword '*ReceiveBuffers' -RegistryValue ([string]$p.NumericParameterMaxValue) -NoRestart -ErrorAction Stop"),
            revert: concat!(nic_prefix!(), "if ('{value}' -match '^\\d+$') { Set-NetAdapterAdvancedProperty -Name $Adapter -RegistryKeyword '*ReceiveBuffers' -RegistryValue '{value}' -NoRestart }"),
        },
    ]),
    tw!("reduce-nic-interrupt-moderation", "Reduzir latência da placa de rede (Interrupt Moderation)", "A placa avisa a CPU a cada pacote em vez de juntar vários: menos atraso, um pouco mais de CPU.", Network, Medium, Reboot, Perf, true, [
        nic_adv_op!("*InterruptModeration", "0"),
    ]),
    tw!("disable-nic-eee", "Desligar o Energy-Efficient Ethernet", "Impede o cabo de rede de entrar em economia entre pacotes, o que gera micro-atrasos.", Network, Low, Reboot, Perf, true, [
        nic_adv_op!("*EEE", "0"),
    ]),
    tw!("disable-nic-power-saving", "Desativar economia de energia da placa de rede", "O Windows não desliga mais a placa de rede para economizar energia.", Power, Low, None, Perf, true, [
        Cmd {
            check: concat!(nic_prefix!(), "$r = Get-NetAdapterPowerManagement -Name $Adapter -ErrorAction SilentlyContinue; if (-not $r) { 'none' } else { $r.AllowComputerToTurnOffDevice.ToString() }"),
            want: "Disabled",
            apply: concat!(nic_prefix!(), "Disable-NetAdapterPowerManagement -Name $Adapter -NoRestart -ErrorAction Stop"),
            revert: concat!(nic_prefix!(), "if ('{value}' -eq 'Enabled') { Enable-NetAdapterPowerManagement -Name $Adapter -NoRestart }"),
        },
    ]),
    tw!("disable-epp-power-saving", "Priorizar desempenho do processador", "Ajusta a preferência de energia da CPU para desempenho máximo no plano atual.", Power, Low, None, Perf, true, [
        Cmd {
            check: "$o = powercfg /qh scheme_current sub_processor PERFEPP | Out-String; $m = [regex]::Matches($o, '0x([0-9a-fA-F]{8})'); if ($m.Count -ge 2) { [Convert]::ToInt32($m[$m.Count - 2].Groups[1].Value, 16) } else { 'x' }",
            want: "0",
            apply: "powercfg -setacvalueindex scheme_current sub_processor PERFEPP 0; powercfg -setactive scheme_current",
            revert: "if ('{value}' -ne 'x') { powercfg -setacvalueindex scheme_current sub_processor PERFEPP {value}; powercfg -setactive scheme_current }",
        },
    ]),
    tw!("disable-modern-standby", "Desativar o Modo de Espera Moderno", "Volta ao suspender clássico: o PC para de acordar sozinho e gastar bateria na mochila.", Power, Medium, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\Power", "PlatformAoAcOverride", D(0)),
    ]),
    // ---------------- Privacidade ----------------
    tw!("disable-click-to-do", "Desativar o Click to Do", "Desliga a ferramenta de IA que analisa o que está na tela.", Privacy, Low, Logon, Perf, false, [
        Reg(Cu, r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI", "DisableClickToDo", D(1)),
    ]),
    tw!("disable-paint-ai", "Desativar a IA do Paint", "Tira o Cocreator, o Criador de Imagens e o Preenchimento Generativo do Paint.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint", "DisableCocreator", D(1)),
        Reg(Lm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint", "DisableImageCreator", D(1)),
        Reg(Lm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Paint", "DisableGenerativeFill", D(1)),
    ]),
    tw!("disable-edge-compose", "Desativar a escrita com IA do Edge", "O Edge para de sugerir textos com IA dentro das páginas.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Edge", "ComposeInlineEnabled", D(0)),
    ]),
    tw!("disable-nvidia-telemetry", "Desativar telemetria da NVIDIA", "O driver da NVIDIA para de enviar relatórios de uso.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\NVIDIA Corporation\Global\FTS", "EnableRID44231", D(0)),
        Reg(Lm, r"SOFTWARE\NVIDIA Corporation\Global\FTS", "EnableRID64640", D(0)),
        Reg(Lm, r"SOFTWARE\NVIDIA Corporation\Global\FTS", "EnableRID66610", D(0)),
    ]),
    tw!("disable-telemetry-tasks", "Desativar tarefas agendadas de telemetria", "Desliga as tarefas que coletam e enviam dados de uso em segundo plano.", Privacy, Low, None, Perf, false, [
        tasks_op!(r"'\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser','\Microsoft\Windows\Application Experience\ProgramDataUpdater','\Microsoft\Windows\Customer Experience Improvement Program\Consolidator','\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip','\Microsoft\Windows\Autochk\Proxy','\Microsoft\Windows\Feedback\Siuf\DmClient'"),
    ]),
    tw!("disable-diagnostic-tasks", "Desativar tarefas de coleta de diagnóstico", "Para a coleta periódica de dados de disco e de rede para a Microsoft.", Privacy, Low, None, Perf, false, [
        tasks_op!(r"'\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector','\Microsoft\Windows\NetTrace\GatherNetworkInfo'"),
    ]),
    tw!("disable-device-census", "Desativar o Device Census", "Para a tarefa que faz o inventário do hardware para a Microsoft.", Privacy, Low, None, Perf, false, [
        tasks_op!(r"'\Microsoft\Windows\Device Information\Device'"),
    ]),
    tw!("disable-inventory-collector", "Desativar o inventário de programas", "O Windows para de listar e enviar os programas instalados.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, APPCOMPAT, "DisableInventory", D(1)),
    ]),
    tw!("disable-steps-recorder", "Desativar o Gravador de Passos", "Desliga o gravador de passos usado para relatórios de problemas.", Privacy, Low, None, Perf, false, [
        Reg(Lm, APPCOMPAT, "DisableUAR", D(1)),
    ]),
    tw!("disable-cross-device", "Desativar experiências entre dispositivos", "Para de compartilhar atividades e apps com outros aparelhos da sua conta.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableCdp", D(0)),
    ]),
    tw!("disable-settings-sync", "Desativar a sincronização de configurações", "Temas, senhas e preferências deixam de ser copiados para a nuvem.", Privacy, Medium, Logon, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\SettingSync", "DisableSettingSync", D(2)),
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\SettingSync", "DisableSettingSyncUserOverride", D(1)),
    ]),
    tw!("disable-app-data-access", "Bloquear dados pessoais para apps da Loja", "Apps da Loja não leem mais conta, contatos, agenda, e-mail, tarefas e diagnóstico.", Privacy, Medium, None, Perf, false, [
        Reg(Lm, APPPRIV, "LetAppsAccessAccountInfo", D(2)),
        Reg(Lm, APPPRIV, "LetAppsAccessContacts", D(2)),
        Reg(Lm, APPPRIV, "LetAppsAccessCalendar", D(2)),
        Reg(Lm, APPPRIV, "LetAppsAccessEmail", D(2)),
        Reg(Lm, APPPRIV, "LetAppsAccessTasks", D(2)),
        Reg(Lm, APPPRIV, "LetAppsGetDiagnosticInfo", D(2)),
    ]),
    tw!("disable-device-metadata-network", "Bloquear metadados de dispositivo pela rede", "O Windows não baixa ícones e informações de aparelhos pela internet.", Privacy, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\Device Metadata", "PreventDeviceMetadataFromNetwork", D(1)),
    ]),
    tw!("disable-defender-sample-submission", "Parar envio automático de amostras ao Defender", "O antivírus continua protegendo, mas não manda arquivos seus para a Microsoft sem perguntar.", Privacy, Medium, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows Defender\Spynet", "SubmitSamplesConsent", D(2)),
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows Defender\Spynet", "SpynetReporting", D(0)),
    ]),
    tw!("disable-smartscreen", "Desativar o SmartScreen", "Para a checagem de arquivos baixados e sites. Reduz a proteção contra programas maliciosos.", Privacy, High, Reboot, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableSmartScreen", D(0)),
    ]),
    tw!("disable-wpbt", "Bloquear binário de firmware no boot (WPBT)", "Impede que a placa-mãe instale programas do fabricante no Windows a cada boot.", Privacy, Low, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Control\Session Manager", "DisableWpbtExecution", D(1)),
    ]),
    // ---------------- Serviços ----------------
    tw!("disable-compatibility-assistant", "Desativar o Assistente de Compatibilidade", "Para o serviço que vigia programas antigos ao abrirem.", Services, Low, Reboot, Perf, false, [
        Reg(Lm, APPCOMPAT, "DisablePCA", D(1)),
        Svc("PcaSvc", 4),
    ]),
    tw!("disable-data-usage-service", "Colocar o Uso de Dados sob demanda", "O serviço de contagem de dados só liga quando você abrir essa tela.", Services, Low, Reboot, Perf, false, [
        Svc("DusmSvc", 3),
    ]),
    tw!("disable-file-sharing-server", "Colocar o compartilhamento de arquivos sob demanda", "O servidor de pastas compartilhadas só liga quando algo precisar dele.", Services, Medium, Reboot, Perf, false, [
        Svc("LanmanServer", 3),
    ]),
    tw!("disable-media-sharing", "Desativar compartilhamento de mídia", "Para o serviço do Windows Media Player que compartilha músicas e vídeos na rede.", Services, Low, Reboot, Perf, false, [
        Svc("WMPNetworkSvc", 4),
    ]),
    tw!("disable-homegroup", "Desativar Grupo Doméstico", "Serviços do antigo Grupo Doméstico (só existem em Windows mais antigos).", Services, Low, Reboot, Perf, false, [
        Svc("HomeGroupListener", 4),
        Svc("HomeGroupProvider", 4),
    ]),
    tw!("disable-tablet-input-service", "Desativar teclado de toque e escrita à mão", "Só para PCs sem tela de toque: também some o painel de emojis (Win + .).", Services, Medium, Reboot, Perf, false, [
        Svc("TabletInputService", 4),
    ]),
    tw!("optimize-misc-background-services", "Colocar serviços residuais sob demanda", "Arquivos Offline e Compartilhamento de Internet só ligam quando forem usados.", Services, Low, Reboot, Perf, false, [
        Svc("CscService", 3),
        Svc("SharedAccess", 3),
    ]),
    tw!("disable-miracast", "Remover a transmissão Miracast", "Desliga o recebimento de projeção sem fio de outros aparelhos neste PC.", Services, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\Connect", "AllowProjectionToPC", D(0)),
    ]),
    tw!("disable-windows-ink", "Desativar o Windows Ink", "Remove a área de trabalho de caneta do Windows.", Services, Low, Logon, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\WindowsInkWorkspace", "AllowWindowsInkWorkspace", D(0)),
    ]),
    // ---------------- Desempenho / Armazenamento ----------------
    tw!("disable-performance-counters", "Desativar contadores de desempenho", "Para os contadores de sistema, disco e processos. Alguns monitores (inclusive o Gerenciador de Tarefas) podem mostrar menos dados.", Performance, High, Reboot, Perf, false, [
        Reg(Lm, r"SYSTEM\CurrentControlSet\Services\PerfOS\Performance", "Disable Performance Counters", D(1)),
        Reg(Lm, r"SYSTEM\CurrentControlSet\Services\PerfDisk\Performance", "Disable Performance Counters", D(1)),
        Reg(Lm, r"SYSTEM\CurrentControlSet\Services\PerfProc\Performance", "Disable Performance Counters", D(1)),
    ]),
    tw!("reserved-storage-disable", "Liberar o Armazenamento Reservado", "Devolve os ~7 GB que o Windows guarda para atualizações.", Storage, Medium, None, Perf, false, [
        Cmd {
            check: "$s = Get-WindowsReservedStorageState -ErrorAction Stop; if ($s.ReservedStorageState -eq 'Disabled') { 'Disabled' } else { 'Enabled' }",
            want: "Disabled",
            apply: "Set-WindowsReservedStorageState -State Disabled -ErrorAction Stop",
            revert: "Set-WindowsReservedStorageState -State {value}",
        },
    ]),
    tw!("disable-maps-updates", "Desativar a atualização automática de mapas", "O app Mapas para de baixar mapas offline sozinho.", Debloat, Low, None, Perf, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\Maps", "AutoDownloadAndUpdateMapData", D(0)),
        tasks_op!(r"'\Microsoft\Windows\Maps\MapsUpdateTask','\Microsoft\Windows\Maps\MapsToastTask'"),
    ]),
    tw!("disable-family-safety-tasks", "Desativar as tarefas do Controle dos Pais", "Só se ninguém usa o Microsoft Family neste PC.", Debloat, Medium, None, Perf, false, [
        tasks_op!(r"'\Microsoft\Windows\Shell\FamilySafetyMonitor','\Microsoft\Windows\Shell\FamilySafetyRefreshTask'"),
    ]),
    tw!("disable-account-notifications", "Tirar avisos de conta do Iniciar", "Some o lembrete de entrar ou fazer backup com conta Microsoft no Iniciar.", Debloat, Low, Explorer, Perf, false, [
        Reg(Cu, ADV, "Start_AccountNotifications", D(0)),
    ]),
    // ---------------- Explorer e aparência ----------------
    tw!("hide-settings-home-page", "Ocultar a página inicial das Configurações", "As Configurações abrem direto em Sistema, sem a página de sugestões.", Explorer, Low, None, Preference, false, [
        Reg(Lm, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\Explorer", "SettingsPageVisibility", S("hide:home")),
    ]),
    tw!("hide-explorer-home-gallery", "Remover Início e Galeria do Explorador", "O Explorador abre em Este Computador e sem a Galeria na lateral.", Explorer, Low, Explorer, Preference, false, [
        Reg(Cu, ADV, "HubMode", D(1)),
        Reg(Cu, ADV, "LaunchTo", D(1)),
        Reg(Cu, r"SOFTWARE\Classes\CLSID\{e88865ea-0e1c-4e20-9aa6-edcd0212c87c}", "System.IsPinnedToNameSpaceTree", D(0)),
    ]),
    tw!("disable-logon-acrylic-blur", "Desativar desfoque na tela de login", "A tela de entrada mostra o fundo nítido, sem o efeito de vidro.", Explorer, Low, Logon, Visual, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\System", "DisableAcrylicBackgroundOnLogon", D(1)),
    ]),
    tw!("skip-lock-screen", "Pular a tela de bloqueio", "Ao ligar ou bloquear, vai direto para a senha.", Explorer, Low, Reboot, Preference, false, [
        Reg(Lm, r"SOFTWARE\Policies\Microsoft\Windows\Personalization", "NoLockScreen", D(1)),
    ]),
    tw!("disable-window-snapping", "Desativar o encaixe automático de janelas", "Arrastar uma janela até a borda não a redimensiona mais.", Explorer, Low, Logon, Preference, false, [
        Reg(Cu, r"Control Panel\Desktop", "WindowArrangementActive", S("0")),
    ]),
];

/// Ajustes aposentados: sem efeito comprovado no Windows 10/11 atual (mitos antigos) ou com
/// mais risco que ganho. Não aparecem mais nem são aplicados, mas continuam no catálogo para
/// que quem já aplicou possa desfazer (Histórico, "Desfazer tudo" ou o aviso na página Ajustes).
pub const RETIRED: &[&str] = &[
    "optimize-games-scheduling",   // MMCSS "Games": só vale para apps registrados no MMCSS, jogos quase nunca são
    "disable-network-throttling",  // NetworkThrottlingIndex: só afeta reprodução multimídia, não jogos
    "disable-nagle",               // jogos usam UDP ou já ligam TCP_NODELAY
    "disable-dynamic-tick",        // sem ganho medível, gasta mais energia
    "disable-core-parking",        // o agendador do Windows 11 decide melhor (CPUs híbridas)
    "disable-paging-executive",    // mito: sem efeito com RAM moderna
    "disable-memory-compression",  // costuma piorar: mais uso de disco
    "disable-cpu-mitigations",     // ganho pequeno em CPUs atuais, risco de segurança grande
    "prioritize-foreground-app",   // o padrão do Windows já favorece o app em primeiro plano
    "disable-prefetch",            // sem ganho em SSD e piora em HD
    "optimize-ntfs-memory",        // ignorado desde o Windows 10
    "disable-8dot3-names",         // ganho irrelevante
    "reduce-input-queue-delay",    // mito: tamanho da fila não muda a latência
    "disable-ipv6",                // a Microsoft desaconselha: quebra recursos do Windows
    "disable-teredo",              // usado por Xbox Live e jogos em rede
    "disable-performance-counters", // quebra ferramentas e o próprio Gerenciador de Tarefas
];

pub fn is_retired(id: &str) -> bool {
    RETIRED.contains(&id)
}

pub fn find(id: &str) -> Option<&'static Tweak> {
    TWEAKS.iter().find(|t| t.id == id)
}
