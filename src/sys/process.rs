//! Acciones sobre procesos.
use super::monitor::is_critical;
use super::winutil::OwnedHandle;
use super::Result;
use anyhow::anyhow;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use windows::Win32::Foundation::ERROR_ACCESS_DENIED;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, PROCESS_TERMINATE};

fn process_name(pid: u32) -> Option<String> {
    let mut sys = System::new().ok()?;
    let p = Pid::from_u32(pid);
    sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[p]), true, ProcessRefreshKind::nothing());
    sys.process(p).map(|x| x.name().to_string_lossy().into_owned())
}

/// Termina el proceso. Rechaza (Err) procesos críticos de Windows.
pub fn kill(pid: u32) -> Result<()> {
    if pid == std::process::id() {
        return Err(anyhow!("No se puede cerrar la propia aplicación desde aquí."));
    }
    let Some(name) = process_name(pid) else {
        return Err(anyhow!("El proceso ya no existe."));
    };
    if is_critical(&name, pid) {
        return Err(anyhow!(
            "«{name}» es un proceso crítico de Windows y no se puede cerrar."
        ));
    }
    // SAFETY: OpenProcess devuelve un handle propio que OwnedHandle cierra.
    let handle = unsafe { OpenProcess(PROCESS_TERMINATE, false, pid) }.map_err(|e| {
        if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
            anyhow!("No tienes permiso para cerrar «{name}». Prueba a ejecutar la app como administrador.")
        } else {
            anyhow!("No se pudo abrir «{name}»: {e}")
        }
    })?;
    let handle = OwnedHandle::new(handle);
    // SAFETY: handle válido con permiso PROCESS_TERMINATE.
    unsafe { TerminateProcess(handle.raw(), 1) }
        .map_err(|e| anyhow!("No se pudo cerrar «{name}»: {e}"))
}
