//! Loads the example plugin built for wasm32 (set WAFL_TEST_PLUGIN to its path; skipped otherwise, CI sets it).
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use wafl_adapters::{Budget, GlobalLimits, Limits, WasmPlugin, check_plugin};
use wafl_core::{Files, Middleware};

/// Copy next to its registry under the name the contract wants (`example.wasm`).
fn staged() -> Option<PathBuf> {
    let p = std::env::var_os("WAFL_TEST_PLUGIN")?;
    // one folder per test: parallel tests must not copy over a file another one has loaded (locked on Windows)
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = std::env::temp_dir().join(format!(
        "wafl-plugin-test-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::copy(&p, d.join("example.wasm")).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../plugin-example/example.errors.json"),
        d.join("example.errors.json"),
    )
    .unwrap();
    Some(d.join("example.wasm"))
}

#[test]
fn example_plugin_counts_lines() {
    let Some(p) = staged() else { return };
    let plugin =
        WasmPlugin::load(&p, Limits::default(), Budget::new(GlobalLimits::default())).unwrap();
    assert_eq!(plugin.name(), "wafl.example");
    assert_eq!(plugin.needs(), ["game_{id}.log"]);
    let mut files = Files::new();
    files.insert("game_7.log".into(), "a\nb\nc\n".into());
    plugin.process("7", &mut files).unwrap();
    assert_eq!(files["example-7.txt"], "3");
}

#[test]
fn example_plugin_is_conformant() {
    let Some(p) = staged() else { return };
    let r = check_plugin(&p, None).unwrap();
    let bad: Vec<_> = r.iter().filter_map(|c| c.error.as_ref()).collect();
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn global_budget_is_enforced() {
    let Some(p) = staged() else { return };
    let d = p.parent().unwrap();
    let g = GlobalLimits { max_memory_mb: 512 };
    let e = wafl_adapters::load_plugins(d, &["example".into()], &Default::default(), g).err();
    assert!(e.unwrap().to_string().contains("global budget"));
}
