//! Capa de sistema: todo lo que habla con Windows.
//!
//! CONTRATO entre la capa de sistema (`src/sys/*`) y la interfaz (`src/ui/*`).
//! Los tipos y firmas públicas de este archivo NO se cambian sin acordarlo:
//! la interfaz se programa contra ellos. Las funciones devuelven
//! `anyhow::Result` con mensajes en español listos para mostrar al usuario.
//!
//! Ninguna función de aquí abre ventanas ni hace prints; todas pueden
//! llamarse desde un hilo que no sea el de la interfaz.

pub mod cleanup;
pub mod elevation;
pub mod memory;
pub mod monitor;
pub mod process;
pub mod services;
pub mod startup;
mod winutil;

pub use anyhow::Result;

// ---------------------------------------------------------------- monitor

/// Foto del estado del equipo en un instante.
#[derive(Debug, Clone, Default)]
pub struct SystemSnapshot {
    pub ram_total_bytes: u64,
    pub ram_used_bytes: u64,
    /// Uso total de CPU, 0.0..=100.0
    pub cpu_usage_pct: f32,
    /// Frecuencia real actual en MHz (no la base). 0 si no se pudo medir.
    pub cpu_current_mhz: u32,
    /// Frecuencia base del procesador en MHz.
    pub cpu_base_mhz: u32,
    pub cpu_name: String,
    pub cpu_cores_physical: usize,
    pub cpu_threads: usize,
    pub disks: Vec<DiskInfo>,
    pub uptime_secs: u64,
}

#[derive(Debug, Clone)]
pub struct DiskInfo {
    /// Ej. "C:\\"
    pub mount: String,
    pub name: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct ProcessInfo {
    pub pid: u32,
    pub name: String,
    /// Memoria (working set) en bytes.
    pub mem_bytes: u64,
    /// CPU % del proceso (puede superar 100 en multi-núcleo, como sysinfo).
    pub cpu_pct: f32,
    /// Procesos críticos de Windows que la interfaz no debe dejar cerrar.
    pub is_critical: bool,
}

// ----------------------------------------------------------------- memory

#[derive(Debug, Clone, Default)]
pub struct BoostReport {
    pub ram_used_before: u64,
    pub ram_used_after: u64,
    /// Procesos cuyo working set se pudo recortar.
    pub processes_trimmed: u32,
    /// true si además se vació la lista standby (solo con admin).
    pub standby_purged: bool,
}

// ---------------------------------------------------------------- startup

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupLocation {
    /// HKCU\Software\Microsoft\Windows\CurrentVersion\Run
    UserRun,
    /// HKLM\Software\Microsoft\Windows\CurrentVersion\Run (cambiar requiere admin)
    MachineRun,
    /// Carpeta Inicio del usuario (.lnk)
    UserStartupFolder,
    /// Carpeta Inicio común (requiere admin)
    CommonStartupFolder,
}

#[derive(Debug, Clone)]
pub struct StartupItem {
    /// Nombre del valor del registro o del archivo .lnk
    pub name: String,
    pub command: String,
    pub location: StartupLocation,
    pub enabled: bool,
}

// ---------------------------------------------------------------- cleanup

#[derive(Debug, Clone)]
pub struct CleanupTarget {
    /// Identificador estable, ej. "user_temp", "windows_temp",
    /// "wu_cache", "recycle_bin", "thumbnails", "crash_dumps".
    pub id: &'static str,
    /// Texto para mostrar, en español.
    pub label: &'static str,
    pub description: &'static str,
    pub size_bytes: u64,
    pub file_count: u64,
    pub requires_admin: bool,
}

#[derive(Debug, Clone, Default)]
pub struct CleanReport {
    pub freed_bytes: u64,
    pub files_deleted: u64,
    /// Archivos en uso u otros errores que se saltaron (normal).
    pub files_skipped: u64,
}

// --------------------------------------------------------------- services

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceStartType {
    Automatic,
    AutomaticDelayed,
    Manual,
    Disabled,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceStatus {
    Running,
    Stopped,
    Other,
}

/// Servicio de la lista curada de servicios "seguros de tocar".
#[derive(Debug, Clone)]
pub struct ServiceItem {
    pub name: String,
    pub display_name: String,
    /// Por qué se puede desactivar, en español.
    pub reason: &'static str,
    pub status: ServiceStatus,
    pub start_type: ServiceStartType,
    /// Tipo de inicio que trae Windows por defecto (para "Restaurar").
    pub default_start_type: ServiceStartType,
    /// Tipo de inicio que recomienda la app.
    pub recommended_start_type: ServiceStartType,
}
