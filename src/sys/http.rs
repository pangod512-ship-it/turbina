//! Descargas HTTPS con WinHTTP, el cliente que trae Windows. Usa los
//! certificados y el proxy del sistema y no añade librerías al `.exe`.
//! Solo GET, con redirecciones (GitHub redirige las descargas a su CDN).

use super::Result;
use anyhow::{anyhow, bail};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE,
};

/// Handle de WinHTTP que se cierra al salir de ámbito.
struct Handle(*mut core::ffi::c_void);

impl Handle {
    fn new(h: *mut core::ffi::c_void, what: &str) -> Result<Self> {
        if h.is_null() {
            Err(anyhow!("No se pudo conectar ({what}): {}", windows::core::Error::from_thread()))
        } else {
            Ok(Self(h))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: handle propio y no nulo, se cierra una sola vez.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// Descarga `url` (solo https) y devuelve el cuerpo. `max_bytes` limita el
/// tamaño para no llenar la memoria si el servidor devuelve algo inesperado.
pub fn get(url: &str, max_bytes: usize) -> Result<Vec<u8>> {
    let wide: Vec<u16> = url.encode_utf16().collect();
    let mut host = vec![0u16; 256];
    let mut path = vec![0u16; 2048];
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        lpszHostName: windows::core::PWSTR(host.as_mut_ptr()),
        dwHostNameLength: host.len() as u32,
        lpszUrlPath: windows::core::PWSTR(path.as_mut_ptr()),
        dwUrlPathLength: path.len() as u32,
        ..Default::default()
    };
    // SAFETY: buffers propios con su longitud declarada.
    unsafe { WinHttpCrackUrl(&wide, 0, &mut parts) }.map_err(|e| anyhow!("Dirección no válida: {e}"))?;
    if parts.nScheme.0 != 2 {
        bail!("Solo se permiten descargas https.");
    }
    let host = HSTRING::from_wide(&host[..parts.dwHostNameLength as usize]);
    let path = HSTRING::from_wide(&path[..parts.dwUrlPathLength as usize]);

    // SAFETY: llamadas WinHTTP con cadenas UTF-16 válidas durante la llamada;
    // cada handle lo cierra su `Handle` en orden inverso.
    unsafe {
        let agent = HSTRING::from(format!("Turbina/{}", env!("CARGO_PKG_VERSION")));
        let session = Handle::new(
            WinHttpOpen(&agent, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0),
            "sesión",
        )?;
        // Resolución, conexión, envío y recepción: 15 s cada uno.
        let _ = WinHttpSetTimeouts(session.0, 15_000, 15_000, 15_000, 30_000);
        let connect = Handle::new(WinHttpConnect(session.0, &host, parts.nPort, 0), "servidor")?;
        let request = Handle::new(
            WinHttpOpenRequest(connect.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE),
            "petición",
        )?;
        let headers: Vec<u16> = "Accept: application/vnd.github+json, application/octet-stream\r\n".encode_utf16().collect();
        WinHttpSendRequest(request.0, Some(&headers), None, 0, 0, 0)
            .map_err(|e| anyhow!("No hay conexión a internet o GitHub no responde ({e})."))?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())
            .map_err(|e| anyhow!("GitHub no respondió ({e})."))?;

        let mut status = 0u32;
        let mut len = 4u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut core::ffi::c_void),
            &mut len,
            std::ptr::null_mut(),
        )?;
        if status != 200 {
            bail!("El servidor respondió con el código {status}.");
        }

        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available)?;
            if available == 0 {
                break;
            }
            if body.len() + available as usize > max_bytes {
                bail!("La descarga es más grande de lo esperado; se canceló.");
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(request.0, body[start..].as_mut_ptr() as *mut core::ffi::c_void, available, &mut read)?;
            body.truncate(start + read as usize);
        }
        Ok(body)
    }
}
