//! Example plugin: for `game_<id>.log` it adds `example-<id>.txt` containing the number of lines.
//! Build: `cargo build --release -p wafl-plugin-example --target wasm32-unknown-unknown`, copy
//! `wafl_plugin_example.wasm` to the plugins folder as `example.wasm`, enable it with `--plugins example`; `example.errors.json` (here empty) is its error registry. ABI: contract/plugin-abi/CONTRACT.md.
use serde_json::{Value, json};

fn leak(v: Value) -> u64 {
    let b = v.to_string().into_bytes().leak();
    ((b.as_ptr() as u64) << 32) | b.len() as u64
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: u32) -> *mut u8 {
    let mut v = Vec::<u8>::with_capacity(len as usize);
    let p = v.as_mut_ptr();
    std::mem::forget(v);
    p
}

#[unsafe(no_mangle)]
pub extern "C" fn meta() -> u64 {
    leak(
        json!({ "abi": "1.0", "vendor": "wafl", "name": "example", "version": "0.1.0", "needs": ["game_{id}.log"], "provides": ["example-{id}.txt"] }),
    )
}

/// # Safety
/// `ptr..ptr+len` must come from `alloc`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn run(ptr: *const u8, len: u32) -> u64 {
    let input: Value =
        serde_json::from_slice(unsafe { std::slice::from_raw_parts(ptr, len as usize) })
            .unwrap_or_default();
    let id = input["game_id"].as_str().unwrap_or_default();
    let lines = input["files"][format!("game_{id}.log")]
        .as_str()
        .map_or(0, |t| t.lines().count());
    leak(json!({ "files": { format!("example-{id}.txt"): lines.to_string() } }))
}
