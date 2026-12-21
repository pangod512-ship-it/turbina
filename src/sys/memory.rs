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
