//! Inicio con Windows: minimizado y con permisos de administrador.
//!
//! Una entrada en `Run` no puede arrancar elevada sin el aviso de UAC, así que
//! se usa una tarea programada "al iniciar sesión" con el nivel más alto.
//! Se crea desde XML para poder quitar los límites que `schtasks` pone por
//! defecto (no arrancar con batería y matar la tarea a las 72 h).

use super::Result;
use anyhow::{anyhow, Context};
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::Command;

const TASK_NAME: &str = "Turbina";
/// Argumento con el que la tarea abre la app.
pub const MINIMIZED_ARG: &str = "--minimized";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn schtasks(args: &[&str]) -> std::io::Result<std::process::Output> {
    Command::new("schtasks.exe").args(args).creation_flags(CREATE_NO_WINDOW).output()
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn current_user() -> String {
    let user = std::env::var("USERNAME").unwrap_or_default();
    match std::env::var("USERDOMAIN") {
        Ok(d) if !d.is_empty() => format!("{d}\\{user}"),
        _ => user,
    }
}

fn task_xml(exe: &Path, user: &str) -> String {
    let exe = xml_escape(&exe.to_string_lossy());
    let user = xml_escape(user);
    format!(
        r#"<?xml version="1.0" encoding="UTF-16"?>
<Task version="1.2" xmlns="http://schemas.microsoft.com/windows/2004/02/mit/task">
  <RegistrationInfo>
    <Description>Abre Turbina minimizado y con permisos de administrador al iniciar sesión.</Description>
  </RegistrationInfo>
  <Triggers>
    <LogonTrigger>
      <Enabled>true</Enabled>
      <UserId>{user}</UserId>
      <Delay>PT10S</Delay>
    </LogonTrigger>
  </Triggers>
  <Principals>
    <Principal id="Author">
      <UserId>{user}</UserId>
      <LogonType>InteractiveToken</LogonType>
      <RunLevel>HighestAvailable</RunLevel>
    </Principal>
  </Principals>
  <Settings>
    <MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy>
    <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>
    <StopIfGoingOnBatteries>false</StopIfGoingOnBatteries>
    <AllowHardTerminate>true</AllowHardTerminate>
    <StartWhenAvailable>false</StartWhenAvailable>
    <RunOnlyIfNetworkAvailable>false</RunOnlyIfNetworkAvailable>
    <IdleSettings>
      <StopOnIdleEnd>false</StopOnIdleEnd>
      <RestartOnIdle>false</RestartOnIdle>
    </IdleSettings>
    <AllowStartOnDemand>true</AllowStartOnDemand>
    <Enabled>true</Enabled>
    <Hidden>false</Hidden>
    <ExecutionTimeLimit>PT0S</ExecutionTimeLimit>
    <Priority>5</Priority>
  </Settings>
  <Actions Context="Author">
    <Exec>
      <Command>{exe}</Command>
      <Arguments>{MINIMIZED_ARG}</Arguments>
    </Exec>
  </Actions>
</Task>
"#
    )
}

/// Dónde se guarda la ruta del `.exe` registrado en la tarea. La salida de
/// `schtasks` viene en la página de códigos de consola y rompe rutas con
/// acentos o "ñ", así que no se compara contra ella.
pub(crate) const REG_KEY: &str = r"Software\Turbina";
const REG_VALUE: &str = "AutostartExe";

fn task_exists() -> bool {
    schtasks(&["/Query", "/TN", TASK_NAME]).is_ok_and(|o| o.status.success())
}

/// true si la tarea existe y apunta a este mismo `.exe` (si moviste el
/// programa de carpeta, hay que volver a activarlo).
pub fn is_enabled() -> bool {
    let Ok(exe) = std::env::current_exe() else { return false };
    let saved: Option<String> = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER)
        .open_subkey(REG_KEY)
        .and_then(|k| k.get_value(REG_VALUE))
        .ok();
    saved.is_some_and(|s| s.eq_ignore_ascii_case(&exe.to_string_lossy())) && task_exists()
}

fn remember_exe(exe: Option<&Path>) {
    let hkcu = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER);
    match exe {
        Some(p) => {
            if let Ok((k, _)) = hkcu.create_subkey(REG_KEY) {
                let _ = k.set_value(REG_VALUE, &p.to_string_lossy().into_owned());
            }
        }
        None => {
            if let Ok(k) = hkcu.open_subkey_with_flags(REG_KEY, winreg::enums::KEY_SET_VALUE) {
                let _ = k.delete_value(REG_VALUE);
            }
        }
    }
}

/// Activa o quita el inicio automático de esta copia. Requiere administrador.
pub fn set_enabled(enabled: bool) -> Result<()> {
    let exe = std::env::current_exe().context("No se pudo saber dónde está el programa")?;
    set_enabled_for(&exe, enabled)
}

/// Como `set_enabled`, pero para el `.exe` indicado (lo usa el instalador).
pub fn set_enabled_for(exe: &Path, enabled: bool) -> Result<()> {
    if !super::elevation::is_elevated() {
        return Err(anyhow!("Requiere permisos de administrador"));
    }
    if !enabled {
        let out = schtasks(&["/Delete", "/TN", TASK_NAME, "/F"]).context("No se pudo ejecutar schtasks")?;
        // Si ya no existía, también vale.
        if !out.status.success() && task_exists() {
            return Err(anyhow!("No se pudo quitar el inicio automático."));
        }
        remember_exe(None);
        return Ok(());
    }

    let xml = task_xml(exe, &current_user());
    // schtasks lee el XML en UTF-16 LE con BOM.
    let mut bytes = vec![0xFF, 0xFE];
    bytes.extend(xml.encode_utf16().flat_map(u16::to_le_bytes));
    let tmp = std::env::temp_dir().join(format!("turbina_task_{}.xml", std::process::id()));
    std::fs::write(&tmp, bytes).context("No se pudo preparar la tarea")?;
    let out = schtasks(&["/Create", "/TN", TASK_NAME, "/XML", &tmp.to_string_lossy(), "/F"]);
    let _ = std::fs::remove_file(&tmp);
    let out = out.context("No se pudo ejecutar schtasks")?;
    if !out.status.success() {
        let msg = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(anyhow!("No se pudo crear el inicio automático. {msg}"));
    }
    remember_exe(Some(exe));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_is_well_formed_and_escaped() {
        let xml = task_xml(Path::new(r"C:\Apps & Co\turbina.exe"), r"PC\Ana");
        assert!(xml.contains(r"<Command>C:\Apps &amp; Co\turbina.exe</Command>"));
        assert!(xml.contains("<Arguments>--minimized</Arguments>"));
        assert!(xml.contains("<RunLevel>HighestAvailable</RunLevel>"));
        assert!(xml.contains("<DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries>"));
        assert!(xml.contains("<ExecutionTimeLimit>PT0S</ExecutionTimeLimit>"));
        assert_eq!(xml.matches("<UserId>PC\\Ana</UserId>").count(), 2);
    }
}
