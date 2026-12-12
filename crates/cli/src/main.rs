use anyhow::{Context, Result};
use wafl_adapters::{Config, FsSource, ParquetStore, SysProbe, WasmParser};
use wafl_core::{GameSource, HostProbe, SeriesStore, ingest_game};

const USAGE: &str = "usage: wafl-reporting ingest [GAME_ID...]   (no id = every game folder)\n       wafl-reporting probe-host [GAME_ID]   (writes hw.json in the game folder, or prints it)\n       wafl-reporting config-path";

fn main() -> Result<()> {
    let mut a = std::env::args().skip(1);
    let cmd = a.next().unwrap_or_default();
    let ids: Vec<String> = a.collect();
    match cmd.as_str() {
        "config-path" => println!("{}", Config::path()?.display()),
        "probe-host" => {
            let json = serde_json_pretty(&SysProbe.probe())?;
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
        _ => eprintln!("{USAGE}"),
    }
    Ok(())
}

fn serde_json_pretty(h: &wafl_core::Host) -> Result<String> {
    Ok(wafl_core::host_json(h)?)
}
