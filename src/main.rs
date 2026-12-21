// Sin ventana de consola en release.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sys;
mod ui;

fn main() -> eframe::Result<()> {
    ui::run()
}
