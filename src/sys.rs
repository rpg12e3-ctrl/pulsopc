//! Acesso ao Windows: registro, serviços, PowerShell, memória, rede, limpeza.

use crate::engine::RegPrev;
use crate::tweaks::{Root, Val};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use winreg::enums::*;
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// ---------------------------------------------------------------- registro

fn hive(r: Root) -> RegKey {
    match r {
        Root::Cu => RegKey::predef(HKEY_CURRENT_USER),
        Root::Lm => RegKey::predef(HKEY_LOCAL_MACHINE),
    }
}

pub fn reg_read(root: Root, path: &str, name: &str) -> Option<RegPrev> {
    let k = hive(root).open_subkey_with_flags(path, KEY_READ).ok()?;
    let raw = k.get_raw_value(name).ok()?;
    // O tipo do valor decide como ele é guardado: assim o "desfazer" devolve exatamente
    // o mesmo tipo (REG_EXPAND_SZ continua EXPAND_SZ, REG_QWORD continua QWORD...).
    match raw.vtype {
        REG_DWORD => k.get_value::<u32, _>(name).ok().map(RegPrev::Dword),
        REG_SZ => k.get_value::<String, _>(name).ok().map(RegPrev::Str),
        REG_BINARY => Some(RegPrev::Bin(raw.bytes.to_vec())),
        _ => Some(RegPrev::Raw { vtype: raw.vtype.clone() as u32, bytes: raw.bytes.to_vec() }),
    }
}

/// Texto de um valor de registro, seja REG_SZ ou REG_EXPAND_SZ (sem expandir as variáveis).
pub fn reg_read_text(root: Root, path: &str, name: &str) -> Option<String> {
    match reg_read(root, path, name)? {
        RegPrev::Str(s) => Some(s),
        RegPrev::Raw { vtype: 2, bytes } => Some(utf16_text(&bytes)),
        _ => None,
    }
}

fn utf16_text(bytes: &[u8]) -> String {
    let w: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    String::from_utf16_lossy(&w).trim_end_matches('\0').to_string()
}

fn reg_type(v: u32) -> Option<RegType> {
    Some(match v {
        0 => REG_NONE,
        1 => REG_SZ,
        2 => REG_EXPAND_SZ,
        3 => REG_BINARY,
        4 => REG_DWORD,
        5 => REG_DWORD_BIG_ENDIAN,
        6 => REG_LINK,
        7 => REG_MULTI_SZ,
        11 => REG_QWORD,
        _ => return None,
    })
}

/// Grava um valor com o tipo e os bytes exatos que foram lidos antes.
pub fn reg_write_raw(root: Root, path: &str, name: &str, vtype: u32, bytes: &[u8]) -> Result<(), String> {
    let t = reg_type(vtype).ok_or_else(|| format!("tipo de registro desconhecido: {}", vtype))?;
    let (k, _) = hive(root).create_subkey_with_flags(path, KEY_ALL_ACCESS).map_err(|e| format!("{}: {}", path, e))?;
    k.set_raw_value(name, &winreg::RegValue { bytes: bytes.to_vec(), vtype: t }).map_err(|e| format!("{}\\{}: {}", path, name, e))
}

pub fn reg_write(root: Root, path: &str, name: &str, v: &Val) -> Result<(), String> {
    let (k, _) = hive(root)
        .create_subkey_with_flags(path, KEY_ALL_ACCESS)
        .map_err(|e| format!("{}: {}", path, e))?;
    match v {
        Val::D(d) => k.set_value(name, d),
        Val::S(s) => k.set_value(name, &s.to_string()),
        Val::B(b) => k.set_raw_value(name, &winreg::RegValue { bytes: b.to_vec(), vtype: REG_BINARY }),
    }
    .map_err(|e| format!("{}\\{}: {}", path, name, e))
}

pub fn reg_write_string(root: Root, path: &str, name: &str, s: &str) -> Result<(), String> {
    let (k, _) = hive(root).create_subkey_with_flags(path, KEY_ALL_ACCESS).map_err(|e| e.to_string())?;
    k.set_value(name, &s.to_string()).map_err(|e| e.to_string())
}

pub fn reg_write_binary(root: Root, path: &str, name: &str, b: &[u8]) -> Result<(), String> {
    let (k, _) = hive(root).create_subkey_with_flags(path, KEY_ALL_ACCESS).map_err(|e| e.to_string())?;
    k.set_raw_value(name, &winreg::RegValue { bytes: b.to_vec(), vtype: REG_BINARY }).map_err(|e| e.to_string())
}

pub fn reg_delete(root: Root, path: &str, name: &str) -> Result<(), String> {
    match hive(root).open_subkey_with_flags(path, KEY_ALL_ACCESS) {
        Ok(k) => match k.delete_value(name) {
            Ok(_) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

pub fn reg_values(root: Root, path: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    if let Ok(k) = hive(root).open_subkey_with_flags(path, KEY_READ) {
        for (name, _) in k.enum_values().flatten() {
            if let Some(s) = reg_read_text(root, path, &name) {
                out.push((name, s));
            }
        }
    }
    out
}

/// Nome que o `sc.exe config ... start=` entende para cada tipo de início do registro.
/// 0 e 1 são drivers de boot e de sistema: nunca podem virar "disabled" por engano.
pub fn sc_start_mode(start: u32) -> Option<&'static str> {
    Some(match start {
        0 => "boot",
        1 => "system",
        2 => "auto",
        3 => "demand",
        4 => "disabled",
        _ => return None,
    })
}

pub fn svc_start(name: &str) -> Option<u32> {
    reg_read(Root::Lm, &format!(r"SYSTEM\CurrentControlSet\Services\{}", name), "Start").and_then(|v| match v {
        RegPrev::Dword(d) => Some(d),
        _ => None,
    })
}

pub fn svc_set_start(name: &str, start: u32) -> Result<(), String> {
    let r = reg_write(Root::Lm, &format!(r"SYSTEM\CurrentControlSet\Services\{}", name), "Start", &Val::D(start));
    if r.is_err() {
        let Some(mode) = sc_start_mode(start) else {
            return Err(format!("Tipo de início inválido para o serviço {}: {}", name, start));
        };
        return run("sc.exe", &["config", name, "start=", mode]).map(|_| ());
    }
    if start == 4 {
        let _ = run("sc.exe", &["stop", name]);
    }
    r
}

// ---------------------------------------------------------------- processos externos

pub fn ps(script: &str) -> Result<String, String> {
    ps_timeout(script, PS_TIMEOUT)
}

/// Tempo máximo padrão de um comando de PowerShell antes de ser encerrado.
pub const PS_TIMEOUT: Duration = Duration::from_secs(180);

/// PowerShell com tempo máximo: se passar do limite, o processo é encerrado e vira erro.
pub fn ps_timeout(script: &str, limit: Duration) -> Result<String, String> {
    let full = format!(
        "$ProgressPreference='SilentlyContinue'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; {}",
        script
    );
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", &full]);
    let (ok, so, se) = output_with_timeout(cmd, limit)?;
    if ok {
        Ok(so)
    } else {
        Err(error_summary(&se, &so))
    }
}

/// Resume a saída de erro: as primeiras linhas que dizem algo (sem "At line", "+ ...", etc.).
pub fn error_summary(stderr: &str, stdout: &str) -> String {
    let src = if stderr.trim().is_empty() { stdout } else { stderr };
    let lines: Vec<&str> = src
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with('+') && !l.starts_with("At line") && !l.starts_with("No linha") && !l.starts_with("Em linha"))
        .take(3)
        .collect();
    let mut s = lines.join(" · ");
    if s.chars().count() > 300 {
        s = s.chars().take(300).collect::<String>() + "…";
    }
    if s.is_empty() {
        "falhou".into()
    } else {
        s
    }
}

/// Roda um programa sem janela, lendo a saída em paralelo (sem travar o cano) e encerrando
/// o processo se passar de `limit`. Devolve (sucesso, saída, erro).
pub fn output_with_timeout(mut cmd: Command, limit: Duration) -> Result<(bool, String, String), String> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = cmd
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let mut out = child.stdout.take();
    let mut err = child.stderr.take();
    let to = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(o) = out.as_mut() {
            let _ = o.read_to_end(&mut b);
        }
        b
    });
    let te = std::thread::spawn(move || {
        let mut b = Vec::new();
        if let Some(e) = err.as_mut() {
            let _ = e.read_to_end(&mut b);
        }
        b
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break s,
            Ok(None) if start.elapsed() >= limit => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("demorou mais de {} s e foi interrompido", limit.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let so = String::from_utf8_lossy(&to.join().unwrap_or_default()).to_string();
    let se = String::from_utf8_lossy(&te.join().unwrap_or_default()).to_string();
    Ok((status.success(), so, se))
}

pub fn run(exe: &str, args: &[&str]) -> Result<String, String> {
    run_timeout(exe, args, PS_TIMEOUT)
}

pub fn run_timeout(exe: &str, args: &[&str], limit: Duration) -> Result<String, String> {
    let mut cmd = Command::new(exe);
    cmd.args(args);
    let (ok, so, se) = output_with_timeout(cmd, limit)?;
    if ok {
        Ok(so)
    } else if se.trim().is_empty() {
        Err(so)
    } else {
        Err(se)
    }
}

pub fn restart_explorer() {
    let _ = run("taskkill.exe", &["/f", "/im", "explorer.exe"]);
    std::thread::sleep(Duration::from_millis(700));
    let _ = Command::new("explorer.exe").spawn();
}

// ---------------------------------------------------------------- administrador

pub fn is_admin() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elev = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elev as *mut _ as *mut _,
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        ok != 0 && elev.TokenIsElevated != 0
    }
}

pub fn relaunch_as_admin() -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let exe = std::env::current_exe().unwrap_or_default();
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let verb = w("runas");
    let file = w(&exe.to_string_lossy());
    let params = w("--elevated");
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), file.as_ptr(), params.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
    (r as isize) > 32
}

/// Abre um programa pedindo administrador (janela do UAC). Usado pelo atualizador quando o
/// app não está como administrador: o instalador exige administrador.
pub fn run_elevated(file: &std::path::Path, params: &str) -> Result<(), String> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (verb, f, p) = (w("runas"), w(&file.to_string_lossy()), w(params));
    let r = unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), f.as_ptr(), p.as_ptr(), std::ptr::null(), SW_SHOWNORMAL) };
    if (r as isize) > 32 {
        Ok(())
    } else {
        Err("A instalação precisa do modo administrador e foi cancelada.".into())
    }
}

fn enable_privilege(name: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, LUID};
    use windows_sys::Win32::Security::{
        AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES,
        TOKEN_PRIVILEGES, TOKEN_QUERY,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    unsafe {
        let mut token = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let wname: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let mut luid = LUID { LowPart: 0, HighPart: 0 };
        let mut ok = LookupPrivilegeValueW(std::ptr::null(), wname.as_ptr(), &mut luid) != 0;
        if ok {
            let tp = TOKEN_PRIVILEGES {
                PrivilegeCount: 1,
                Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }],
            };
            // AdjustTokenPrivileges "dá certo" mesmo sem o privilégio: o erro real vem em GetLastError.
            windows_sys::Win32::Foundation::SetLastError(0);
            ok = AdjustTokenPrivileges(token, 0, &tp, 0, std::ptr::null_mut(), std::ptr::null_mut()) != 0
                && windows_sys::Win32::Foundation::GetLastError() != windows_sys::Win32::Foundation::ERROR_NOT_ALL_ASSIGNED;
        }
        CloseHandle(token);
        ok
    }
}

// ---------------------------------------------------------------- hora local

pub fn now_text() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        st
    };
    format!("{:02}/{:02}/{} {:02}:{:02}", st.wDay, st.wMonth, st.wYear, st.wHour, st.wMinute)
}

/// Segundos até a próxima vez que o relógio marcar `hour`:00 (hoje, ou amanhã se já passou).
pub fn secs_until_hour(hour: u8) -> u32 {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        st
    };
    secs_until(st.wHour as u32, st.wMinute as u32, st.wSecond as u32, hour as u32)
}

fn secs_until(h: u32, m: u32, s: u32, target: u32) -> u32 {
    let now = h * 3600 + m * 60 + s;
    let t = (target % 24) * 3600;
    if t > now {
        t - now
    } else {
        t + 86400 - now
    }
}

/// Agenda o reinício do Windows (o próprio Windows avisa antes e dá para cancelar).
pub fn schedule_reboot(secs: u32) -> Result<(), String> {
    let t = secs.clamp(30, 7 * 86400).to_string();
    run("shutdown.exe", &["/r", "/t", &t, "/c", "PulsoPC: reinicio agendado para aplicar os ajustes. Salve o que estiver aberto."]).map(|_| ())
}

pub fn cancel_reboot() -> Result<(), String> {
    run("shutdown.exe", &["/a"]).map(|_| ())
}

pub fn clock_text() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let st = unsafe {
        let mut st = std::mem::zeroed();
        GetLocalTime(&mut st);
        st
    };
    format!("{:02}:{:02}", st.wHour, st.wMinute)
}

// ---------------------------------------------------------------- memória

#[link(name = "ntdll")]
extern "system" {
    fn NtSetSystemInformation(class: i32, info: *mut std::ffi::c_void, len: u32) -> i32;
}

const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 80;
#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: i32, info: *mut std::ffi::c_void, len: u32, ret: *mut u32) -> i32;
}

/// SYSTEM_MEMORY_LIST_INFORMATION (classe 80): contagem de páginas em cada lista de memória.
#[repr(C)]
#[derive(Default)]
struct MemoryLists {
    zero: usize,
    free: usize,
    modified: usize,
    modified_no_write: usize,
    bad: usize,
    standby_by_priority: [usize; 8],
    repurposed_by_priority: [usize; 8],
    modified_page_file: usize,
}

/// Comandos da classe 80: gravar a lista modificada no disco (3) e esvaziar a lista em espera (4).
const FLUSH_MODIFIED: i32 = 3;
const PURGE_STANDBY: i32 = 4;
/// Espera depois de esvaziar, antes de medir de novo.
pub const PURGE_SETTLE_MS: u64 = 300;

/// Memória realmente livre (listas zerada + livre) e cache em espera, em bytes.
/// "Disponível" no Gerenciador de Tarefas = livre + espera; por isso esvaziar a espera não muda
/// o "disponível", mas sim a memória livre na hora, que é o que evita travadas.
pub fn memory_lists() -> Option<(u64, u64)> {
    let mut m = MemoryLists::default();
    let mut ret = 0u32;
    let st = unsafe { NtQuerySystemInformation(SYSTEM_MEMORY_LIST_INFORMATION, &mut m as *mut _ as *mut _, std::mem::size_of::<MemoryLists>() as u32, &mut ret) };
    if st != 0 {
        return None;
    }
    let page = 4096u64;
    Some(((m.zero + m.free) as u64 * page, m.standby_by_priority.iter().sum::<usize>() as u64 * page))
}

pub struct FreeResult {
    /// Quanto a memória livre aumentou.
    pub freed: u64,
    pub purged: bool,
}

/// Libera RAM esvaziando a lista em espera (cache de arquivos que o Windows guarda "por via das
/// dúvidas"), como o ISLC. Diferente de cortar a memória dos processos, não obriga ninguém a
/// buscar tudo de novo no disco, por isso pode rodar até com jogo aberto. Precisa de administrador.
pub fn free_memory() -> FreeResult {
    let before = memory_lists().map(|m| m.0).unwrap_or(0);
    let mut purged = false;
    if enable_privilege("SeProfileSingleProcessPrivilege") {
        purged = [FLUSH_MODIFIED, PURGE_STANDBY].iter().all(|&c| {
            let mut cmd = c;
            unsafe { NtSetSystemInformation(SYSTEM_MEMORY_LIST_INFORMATION, &mut cmd as *mut _ as *mut _, 4) == 0 }
        });
    }
    std::thread::sleep(std::time::Duration::from_millis(PURGE_SETTLE_MS));
    let after = memory_lists().map(|m| m.0).unwrap_or(before);
    FreeResult { freed: after.saturating_sub(before), purged }
}

/// Uso total da CPU medido direto no Windows (GetSystemTimes): diferença entre duas leituras.
/// Não depende dos contadores de desempenho, que têm nomes traduzidos e às vezes falham.
pub fn cpu_usage_native() -> Option<f32> {
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::GetSystemTimes;
    static LAST: Mutex<Option<(u64, u64, u64)>> = Mutex::new(None);
    let ft = |f: &FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    let (mut i, mut k, mut u) = (FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 }, FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 });
    if unsafe { GetSystemTimes(&mut i, &mut k, &mut u) } == 0 {
        return None;
    }
    let now = (ft(&i), ft(&k), ft(&u));
    let mut last = LAST.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let prev = last.replace(now)?;
    let idle = now.0.saturating_sub(prev.0) as f64;
    // o tempo de kernel já inclui o tempo ocioso
    let total = (now.1.saturating_sub(prev.1) + now.2.saturating_sub(prev.2)) as f64;
    if total <= 0.0 {
        return None;
    }
    Some((((total - idle) / total) * 100.0).clamp(0.0, 100.0) as f32)
}

pub fn set_priority(pid: u32, class: u32) -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, SetPriorityClass, PROCESS_SET_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_SET_INFORMATION, 0, pid);
        if h.is_null() {
            return false;
        }
        let ok = SetPriorityClass(h, class) != 0;
        CloseHandle(h);
        ok
    }
}

/// Prioridade atual de um processo (None se não der para abrir).
pub fn get_priority(pid: u32) -> Option<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetPriorityClass, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let c = GetPriorityClass(h);
        CloseHandle(h);
        (c != 0).then_some(c)
    }
}

/// O PC está na tomada? (Desktop sem bateria conta como tomada.)
pub fn on_ac_power() -> bool {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut s: SYSTEM_POWER_STATUS = unsafe { std::mem::zeroed() };
    if unsafe { GetSystemPowerStatus(&mut s) } == 0 {
        return true;
    }
    s.ACLineStatus != 0
}

pub const PRIO_HIGH: u32 = 0x0000_0080;
pub const PRIO_ABOVE: u32 = 0x0000_8000;
pub const PRIO_NORMAL: u32 = 0x0000_0020;
pub const PRIO_BELOW: u32 = 0x0000_4000;
pub const PRIO_IDLE: u32 = 0x0000_0040;

// ---------------------------------------------------------------- rede

pub struct DnsProvider {
    pub name: &'static str,
    pub primary: &'static str,
    pub secondary: &'static str,
    /// Endereços IPv6 do mesmo serviço (vazio = o provedor não publica IPv6; o IPv6 da placa fica como está).
    pub v6: &'static [&'static str],
}

pub static DNS_PROVIDERS: &[DnsProvider] = &[
    DnsProvider { name: "Cloudflare", primary: "1.1.1.1", secondary: "1.0.0.1" , v6: &["2606:4700:4700::1111", "2606:4700:4700::1001"] },
    DnsProvider { name: "Cloudflare Security", primary: "1.1.1.2", secondary: "1.0.0.2" , v6: &["2606:4700:4700::1112", "2606:4700:4700::1002"] },
    DnsProvider { name: "Google", primary: "8.8.8.8", secondary: "8.8.4.4" , v6: &["2001:4860:4860::8888", "2001:4860:4860::8844"] },
    DnsProvider { name: "Quad9", primary: "9.9.9.9", secondary: "149.112.112.112" , v6: &["2620:fe::fe", "2620:fe::9"] },
    DnsProvider { name: "Quad9 Unsecured", primary: "9.9.9.10", secondary: "149.112.112.10" , v6: &["2620:fe::10", "2620:fe::fe:10"] },
    DnsProvider { name: "OpenDNS", primary: "208.67.222.222", secondary: "208.67.220.220" , v6: &["2620:119:35::35", "2620:119:53::53"] },
    DnsProvider { name: "OpenDNS Family", primary: "208.67.222.123", secondary: "208.67.220.123" , v6: &["2620:119:35::123", "2620:119:53::123"] },
    DnsProvider { name: "AdGuard", primary: "94.140.14.14", secondary: "94.140.15.15" , v6: &["2a10:50c0::ad1:ff", "2a10:50c0::ad2:ff"] },
    DnsProvider { name: "AdGuard Unfiltered", primary: "94.140.14.140", secondary: "94.140.14.141" , v6: &["2a10:50c0::1:ff", "2a10:50c0::2:ff"] },
    DnsProvider { name: "Control D", primary: "76.76.2.0", secondary: "76.76.10.0" , v6: &["2606:1a40::", "2606:1a40:1::"] },
    DnsProvider { name: "NextDNS", primary: "45.90.28.0", secondary: "45.90.30.0" , v6: &[] },
    DnsProvider { name: "Verisign", primary: "64.6.64.6", secondary: "64.6.65.6" , v6: &[] },
    DnsProvider { name: "Neustar", primary: "156.154.70.5", secondary: "156.154.71.5" , v6: &[] },
    DnsProvider { name: "Comodo Secure", primary: "8.26.56.26", secondary: "8.20.247.20" , v6: &[] },
    DnsProvider { name: "CleanBrowsing", primary: "185.228.168.9", secondary: "185.228.169.9" , v6: &["2a0d:2a00:1::2", "2a0d:2a00:2::2"] },
    DnsProvider { name: "DNS.WATCH", primary: "84.200.69.80", secondary: "84.200.70.40" , v6: &[] },
    DnsProvider { name: "Level3", primary: "209.244.0.3", secondary: "209.244.0.4" , v6: &[] },
    DnsProvider { name: "Yandex", primary: "77.88.8.8", secondary: "77.88.8.1" , v6: &["2a02:6b8::feed:0ff", "2a02:6b8:0:1::feed:0ff"] },
    DnsProvider { name: "Mullvad", primary: "194.242.2.2", secondary: "194.242.2.3" , v6: &["2a07:e340::2"] },
    DnsProvider { name: "DNS0.eu", primary: "193.110.81.0", secondary: "185.253.5.0" , v6: &["2a0f:fc80::", "2a0f:fc81::"] },
    DnsProvider { name: "Alternate DNS", primary: "76.76.19.19", secondary: "76.223.122.150" , v6: &[] },
];

/// Mede o tempo de resposta de um servidor DNS (consulta UDP real). Menor de 3 tentativas.
pub fn dns_latency(server: &str) -> Option<f32> {
    use std::net::UdpSocket;
    let mut best: Option<f32> = None;
    for i in 0..3u16 {
        let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
        sock.set_read_timeout(Some(Duration::from_millis(1500))).ok()?;
        let id = 0x5a00 + i;
        let mut q = vec![(id >> 8) as u8, id as u8, 0x01, 0x00, 0, 1, 0, 0, 0, 0, 0, 0];
        let host = ["www.microsoft.com", "www.google.com", "www.wikipedia.org"][i as usize];
        for label in host.split('.') {
            q.push(label.len() as u8);
            q.extend_from_slice(label.as_bytes());
        }
        q.extend_from_slice(&[0, 0, 1, 0, 1]);
        let t = Instant::now();
        if sock.send_to(&q, (server, 53)).is_err() {
            continue;
        }
        let mut buf = [0u8; 512];
        if let Ok((n, _)) = sock.recv_from(&mut buf) {
            if n >= 2 && buf[0] == q[0] && buf[1] == q[1] {
                let ms = t.elapsed().as_secs_f32() * 1000.0;
                best = Some(best.map_or(ms, |b: f32| b.min(ms)));
            }
        }
    }
    best
}

/// Tempo de conexão TCP até um endereço (usado como "ping" sem precisar de ICMP).
pub fn tcp_ping(addr: &str) -> Option<f32> {
    use std::net::{SocketAddr, TcpStream};
    let sa: SocketAddr = addr.parse().ok()?;
    let t = Instant::now();
    TcpStream::connect_timeout(&sa, Duration::from_millis(1500)).ok()?;
    Some(t.elapsed().as_secs_f32() * 1000.0)
}

pub fn current_dns() -> String {
    ps("(Get-DnsClientServerAddress -AddressFamily IPv4 | Where-Object { $_.ServerAddresses -and (Get-NetAdapter -InterfaceIndex $_.InterfaceIndex -ErrorAction SilentlyContinue).Status -eq 'Up' } | Select-Object -First 1).ServerAddresses -join ', '")
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

/// DNS que uma placa usava antes da troca (vazio = automático/DHCP).
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct DnsBackup {
    pub guid: String,
    pub v4: String,
    pub v6: String,
}

/// Só placas físicas conectadas: VPN, Hyper-V, WSL e outras virtuais ficam como estão.
const DNS_ADAPTERS: &str = "Get-NetAdapter -Physical -ErrorAction SilentlyContinue | Where-Object { $_.Status -eq 'Up' }";

/// Endereço IP (v4 ou v6) ou lista deles: só números, letras hexadecimais, '.', ':', ',' e espaço.
/// Os valores guardados voltam para um script rodado como administrador; nada além disso passa.
pub fn safe_dns_list(s: &str) -> bool {
    s.len() <= 400 && s.chars().all(|c| c.is_ascii_hexdigit() || matches!(c, '.' | ':' | ',' | ' '))
}

fn safe_guid(s: &str) -> bool {
    s.len() <= 40 && s.chars().all(|c| c.is_ascii_hexdigit() || matches!(c, '{' | '}' | '-'))
}

/// DNS configurado à mão em cada placa física conectada (lido do registro: vazio = automático).
pub fn dns_snapshot() -> Result<Vec<DnsBackup>, String> {
    let out = ps(&format!(
        "{} | ForEach-Object {{ $g = $_.InterfaceGuid; \
         $a = (Get-ItemProperty \"HKLM:\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters\\Interfaces\\$g\" -Name NameServer -ErrorAction SilentlyContinue).NameServer; \
         $b = (Get-ItemProperty \"HKLM:\\SYSTEM\\CurrentControlSet\\Services\\Tcpip6\\Parameters\\Interfaces\\$g\" -Name NameServer -ErrorAction SilentlyContinue).NameServer; \
         \"$g|$a|$b\" }}",
        DNS_ADAPTERS
    ))?;
    Ok(parse_dns_snapshot(&out))
}

pub fn parse_dns_snapshot(out: &str) -> Vec<DnsBackup> {
    out.lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.trim().split('|').collect();
            (p.len() == 3 && safe_guid(p[0]) && !p[0].is_empty()).then(|| DnsBackup { guid: p[0].into(), v4: p[1].trim().into(), v6: p[2].trim().into() })
        })
        .filter(|b| safe_dns_list(&b.v4) && safe_dns_list(&b.v6))
        .collect()
}

fn ps_list(addrs: &[&str]) -> String {
    addrs.iter().map(|a| format!("'{}'", a)).collect::<Vec<_>>().join(",")
}

/// Troca o DNS de cada placa física conectada. Uma placa que falhar não impede as outras;
/// as falhas voltam juntas no erro.
pub fn apply_dns(p: &DnsProvider, flush: bool) -> Result<(), String> {
    let mut addrs = vec![p.primary, p.secondary];
    addrs.extend_from_slice(p.v6);
    let out = ps(&format!(
        "{} | ForEach-Object {{ try {{ Set-DnsClientServerAddress -InterfaceIndex $_.ifIndex -ServerAddresses ({}) -ErrorAction Stop }} catch {{ \"ERRO $($_.Exception.Message)\" }} }}",
        DNS_ADAPTERS,
        ps_list(&addrs)
    ))?;
    if flush {
        let _ = run("ipconfig.exe", &["/flushdns"]);
    }
    dns_errors(&out)
}

fn dns_errors(out: &str) -> Result<(), String> {
    let errs: Vec<&str> = out.lines().filter_map(|l| l.trim().strip_prefix("ERRO ")).collect();
    if errs.is_empty() {
        Ok(())
    } else {
        Err(errs.join("; "))
    }
}

/// Volta o DNS que cada placa tinha antes da primeira troca. Sem cópia (troca feita por versões
/// antigas do app), volta ao automático.
pub fn restore_dns(saved: Option<&[DnsBackup]>) -> Result<(), String> {
    let out = match saved {
        Some(list) if !list.is_empty() => {
            let mut script = String::new();
            for b in list {
                if !safe_guid(&b.guid) || !safe_dns_list(&b.v4) || !safe_dns_list(&b.v6) {
                    return Err("Cópia do DNS anterior inválida: por segurança, não foi usada.".into());
                }
                let addrs: Vec<&str> = b.v4.split([',', ' ']).chain(b.v6.split([',', ' '])).map(|s| s.trim()).filter(|s| !s.is_empty()).collect();
                let set = if addrs.is_empty() { "-ResetServerAddresses".to_string() } else { format!("-ServerAddresses ({})", ps_list(&addrs)) };
                script.push_str(&format!(
                    "$a = Get-NetAdapter -ErrorAction SilentlyContinue | Where-Object {{ $_.InterfaceGuid -eq '{}' }}; if ($a) {{ try {{ Set-DnsClientServerAddress -InterfaceIndex $a.ifIndex {} -ErrorAction Stop }} catch {{ \"ERRO $($_.Exception.Message)\" }} }}; ",
                    b.guid, set
                ));
            }
            ps(&script)?
        }
        _ => ps(&format!(
            "{} | ForEach-Object {{ try {{ Set-DnsClientServerAddress -InterfaceIndex $_.ifIndex -ResetServerAddresses -ErrorAction Stop }} catch {{ \"ERRO $($_.Exception.Message)\" }} }}",
            DNS_ADAPTERS
        ))?,
    };
    let _ = run("ipconfig.exe", &["/flushdns"]);
    dns_errors(&out)
}

pub fn flush_network_cache() -> (bool, bool) {
    let dns = run("ipconfig.exe", &["/flushdns"]).is_ok();
    let arp = run("netsh.exe", &["interface", "ip", "delete", "arpcache"]).is_ok();
    (dns, arp)
}

// ---------------------------------------------------------------- energia

#[derive(Clone, Debug)]
pub struct PowerPlan {
    pub guid: String,
    pub name: String,
    pub active: bool,
}

pub const PLAN_BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
pub const PLAN_HIGH: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
pub const PLAN_ULTIMATE: &str = "e9a42b02-d5df-448d-aa00-03f14749eb61";
pub const PLAN_SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";

/// Plano próprio do PulsoPC (GUID fixo): Alto desempenho + USB e PCIe sem economia + boost agressivo.
pub const PLAN_PULSO: &str = "9d1b5a30-5050-4c53-9f50-50756c736f50";

/// Os planos que a aba BIOS mostra, do mais forte ao mais econômico.
pub const MAIN_PLANS: [(&str, &str); 5] = [
    (PLAN_PULSO, "PulsoPC (jogos)"),
    (PLAN_ULTIMATE, "Desempenho Máximo"),
    (PLAN_HIGH, "Alto desempenho"),
    (PLAN_BALANCED, "Equilibrado"),
    (PLAN_SAVER, "Economia de energia"),
];

/// GUID fixo da cópia que o PulsoPC cria quando o modelo vem oculto (comum em notebooks com
/// Modern Standby). Com GUID fixo, ativar de novo reaproveita a mesma cópia em vez de criar
/// mais um "Alto desempenho" repetido a cada clique.
pub fn plan_copy_guid(template: &str) -> Option<&'static str> {
    match template.to_ascii_lowercase().as_str() {
        PLAN_HIGH => Some("9d1b5a30-8c5e-4a96-9a85-a6e23a8c635c"),
        PLAN_ULTIMATE => Some("9d1b5a30-e9a4-448d-aa00-03f14749eb61"),
        PLAN_SAVER => Some("9d1b5a30-a184-4fab-bc81-f71556f20b4a"),
        _ => None,
    }
}

/// O plano instalado que representa este modelo: o original ou a cópia fixa do PulsoPC.
pub fn plan_for<'a>(plans: &'a [PowerPlan], template: &str) -> Option<&'a PowerPlan> {
    plans
        .iter()
        .find(|p| p.guid.eq_ignore_ascii_case(template))
        .or_else(|| plan_copy_guid(template).and_then(|c| plans.iter().find(|p| p.guid.eq_ignore_ascii_case(c))))
}

pub fn power_plans() -> Vec<PowerPlan> {
    let out = run("powercfg.exe", &["/list"]).unwrap_or_default();
    let mut v = Vec::new();
    for line in out.lines() {
        if let Some(i) = line.find(':') {
            let rest = line[i + 1..].trim();
            let guid: String = rest.chars().take(36).collect();
            if guid.len() == 36 && guid.chars().filter(|c| *c == '-').count() == 4 {
                let name = rest
                    .find('(')
                    .and_then(|a| rest[a + 1..].find(')').map(|b| rest[a + 1..a + 1 + b].to_string()))
                    .unwrap_or_else(|| guid.clone());
                v.push(PowerPlan { guid, name, active: line.trim_end().ends_with('*') });
            }
        }
    }
    v
}

/// Cria (uma vez) e ajusta o plano PulsoPC. Só mexe nos valores "na tomada": na bateria o plano
/// segue o modelo de origem, para o notebook não esquentar à toa.
fn ensure_pulso_plan(plans: &[PowerPlan]) -> Result<(), String> {
    if !plans.iter().any(|p| p.guid.eq_ignore_ascii_case(PLAN_PULSO)) {
        // Em notebooks com Modern Standby o modelo Alto desempenho pode não existir: usa o Equilibrado.
        if run("powercfg.exe", &["-duplicatescheme", PLAN_HIGH, PLAN_PULSO]).is_err() {
            run("powercfg.exe", &["-duplicatescheme", PLAN_BALANCED, PLAN_PULSO])?;
        }
        run("powercfg.exe", &["-changename", PLAN_PULSO, "PulsoPC", "Criado pelo PulsoPC: desempenho alto sem economia de USB/PCIe."])?;
    }
    // (subgrupo, configuração, valor na tomada)
    const AC: [(&str, &str, &str); 5] = [
        ("2a737441-1930-4402-8d77-b2bebba308a3", "48e6b7a6-50f5-4782-a5d4-53bb8f07e226", "0"), // USB: suspensão seletiva desligada
        ("501a4d13-42af-4429-9fd1-a8218c268e20", "ee12f906-d277-404b-b6da-e5fa1a576df5", "0"), // PCIe: ASPM desligado
        ("54533251-82be-4824-96c1-47b60b740d00", "be337238-0d82-4146-a960-4f3749d470c7", "2"), // Boost do processador: agressivo
        ("54533251-82be-4824-96c1-47b60b740d00", "893dee8e-2bef-41e0-89c6-b55d0929964c", "100"), // Estado mínimo do processador: 100%
        ("0012ee47-9041-4b5d-9b77-535fba8b1442", "6738e2c4-e8a5-4a42-b16a-e040e769756e", "0"), // Disco: nunca desligar
    ];
    // Cada ajuste é conferido: uma falha vira erro para o usuário, não some em silêncio.
    let mut falhas = Vec::new();
    for (sub, set, v) in AC {
        if let Err(e) = run("powercfg.exe", &["-setacvalueindex", PLAN_PULSO, sub, set, v]) {
            falhas.push(format!("{set}: {e}"));
        }
    }
    if falhas.is_empty() {
        Ok(())
    } else {
        Err(format!("Plano PulsoPC criado, mas {} ajuste(s) de energia falharam: {}", falhas.len(), falhas.join("; ")))
    }
}

pub fn set_power_plan(guid: &str) -> Result<String, String> {
    let plans = power_plans();
    if guid.eq_ignore_ascii_case(PLAN_PULSO) {
        ensure_pulso_plan(&plans)?;
        return run("powercfg.exe", &["/setactive", PLAN_PULSO]).map(|_| PLAN_PULSO.to_string());
    }
    let mut target = guid.to_string();
    if let Some(p) = plan_for(&plans, guid) {
        target = p.guid.clone();
    } else if let Some(copy) = plan_copy_guid(guid) {
        // Modelo oculto: cria a cópia uma vez só, com GUID fixo.
        run("powercfg.exe", &["-duplicatescheme", guid, copy])?;
        target = copy.to_string();
    } else {
        // Planos que não vêm instalados (Desempenho Máximo) são criados a partir do modelo.
        let out = run("powercfg.exe", &["-duplicatescheme", guid])?;
        if let Some(g) = out
            .split_whitespace()
            .find(|w| w.len() == 36 && w.chars().filter(|c| *c == '-').count() == 4)
        {
            target = g.to_string();
        }
    }
    run("powercfg.exe", &["/setactive", &target]).map(|_| target)
}

pub fn active_plan_name() -> String {
    power_plans().into_iter().find(|p| p.active).map(|p| p.name).unwrap_or_default()
}

// ---------------------------------------------------------------- ponto de restauração

const SR_KEY: &str = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\SystemRestore";
const SR_FREQ: &str = "SystemRestorePointCreationFrequency";

/// Cria um ponto de restauração. Devolve `true` se foi preciso ligar a Proteção do Sistema
/// no disco do Windows (ela estava desligada) — quem chama registra isso no histórico.
/// O limite de "um ponto a cada 24 h" do Windows é suspenso só durante a criação e depois
/// volta ao valor que havia.
pub fn create_restore_point() -> Result<bool, String> {
    let prev_freq = reg_read(Root::Lm, SR_KEY, SR_FREQ);
    let _ = reg_write(Root::Lm, SR_KEY, SR_FREQ, &Val::D(0));
    let r = ps(
        "$c = Get-CimInstance -Namespace root/default -ClassName SystemRestoreConfig -ErrorAction SilentlyContinue; \
         $on = $c -and $c.RPSessionInterval -ne 0; \
         if (-not $on) { Enable-ComputerRestore -Drive \"$env:SystemDrive\\\" -ErrorAction Stop; 'LIGADA' }; \
         Checkpoint-Computer -Description 'PulsoPC' -RestorePointType MODIFY_SETTINGS -ErrorAction Stop",
    );
    let _ = match prev_freq {
        Some(RegPrev::Dword(d)) => reg_write(Root::Lm, SR_KEY, SR_FREQ, &Val::D(d)),
        Some(RegPrev::Raw { vtype, bytes }) => reg_write_raw(Root::Lm, SR_KEY, SR_FREQ, vtype, &bytes),
        Some(_) => Ok(()),
        None => reg_delete(Root::Lm, SR_KEY, SR_FREQ),
    };
    r.map(|out| out.lines().any(|l| l.trim() == "LIGADA"))
}

// ---------------------------------------------------------------- arquivos

/// Caminho de uma variável de ambiente. Variável ausente ou vazia devolve um caminho vazio,
/// que `clear_dir` recusa (nunca vira uma pasta relativa à pasta atual).
pub fn env_path(var: &str) -> PathBuf {
    PathBuf::from(std::env::var(var).unwrap_or_default())
}

/// Pasta que pode ter o conteúdo apagado: caminho absoluto, ao menos dois níveis abaixo da raiz
/// do disco e que não seja uma das pastas-base do Windows ou do usuário.
pub fn safe_to_clear(p: &Path) -> bool {
    if !p.is_absolute() || p.components().count() < 3 {
        return false;
    }
    let norm = |x: &Path| x.to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase();
    let me = norm(p);
    let bases = ["SystemRoot", "USERPROFILE", "LOCALAPPDATA", "APPDATA", "ProgramData", "ProgramFiles", "ProgramFiles(x86)", "ProgramW6432", "PUBLIC"];
    !bases.iter().any(|v| std::env::var(v).map(|b| !b.is_empty() && norm(Path::new(&b)) == me).unwrap_or(false))
        && !["windows", "windows\\system32", "users"].iter().any(|s| me.ends_with(&format!(":\\{}", s)))
}

pub fn dir_size(p: &Path, cancel: &dyn Fn() -> bool) -> (u64, u64) {
    let mut size = 0u64;
    let mut files = 0u64;
    let mut stack = vec![p.to_path_buf()];
    while let Some(d) = stack.pop() {
        if cancel() {
            break;
        }
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_dir() {
                stack.push(e.path());
            } else if let Ok(m) = e.metadata() {
                size += m.len();
                files += 1;
            }
        }
    }
    (size, files)
}

/// Apaga o conteúdo de uma pasta (não a própria pasta). Arquivos em uso ficam.
/// Caches de programas: tudo pode sair.
pub fn clear_dir(p: &Path) -> u64 {
    clear_dir_older(p, None)
}

/// Idade mínima dos arquivos temporários apagados: o que foi mexido nas últimas 24 h pode ser
/// de um instalador ou programa ainda em andamento.
pub const TEMP_MIN_AGE: Duration = Duration::from_secs(24 * 3600);

/// Apaga o conteúdo de uma pasta, só o que não foi modificado há pelo menos `min_age`.
/// Atalhos de pasta (links/junções) são removidos sem entrar neles.
pub fn clear_dir_older(p: &Path, min_age: Option<Duration>) -> u64 {
    if !safe_to_clear(p) {
        return 0;
    }
    clear_inner(p, min_age)
}

fn old_enough(m: &std::fs::Metadata, min_age: Option<Duration>) -> bool {
    let Some(age) = min_age else { return true };
    m.modified().ok().and_then(|t| t.elapsed().ok()).map(|e| e >= age).unwrap_or(false)
}

fn clear_inner(p: &Path, min_age: Option<Duration>) -> u64 {
    let mut freed = 0u64;
    let Ok(rd) = std::fs::read_dir(p) else { return 0 };
    for e in rd.flatten() {
        let path = e.path();
        let Ok(ft) = e.file_type() else { continue };
        let Ok(meta) = std::fs::symlink_metadata(&path) else { continue };
        if ft.is_symlink() {
            if old_enough(&meta, min_age) {
                // remove só o link; o destino não é tocado
                let _ = std::fs::remove_file(&path).or_else(|_| std::fs::remove_dir(&path));
            }
        } else if ft.is_dir() {
            freed += clear_inner(&path, min_age);
            if old_enough(&meta, min_age) {
                let _ = std::fs::remove_dir(&path);
            }
        } else if old_enough(&meta, min_age) && std::fs::remove_file(&path).is_ok() {
            freed += meta.len();
        }
    }
    freed
}

pub fn fmt_bytes(b: u64) -> String {
    let b = b as f64;
    if b >= 1024.0 * 1024.0 * 1024.0 {
        format!("{:.1} GB", b / 1024.0 / 1024.0 / 1024.0)
    } else if b >= 1024.0 * 1024.0 {
        format!("{:.0} MB", b / 1024.0 / 1024.0)
    } else if b >= 1024.0 {
        format!("{:.0} KB", b / 1024.0)
    } else {
        format!("{} B", b as u64)
    }
}

// ---------------------------------------------------------------- winget

#[derive(Clone, Debug)]
pub struct Upgrade {
    pub name: String,
    pub id: String,
    pub version: String,
    pub available: String,
}

pub fn winget_upgrades() -> Result<Vec<Upgrade>, String> {
    let out = run_timeout("winget.exe", &["upgrade", "--accept-source-agreements", "--disable-interactivity"], Duration::from_secs(300))
        .or_else(|e| if e.contains("---") { Ok(e) } else { Err(e) })
        .map_err(|e| {
            if e.contains("demorou") {
                format!("O winget não respondeu: {}", e)
            } else if e.contains("program not found") || e.contains("os error 2") {
                "O winget (Instalador de Aplicativos) não foi encontrado neste PC.".to_string()
            } else {
                format!("O winget falhou: {}", error_summary(&e, ""))
            }
        })?;
    let lines: Vec<&str> = out.lines().map(|l| l.rsplit('\r').next().unwrap_or(l)).collect();
    let Some(dash) = lines.iter().position(|l| l.trim_start().starts_with("---")) else {
        return Ok(vec![]);
    };
    if dash == 0 {
        return Ok(vec![]);
    }
    let header: Vec<char> = lines[dash - 1].chars().collect();
    let mut cols = Vec::new();
    for i in 0..header.len() {
        if header[i] != ' ' && (i == 0 || header[i - 1] == ' ') {
            cols.push(i);
        }
    }
    if cols.len() < 4 {
        return Ok(vec![]);
    }
    let mut v = Vec::new();
    for l in &lines[dash + 1..] {
        let ch: Vec<char> = l.chars().collect();
        if ch.len() < cols[3] || l.trim().is_empty() {
            break;
        }
        let cut = |a: usize, b: Option<usize>| -> String {
            let end = b.unwrap_or(ch.len()).min(ch.len());
            if a >= end {
                String::new()
            } else {
                ch[a..end].iter().collect::<String>().trim().to_string()
            }
        };
        let u = Upgrade {
            name: cut(cols[0], Some(cols[1])),
            id: cut(cols[1], Some(cols[2])),
            version: cut(cols[2], Some(cols[3])),
            available: cut(cols[3], cols.get(4).copied()),
        };
        if !u.id.is_empty() && !u.available.is_empty() {
            v.push(u);
        }
    }
    Ok(v)
}

pub fn winget_upgrade(id: &str) -> Result<(), String> {
    run_timeout(
        "winget.exe",
        &["upgrade", "--id", id, "-e", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"],
        Duration::from_secs(20 * 60),
    )
    .map(|_| ())
}

// ---------------------------------------------------------------- debloat

pub struct Bloat {
    pub name: &'static str,
    pub package: &'static str,
    pub group: &'static str,
}

pub static BLOAT: &[Bloat] = &[
    Bloat { name: "3D Viewer", package: "Microsoft.Microsoft3DViewer", group: "Microsoft" },
    Bloat { name: "Bing News", package: "Microsoft.BingNews", group: "Microsoft" },
    Bloat { name: "Bing Weather", package: "Microsoft.BingWeather", group: "Microsoft" },
    Bloat { name: "Bing Search", package: "Microsoft.BingSearch", group: "Microsoft" },
    Bloat { name: "Clipchamp", package: "Clipchamp.Clipchamp", group: "Mídia" },
    Bloat { name: "Cortana", package: "Microsoft.549981C3F5F10", group: "Microsoft" },
    Bloat { name: "Copilot", package: "Microsoft.Copilot", group: "Microsoft" },
    Bloat { name: "Feedback Hub", package: "Microsoft.WindowsFeedbackHub", group: "Microsoft" },
    Bloat { name: "Email e Calendário", package: "microsoft.windowscommunicationsapps", group: "Comunicação" },
    Bloat { name: "Mapas", package: "Microsoft.WindowsMaps", group: "Microsoft" },
    Bloat { name: "Microsoft News", package: "Microsoft.News", group: "Microsoft" },
    Bloat { name: "Microsoft Solitaire", package: "Microsoft.MicrosoftSolitaireCollection", group: "Jogos" },
    Bloat { name: "Dicas", package: "Microsoft.Getstarted", group: "Microsoft" },
    Bloat { name: "Microsoft To Do", package: "Microsoft.Todos", group: "Utilitários" },
    Bloat { name: "Portal de Realidade Misturada", package: "Microsoft.MixedReality.Portal", group: "Microsoft" },
    Bloat { name: "Filmes e TV", package: "Microsoft.ZuneVideo", group: "Mídia" },
    Bloat { name: "Groove Música", package: "Microsoft.ZuneMusic", group: "Mídia" },
    Bloat { name: "Office Hub", package: "Microsoft.MicrosoftOfficeHub", group: "Microsoft" },
    Bloat { name: "OneNote para Windows", package: "Microsoft.Office.OneNote", group: "Utilitários" },
    Bloat { name: "Outlook (novo)", package: "Microsoft.OutlookForWindows", group: "Comunicação" },
    Bloat { name: "Paint 3D", package: "Microsoft.MSPaint", group: "Mídia" },
    Bloat { name: "Pessoas", package: "Microsoft.People", group: "Comunicação" },
    Bloat { name: "Vincular ao Celular", package: "Microsoft.YourPhone", group: "Comunicação" },
    Bloat { name: "Power Automate", package: "Microsoft.PowerAutomateDesktop", group: "Utilitários" },
    Bloat { name: "Assistência Rápida", package: "MicrosoftCorporationII.QuickAssist", group: "Utilitários" },
    Bloat { name: "Skype", package: "Microsoft.SkypeApp", group: "Comunicação" },
    Bloat { name: "Notas Autoadesivas", package: "Microsoft.MicrosoftStickyNotes", group: "Utilitários" },
    Bloat { name: "Teams (pessoal)", package: "MSTeams", group: "Comunicação" },
    Bloat { name: "Gravador de Voz", package: "Microsoft.WindowsSoundRecorder", group: "Utilitários" },
    Bloat { name: "Widgets", package: "MicrosoftWindows.Client.WebExperience", group: "Microsoft" },
    Bloat { name: "Xbox App", package: "Microsoft.XboxApp", group: "Jogos" },
    Bloat { name: "Xbox Game Bar", package: "Microsoft.XboxGamingOverlay", group: "Jogos" },
    Bloat { name: "Xbox (Gaming App)", package: "Microsoft.GamingApp", group: "Jogos" },
    Bloat { name: "Edge Game Assist", package: "Microsoft.Edge.GameAssist", group: "Jogos" },
    Bloat { name: "Microsoft Journal", package: "Microsoft.MicrosoftJournal", group: "Utilitários" },
    Bloat { name: "Dev Home", package: "Microsoft.Windows.DevHome", group: "Utilitários" },
    Bloat { name: "Print 3D", package: "Microsoft.Print3D", group: "Mídia" },
];

pub fn installed_appx() -> Result<Vec<String>, String> {
    ps("Get-AppxPackage | Select-Object -ExpandProperty Name").map(|s| s.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect())
}

pub fn remove_appx(package: &str) -> Result<(), String> {
    ps(&format!(
        "Get-AppxPackage -Name '{p}' | Remove-AppxPackage -ErrorAction Stop; Get-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Where-Object {{ $_.DisplayName -eq '{p}' }} | Remove-AppxProvisionedPackage -Online -ErrorAction SilentlyContinue | Out-Null",
        p = package
    ))
    .map(|_| ())
}

// ---------------------------------------------------------------- inicialização

pub const RUN_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";

pub const RUN32_KEY: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

/// De onde vem o item de inicialização (os mesmos lugares que o Gerenciador de Tarefas mostra).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartupSource {
    /// Chave Run (programas de 64 bits ou do usuário).
    Run,
    /// Chave Run de programas de 32 bits (WOW6432Node).
    Run32,
    /// Atalho na pasta Inicializar.
    Folder,
}

impl StartupSource {
    fn approved_key(&self) -> String {
        format!(
            r"{}\{}",
            APPROVED,
            match self {
                StartupSource::Run => "Run",
                StartupSource::Run32 => "Run32",
                StartupSource::Folder => "StartupFolder",
            }
        )
    }
}

#[derive(Clone, Debug)]
pub struct StartupItem {
    pub root: Root,
    pub source: StartupSource,
    /// Nome do valor no registro, ou nome do arquivo na pasta Inicializar.
    pub name: String,
    pub command: String,
    pub enabled: bool,
}

/// Estado gravado pelo Windows em StartupApproved: primeiro byte par = ligado, ímpar = desligado.
pub fn approved_enabled(bytes: &[u8]) -> bool {
    bytes.first().map(|b| b % 2 == 0).unwrap_or(true)
}

/// Bytes que o Gerenciador de Tarefas grava: 02 = ligado; 03 + data/hora (FILETIME) = desligado.
pub fn approved_bytes(on: bool, unix_secs: u64) -> Vec<u8> {
    let mut b = vec![if on { 2u8 } else { 3u8 }, 0, 0, 0];
    let ft = if on { 0u64 } else { (unix_secs + 11_644_473_600) * 10_000_000 };
    b.extend_from_slice(&ft.to_le_bytes());
    b
}

fn startup_folder(root: Root) -> PathBuf {
    let base = match root {
        Root::Cu => env_path("APPDATA"),
        Root::Lm => env_path("ProgramData"),
    };
    base.join("Microsoft").join("Windows").join("Start Menu").join("Programs").join("Startup")
}

pub fn startup_items() -> Vec<StartupItem> {
    let mut v = Vec::new();
    let state = |root: Root, src: StartupSource, name: &str| match reg_read(root, &src.approved_key(), name) {
        Some(RegPrev::Bin(b)) => approved_enabled(&b),
        _ => true,
    };
    for root in [Root::Cu, Root::Lm] {
        for (src, key) in [(StartupSource::Run, RUN_KEY), (StartupSource::Run32, RUN32_KEY)] {
            for (name, command) in reg_values(root, key) {
                let enabled = state(root, src, &name);
                v.push(StartupItem { root, source: src, name, command, enabled });
            }
        }
        let dir = startup_folder(root);
        if dir.is_absolute() {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.eq_ignore_ascii_case("desktop.ini") || e.path().is_dir() {
                        continue;
                    }
                    let enabled = state(root, StartupSource::Folder, &name);
                    v.push(StartupItem { root, source: StartupSource::Folder, command: e.path().display().to_string(), name, enabled });
                }
            }
        }
    }
    v
}

/// Liga/desliga um item como o Gerenciador de Tarefas faz: nada é apagado, só o estado muda.
pub fn set_startup_enabled(it: &StartupItem, on: bool) -> Result<(), String> {
    reg_write_binary(it.root, &it.source.approved_key(), &it.name, &approved_bytes(on, crate::update::now_secs()))
}

/// Texto seguro dentro de aspas simples do PowerShell.
pub fn ps_quote(s: &str) -> String {
    s.replace('\'', "''")
}

/// Separa uma linha de comando do registro em (programa, argumentos).
/// Aceita `"C:\caminho com espaço\app.exe" -x` e `C:\caminho\app.exe -x` (sem aspas, corta após o .exe).
pub fn split_command(cmd: &str) -> (String, String) {
    let cmd = cmd.trim();
    if let Some(rest) = cmd.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (rest[..end].to_string(), rest[end + 1..].trim().to_string());
        }
        return (rest.to_string(), String::new());
    }
    let lower = cmd.to_ascii_lowercase();
    if let Some(i) = lower.find(".exe") {
        let end = i + 4;
        if cmd[end..].is_empty() || cmd[end..].starts_with(' ') {
            return (cmd[..end].to_string(), cmd[end..].trim().to_string());
        }
    }
    match cmd.split_once(' ') {
        Some((a, b)) => (a.to_string(), b.trim().to_string()),
        None => (cmd.to_string(), String::new()),
    }
}

/// Nome da tarefa agendada que abre um item de inicialização atrasado.
pub fn delay_task_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if "\\/:*?\"<>|".contains(c) { '_' } else { c }).collect();
    format!("Atrasado - {}", clean)
}

/// Atrasa um programa de inicialização: desliga a entrada normal e cria uma tarefa agendada
/// que o abre `secs` segundos depois do logon, sem privilégio de administrador (como ele abria antes).
pub fn delay_startup(it: &StartupItem, secs: u32) -> Result<(), String> {
    let (exe, args) = match it.source {
        // Atalho da pasta Inicializar: o Explorer abre o .lnk como um clique duplo.
        StartupSource::Folder => ("explorer.exe".to_string(), format!("\"{}\"", it.command)),
        _ => split_command(&it.command),
    };
    if exe.is_empty() {
        return Err("comando vazio".into());
    }
    let arg = if args.is_empty() { String::new() } else { format!(" -Argument '{}'", ps_quote(&args)) };
    let script = format!(
        "$ErrorActionPreference = 'Stop'; $u = \"$env:USERDOMAIN\\$env:USERNAME\"; \
         $a = New-ScheduledTaskAction -Execute '{exe}'{arg}; \
         $t = New-ScheduledTaskTrigger -AtLogOn -User $u; $t.Delay = 'PT{secs}S'; \
         $p = New-ScheduledTaskPrincipal -UserId $u -LogonType Interactive -RunLevel Limited; \
         $s = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
         Register-ScheduledTask -TaskPath '\\PulsoPC\\' -TaskName '{name}' -Action $a -Trigger $t -Principal $p -Settings $s -Force | Out-Null",
        exe = ps_quote(&exe),
        arg = arg,
        secs = secs,
        name = ps_quote(&delay_task_name(&it.name)),
    );
    ps(&script)?;
    if let Err(e) = set_startup_enabled(it, false) {
        let _ = undelay_task(&it.name);
        return Err(e);
    }
    Ok(())
}

/// Apaga a tarefa de atraso (não mexe na entrada de inicialização).
pub fn undelay_task(name: &str) -> Result<(), String> {
    ps(&format!(
        "Unregister-ScheduledTask -TaskPath '\\PulsoPC\\' -TaskName '{}' -Confirm:$false -ErrorAction SilentlyContinue",
        ps_quote(&delay_task_name(name))
    ))
    .map(|_| ())
}

/// Versão antiga de um driver que ficou guardada no repositório de drivers do Windows.
#[derive(Clone, Debug)]
pub struct OldDriver {
    /// Nome publicado (oemNN.inf), usado pelo pnputil.
    pub inf: String,
    pub provider: String,
    pub class: String,
    pub version: String,
    pub date: String,
}

/// Drivers que têm uma versão mais nova instalada do mesmo pacote (mesmo .inf original e fabricante).
/// O mais novo de cada grupo nunca entra na lista.
pub fn old_drivers() -> Result<Vec<OldDriver>, String> {
    let out = ps_timeout(
        "Get-WindowsDriver -Online -ErrorAction Stop | Group-Object { (Split-Path $_.OriginalFileName -Leaf) + '|' + $_.ProviderName } | Where-Object Count -gt 1 | ForEach-Object { $_.Group | Sort-Object { try { [version]$_.Version } catch { [version]'0.0' } } -Descending | Select-Object -Skip 1 | ForEach-Object { \"$($_.Driver)|$($_.ProviderName)|$($_.ClassName)|$($_.Version)|$($_.Date.ToString('dd/MM/yyyy'))\" } }",
        std::time::Duration::from_secs(180),
    )?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.trim().split('|').collect();
            (p.len() == 5 && is_oem_inf(p[0])).then(|| OldDriver { inf: p[0].to_string(), provider: p[1].to_string(), class: p[2].to_string(), version: p[3].to_string(), date: p[4].to_string() })
        })
        .collect())
}

fn is_oem_inf(s: &str) -> bool {
    let l = s.to_ascii_lowercase();
    l.strip_prefix("oem").and_then(|r| r.strip_suffix(".inf")).is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
}

/// Remove um pacote de driver do repositório. Sem /force: o Windows recusa se algum aparelho usa.
pub fn delete_driver(inf: &str) -> Result<(), String> {
    if !is_oem_inf(inf) {
        return Err(format!("nome de driver inválido: {}", inf));
    }
    run("pnputil.exe", &["/delete-driver", inf]).map(|_| ())
}

/// Pasta da instalação anterior do Windows (fica depois de uma atualização grande).
pub fn windows_old() -> PathBuf {
    PathBuf::from(std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into()) + "\\Windows.old")
}

/// Apaga o Windows.old: toma posse para os Administradores, dá controle total e remove.
/// Depois disso não dá mais para voltar à versão anterior do Windows.
pub fn remove_windows_old() -> Result<(), String> {
    let dir = windows_old();
    if !dir.is_dir() {
        return Ok(());
    }
    let p = dir.display().to_string();
    // S-1-5-32-544 = grupo Administradores (funciona em qualquer idioma do Windows).
    let _ = run("icacls.exe", &[&p, "/setowner", "*S-1-5-32-544", "/T", "/C", "/Q"]);
    let _ = run("icacls.exe", &[&p, "/grant", "*S-1-5-32-544:F", "/T", "/C", "/Q"]);
    let _ = run("cmd.exe", &["/c", "rd", "/s", "/q", &p]);
    if dir.exists() {
        Err("parte dos arquivos ficou (em uso ou protegidos). Tente de novo depois de reiniciar.".into())
    } else {
        Ok(())
    }
}

/// Programas que o próprio Windows registrou como "deixou a inicialização lenta"
/// (log Diagnostics-Performance, eventos 101). Devolve (nome do arquivo em minúsculas, atraso em ms).
pub fn slow_boot_apps() -> Vec<(String, u32)> {
    let out = ps(
        "Get-WinEvent -FilterHashtable @{ LogName = 'Microsoft-Windows-Diagnostics-Performance/Operational'; Id = 101 } -MaxEvents 40 -ErrorAction SilentlyContinue | ForEach-Object { $d = ([xml]$_.ToXml()).Event.EventData.Data; $f = ($d | Where-Object { $_.Name -eq 'FileName' }).'#text'; $m = ($d | Where-Object { $_.Name -eq 'DegradationTime' }).'#text'; \"$f|$m\" }",
    )
    .unwrap_or_default();
    let mut v: Vec<(String, u32)> = Vec::new();
    for line in out.lines() {
        let Some((f, m)) = line.trim().split_once('|') else { continue };
        let f = f.trim().to_ascii_lowercase();
        let m: u32 = m.trim().parse().unwrap_or(0);
        if f.is_empty() || m == 0 {
            continue;
        }
        match v.iter_mut().find(|(n, _)| *n == f) {
            Some(e) => e.1 = e.1.max(m),
            None => v.push((f, m)),
        }
    }
    v
}

// ---------------------------------------------------------------- hardware

#[derive(Clone, Debug, Default)]
pub struct Hardware {
    pub cpu: String,
    pub cores: String,
    pub gpus: Vec<String>,
    pub board: String,
    pub bios: String,
    pub ram_rated: u32,
    pub ram_configured: u32,
    pub ram_modules: u32,
    pub os: String,
    pub virtualization: String,
}

pub fn hardware() -> Hardware {
    let script = r#"
$c = Get-CimInstance Win32_Processor | Select-Object -First 1
$g = (Get-CimInstance Win32_VideoController | ForEach-Object { $_.Name }) -join '|'
$b = Get-CimInstance Win32_BaseBoard | Select-Object -First 1
$bi = Get-CimInstance Win32_BIOS | Select-Object -First 1
$m = @(Get-CimInstance Win32_PhysicalMemory)
$os = Get-CimInstance Win32_OperatingSystem
"CPU=$($c.Name)"
"CORES=$($c.NumberOfCores) núcleos / $($c.NumberOfLogicalProcessors) threads"
"GPU=$g"
"BOARD=$($b.Manufacturer) $($b.Product)"
"BIOS=$($bi.Manufacturer) $($bi.SMBIOSBIOSVersion)"
"RATED=$(($m | Measure-Object Speed -Maximum).Maximum)"
"CONF=$(($m | Measure-Object ConfiguredClockSpeed -Maximum).Maximum)"
"MODS=$($m.Count)"
"OS=$($os.Caption) $($os.BuildNumber)"
"VIRT=$($c.VirtualizationFirmwareEnabled)"
"#;
    let out = ps(script).unwrap_or_default();
    let mut h = Hardware::default();
    for l in out.lines() {
        let Some((k, v)) = l.split_once('=') else { continue };
        let v = v.trim().to_string();
        match k.trim() {
            "CPU" => h.cpu = v,
            "CORES" => h.cores = v,
            "GPU" => h.gpus = v.split('|').map(|s| s.to_string()).filter(|s| !s.is_empty()).collect(),
            "BOARD" => h.board = v,
            "BIOS" => h.bios = v,
            "RATED" => h.ram_rated = v.parse().unwrap_or(0),
            "CONF" => h.ram_configured = v.parse().unwrap_or(0),
            "MODS" => h.ram_modules = v.parse().unwrap_or(0),
            "OS" => h.os = v,
            "VIRT" => h.virtualization = v,
            _ => {}
        }
    }
    h
}

// ---------------------------------------------------------------- dispositivos fantasma

#[derive(Clone, Debug)]
pub struct Ghost {
    pub name: String,
    pub class: String,
    pub instance: String,
}

pub fn ghost_devices() -> Result<Vec<Ghost>, String> {
    // Só aparelhos que não são vistos há mais de 30 dias: fone Bluetooth desligado, controle,
    // dock ou impressora que só estão desconectados agora não entram (perderiam as configurações).
    // Classes de sistema e de áudio/Bluetooth nunca entram.
    let out = ps_timeout(
        "$lim = (Get-Date).AddDays(-30); \
         Get-PnpDevice | Where-Object { -not $_.Present -and $_.Class -notin @('SoftwareDevice','System','Volume','VolumeSnapshot','LegacyDriver','Bluetooth','AudioEndpoint','SoftwareComponent','Firmware','Processor','Computer') } | ForEach-Object { \
           $d = (Get-PnpDeviceProperty -InstanceId $_.InstanceId -KeyName 'DEVPKEY_Device_LastArrivalDate' -ErrorAction SilentlyContinue).Data; \
           if ($d -and $d -lt $lim) { \"$($_.FriendlyName)`t$($_.Class)`t$($_.InstanceId)\" } }",
        Duration::from_secs(600),
    )?;
    Ok(out
        .lines()
        .filter_map(|l| {
            let p: Vec<&str> = l.split('\t').collect();
            (p.len() == 3).then(|| Ghost { name: p[0].trim().to_string(), class: p[1].trim().to_string(), instance: p[2].trim().to_string() })
        })
        .collect())
}

pub fn remove_device(instance: &str) -> Result<(), String> {
    run("pnputil.exe", &["/remove-device", instance]).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn main_plans_use_original_or_fixed_copy() {
        let pp = |g: &str, active: bool| PowerPlan { guid: g.into(), name: "x".into(), active };
        // original oculto, só existem cópias repetidas de outros programas + a cópia fixa
        let plans = vec![pp("01d81c6a-c9b4-4005-ab4f-da07daf259fd", false), pp("9d1b5a30-8c5e-4a96-9a85-a6e23a8c635c", true), pp(PLAN_BALANCED, false)];
        assert_eq!(plan_for(&plans, PLAN_HIGH).map(|p| p.active), Some(true));
        assert_eq!(plan_for(&plans, PLAN_BALANCED).map(|p| p.guid.as_str()), Some(PLAN_BALANCED));
        assert!(plan_for(&plans, PLAN_ULTIMATE).is_none());
        assert_eq!(plan_copy_guid(&PLAN_SAVER.to_uppercase()), Some("9d1b5a30-a184-4fab-bc81-f71556f20b4a"));
        assert_eq!(plan_copy_guid(PLAN_BALANCED), None);
        for (g, _) in MAIN_PLANS {
            assert!(crate::engine::valid_guid(g));
            if let Some(c) = plan_copy_guid(g) {
                assert!(crate::engine::valid_guid(c));
            }
        }
    }

    #[test]
    fn horario_do_reinicio() {
        assert_eq!(secs_until(2, 0, 0, 3), 3600);
        assert_eq!(secs_until(3, 0, 0, 3), 86400);
        assert_eq!(secs_until(23, 30, 0, 3), 30 * 60 + 3 * 3600);
    }

    #[test]
    fn separa_comando_de_inicializacao() {
        assert_eq!(split_command(r#""C:\Program Files\Apppp.exe" --min"#), (r"C:\Program Files\Apppp.exe".into(), "--min".into()));
        assert_eq!(split_command(r"C:\Program Files\Apppp.exe -x 1"), (r"C:\Program Files\Apppp.exe".into(), "-x 1".into()));
        assert_eq!(split_command(r"C:.EXE"), (r"C:.EXE".into(), String::new()));
        assert_eq!(split_command("rundll32 shell32.dll,Foo"), ("rundll32".into(), "shell32.dll,Foo".into()));
        assert!(is_oem_inf("oem12.inf") && is_oem_inf("OEM3.INF"));
        assert!(!is_oem_inf("oem.inf") && !is_oem_inf("nvlddmkm.inf") && !is_oem_inf("oem1.inf & calc"));
        assert_eq!(delay_task_name("a/b:c"), "Atrasado - a_b_c");
    }

    #[test]
    fn modo_de_inicio_do_sc_nunca_desliga_driver_de_boot() {
        assert_eq!(sc_start_mode(0), Some("boot"));
        assert_eq!(sc_start_mode(1), Some("system"));
        assert_eq!(sc_start_mode(2), Some("auto"));
        assert_eq!(sc_start_mode(3), Some("demand"));
        assert_eq!(sc_start_mode(4), Some("disabled"));
        assert_eq!(sc_start_mode(9), None);
    }

    #[test]
    fn startup_approved_ida_e_volta() {
        let on = approved_bytes(true, 1_700_000_000);
        let off = approved_bytes(false, 1_700_000_000);
        assert_eq!(on.len(), 12);
        assert_eq!(off.len(), 12);
        assert!(approved_enabled(&on));
        assert!(!approved_enabled(&off));
        assert_eq!(&on[4..], &[0u8; 8]);
        let ft = u64::from_le_bytes(off[4..12].try_into().unwrap());
        assert_eq!(ft, (1_700_000_000 + 11_644_473_600) * 10_000_000);
        // sem valor gravado o Windows considera ligado
        assert!(approved_enabled(&[]));
        assert!(approved_enabled(&[6, 0, 0, 0]));
        assert!(!approved_enabled(&[7, 0, 0, 0]));
    }

    #[test]
    fn dns_snapshot_aceita_so_texto_seguro() {
        let out = "{AAAA-1111}|1.1.1.1,8.8.8.8|2606:4700::1111\r\n\
                   {BBBB-2222}||\r\n\
                   {CCCC-3333}|1.1.1.1'; calc; '|\r\n\
                   lixo\r\n\
                   x y|1.1.1.1|";
        let v = parse_dns_snapshot(out);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], DnsBackup { guid: "{AAAA-1111}".into(), v4: "1.1.1.1,8.8.8.8".into(), v6: "2606:4700::1111".into() });
        assert_eq!(v[1].v4, "");
        assert!(safe_dns_list("1.1.1.1, 2606:4700::1111"));
        assert!(!safe_dns_list("1.1.1.1;calc"));
        assert!(!safe_dns_list("$(x)"));
    }

    #[test]
    fn resumo_de_erro_pula_ruido_do_powershell() {
        let se = "Set-Thing : acesso negado\r\nAt line:1 char:1\r\n+ Set-Thing\r\n+ ~~~~\r\n";
        assert_eq!(error_summary(se, "ignorado"), "Set-Thing : acesso negado");
        assert_eq!(error_summary("", "veio pelo stdout"), "veio pelo stdout");
        assert_eq!(error_summary("", ""), "falhou");
        assert!(error_summary(&"x".repeat(1000), "").chars().count() <= 301);
    }

    #[test]
    fn limpeza_recusa_pastas_base() {
        assert!(!safe_to_clear(Path::new("")));
        assert!(!safe_to_clear(Path::new("temp")));
        assert!(!safe_to_clear(Path::new("C:\\")));
        assert!(!safe_to_clear(Path::new("C:\\Windows")));
        assert!(!safe_to_clear(Path::new("C:\\Users")));
        if let Ok(home) = std::env::var("USERPROFILE") {
            assert!(!safe_to_clear(Path::new(&home)));
            assert!(!safe_to_clear(Path::new(&(home + "\\"))));
        }
        assert!(safe_to_clear(Path::new("C:\\Windows\\Temp")));
        assert!(safe_to_clear(&std::env::temp_dir()));
    }

    #[test]
    fn registro_guarda_e_devolve_tipo_exato() {
        const KEY: &str = r"Software\PulsoPC-Test";
        let qword = 0x0102_0304_0506_0708u64.to_le_bytes();
        reg_write_raw(Root::Cu, KEY, "q", 11, &qword).unwrap();
        let exp: Vec<u8> = "%TEMP%\\x\0".encode_utf16().flat_map(|c| c.to_le_bytes()).collect();
        reg_write_raw(Root::Cu, KEY, "e", 2, &exp).unwrap();
        reg_write(Root::Cu, KEY, "d", &Val::D(7)).unwrap();
        reg_write(Root::Cu, KEY, "s", &Val::S("oi")).unwrap();

        let q = reg_read(Root::Cu, KEY, "q");
        let e = reg_read(Root::Cu, KEY, "e");
        let d = reg_read(Root::Cu, KEY, "d");
        let s = reg_read(Root::Cu, KEY, "s");
        let txt = reg_read_text(Root::Cu, KEY, "e");
        reg_delete(Root::Cu, KEY, "q").unwrap();
        let gone = reg_read(Root::Cu, KEY, "q");
        let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(KEY);

        assert_eq!(q, Some(RegPrev::Raw { vtype: 11, bytes: qword.to_vec() }));
        assert_eq!(e, Some(RegPrev::Raw { vtype: 2, bytes: exp }));
        assert_eq!(d, Some(RegPrev::Dword(7)));
        assert_eq!(s, Some(RegPrev::Str("oi".into())));
        assert_eq!(txt.as_deref(), Some("%TEMP%\\x"));
        assert_eq!(gone, None);
        assert!(reg_write_raw(Root::Cu, KEY, "z", 99, &[]).is_err());
    }
}
