// Sin ventana de consola en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use turbina::{sys, ui};

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();

    // Modo sin ventana para scripts de instalación:
    //   turbina.exe --autostart-on   -> inicia con Windows (minimizado, admin)
    //   turbina.exe --autostart-off  -> lo quita
    // Código de salida 0 = bien, 1 = error.
    for (flag, on) in [("--autostart-on", true), ("--autostart-off", false)] {
        if args.iter().any(|a| a == flag) {
            std::process::exit(match sys::autostart::set_enabled(on) {
                Ok(()) => 0,
                Err(_) => 1,
            });
        }
    }

    let minimized = args.iter().any(|a| a == sys::autostart::MINIMIZED_ARG);
    ui::run(minimized)
}
