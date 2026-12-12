//! Loads the example plugin built for wasm32 (set WAFL_TEST_PLUGIN to its path; skipped otherwise, CI sets it).
use wafl_adapters::WasmPlugin;
use wafl_core::{Files, Middleware};

#[test]
fn example_plugin_counts_lines() {
    let Some(p) = std::env::var_os("WAFL_TEST_PLUGIN") else {
        return;
    };
    let plugin = WasmPlugin::load(std::path::Path::new(&p)).unwrap();
    assert_eq!(plugin.name(), "example");
    assert_eq!(plugin.needs(), ["game_{id}.log"]);
    let mut files = Files::new();
    files.insert("game_7.log".into(), "a\nb\nc\n".into());
    plugin.process("7", &mut files).unwrap();
    assert_eq!(files["example-7.txt"], "3");
}
