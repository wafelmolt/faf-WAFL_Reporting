//! End-of-game triage of a FAF game log, per project thread (port of `wafl_tri.py`). No I/O: callers feed lines.
pub mod decode;
mod triage;
pub use triage::{Report, parse, render};
