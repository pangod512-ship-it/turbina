//! Permisos de administrador.
use super::Result;

pub fn is_elevated() -> bool {
    todo!()
}

/// Vuelve a abrir la app con "Ejecutar como administrador" (UAC).
/// Si el usuario acepta, el llamador debe cerrar la instancia actual.
pub fn relaunch_as_admin() -> Result<()> {
    todo!()
}
