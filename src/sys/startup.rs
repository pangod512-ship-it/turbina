//! Programas de inicio. Activar/desactivar usa las claves
//! Explorer\StartupApproved (igual que el Administrador de tareas),
//! nunca borra la entrada original.
use super::{Result, StartupItem, StartupLocation};
use anyhow::anyhow;
use std::io;
use std::path::PathBuf;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, RegType};
use winreg::types::FromRegValue;
use winreg::{RegKey, RegValue, HKEY};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_WOW: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved";

const ERR_ADMIN: &str = "Requiere permisos de administrador";

/// Interpreta el valor binario de StartupApproved:
/// primer byte par (02/06) = activado, impar (03/07) = desactivado, vacío = activado.
fn parse_approved(bytes: &[u8]) -> bool {
    bytes.first().is_none_or(|b| b % 2 == 0)
}

/// Valor de 12 bytes que escribe el Administrador de tareas.
fn approved_value(enabled: bool) -> [u8; 12] {
    let mut v = [0u8; 12];
    v[0] = if enabled { 2 } else { 3 };
    v
}

fn root_for(location: &StartupLocation) -> HKEY {
    match location {
        StartupLocation::UserRun | StartupLocation::UserStartupFolder => HKEY_CURRENT_USER,
        StartupLocation::MachineRun | StartupLocation::CommonStartupFolder => HKEY_LOCAL_MACHINE,
    }
}

fn read_approved(root: HKEY, subkey: &str, name: &str) -> Option<bool> {
    let key = RegKey::predef(root)
        .open_subkey_with_flags(format!(r"{APPROVED}\{subkey}"), KEY_READ)
        .ok()?;
    let value = key.get_raw_value(name).ok()?;
    Some(parse_approved(&value.bytes))
}

fn startup_dirs() -> (Option<PathBuf>, Option<PathBuf>) {
    let sub = r"Microsoft\Windows\Start Menu\Programs\Startup";
    let user = std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join(sub));
    let common = std::env::var_os("ProgramData").map(|p| PathBuf::from(p).join(sub));
    (user, common)
}

fn list_run_key(
    root: HKEY,
    path: &str,
    location: StartupLocation,
    approved_keys: &[&str],
    out: &mut Vec<StartupItem>,
) {
    let Ok(key) = RegKey::predef(root).open_subkey_with_flags(path, KEY_READ) else {
        return;
    };
    for entry in key.enum_values().flatten() {
        let (name, value) = entry;
        let command = match value.vtype {
            RegType::REG_SZ | RegType::REG_EXPAND_SZ => {
                String::from_reg_value(&value).unwrap_or_default()
            }
            _ => String::new(),
        };
        let enabled = approved_keys
            .iter()
            .find_map(|k| read_approved(root, k, &name))
            .unwrap_or(true);
        out.push(StartupItem {
            name,
            command,
            location: location.clone(),
            enabled,
        });
    }
}

fn list_folder(dir: Option<PathBuf>, location: StartupLocation, root: HKEY, out: &mut Vec<StartupItem>) {
    let Some(dir) = dir else { return };
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for entry in read.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.eq_ignore_ascii_case("desktop.ini") {
            continue;
        }
        let enabled = read_approved(root, "StartupFolder", &name).unwrap_or(true);
        out.push(StartupItem {
            name,
            command: path.to_string_lossy().into_owned(),
            location: location.clone(),
            enabled,
        });
    }
}

pub fn list() -> Result<Vec<StartupItem>> {
    let mut items = Vec::new();
    list_run_key(HKEY_CURRENT_USER, RUN, StartupLocation::UserRun, &["Run"], &mut items);
    list_run_key(HKEY_LOCAL_MACHINE, RUN, StartupLocation::MachineRun, &["Run"], &mut items);
    list_run_key(HKEY_LOCAL_MACHINE, RUN_WOW, StartupLocation::MachineRun, &["Run32", "Run"], &mut items);
    let (user_dir, common_dir) = startup_dirs();
    list_folder(user_dir, StartupLocation::UserStartupFolder, HKEY_CURRENT_USER, &mut items);
    list_folder(common_dir, StartupLocation::CommonStartupFolder, HKEY_LOCAL_MACHINE, &mut items);
    items.sort_by_key(|i| i.name.to_lowercase());
    Ok(items)
}

/// Rama de StartupApproved donde vive el elemento.
fn approved_subkey(item: &StartupItem) -> &'static str {
    match item.location {
        StartupLocation::UserRun => "Run",
        StartupLocation::UserStartupFolder | StartupLocation::CommonStartupFolder => "StartupFolder",
        StartupLocation::MachineRun => {
            let in_native = RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey_with_flags(RUN, KEY_READ)
                .and_then(|k| k.get_raw_value(&item.name))
                .is_ok();
            let in_wow = RegKey::predef(HKEY_LOCAL_MACHINE)
                .open_subkey_with_flags(RUN_WOW, KEY_READ)
                .and_then(|k| k.get_raw_value(&item.name))
                .is_ok();
            if in_wow && !in_native {
                "Run32"
            } else {
                "Run"
            }
        }
    }
}

fn map_write_error(e: io::Error, item: &StartupItem) -> anyhow::Error {
    if e.kind() == io::ErrorKind::PermissionDenied {
        anyhow!(ERR_ADMIN)
    } else {
        anyhow!("No se pudo cambiar «{}»: {e}", item.name)
    }
}

pub fn set_enabled(item: &StartupItem, enabled: bool) -> Result<()> {
    if item.name.is_empty() || item.name.contains(['\\', '/']) {
        return Err(anyhow!("Nombre de programa de inicio no válido."));
    }
    let root = root_for(&item.location);
    let path = format!(r"{APPROVED}\{}", approved_subkey(item));
    let (key, _) = RegKey::predef(root)
        .create_subkey_with_flags(path, KEY_SET_VALUE)
        .map_err(|e| map_write_error(e, item))?;
    let value = RegValue {
        bytes: std::borrow::Cow::Owned(approved_value(enabled).to_vec()),
        vtype: RegType::REG_BINARY,
    };
    key.set_raw_value(&item.name, &value)
        .map_err(|e| map_write_error(e, item))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_approved_values() {
        assert!(parse_approved(&[]));
        assert!(parse_approved(&[2, 0, 0, 0]));
        assert!(parse_approved(&[6, 0, 0, 0]));
        assert!(!parse_approved(&[3, 0, 0, 0]));
        assert!(!parse_approved(&[7; 12]));
    }

    #[test]
    fn approved_value_layout() {
        let on = approved_value(true);
        let off = approved_value(false);
        assert_eq!((on.len(), on[0], off[0]), (12, 2, 3));
        assert!(on[1..].iter().chain(off[1..].iter()).all(|&b| b == 0));
    }

    #[test]
    fn list_does_not_fail() {
        assert!(list().is_ok());
    }
}
