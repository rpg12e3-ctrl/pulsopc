//! Uma janela só: se o PulsoPC já está aberto, a segunda cópia avisa a primeira
//! (que volta para a frente, mesmo escondida na bandeja) e fecha.

use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::Arc;
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, LocalFree, SetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenEventW, SetEvent, WaitForSingleObject, EVENT_MODIFY_STATE, INFINITE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, IsIconic, PostMessageW, SetForegroundWindow, ShowWindow, ASFW_ANY, SW_HIDE, SW_RESTORE, SW_SHOW, SW_SHOWNOACTIVATE, WM_CLOSE,
};

const MUTEX_NAME: &str = "Local\\PulsoPC.Instance";
const EVENT_NAME: &str = "Local\\PulsoPC.Show";

fn w(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Permite que a cópia sem administrador avise a cópia com administrador (e vice-versa).
/// Sistema e administradores têm acesso total; os demais usuários conectados só podem
/// esperar, consultar e sinalizar (SYNCHRONIZE | MUTANT_QUERY_STATE | EVENT_MODIFY_STATE).
/// Processos de integridade baixa (sandbox) não conseguem sinalizar.
fn open_security() -> (SECURITY_ATTRIBUTES, *mut core::ffi::c_void) {
    let sddl = w("D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;0x00100003;;;AU)S:(ML;;NW;;;ME)");
    let mut sd: *mut core::ffi::c_void = std::ptr::null_mut();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut sd, std::ptr::null_mut());
    }
    (SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: sd, bInheritHandle: 0 }, sd)
}

/// Os identificadores ficam abertos enquanto o processo existir (sem Drop de propósito).
pub struct Instance {
    _mutex: isize,
    pub event: isize,
}

/// Tenta ser a única cópia. Devolve `None` se outra já estiver aberta (ela foi avisada para aparecer).
/// `handoff`: esta cópia acabou de ser reaberta como administrador; espera a anterior fechar.
pub fn acquire(handoff: bool) -> Option<Instance> {
    let (sa, sd) = open_security();
    let tries = if handoff { 60 } else { 1 };
    let mut mutex: HANDLE = std::ptr::null_mut();
    let mut ok = false;
    for i in 0..tries {
        unsafe {
            SetLastError(0);
            mutex = CreateMutexW(&sa, 0, w(MUTEX_NAME).as_ptr());
            // NULL com acesso negado também quer dizer "outra cópia já existe".
            if !mutex.is_null() && GetLastError() != ERROR_ALREADY_EXISTS {
                ok = true;
                break;
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
        }
        if i + 1 < tries {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }
    if !ok {
        unsafe {
            let ev = OpenEventW(EVENT_MODIFY_STATE, 0, w(EVENT_NAME).as_ptr());
            if !ev.is_null() {
                AllowSetForegroundWindow(ASFW_ANY);
                SetEvent(ev);
                CloseHandle(ev);
            }
            LocalFree(sd as _);
        }
        return None;
    }
    let event = unsafe { CreateEventW(&sa, 0, 0, w(EVENT_NAME).as_ptr()) };
    unsafe {
        LocalFree(sd as _);
    }
    Some(Instance { _mutex: mutex as isize, event: event as isize })
}

/// Fica esperando o aviso de outra cópia e chama `on_show` cada vez.
pub fn watch(event: isize, on_show: impl Fn() + Send + 'static) {
    if event == 0 {
        return;
    }
    std::thread::spawn(move || loop {
        let r = unsafe { WaitForSingleObject(event as HANDLE, INFINITE) };
        if r != 0 {
            break;
        }
        on_show();
    });
}

/// Mostra a janela (mesmo escondida na bandeja ou minimizada) e traz para a frente.
pub fn show_window(hwnd: &Arc<AtomicIsize>) {
    let h = hwnd.load(Ordering::Relaxed);
    if h == 0 {
        return;
    }
    unsafe {
        let h = h as windows_sys::Win32::Foundation::HWND;
        ShowWindow(h, SW_SHOW);
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
}

pub fn hide_window(hwnd: &Arc<AtomicIsize>) {
    let h = hwnd.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            ShowWindow(h as windows_sys::Win32::Foundation::HWND, SW_HIDE);
        }
    }
}

/// Fecha o app de verdade (usado pelo "Sair" da bandeja).
pub fn close_window(hwnd: &Arc<AtomicIsize>) {
    let h = hwnd.load(Ordering::Relaxed);
    if h != 0 {
        unsafe {
            let h = h as windows_sys::Win32::Foundation::HWND;
            ShowWindow(h, SW_SHOWNOACTIVATE);
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
    }
}
