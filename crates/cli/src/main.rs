use anyhow::{Context, Result};
use wafl_adapters::{Config, DuckLog, FsSource, LayoutSource, ParquetStore, SysProbe, WasmParser};
use wafl_core::{GameSource, HostProbe, SeriesStore, ingest_game, ingest_new};

const USAGE: &str = "usage: wafl-reporting ingest [GAME_ID...]   (no id = every game folder)\n       wafl-reporting probe-host [GAME_ID]   (writes hw.json in the game folder, or prints it)\n       wafl-reporting watch   (every interval_s: ingest the finished games missing from the journal; see README)
       wafl-reporting config-path";

fn main() -> Result<()> {
    let mut a = std::env::args().skip(1);
    let cmd = a.next().unwrap_or_default();
    let mut ids: Vec<String> = a.collect();
    if ids.iter().any(|i| i == "latest") {
        let cfg = Config::load()?;
        // game ids grow with time: the latest is the highest numeric folder name
        let latest = FsSource(cfg.input_dir).game_ids()?.into_iter().filter_map(|i| Some((i.parse::<u64>().ok()?, i))).max();
        let latest = latest.context("no numeric game folder in input_dir")?.1;
        ids.iter_mut().filter(|i| *i == "latest").for_each(|i| *i = latest.clone());
    }
    match cmd.as_str() {
        "config-path" => println!("{}", Config::path()?.display()),
        "probe-host" => {
            let mut host = SysProbe.probe();
            // per-machine manual values, e.g. {"ram_speed_mhz": 6000}
            let ov = Config::path()?.with_file_name("hw.override.json");
            if let Ok(t) = std::fs::read_to_string(&ov) {
                let mut v = serde_json::to_value(&host)?;
                v.as_object_mut().unwrap().extend(serde_json::from_str::<serde_json::Map<_, _>>(&t)?);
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
            let (src, store) = (FsSource(cfg.input_dir.clone()), ParquetStore(cfg.output_dir.clone()));
            let parser = WasmParser::load(&cfg.wasm_path()?)?;
            let ids = if ids.is_empty() { src.game_ids()? } else { ids };
            for id in &ids {
                let g = ingest_game(&src, &parser, &store as &dyn SeriesStore, id)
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
            };
            let store = ParquetStore(cfg.output_dir.clone());
            let log = DuckLog(cfg.state_db.clone().unwrap_or_else(|| cfg.output_dir.join("ingest.duckdb")));
            let parser = WasmParser::load(&cfg.wasm_path()?)?;
            loop {
                match ingest_new(&src, &parser, &store, &log, cfg.settle_s) {
                    Ok(v) => v.iter().for_each(|g| println!("{}: {} s of game time", g.game_id, g.duration_game_s)),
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
