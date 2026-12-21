//! Limpieza de archivos basura.
use super::{CleanReport, CleanupTarget, Result};

/// Calcula cuánto ocupa cada categoría, sin borrar nada.
/// Puede tardar: llamar desde un hilo aparte.
pub fn scan() -> Result<Vec<CleanupTarget>> {
    todo!()
}

/// Borra las categorías indicadas por `id`. Salta archivos en uso.
pub fn clean(ids: &[&str]) -> Result<CleanReport> {
    let _ = ids;
    todo!()
}
