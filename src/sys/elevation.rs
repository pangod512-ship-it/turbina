//! Permisos de administrador.
use super::winutil::{wide_os, OwnedHandle};
use super::Result;
use anyhow::anyhow;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GetLastError, ERROR_CANCELLED, HANDLE};
use windows::Win32::Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn open_own_token(access: windows::Win32::Security::TOKEN_ACCESS_MASK) -> Option<OwnedHandle> {
    let mut token = HANDLE::default();
    // SAFETY: GetCurrentProcess devuelve un pseudo-handle válido y `token` es un destino válido.
    unsafe { OpenProcessToken(GetCurrentProcess(), access, &mut token).ok()? };
    Some(OwnedHandle::new(token))
}

pub fn is_elevated() -> bool {
    let Some(token) = open_own_token(TOKEN_QUERY) else {
        return false;
    };
    let mut elevation = TOKEN_ELEVATION::default();
    let mut returned = 0u32;
    // SAFETY: el buffer es una estructura TOKEN_ELEVATION del tamaño indicado.
    let ok = unsafe {
        GetTokenInformation(
            token.raw(),
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut core::ffi::c_void),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        )
    };
    ok.is_ok() && elevation.TokenIsElevated != 0
}

/// Abre el token del proceso con los permisos pedidos (uso interno de otros módulos).
pub(super) fn own_token(access: windows::Win32::Security::TOKEN_ACCESS_MASK) -> Option<OwnedHandle> {
    open_own_token(access)
}

/// Vuelve a abrir la app con "Ejecutar como administrador" (UAC).
/// Si el usuario acepta, el llamador debe cerrar la instancia actual.
pub fn relaunch_as_admin() -> Result<()> {
    let exe = std::env::current_exe()
        .map_err(|e| anyhow!("No se pudo localizar el programa: {e}"))?;
    let exe_w = wide_os(exe.as_os_str());
    // SAFETY: las cadenas son UTF-16 terminadas en nulo y viven durante la llamada.
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("runas"),
            PCWSTR(exe_w.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    // Valores <= 32 indican error.
    if (result.0 as isize) > 32 {
        return Ok(());
    }
    // SAFETY: lectura del último error del hilo actual.
    let last = unsafe { GetLastError() };
    if last == ERROR_CANCELLED || (result.0 as isize) == 5 {
        Err(anyhow!("Cancelado por el usuario"))
    } else {
        Err(anyhow!(
            "No se pudo reiniciar como administrador (código {}).",
            result.0 as isize
        ))
    }
}
