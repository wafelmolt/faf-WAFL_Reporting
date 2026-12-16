//! Adapters implementing the core ports.
mod archive;
mod config;
mod conformance;
mod fs;
pub mod mem;
mod parquet_store;
mod plugin;
mod probe;
mod wasm;

pub use archive::{ArchiveSource, bridge_slice};
pub use config::Config;
pub use conformance::{Check, check_plugin};
pub use fs::{FsSource, LayoutSource, MetaSource};
pub use parquet_store::ParquetStore;
pub use plugin::{Budget, GlobalLimits, Limits, PluginLimits, WasmPlugin, load_plugins};
pub use probe::SysProbe;
pub use wasm::WasmParser;
