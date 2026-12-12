use anyhow::{Context, Result};
use wafl_adapters::{
    Config, FsSource, LayoutSource, ParquetStore, SysProbe, WasmParser, load_plugins,
};
use wafl_core::{GameSource, HostProbe, SeriesStore, ingest_game, ingest_new};

const USAGE: &str = "usage: wafl-reporting ingest [GAME_ID...]   (no id = every game folder)\n       wafl-reporting probe-host [GAME_ID]   (writes hw.json in the game folder, or prints it)\n       wafl-reporting watch   (every interval_s: ingest the finished games missing from the journal; see README)
       ingest and watch accept --plugins a,b (WASM middlewares from the plugins folder, also WAFL_ENABLE_PLUGINS)
       wafl-reporting plugin-check <plugin.wasm> [--vectors DIR]   (contract conformance, exit code != 0 on failure)
       wafl-reporting config-path";

fn main() -> Result<()> {
    let mut a = std::env::args().skip(1);
    let cmd = a.next().unwrap_or_default();
    let mut plugins: Option<Vec<String>> = None;
    let mut ids = Vec::new();
    let mut vectors: Option<std::path::PathBuf> = None;
    while let Some(x) = a.next() {
        if x == "--plugins" {
            let v = a.next().context("--plugins needs a comma-separated list")?;
            plugins = Some(
                v.split(',')
                    .filter(|s| !s.is_empty())
                    .map(String::from)
                    .collect(),
            );
        } else if x == "--vectors" {
            vectors = Some(a.next().context("--vectors needs a folder")?.into());
        } else {
            ids.push(x);
        }
    }
    if ids.iter().any(|i| i == "latest") {
        let cfg = Config::load()?;
        // game ids grow with time: the latest is the highest numeric folder name
        let latest = FsSource(cfg.input_dir)
            .game_ids()?
            .into_iter()
            .filter_map(|i| Some((i.parse::<u64>().ok()?, i)))
            .max();
        let latest = latest.context("no numeric game folder in input_dir")?.1;
        ids.iter_mut()
            .filter(|i| *i == "latest")
            .for_each(|i| *i = latest.clone());
    }
    match cmd.as_str() {
        "config-path" => println!("{}", Config::path()?.display()),
        "plugin-check" => {
            let p = ids.first().context("plugin-check needs a .wasm path")?;
            let res = wafl_adapters::check_plugin(std::path::Path::new(p), vectors.as_deref())?;
            let mut bad = 0;
            for c in &res {
                match &c.error {
                    None => println!("ok    {}", c.name),
                    Some(e) => {
                        bad += 1;
                        println!("FAIL  {}: {e}", c.name)
                    }
                }
            }
            anyhow::ensure!(bad == 0, "{bad} check(s) failed");
        }
        "probe-host" => {
            let mut host = SysProbe.probe();
            // per-machine manual values, e.g. {"ram_speed_mhz": 6000}
            let ov = Config::path()?.with_file_name("hw.override.json");
            if let Ok(t) = std::fs::read_to_string(&ov) {
                let mut v = serde_json::to_value(&host)?;
                v.as_object_mut()
                    .unwrap()
                    .extend(serde_json::from_str::<serde_json::Map<_, _>>(&t)?);
                host = serde_json::from_value(v)?;
            }
            let json = serde_json_pretty(&host)?;
            match ids.first() {
                Some(id) => {
                    let cfg = Config::load()?;
                    anyhow::ensure!(!id.contains(['/', '\\']), "bad game id");
                    let d = cfg.input_dir.join(id);
                    std::fs::create_dir_all(&d)?;
                    std::fs::write(d.join(wafl_core::HW), json)?;
                }
                None => println!("{json}"),
            }
        }
        "ingest" => {
            let cfg = Config::load()?;
            let (src, store) = (
                FsSource(cfg.input_dir.clone()),
                ParquetStore(cfg.output_dir.clone()),
            );
            let parser = WasmParser::load(&cfg.wasm_path()?)?;
            let mw = load_plugins(
                &cfg.plugins_path()?,
                plugins.as_deref().unwrap_or(&cfg.plugins),
                &cfg.plugin,
                cfg.plugin_global,
            )?;
            let ids = if ids.is_empty() { src.game_ids()? } else { ids };
            for id in &ids {
                let g = ingest_game(&src, &parser, &store as &dyn SeriesStore, &mw, id)
                    .with_context(|| format!("game {id}"))?;
                println!("{id}: {} s of game time", g.duration_game_s);
            }
        }
        "watch" => {
            let cfg = Config::load()?;
            let src = LayoutSource {
                game_logs: cfg.game_log_dir.clone().context("game_log_dir not set")?,
                memlogs: cfg.memlog_dir.clone(),
                audits: cfg.audit_dir.clone(),
                hw_json: cfg.hw_json.clone(),
                bridge_log: cfg.bridge_log.clone(),
            };
            let store = ParquetStore(cfg.output_dir.clone());
            let parser = WasmParser::load(&cfg.wasm_path()?)?;
            let mw = load_plugins(
                &cfg.plugins_path()?,
                plugins.as_deref().unwrap_or(&cfg.plugins),
                &cfg.plugin,
                cfg.plugin_global,
            )?;
            loop {
                match ingest_new(&src, &parser, &store, &mw, cfg.settle_s) {
                    Ok(v) => v.iter().for_each(|g| {
                        println!("{}: {} s of game time", g.game_id, g.duration_game_s)
                    }),
                    Err(e) => eprintln!("pass failed: {e:#}"),
                }
                std::thread::sleep(std::time::Duration::from_secs(cfg.interval_s));
            }
        }
        _ => eprintln!("{USAGE}"),
    }
    Ok(())
}

fn serde_json_pretty(h: &wafl_core::Host) -> Result<String> {
    Ok(wafl_core::host_json(h)?)
}
