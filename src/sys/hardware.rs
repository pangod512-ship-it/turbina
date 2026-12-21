//! DetecciÃ³n de componentes. No hay nada fijo para un modelo concreto: todo se
//! lee del equipo en el que corre la app (SMBIOS, sysinfo y la API de energÃ­a),
//! asÃ­ funciona igual en cualquier portÃ¡til o PC nuevo.

use super::{BatteryInfo, DiskHardware, GpuHardware, HardwareInfo};
use sysinfo::{CpuRefreshKind, DiskKind, DiskRefreshKind, Disks, Gpus, MemoryRefreshKind, Motherboard, Product, System};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

/// Textos genÃ©ricos que algunos fabricantes dejan en SMBIOS.
fn meaningful(s: Option<String>) -> Option<String> {
    let s = s?.trim().to_string();
    let lower = s.to_lowercase();
    let junk = ["to be filled by o.e.m.", "system product name", "system manufacturer", "default string", "not applicable", "none", "o.e.m."];
    (!s.is_empty() && !junk.iter().any(|j| lower == *j)).then_some(s)
}

/// Detecta los componentes del equipo. Tarda unos cientos de ms: llamar una
/// vez al arrancar (en un hilo) y guardar el resultado.
pub fn detect() -> HardwareInfo {
    let mut info = HardwareInfo {
        manufacturer: meaningful(Product::vendor_name().ok()).unwrap_or_else(|| "Desconocido".into()),
        model: meaningful(Product::name().ok())
            .or_else(|| meaningful(Product::family().ok()))
            .unwrap_or_else(|| "Desconocido".into()),
        os: System::long_os_version().unwrap_or_else(|_| "Windows".into()),
        cpu_cores_physical: System::physical_core_count().unwrap_or(0),
        ..Default::default()
    };

    if let Ok(mb) = Motherboard::new() {
        info.motherboard = [meaningful(mb.vendor_name()), meaningful(mb.name())]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
    }

    if let Ok(mut sys) = System::new() {
        sys.refresh_cpu_specifics(CpuRefreshKind::nothing().with_frequency());
        sys.refresh_memory_specifics(MemoryRefreshKind::nothing().with_ram());
        if let Some(cpu) = sys.cpus().first() {
            info.cpu_name = cpu.brand().trim().to_string();
            info.cpu_base_mhz = cpu.frequency() as u32;
        }
        info.cpu_threads = sys.cpus().len();
        info.ram_total_bytes = sys.total_memory();
    }

    if let Ok(gpus) = Gpus::new_with_refreshed_list() {
        info.gpus = (&gpus)
            .into_iter()
            .filter_map(|g| {
                let name = g.model()?.trim().to_string();
                (!name.is_empty() && !name.contains("Microsoft Basic")).then(|| GpuHardware {
                    vram_bytes: g.total_memory().unwrap_or(0),
                    name,
                })
            })
            .collect();
    }

    if let Ok(disks) = Disks::new_with_refreshed_list_specifics(DiskRefreshKind::nothing().with_kind().with_storage()) {
        info.disks = disks
            .iter()
            .filter(|d| d.total_space() > 0)
            .map(|d| DiskHardware {
                mount: d.mount_point().to_string_lossy().into_owned(),
                name: d.name().to_string_lossy().into_owned(),
                kind: match d.kind() {
                    DiskKind::SSD => "SSD",
                    DiskKind::HDD => "HDD",
                    DiskKind::Unknown(_) => "Desconocido",
                }
                .to_string(),
                total_bytes: d.total_space(),
                removable: d.is_removable(),
            })
            .collect();
    }
    info
}

/// Estado de la baterÃ­a; `None` en equipos sin baterÃ­a.
pub fn battery() -> Option<BatteryInfo> {
    let mut st = SYSTEM_POWER_STATUS::default();
    // SAFETY: destino vÃ¡lido.
    unsafe { GetSystemPowerStatus(&mut st) }.ok()?;
    // 128 = sin baterÃ­a; 255 = estado desconocido.
    if st.BatteryFlag == 128 || st.BatteryFlag == 255 || st.BatteryLifePercent > 100 {
        return None;
    }
    Some(BatteryInfo {
        percent: st.BatteryLifePercent,
        charging: st.BatteryFlag & 8 != 0 || st.ACLineStatus == 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_this_machine() {
        let h = detect();
        println!("{h:#?}");
        assert!(!h.cpu_name.is_empty());
        assert!(h.cpu_threads > 0 && h.ram_total_bytes > 0);
        assert!(!h.disks.is_empty());
    }

    #[test]
    fn junk_smbios_is_ignored() {
        assert_eq!(meaningful(Some("To be filled by O.E.M.".into())), None);
        assert_eq!(meaningful(Some("  ".into())), None);
        assert_eq!(meaningful(Some("ASUSTeK COMPUTER INC.".into())).as_deref(), Some("ASUSTeK COMPUTER INC."));
    }
}
