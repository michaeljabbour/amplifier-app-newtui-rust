//! Library surface of the ratatui client. The binary (`main.rs`) is a thin shell;
//! all layers live here so units port over from the Python app one module at a
//! time (see MIGRATION.md at the repo root) with their tests alongside.

pub mod app;
pub mod commands;
pub mod core_client;
pub mod kernel;
pub mod message;
pub mod model;
pub mod protocol;
pub mod runtime;
pub mod ui;

/// Locate the Python `amplifier-app-newtui` checkout used for the dev
/// backend and the oracle/drift tests: `AMPLIFIER_PY_CHECKOUT` when set,
/// else the sibling `../amplifier-app-newtui` directory next to this crate.
///
/// The returned path is a *candidate* — callers must check that what they
/// need exists inside it, and either skip loudly (tests) or fall through to
/// the next resolution step (backend launch) when it doesn't.
pub fn py_checkout() -> std::path::PathBuf {
    match std::env::var_os("AMPLIFIER_PY_CHECKOUT") {
        Some(path) => std::path::PathBuf::from(path),
        None => std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../amplifier-app-newtui"),
    }
}
