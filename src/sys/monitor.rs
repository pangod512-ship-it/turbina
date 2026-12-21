//! Monitor en vivo de RAM, CPU, discos y procesos.
use super::{ProcessInfo, SystemSnapshot};

/// Mantiene el estado entre refrescos (sysinfo necesita dos lecturas para CPU %).
/// Crear UNA vez y llamar `refresh` ~1 vez por segundo.
pub struct Monitor {
    // campos privados a elección de la capa de sistema
}

impl Monitor {
    pub fn new() -> Self {
        todo!()
    }

    /// Refresca RAM, CPU (uso y MHz reales), discos y uptime. Barato.
    pub fn refresh(&mut self) -> SystemSnapshot {
        todo!()
    }

    /// Refresca y devuelve los procesos, ordenados por memoria descendente.
    /// Más caro: llamar cada ~2 s y solo si la pestaña Procesos está visible.
    pub fn processes(&mut self) -> Vec<ProcessInfo> {
        todo!()
    }
}
