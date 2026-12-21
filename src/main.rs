// Sin ventana de consola en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use turbina::{sys, ui};

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);

    // Modo sin ventana para scripts:
    //   turbina.exe --autostart-on   -> inicia con Windows (minimizado, admin)
    //   turbina.exe --autostart-off  -> lo quita
    // Código de salida 0 = bien, 1 = error.
    for (flag, on) in [("--autostart-on", true), ("--autostart-off", false)] {
        if has(flag) {
            std::process::exit(match sys::autostart::set_enabled(on) {
                Ok(()) => 0,
                Err(_) => 1,
            });
        }
    }

    // Instalación sin ventana: turbina.exe --install
    if has(sys::install::INSTALL_ARG) {
        std::process::exit(sys::install::install_files().is_ok() as i32 ^ 1);
    }

    // Desde "Aplicaciones instaladas" de Windows (o --uninstall --silent).
    if has(sys::install::UNINSTALL_ARG) {
        if has(sys::install::SILENT_ARG) {
            std::process::exit(sys::install::uninstall().is_ok() as i32 ^ 1);
        }
        uninstall_from_settings();
        return Ok(());
    }

    // Una sola copia abierta: si ya hay otra, se trae al frente y esta sale.
    let Some(_instance) = sys::install::single_instance(has(sys::install::REPLACE_ARG)) else {
        return Ok(());
    };
    sys::update::cleanup_old();
    ui::run(has(sys::autostart::MINIMIZED_ARG))
}

fn uninstall_from_settings() {
    use windows::core::HSTRING;
    use windows::Win32::UI::WindowsAndMessaging::{
        MessageBoxW, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_YESNO,
    };
    let title = HSTRING::from("Turbina");
    let msg = |text: &str, style| {
        // SAFETY: cadenas válidas durante la llamada; sin ventana propietaria.
        unsafe { MessageBoxW(None, &HSTRING::from(text), &title, style) }
    };
    if msg("¿Desinstalar Turbina de este equipo?", MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }
    match sys::install::uninstall() {
        Ok(()) => msg("Turbina se desinstaló.", MB_OK | MB_ICONINFORMATION),
        Err(e) => msg(&format!("No se pudo desinstalar: {e:#}"), MB_OK | MB_ICONERROR),
    };
}
