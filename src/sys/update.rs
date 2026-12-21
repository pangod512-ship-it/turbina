//! Actualizaciones desde las Releases de GitHub.
//!
//! Consulta `releases/latest` del repositorio, compara la versión y, si hay
//! una más nueva, descarga `turbina.exe`, comprueba su SHA-256 (el que publica
//! GitHub) y sustituye el `.exe` en uso: Windows permite renombrar un `.exe`
//! abierto, así que el actual pasa a `turbina.old.exe` y el nuevo ocupa su
//! sitio. Al arrancar, la versión nueva borra el `.old`.

use super::Result;
use anyhow::{anyhow, bail, Context};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const REPO: &str = "pangod512-ship-it/turbina";
const API_LATEST: &str = "https://api.github.com/repos/pangod512-ship-it/turbina/releases/latest";
const DOWNLOAD_PREFIX: &str = "https://github.com/pangod512-ship-it/turbina/releases/download/";
const ASSET: &str = "turbina.exe";
const MAX_EXE: usize = 64 * 1024 * 1024;

const REG_AUTO: &str = "AutoUpdate";

#[derive(Debug, Clone)]
pub struct Release {
    /// Versión sin la "v", p. ej. "0.2.0".
    pub version: String,
    url: String,
    size: u64,
    sha256: Option<String>,
}

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let s = s.trim().trim_start_matches(['v', 'V']);
    let core = s.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u32>().ok());
    Some((it.next()??, it.next().flatten().unwrap_or(0), it.next().flatten().unwrap_or(0)))
}

fn is_newer(remote: &str, local: &str) -> bool {
    matches!((parse_version(remote), parse_version(local)), (Some(r), Some(l)) if r > l)
}

fn parse_release(json: &[u8]) -> Result<Release> {
    let v: serde_json::Value = serde_json::from_slice(json).context("Respuesta de GitHub no válida")?;
    let tag = v["tag_name"].as_str().ok_or_else(|| anyhow!("La versión publicada no tiene número"))?;
    let asset = v["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(ASSET))))
        .ok_or_else(|| anyhow!("La versión {tag} no incluye {ASSET}"))?;
    let url = asset["browser_download_url"].as_str().unwrap_or_default().to_string();
    if !url.starts_with(DOWNLOAD_PREFIX) {
        bail!("La descarga no viene del repositorio de Turbina");
    }
    Ok(Release {
        version: tag.trim_start_matches(['v', 'V']).to_string(),
        url,
        size: asset["size"].as_u64().unwrap_or(0),
        sha256: asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(|s| s.to_ascii_lowercase()),
    })
}

/// `Some` si hay una versión más nueva que esta.
pub fn check() -> Result<Option<Release>> {
    let body = super::http::get(API_LATEST, 512 * 1024)?;
    let rel = parse_release(&body)?;
    Ok(is_newer(&rel.version, current_version()).then_some(rel))
}

fn sha256_hex(data: &[u8]) -> Result<String> {
    use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
    let mut out = [0u8; 32];
    // SAFETY: buffers propios; el handle de algoritmo es un pseudo-handle constante.
    let st = unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, data, &mut out) };
    if st.is_err() {
        bail!("No se pudo verificar la descarga");
    }
    Ok(out.iter().map(|b| format!("{b:02x}")).collect())
}

fn old_path(exe: &Path) -> PathBuf {
    exe.with_file_name("turbina.old.exe")
}

/// Borra el `.exe` anterior que dejó una actualización.
pub fn cleanup_old() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = std::fs::remove_file(old_path(&exe));
    }
}

/// Descarga, verifica e instala `rel` sobre el `.exe` en uso y abre la versión
/// nueva (minimizada si `minimized`). El llamador debe cerrarse después.
pub fn apply(rel: &Release, minimized: bool) -> Result<()> {
    let data = super::http::get(&rel.url, MAX_EXE)?;
    if rel.size > 0 && data.len() as u64 != rel.size {
        bail!("La descarga llegó incompleta; inténtalo más tarde.");
    }
    if !data.starts_with(b"MZ") {
        bail!("Lo descargado no es un programa de Windows.");
    }
    if let Some(expected) = &rel.sha256 {
        if &sha256_hex(&data)? != expected {
            bail!("La descarga no coincide con la publicada (SHA-256); no se instaló.");
        }
    }

    let exe = std::env::current_exe().context("No se pudo saber dónde está el programa")?;
    let old = old_path(&exe);
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).context("No se pudo reemplazar el programa (¿falta permiso de administrador?)")?;
    if let Err(e) = std::fs::write(&exe, &data) {
        let _ = std::fs::rename(&old, &exe);
        return Err(anyhow!("No se pudo guardar la versión nueva: {e}"));
    }
    let mut cmd = Command::new(&exe);
    cmd.arg(super::install::REPLACE_ARG);
    if minimized {
        cmd.arg(super::autostart::MINIMIZED_ARG);
    }
    if let Err(e) = cmd.spawn() {
        // Se deja todo como estaba.
        let _ = std::fs::remove_file(&exe);
        let _ = std::fs::rename(&old, &exe);
        return Err(anyhow!("No se pudo abrir la versión nueva: {e}"));
    }
    Ok(())
}

/// Instalar actualizaciones sin preguntar (por defecto sí).
pub fn auto_enabled() -> bool {
    winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(super::autostart::REG_KEY)
        .and_then(|k| k.get_value::<u32, _>(REG_AUTO))
        .map(|v| v != 0)
        .unwrap_or(true)
}

pub fn set_auto(on: bool) -> Result<()> {
    let (k, _) = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .create_subkey(super::autostart::REG_KEY)
        .context("No se pudo guardar el ajuste")?;
    k.set_value(REG_AUTO, &(on as u32)).context("No se pudo guardar el ajuste")?;
    Ok(())
}

/// Versión encontrada por la búsqueda automática, para que la UI la muestre.
pub type Found = Arc<Mutex<Option<Release>>>;

/// Hilo que busca actualizaciones 1 min después de arrancar y luego cada 12 h.
/// Duerme el resto del tiempo (sin CPU ni memoria apreciables).
///
/// Si hay una versión nueva y la actualización automática está activada, se
/// instala en cuanto la ventana esté minimizada (para no interrumpir) y la app
/// se reabre minimizada. Si no, se deja en `found` y se llama a `notify`.
pub fn spawn_background(hwnd: Option<isize>, found: Found, notify: impl Fn() + Send + 'static) {
    let _ = std::thread::Builder::new().name("actualizaciones".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(60));
        loop {
            let result = check();
            // La consulta carga WinHTTP y TLS: se devuelve esa memoria enseguida.
            super::memory::trim_self_if(hwnd);
            let next = match result {
                Ok(Some(rel)) => {
                    *found.lock().unwrap_or_else(|e| e.into_inner()) = Some(rel.clone());
                    notify();
                    // Esperar a que se minimice para instalar sin molestar.
                    loop {
                        if auto_enabled() && hwnd.is_some_and(super::memory::is_window_minimized) {
                            if apply(&rel, true).is_ok() {
                                std::process::exit(0);
                            }
                            break;
                        }
                        std::thread::sleep(Duration::from_secs(30));
                    }
                    Duration::from_secs(6 * 3600)
                }
                Ok(None) => Duration::from_secs(12 * 3600),
                // Sin internet: se reintenta antes.
                Err(_) => Duration::from_secs(3600),
            };
            std::thread::sleep(next);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("v1", "0.9.0"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.1.0", "0.2.0"));
        assert!(!is_newer("basura", "0.1.0"));
    }

    #[test]
    fn parses_github_release() {
        let json = br#"{"tag_name":"v0.2.0","assets":[
            {"name":"install.ps1","browser_download_url":"https://github.com/pangod512-ship-it/turbina/releases/download/v0.2.0/install.ps1","size":3},
            {"name":"turbina.exe","size":7345152,"digest":"sha256:ABCD",
             "browser_download_url":"https://github.com/pangod512-ship-it/turbina/releases/download/v0.2.0/turbina.exe"}]}"#;
        let r = parse_release(json).unwrap();
        assert_eq!(r.version, "0.2.0");
        assert_eq!(r.size, 7345152);
        assert_eq!(r.sha256.as_deref(), Some("abcd"));
    }

    #[test]
    fn rejects_foreign_download() {
        let json = br#"{"tag_name":"v9.0.0","assets":[{"name":"turbina.exe","size":1,
            "browser_download_url":"https://example.com/turbina.exe"}]}"#;
        assert!(parse_release(json).is_err());
    }

    #[test]
    fn sha256_matches_known_value() {
        assert_eq!(
            sha256_hex(b"abc").unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    /// Consulta real a GitHub (necesita internet).
    #[test]
    #[ignore]
    fn checks_github() {
        let body = crate::sys::http::get(API_LATEST, 512 * 1024).unwrap();
        let r = parse_release(&body).unwrap();
        println!("última publicada: {} ({} bytes, sha {:?})", r.version, r.size, r.sha256);
        let data = crate::sys::http::get(&r.url, MAX_EXE).unwrap();
        assert_eq!(data.len() as u64, r.size);
        assert_eq!(Some(sha256_hex(&data).unwrap()), r.sha256);
    }
}
