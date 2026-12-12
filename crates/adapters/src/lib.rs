//! Adapters implementing the core ports.
mod config;
mod fs;
mod ingest_log;
mod parquet_store;
mod probe;
mod wasm;

pub use config::Config;
pub use fs::{FsSource, LayoutSource};
pub use ingest_log::DuckLog;
pub use parquet_store::ParquetStore;
pub use probe::SysProbe;
pub use wasm::WasmParser;
