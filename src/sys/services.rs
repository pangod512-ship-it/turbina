//! Lista curada de servicios seguros de tocar. Nunca expone Defender,
//! Windows Update, Firewall, audio, red básica, etc.
use super::{Result, ServiceItem, ServiceStartType};

pub fn list() -> Result<Vec<ServiceItem>> {
    todo!()
}

/// Cambia el tipo de inicio (requiere admin). Si pasa a Disabled, además lo detiene.
pub fn set_start_type(name: &str, start_type: ServiceStartType) -> Result<()> {
    let _ = (name, start_type);
    todo!()
}
