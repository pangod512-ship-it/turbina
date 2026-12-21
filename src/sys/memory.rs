//! "Impulsar": libera RAM.
use super::elevation::{is_elevated, own_token};
use super::winutil::OwnedHandle;
use super::{BoostReport, Result};
use anyhow::anyhow;
use std::time::Duration;
use sysinfo::{MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::Win32::Foundation::LUID;
use windows::Win32::Security::{
    AdjustTokenPrivileges, LookupPrivilegeValueW, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, SE_PROF_SINGLE_PROCESS_NAME,
    TOKEN_ADJUST_PRIVILEGES, TOKEN_PRIVILEGES, TOKEN_QUERY,
};
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA};
use windows::core::PCWSTR;

const SYSTEM_MEMORY_LIST_INFORMATION: u32 = 80;
const MEMORY_PURGE_STANDBY_LIST: i32 = 4;

#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtSetSystemInformation(class: u32, info: *mut core::ffi::c_void, length: u32) -> i32;
}

fn used_ram(sys: &mut System) -> u64 {
    sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
    sys.used_memory()
}

/// Recorta el working set de un proceso; true si se pudo.
fn trim_process(pid: u32) -> bool {
    // SAFETY: handle propio cerrado por OwnedHandle.
    let Ok(h) = (unsafe { OpenProcess(PROCESS_SET_QUOTA | PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let h = OwnedHandle::new(h);
    // SAFETY: handle válido con PROCESS_SET_QUOTA.
    unsafe { EmptyWorkingSet(h.raw()) }.is_ok()
}

fn enable_profile_privilege() -> bool {
    let Some(token) = own_token(TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY) else {
        return false;
    };
    let mut luid = LUID::default();
    // SAFETY: `luid` es un destino válido y el nombre es una constante UTF-16.
    if unsafe { LookupPrivilegeValueW(PCWSTR::null(), SE_PROF_SINGLE_PROCESS_NAME, &mut luid) }.is_err() {
        return false;
    }
    let privileges = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    // SAFETY: token válido con TOKEN_ADJUST_PRIVILEGES y estructura bien formada.
    unsafe { AdjustTokenPrivileges(token.raw(), false, Some(&privileges), 0, None, None) }.is_ok()
}

fn purge_standby_list() -> bool {
    if !enable_profile_privilege() {
        return false;
    }
    let mut command: i32 = MEMORY_PURGE_STANDBY_LIST;
    // SAFETY: se pasa un puntero a un entero de 4 bytes con su longitud exacta.
    let status = unsafe {
        NtSetSystemInformation(
            SYSTEM_MEMORY_LIST_INFORMATION,
            &mut command as *mut i32 as *mut core::ffi::c_void,
            std::mem::size_of::<i32>() as u32,
        )
    };
    status >= 0
}

/// Devuelve a Windows la memoria que esta misma app no está usando. Se llama
/// al minimizar: la ventana no se dibuja, así que no hace falta tenerla en RAM.
pub fn trim_self() {
    // SAFETY: pseudo-handle del propio proceso; no hace falta cerrarlo.
    unsafe {
        let _ = EmptyWorkingSet(windows::Win32::System::Threading::GetCurrentProcess());
    }
}

/// Memoria física (working set) que ocupa ahora esta app, en bytes.
fn own_working_set() -> usize {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    let mut c = PROCESS_MEMORY_COUNTERS::default();
    // SAFETY: estructura propia con su tamaño; pseudo-handle del propio proceso.
    let ok = unsafe {
        GetProcessMemoryInfo(
            windows::Win32::System::Threading::GetCurrentProcess(),
            &mut c,
            std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        )
    };
    if ok.is_ok() { c.WorkingSetSize } else { 0 }
}

/// Recorta la memoria propia solo si la ventana está minimizada (tras un
/// trabajo en segundo plano, para no dejar páginas sueltas en RAM).
pub fn trim_self_if(hwnd: Option<isize>) {
    if hwnd.is_some_and(is_window_minimized) {
        trim_self();
    }
}

/// Minimiza la ventana sin quitarle el foco a lo que el usuario esté usando
/// (para el arranque con Windows). Más fiable que hacerlo por eframe, cuyo
/// orden entre "mostrar" y "minimizar" no está garantizado.
pub fn minimize_window(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWMINNOACTIVE};
    // SAFETY: HWND de nuestra propia ventana, recién creada.
    unsafe {
        let _ = ShowWindow(HWND(hwnd as *mut core::ffi::c_void), SW_SHOWMINNOACTIVE);
    }
}

/// true si la ventana está minimizada.
pub fn is_window_minimized(hwnd: isize) -> bool {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::IsIconic;
    // SAFETY: solo consulta el estado de un HWND.
    unsafe { IsIconic(HWND(hwnd as *mut core::ffi::c_void)).as_bool() }
}

/// Vigila la ventana y, cuando queda minimizada, devuelve su memoria a Windows.
///
/// Hace falta un hilo porque eframe no llama a la app mientras la ventana
/// está minimizada. El hilo duerme casi siempre: una comprobación barata cada
/// 3 s, sin coste apreciable de CPU. Termina solo cuando la ventana se cierra.
pub fn trim_when_minimized(hwnd: isize) {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{IsIconic, IsWindow};
    std::thread::Builder::new()
        .name("trim-minimizada".into())
        .spawn(move || {
            let hwnd = HWND(hwnd as *mut core::ffi::c_void);
            let mut trimmed = false;
            loop {
                std::thread::sleep(Duration::from_secs(3));
                // SAFETY: solo se consulta el estado de un HWND; si ya no existe, IsWindow da false.
                let (alive, iconic) = unsafe { (IsWindow(Some(hwnd)).as_bool(), IsIconic(hwnd).as_bool()) };
                if !alive {
                    return;
                }
                // Además de al minimizar, se recorta otra vez si algo en segundo
                // plano (p. ej. la búsqueda de actualizaciones, que despierta
                // al driver gráfico) vuelve a subir la memoria.
                if iconic && (!trimmed || own_working_set() > 8 * 1024 * 1024) {
                    trim_self();
                    trimmed = true;
                } else if !iconic {
                    trimmed = false;
                }
            }
        })
        .ok();
}

/// Recorta el working set de todos los procesos accesibles (EmptyWorkingSet).
/// Si la app corre como admin, además vacía la lista standby.
/// Bloquea unos segundos: llamar desde un hilo aparte.
pub fn boost() -> Result<BoostReport> {
    let mut sys = System::new().map_err(|e| anyhow!("No se pudo leer el estado de la memoria: {e}"))?;
    let before = used_ram(&mut sys);

    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    let mut trimmed = 0u32;
    for pid in sys.processes().keys() {
        let pid = pid.as_u32();
        if pid > 4 && trim_process(pid) {
            trimmed += 1;
        }
    }

    let purged = is_elevated() && purge_standby_list();

    std::thread::sleep(Duration::from_secs(1));
    let after = used_ram(&mut sys);
    Ok(BoostReport {
        ram_used_before: before,
        ram_used_after: after,
        processes_trimmed: trimmed,
        standby_purged: purged,
    })
}
