//! Acciones sobre procesos.
use super::Result;

/// Termina el proceso. Rechaza (Err) procesos críticos de Windows.
pub fn kill(pid: u32) -> Result<()> {
    let _ = pid;
    todo!()
}
