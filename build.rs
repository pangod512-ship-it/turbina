//! Incrusta el manifiesto de Windows en el `.exe`:
//! - pide permisos de administrador al abrir (requireAdministrator), y
//! - activa los controles comunes v6 y DPI por monitor.
//!
//! Solo afecta al binario, no a `cargo test`.

fn main() {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        use embed_manifest::manifest::ExecutionLevel;
        embed_manifest::embed_manifest(
            embed_manifest::new_manifest("Turbina").requested_execution_level(ExecutionLevel::RequireAdministrator),
        )
        .expect("no se pudo incrustar el manifiesto");
    }
    println!("cargo:rerun-if-changed=build.rs");
}
