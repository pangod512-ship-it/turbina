//! Instalación sin instalador: el propio `turbina.exe` se copia a
//! `C:\Program Files\Turbina`, crea sus accesos directos, se registra en
//! "Aplicaciones instaladas" de Windows y activa el inicio con Windows.
//! También se desinstala a sí mismo.

use super::Result;
use anyhow::{anyhow, Context};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

const UNINSTALL_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\Turbina";
/// Argumento con el que "Aplicaciones instaladas" desinstala Turbina.
pub const UNINSTALL_ARG: &str = "--uninstall";
/// Argumento de una instancia que sustituye a otra (tras instalar o actualizar):
/// espera a que la anterior se cierre en lugar de cederle el paso.
pub const REPLACE_ARG: &str = "--replace";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

pub fn install_dir() -> PathBuf {
    let pf = std::env::var_os("ProgramW6432")
        .or_else(|| std::env::var_os("ProgramFiles"))
        .unwrap_or_else(|| r"C:\Program Files".into());
    PathBuf::from(pf).join("Turbina")
}

pub fn installed_exe() -> PathBuf {
    install_dir().join("turbina.exe")
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy())
}

/// true si esta copia es la instalada en Program Files.
pub fn is_running_installed() -> bool {
    std::env::current_exe().is_ok_and(|e| same_path(&e, &installed_exe()))
}

/// true si hay una copia instalada (aunque no sea esta).
pub fn is_installed() -> bool {
    installed_exe().is_file()
}

fn start_menu_link() -> PathBuf {
    let pd = std::env::var_os("ProgramData").unwrap_or_else(|| r"C:\ProgramData".into());
    PathBuf::from(pd).join(r"Microsoft\Windows\Start Menu\Programs\Turbina.lnk")
}

fn desktop_link() -> PathBuf {
    let public = std::env::var_os("PUBLIC").unwrap_or_else(|| r"C:\Users\Public".into());
    PathBuf::from(public).join(r"Desktop\Turbina.lnk")
}

/// Cierra las demás instancias que se ejecutan desde `exe` (no esta).
pub fn stop_instances_of(exe: &Path) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let me = std::process::id();
    let Ok(mut s) = System::new() else { return };
    s.refresh_processes_specifics(
        ProcessesToUpdate::All,
        true,
        ProcessRefreshKind::nothing().with_exe(UpdateKind::Always),
    );
    for (pid, p) in s.processes() {
        if pid.as_u32() != me && p.exe().is_some_and(|e| same_path(e, exe)) {
            let _ = super::process::kill(pid.as_u32());
            p.wait();
        }
    }
}

/// Crea un acceso directo `.lnk` (COM IShellLinkW).
fn create_shortcut(link: &Path, target: &Path) -> Result<()> {
    use windows::core::{Interface, HSTRING};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    if let Some(dir) = link.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    // SAFETY: COM inicializado en este hilo durante el uso; cadenas válidas
    // durante cada llamada. Las interfaces se liberan al salir de ámbito,
    // antes de CoUninitialize.
    unsafe {
        let init = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let r = (|| -> windows::core::Result<()> {
            let sl: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            sl.SetPath(&HSTRING::from(target.as_os_str()))?;
            if let Some(dir) = target.parent() {
                sl.SetWorkingDirectory(&HSTRING::from(dir.as_os_str()))?;
            }
            sl.SetDescription(&HSTRING::from("Turbina: optimizador ligero de Windows"))?;
            sl.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_os_str()), true)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        r.map_err(|e| anyhow!("No se pudo crear el acceso directo: {e}"))
    }
}

fn register_uninstall(exe: &Path, size_bytes: u64) -> Result<()> {
    use winreg::enums::HKEY_LOCAL_MACHINE;
    let (k, _) = winreg::RegKey::predef(HKEY_LOCAL_MACHINE)
        .create_subkey(UNINSTALL_KEY)
        .context("No se pudo registrar en Aplicaciones instaladas")?;
    let exe_s = exe.to_string_lossy().into_owned();
    k.set_value("DisplayName", &"Turbina")?;
    k.set_value("DisplayVersion", &env!("CARGO_PKG_VERSION"))?;
    k.set_value("Publisher", &"pangod512-ship-it")?;
    k.set_value("DisplayIcon", &exe_s)?;
    k.set_value("InstallLocation", &install_dir().to_string_lossy().into_owned())?;
    k.set_value("UninstallString", &format!("\"{exe_s}\" {UNINSTALL_ARG}"))?;
    k.set_value("URLInfoAbout", &format!("https://github.com/{}", super::update::REPO))?;
    k.set_value("NoModify", &1u32)?;
    k.set_value("NoRepair", &1u32)?;
    k.set_value("EstimatedSize", &((size_bytes / 1024) as u32))?;
    Ok(())
}

/// Argumento para instalar sin ventana (scripts): `turbina.exe --install`.
pub const INSTALL_ARG: &str = "--install";
/// Con `--uninstall`, desinstala sin preguntar ni avisar.
pub const SILENT_ARG: &str = "--silent";

/// Instala (o reemplaza) esta copia en Program Files y abre la instalada.
/// El llamador debe cerrarse después.
pub fn install() -> Result<PathBuf> {
    let dest = install_files()?;
    Command::new(&dest)
        .arg(REPLACE_ARG)
        .spawn()
        .context("Se instaló, pero no se pudo abrir la copia instalada")?;
    Ok(dest)
}

/// Como `install`, pero sin abrir la copia instalada.
pub fn install_files() -> Result<PathBuf> {
    if !super::elevation::is_elevated() {
        return Err(anyhow!("Instalar requiere permisos de administrador."));
    }
    let src = std::env::current_exe().context("No se pudo saber dónde está el programa")?;
    let dest = installed_exe();
    if same_path(&src, &dest) {
        return Err(anyhow!("Turbina ya está instalada aquí."));
    }
    std::fs::create_dir_all(install_dir()).context("No se pudo crear la carpeta en Program Files")?;
    stop_instances_of(&dest);
    std::fs::copy(&src, &dest).context("No se pudo copiar Turbina a Program Files")?;
    let size = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);

    create_shortcut(&start_menu_link(), &dest)?;
    let _ = create_shortcut(&desktop_link(), &dest);
    register_uninstall(&dest, size)?;
    super::autostart::set_enabled_for(&dest, true)?;
    Ok(dest)
}

/// Quita todo lo que instaló `install()`. La carpeta se borra unos segundos
/// después, cuando esta copia ya se cerró (Windows no deja borrar un `.exe`
/// en ejecución). El llamador debe cerrarse después.
pub fn uninstall() -> Result<()> {
    if !super::elevation::is_elevated() {
        return Err(anyhow!("Desinstalar requiere permisos de administrador."));
    }
    let dest = installed_exe();
    stop_instances_of(&dest);
    super::autostart::set_enabled_for(&dest, false)?;
    let _ = std::fs::remove_file(start_menu_link());
    let _ = std::fs::remove_file(desktop_link());
    let _ = winreg::RegKey::predef(winreg::enums::HKEY_LOCAL_MACHINE).delete_subkey_all(UNINSTALL_KEY);
    let _ = winreg::RegKey::predef(winreg::enums::HKEY_CURRENT_USER).delete_subkey_all(super::autostart::REG_KEY);

    let dir = install_dir();
    if dir.is_dir() {
        // `ping` como pausa de ~3 s: da tiempo a que esta copia termine.
        Command::new("cmd.exe")
            .raw_arg(format!("/C ping 127.0.0.1 -n 4 >nul & rmdir /S /Q \"{}\"", dir.display()))
            .current_dir(std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .context("No se pudo programar el borrado de la carpeta")?;
    }
    Ok(())
}

// ----------------------------------------------------------- una sola copia

/// Mutex con nombre que marca que Turbina ya está abierta en esta sesión.
/// Se mantiene hasta que el proceso termina.
pub struct SingleInstance(#[allow(dead_code)] windows::Win32::Foundation::HANDLE);

/// `Some` si esta es la única instancia. Si ya hay otra, trae su ventana al
/// frente y devuelve `None`. Con `replace`, espera (hasta 15 s) a que la
/// anterior se cierre, para relanzarse tras instalar o actualizar.
pub fn single_instance(replace: bool) -> Option<SingleInstance> {
    use windows::core::w;
    use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, WAIT_ABANDONED, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
    // SAFETY: nombre constante; el handle se conserva mientras vive el proceso.
    unsafe {
        let Ok(h) = CreateMutexW(None, true, w!("Local\\Turbina.Instancia")) else {
            return Some(SingleInstance(Default::default()));
        };
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return Some(SingleInstance(h));
        }
        if replace {
            let r = WaitForSingleObject(h, 15_000);
            if r == WAIT_OBJECT_0 || r == WAIT_ABANDONED {
                return Some(SingleInstance(h));
            }
        }
        show_existing_window();
        None
    }
}

/// Restaura y enfoca la ventana de otra instancia de Turbina.
fn show_existing_window() {
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindowTextW, GetWindowThreadProcessId, SetForegroundWindow, ShowWindow, SW_RESTORE,
    };

    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> BOOL {
        // SAFETY: llamadas de consulta sobre un HWND que nos da EnumWindows.
        unsafe {
            let mut title = [0u16; 16];
            let n = GetWindowTextW(hwnd, &mut title) as usize;
            if String::from_utf16_lossy(&title[..n]) != "Turbina" {
                return true.into();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == std::process::id() {
                return true.into();
            }
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return true.into() };
            let p = super::winutil::OwnedHandle::new(p);
            let mut buf = [0u16; 1024];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(p.raw(), PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len)
                .is_ok();
            if ok && String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase().ends_with("\\turbina.exe") {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
                return false.into();
            }
            true.into()
        }
    }
    // SAFETY: callback sin estado compartido.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(0));
    }
}
