//! Lista curada de servicios seguros de tocar. Nunca expone Defender,
//! Windows Update, Firewall, audio, red básica, etc.
use super::{Result, ServiceItem, ServiceStartType, ServiceStatus};
use anyhow::anyhow;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_INSUFFICIENT_BUFFER};
use windows::Win32::System::Services::{
    ChangeServiceConfig2W, ChangeServiceConfigW, CloseServiceHandle, ControlService, OpenSCManagerW, OpenServiceW,
    QueryServiceConfig2W, QueryServiceConfigW, QueryServiceStatus, ENUM_SERVICE_TYPE, QUERY_SERVICE_CONFIGW,
    SC_HANDLE, SC_MANAGER_CONNECT, SERVICE_AUTO_START, SERVICE_CHANGE_CONFIG, SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
    SERVICE_CONTROL_STOP, SERVICE_DELAYED_AUTO_START_INFO, SERVICE_DEMAND_START, SERVICE_DISABLED, SERVICE_ERROR,
    SERVICE_NO_CHANGE, SERVICE_QUERY_CONFIG, SERVICE_QUERY_STATUS, SERVICE_RUNNING, SERVICE_START_TYPE,
    SERVICE_STATUS, SERVICE_STOP, SERVICE_STOPPED,
};

use ServiceStartType::{Automatic as Auto, AutomaticDelayed as Delayed, Disabled, Manual};

struct Curated {
    name: &'static str,
    reason: &'static str,
    default: ServiceStartType,
    recommended: ServiceStartType,
}

const CURATED: &[Curated] = &[
    Curated { name: "DiagTrack", reason: "Envía datos de diagnóstico y uso a Microsoft (telemetría).", default: Auto, recommended: Disabled },
    Curated { name: "dmwappushservice", reason: "Enruta mensajes push de WAP usados por la telemetría; no se necesita en un PC de escritorio.", default: Manual, recommended: Disabled },
    Curated { name: "WSAIFabricSvc", reason: "Servicio de infraestructura de IA de Windows; solo lo usan funciones de IA opcionales.", default: Auto, recommended: Disabled },
    Curated { name: "InventorySvc", reason: "Recopila inventario de aplicaciones y compatibilidad para Microsoft.", default: Auto, recommended: Disabled },
    Curated { name: "PcaSvc", reason: "Asistente de compatibilidad de programas; consume recursos en segundo plano.", default: Auto, recommended: Disabled },
    Curated { name: "TrkWks", reason: "Rastrea enlaces de archivos NTFS entre equipos de red; casi nadie lo usa.", default: Auto, recommended: Disabled },
    Curated { name: "DusmSvc", reason: "Contabiliza el uso de datos de red; puede iniciarse solo cuando haga falta.", default: Auto, recommended: Manual },
    Curated { name: "CDPSvc", reason: "Plataforma de dispositivos conectados (compartir entre dispositivos); puede iniciarse bajo demanda.", default: Delayed, recommended: Manual },
    Curated { name: "iphlpsvc", reason: "Ayudante de IP para túneles IPv6; innecesario en la mayoría de redes domésticas.", default: Auto, recommended: Manual },
    Curated { name: "LanmanServer", reason: "Comparte archivos e impresoras de este equipo en la red; si no compartes nada, no hace falta.", default: Auto, recommended: Manual },
    Curated { name: "StiSvc", reason: "Adquisición de imágenes de escáneres y cámaras antiguos.", default: Auto, recommended: Manual },
    Curated { name: "MapsBroker", reason: "Descarga mapas sin conexión; solo útil si usas la app Mapas.", default: Delayed, recommended: Disabled },
    Curated { name: "RetailDemo", reason: "Modo de demostración para tiendas; no sirve en un uso normal.", default: Manual, recommended: Disabled },
    Curated { name: "Fax", reason: "Permite enviar y recibir faxes; obsoleto.", default: Manual, recommended: Disabled },
    Curated { name: "WerSvc", reason: "Informes de errores de Windows; ya está en manual, se deja como referencia.", default: Manual, recommended: Manual },
    Curated { name: "XblGameSave", reason: "Sincroniza partidas guardadas de Xbox; solo útil si juegas con Xbox Live.", default: Manual, recommended: Manual },
];

/// Cierra el handle del SCM o de un servicio al salir de ámbito.
struct ScHandle(SC_HANDLE);

impl Drop for ScHandle {
    fn drop(&mut self) {
        // SAFETY: handle propio, se cierra una sola vez.
        unsafe {
            let _ = CloseServiceHandle(self.0);
        }
    }
}

fn open_scm() -> Result<ScHandle> {
    // SAFETY: parámetros nulos = equipo local y base de datos por defecto.
    unsafe { OpenSCManagerW(PCWSTR::null(), PCWSTR::null(), SC_MANAGER_CONNECT) }
        .map(ScHandle)
        .map_err(|e| anyhow!("No se pudo acceder al administrador de servicios: {e}"))
}

fn open_service(scm: &ScHandle, name: &str, access: u32) -> windows::core::Result<ScHandle> {
    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: nombre UTF-16 terminado en nulo que vive durante la llamada.
    unsafe { OpenServiceW(scm.0, PCWSTR(wide.as_ptr()), access) }.map(ScHandle)
}

fn map_start_type(t: SERVICE_START_TYPE, delayed: bool) -> ServiceStartType {
    if t == SERVICE_AUTO_START {
        if delayed { Delayed } else { Auto }
    } else if t == SERVICE_DEMAND_START {
        Manual
    } else if t == SERVICE_DISABLED {
        Disabled
    } else {
        ServiceStartType::Other
    }
}

fn query_delayed(svc: &ScHandle) -> bool {
    let mut buf = [0u8; 4];
    let mut needed = 0u32;
    // SAFETY: el buffer tiene el tamaño de SERVICE_DELAYED_AUTO_START_INFO (BOOL de 4 bytes).
    let ok = unsafe {
        QueryServiceConfig2W(svc.0, SERVICE_CONFIG_DELAYED_AUTO_START_INFO, Some(&mut buf), &mut needed)
    };
    ok.is_ok() && u32::from_ne_bytes(buf) != 0
}

/// Devuelve (tipo de inicio, nombre para mostrar).
fn query_config(svc: &ScHandle) -> Option<(SERVICE_START_TYPE, String)> {
    let mut needed = 0u32;
    // SAFETY: primera llamada sin buffer para conocer el tamaño necesario.
    let first = unsafe { QueryServiceConfigW(svc.0, None, 0, &mut needed) };
    match first {
        Err(e) if e.code() == ERROR_INSUFFICIENT_BUFFER.to_hresult() && needed > 0 => {}
        _ => return None,
    }
    // Buffer de u64 para garantizar alineación de la estructura.
    let mut buf = vec![0u64; (needed as usize).div_ceil(8)];
    let ptr = buf.as_mut_ptr() as *mut QUERY_SERVICE_CONFIGW;
    // SAFETY: el buffer es al menos de `needed` bytes y está alineado.
    unsafe { QueryServiceConfigW(svc.0, Some(ptr), (buf.len() * 8) as u32, &mut needed) }.ok()?;
    // SAFETY: la API rellenó la estructura y las cadenas apuntan dentro del mismo buffer, vivo aquí.
    let (start, display) = unsafe {
        let cfg = &*ptr;
        let display: PWSTR = cfg.lpDisplayName;
        let text = if display.is_null() { String::new() } else { display.to_string().unwrap_or_default() };
        (cfg.dwStartType, text)
    };
    Some((start, display))
}

fn query_status(svc: &ScHandle) -> ServiceStatus {
    let mut status = SERVICE_STATUS::default();
    // SAFETY: destino válido.
    if unsafe { QueryServiceStatus(svc.0, &mut status) }.is_err() {
        return ServiceStatus::Other;
    }
    if status.dwCurrentState == SERVICE_RUNNING {
        ServiceStatus::Running
    } else if status.dwCurrentState == SERVICE_STOPPED {
        ServiceStatus::Stopped
    } else {
        ServiceStatus::Other
    }
}

pub fn list() -> Result<Vec<ServiceItem>> {
    let scm = open_scm()?;
    let mut items = Vec::new();
    for c in CURATED {
        let Ok(svc) = open_service(&scm, c.name, SERVICE_QUERY_CONFIG | SERVICE_QUERY_STATUS) else {
            continue; // no existe en este equipo
        };
        let Some((start, display)) = query_config(&svc) else {
            continue;
        };
        let delayed = start == SERVICE_AUTO_START && query_delayed(&svc);
        items.push(ServiceItem {
            name: c.name.to_string(),
            display_name: if display.is_empty() { c.name.to_string() } else { display },
            reason: c.reason,
            status: query_status(&svc),
            start_type: map_start_type(start, delayed),
            default_start_type: c.default,
            recommended_start_type: c.recommended,
        });
    }
    Ok(items)
}

fn set_delayed_flag(svc: &ScHandle, delayed: bool) -> windows::core::Result<()> {
    let info = SERVICE_DELAYED_AUTO_START_INFO { fDelayedAutostart: delayed.into() };
    // SAFETY: puntero a estructura válida del tipo que espera el nivel indicado.
    unsafe {
        ChangeServiceConfig2W(
            svc.0,
            SERVICE_CONFIG_DELAYED_AUTO_START_INFO,
            Some(&info as *const _ as *const core::ffi::c_void),
        )
    }
}

fn admin_or(e: windows::core::Error, what: &str) -> anyhow::Error {
    if e.code() == ERROR_ACCESS_DENIED.to_hresult() {
        anyhow!("Requiere permisos de administrador")
    } else {
        anyhow!("{what}: {e}")
    }
}

/// Cambia el tipo de inicio (requiere admin). Si pasa a Disabled, además lo detiene.
pub fn set_start_type(name: &str, start_type: ServiceStartType) -> Result<()> {
    if !CURATED.iter().any(|c| c.name == name) {
        return Err(anyhow!("El servicio «{name}» no está en la lista de servicios que se pueden modificar."));
    }
    let native = match start_type {
        Auto | Delayed => SERVICE_AUTO_START,
        Manual => SERVICE_DEMAND_START,
        Disabled => SERVICE_DISABLED,
        ServiceStartType::Other => return Err(anyhow!("Tipo de inicio no válido.")),
    };
    let scm = open_scm()?;
    let svc = open_service(&scm, name, SERVICE_CHANGE_CONFIG | SERVICE_STOP | SERVICE_QUERY_STATUS)
        .map_err(|e| admin_or(e, &format!("No se pudo abrir el servicio «{name}»")))?;

    // SAFETY: SERVICE_NO_CHANGE conserva el valor actual; las cadenas nulas no se modifican.
    unsafe {
        ChangeServiceConfigW(
            svc.0,
            ENUM_SERVICE_TYPE(SERVICE_NO_CHANGE),
            native,
            SERVICE_ERROR(SERVICE_NO_CHANGE),
            PCWSTR::null(),
            PCWSTR::null(),
            None,
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
            PCWSTR::null(),
        )
    }
    .map_err(|e| admin_or(e, &format!("No se pudo cambiar el servicio «{name}»")))?;

    match start_type {
        Delayed => {
            set_delayed_flag(&svc, true)
                .map_err(|e| admin_or(e, &format!("No se pudo marcar «{name}» como inicio retrasado")))?;
        }
        Auto => {
            let _ = set_delayed_flag(&svc, false);
        }
        _ => {}
    }

    if start_type == Disabled {
        let mut status = SERVICE_STATUS::default();
        // SAFETY: destino válido. Si ya estaba parado (u otro error al detener) la configuración ya quedó
        // aplicada, así que el resultado se ignora a propósito.
        let _ = unsafe { ControlService(svc.0, SERVICE_CONTROL_STOP, &mut status) };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curated_list_is_fixed() {
        assert_eq!(CURATED.len(), 16);
        let names: Vec<_> = CURATED.iter().map(|c| c.name).collect();
        for banned in ["WinDefend", "wuauserv", "mpssvc", "Audiosrv", "Dhcp", "Dnscache"] {
            assert!(!names.contains(&banned));
        }
    }

    #[test]
    fn rejects_unknown_service() {
        assert!(set_start_type("WinDefend", Disabled).is_err());
    }

    #[test]
    fn list_does_not_fail() {
        let items = list().expect("list");
        assert!(items.iter().all(|i| CURATED.iter().any(|c| c.name == i.name)));
    }
}
