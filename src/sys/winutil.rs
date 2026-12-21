//! Utilidades privadas para llamar a la API de Windows de forma segura.
use windows::Win32::Foundation::{CloseHandle, HANDLE};

/// Handle de Windows que se cierra siempre al salir de ámbito.
pub struct OwnedHandle(HANDLE);

impl OwnedHandle {
    pub fn new(handle: HANDLE) -> Self {
        Self(handle)
    }

    pub fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: el handle nos pertenece y se cierra una única vez.
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}


/// Cadena UTF-16 terminada en nulo a partir de una ruta.
pub fn wide_os(s: &std::ffi::OsStr) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    s.encode_wide().chain(std::iter::once(0)).collect()
}
