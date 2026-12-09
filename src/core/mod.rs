//! Pure data collection and business logic. Nothing in this module knows about the UI layer.

pub mod diagnostics;
pub mod fast_diag;
pub mod format;
#[cfg(windows)]
pub mod pdh;
pub mod model;
pub mod processes;
pub mod sampler;
