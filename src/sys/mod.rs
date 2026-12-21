//! Capa de sistema: todo lo que habla con Windows.
//!
//! CONTRATO entre la capa de sistema (`src/sys/*`) y la interfaz (`src/ui/*`).
//! Los tipos y firmas pÃºblicas de este archivo NO se cambian sin acordarlo:
//! la interfaz se programa contra ellos. Las funciones devuelven
//! `anyhow::Result` con mensajes en espaÃ±ol listos para mostrar al usuario.
//!
//! Ninguna funciÃ³n de aquÃ­ abre ventanas ni hace prints; todas pueden
//! llamarse desde un hilo que no sea el de la interfaz.

pub mod autostart;
pub mod cleanup;
pub mod hardware;
pub mod elevation;
pub(crate) mod gpu;
pub(crate) mod http;
pub mod install;
pub mod memory;
pub mod monitor;
pub mod process;
pub mod services;
pub mod startup;
pub mod update;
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
    /// Temperatura de la CPU en °C (zona térmica más caliente). `None` si el
    /// equipo no expone sensores ACPI.
    pub cpu_temp_c: Option<f32>,
    /// Temperatura de cada GPU detectada.
    pub gpus: Vec<GpuStatus>,
}

#[derive(Debug, Clone)]
pub struct GpuStatus {
    pub name: String,
    /// `None` si el driver no la publica o la GPU está apagada (en reposo).
    pub temp_c: Option<f32>,
}

// --------------------------------------------------------------- hardware

/// Componentes detectados al arrancar, en cualquier equipo.
#[derive(Debug, Clone, Default)]
pub struct HardwareInfo {
    /// Fabricante y modelo del equipo, ej. "ASUSTeK — TUF Gaming F15".
    pub manufacturer: String,
    pub model: String,
    pub motherboard: String,
    pub os: String,
    pub cpu_name: String,
    pub cpu_cores_physical: usize,
    pub cpu_threads: usize,
    pub cpu_base_mhz: u32,
    pub ram_total_bytes: u64,
    pub gpus: Vec<GpuHardware>,
    pub disks: Vec<DiskHardware>,
}

#[derive(Debug, Clone)]
pub struct GpuHardware {
    pub name: String,
    /// Memoria de vídeo dedicada; 0 si no se pudo leer.
    pub vram_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct DiskHardware {
    pub mount: String,
    pub name: String,
    /// "SSD", "HDD" o "Desconocido".
    pub kind: String,
    pub total_bytes: u64,
    pub removable: bool,
}

/// Estado de la batería (`None` = equipo de escritorio, sin batería).
#[derive(Debug, Clone, Copy)]
pub struct BatteryInfo {
    pub percent: u8,
    pub charging: bool,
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
    /// CPU % del proceso (puede superar 100 en multi-nÃºcleo, como sysinfo).
    pub cpu_pct: f32,
    /// Procesos crÃ­ticos de Windows que la interfaz no debe dejar cerrar.
    pub is_critical: bool,
}

// ----------------------------------------------------------------- memory

#[derive(Debug, Clone, Default)]
pub struct BoostReport {
    pub ram_used_before: u64,
    pub ram_used_after: u64,
    /// Procesos cuyo working set se pudo recortar.
    pub processes_trimmed: u32,
    /// true si ademÃ¡s se vaciÃ³ la lista standby (solo con admin).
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
    /// Carpeta Inicio comÃºn (requiere admin)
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
    /// Texto para mostrar, en espaÃ±ol.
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
    /// Por quÃ© se puede desactivar, en espaÃ±ol.
    pub reason: &'static str,
    pub status: ServiceStatus,
    pub start_type: ServiceStartType,
    /// Tipo de inicio que trae Windows por defecto (para "Restaurar").
    pub default_start_type: ServiceStartType,
    /// Tipo de inicio que recomienda la app.
    pub recommended_start_type: ServiceStartType,
}
