//! Monitor en vivo de RAM, CPU, discos y procesos.
use super::{DiskInfo, ProcessInfo, SystemSnapshot};
use sysinfo::{
    CpuRefreshKind, DiskRefreshKind, Disks, MemoryRefreshKind, ProcessRefreshKind, ProcessesToUpdate, System,
};
use windows::core::PCWSTR;
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhGetFormattedCounterValue, PdhOpenQueryW, PDH_FMT, PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use super::gpu::GpuSensors;
use super::GpuStatus;

const PDH_FMT_NOCAP100_FLAG: u32 = 0x0000_8000;

/// Nombres (en minúsculas) de procesos que nunca se deben cerrar.
const CRITICAL_NAMES: &[&str] = &[
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "winlogon.exe",
    "svchost.exe",
    "dwm.exe",
    "explorer.exe",
    "msmpeng.exe",
    "memory compression",
    "secure system",
    "fontdrvhost.exe",
];

/// true si el proceso es crítico para Windows o es esta misma app.
pub fn is_critical(name: &str, pid: u32) -> bool {
    if pid == std::process::id() || pid == 0 || pid == 4 {
        return true;
    }
    let lower = name.to_lowercase();
    CRITICAL_NAMES.contains(&lower.as_str())
}

/// Contadores PDH abiertos una sola vez: rendimiento del procesador (para los
/// MHz reales) y temperatura de las zonas térmicas ACPI (para la CPU).
/// Ninguno requiere administrador. Los nombres de zona cambian entre equipos,
/// por eso la temperatura usa el comodín `(*)` y se toma la zona más caliente.
struct PerfCounter {
    query: PDH_HQUERY,
    perf: Option<PDH_HCOUNTER>,
    thermal: Option<PDH_HCOUNTER>,
}

// SAFETY: los handles PDH solo se usan desde un hilo a la vez (`&mut Monitor`).
unsafe impl Send for PerfCounter {}

impl PerfCounter {
    fn open() -> Option<Self> {
        let mut query = PDH_HQUERY::default();
        // SAFETY: punteros de salida válidos; se cierra la consulta si algo falla.
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let add = |path: PCWSTR| {
                let mut counter = PDH_HCOUNTER::default();
                (PdhAddEnglishCounterW(query, path, 0, &mut counter) == 0).then_some(counter)
            };
            let perf = add(windows::core::w!("\\Processor Information(_Total)\\% Processor Performance"));
            let thermal = add(windows::core::w!("\\Thermal Zone Information(*)\\Temperature"));
            if perf.is_none() && thermal.is_none() {
                PdhCloseQuery(query);
                return None;
            }
            // Primera muestra: los contadores de tasa necesitan dos lecturas.
            PdhCollectQueryData(query);
            Some(Self { query, perf, thermal })
        }
    }

    /// Toma una muestra de todos los contadores. Llamar antes de leerlos.
    fn collect(&self) -> bool {
        // SAFETY: consulta válida mientras `self` viva.
        unsafe { PdhCollectQueryData(self.query) == 0 }
    }

    /// Porcentaje de rendimiento (100 = frecuencia base; >100 = turbo).
    fn read_percent(&self) -> Option<f64> {
        let counter = self.perf?;
        // SAFETY: handle válido mientras `self` viva; estructura de salida local.
        unsafe {
            let mut value = PDH_FMT_COUNTERVALUE::default();
            let fmt = PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100_FLAG);
            if PdhGetFormattedCounterValue(counter, fmt, None, &mut value) != 0 || value.CStatus != 0 {
                return None;
            }
            Some(value.Anonymous.doubleValue)
        }
    }

    /// Temperatura más alta de las zonas térmicas, en °C.
    fn read_thermal_c(&self) -> Option<f32> {
        let counter = self.thermal?;
        let mut size = 0u32;
        let mut count = 0u32;
        // SAFETY: primera llamada sin buffer para conocer el tamaño; luego un
        // buffer alineado de al menos `size` bytes que vive durante la lectura.
        unsafe {
            let st = PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, None);
            if st != PDH_MORE_DATA || size == 0 {
                return None;
            }
            let item = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = vec![Default::default(); (size as usize).div_ceil(item)];
            if PdhGetFormattedCounterArrayW(counter, PDH_FMT_DOUBLE, &mut size, &mut count, Some(buf.as_mut_ptr())) != 0 {
                return None;
            }
            buf.iter()
                .take(count as usize)
                .filter(|i| i.FmtValue.CStatus == 0)
                // El contador viene en Kelvin.
                .map(|i| (i.FmtValue.Anonymous.doubleValue - 273.15) as f32)
                .filter(|c| (1.0..150.0).contains(c))
                .reduce(f32::max)
        }
    }
}

impl Drop for PerfCounter {
    fn drop(&mut self) {
        // SAFETY: la consulta se abrió en `open` y se cierra una sola vez.
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

/// Mantiene el estado entre refrescos (sysinfo necesita dos lecturas para CPU %).
/// Crear UNA vez y llamar `refresh` ~1 vez por segundo.
pub struct Monitor {
    sys: Option<System>,
    disks: Option<Disks>,
    perf: Option<PerfCounter>,
    gpus: GpuSensors,
    cpu_name: String,
    cpu_base_mhz: u32,
    cores_physical: usize,
    threads: usize,
}

impl Monitor {
    pub fn new() -> Self {
        let mut sys = System::new().ok();
        let mut cpu_name = String::new();
        let mut cpu_base_mhz = 0u32;
        let mut threads = 0usize;
        if let Some(s) = sys.as_mut() {
            s.refresh_cpu_specifics(CpuRefreshKind::everything());
            s.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
            if let Some(cpu) = s.cpus().first() {
                cpu_name = cpu.brand().trim().to_string();
                cpu_base_mhz = cpu.frequency() as u32;
            }
            threads = s.cpus().len();
        }
        Self {
            sys,
            disks: Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_storage()).ok(),
            perf: PerfCounter::open(),
            gpus: GpuSensors::new(),
            cpu_name,
            cpu_base_mhz,
            cores_physical: System::physical_core_count().unwrap_or(0),
            threads,
        }
    }

    /// Refresca RAM, CPU (uso y MHz reales), discos y uptime. Barato.
    pub fn refresh(&mut self) -> SystemSnapshot {
        let mut snap = SystemSnapshot {
            cpu_name: self.cpu_name.clone(),
            cpu_base_mhz: self.cpu_base_mhz,
            cpu_cores_physical: self.cores_physical,
            cpu_threads: self.threads,
            uptime_secs: System::uptime().unwrap_or(0),
            ..Default::default()
        };
        if let Some(sys) = self.sys.as_mut() {
            sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
            sys.refresh_cpu_usage();
            snap.ram_total_bytes = sys.total_memory();
            snap.ram_used_bytes = sys.used_memory();
            snap.cpu_usage_pct = sys.global_cpu_usage().clamp(0.0, 100.0);
        }
        if let Some(perf) = self.perf.as_ref().filter(|p| p.collect()) {
            if let Some(pct) = perf.read_percent() {
                if pct > 0.0 && self.cpu_base_mhz > 0 {
                    snap.cpu_current_mhz = (self.cpu_base_mhz as f64 * pct / 100.0).round() as u32;
                }
            }
            snap.cpu_temp_c = perf.read_thermal_c();
        }
        snap.gpus = self
            .gpus
            .temperatures()
            .into_iter()
            .map(|(name, temp_c)| GpuStatus { name, temp_c })
            .collect();
        if let Some(disks) = self.disks.as_mut() {
            disks.refresh_specifics(true, DiskRefreshKind::nothing().with_storage());
            snap.disks = disks
                .iter()
                .filter(|d| d.total_space() > 0)
                .map(|d| DiskInfo {
                    mount: d.mount_point().to_string_lossy().into_owned(),
                    name: d.name().to_string_lossy().into_owned(),
                    total_bytes: d.total_space(),
                    free_bytes: d.available_space(),
                })
                .collect();
        }
        snap
    }

    /// Refresca y devuelve los procesos, ordenados por memoria descendente.
    /// Más caro: llamar cada ~2 s y solo si la pestaña Procesos está visible.
    pub fn processes(&mut self) -> Vec<ProcessInfo> {
        let Some(sys) = self.sys.as_mut() else {
            return Vec::new();
        };
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_memory().with_cpu(),
        );
        let mut list: Vec<ProcessInfo> = sys
            .processes()
            .iter()
            .map(|(pid, p)| {
                let pid = pid.as_u32();
                let name = p.name().to_string_lossy().into_owned();
                ProcessInfo {
                    pid,
                    is_critical: is_critical(&name, pid),
                    name,
                    mem_bytes: p.memory(),
                    cpu_pct: p.cpu_usage(),
                }
            })
            .collect();
        list.sort_by_key(|p| std::cmp::Reverse(p.mem_bytes));
        list
    }
}

impl Default for Monitor {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critical_list() {
        assert!(is_critical("LSASS.EXE", 999_999));
        assert!(is_critical("System", 4));
        assert!(is_critical("anything", std::process::id()));
        assert!(!is_critical("notepad.exe", 999_999));
    }

    #[test]
    fn refresh_is_reasonable() {
        let mut m = Monitor::new();
        let _ = m.refresh();
        std::thread::sleep(std::time::Duration::from_millis(300));
        let s = m.refresh();
        assert!(s.ram_total_bytes > 0);
        assert!(s.ram_used_bytes <= s.ram_total_bytes);
        assert!(s.cpu_threads > 0);
        assert!((0.0..=100.0).contains(&s.cpu_usage_pct));
        assert!(!s.disks.is_empty());
        println!("CPU temp: {:?} | GPUs: {:?}", s.cpu_temp_c, s.gpus);
        if let Some(t) = s.cpu_temp_c {
            assert!((1.0..150.0).contains(&t));
        }
        let p = m.processes();
        assert!(!p.is_empty());
        assert!(p.windows(2).all(|w| w[0].mem_bytes >= w[1].mem_bytes));
        assert!(p.iter().any(|x| x.pid == std::process::id() && x.is_critical));
    }
}
