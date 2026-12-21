//! Programas de inicio. Activar/desactivar usa las claves
//! Explorer\StartupApproved (igual que el Administrador de tareas),
//! nunca borra la entrada original.
use super::{Result, StartupItem};

pub fn list() -> Result<Vec<StartupItem>> {
    todo!()
}

pub fn set_enabled(item: &StartupItem, enabled: bool) -> Result<()> {
    let _ = (item, enabled);
    todo!()
}
