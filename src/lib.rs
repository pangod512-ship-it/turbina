//! Turbina: optimizador ligero de Windows.
//!
//! El código vive en esta biblioteca y `main.rs` solo la arranca. Así los
//! tests (`cargo test`) se ejecutan sin el manifiesto de administrador que
//! `build.rs` incrusta en el `.exe`.

pub mod sys;
pub mod ui;
