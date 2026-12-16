use anyhow::{Context, Result};
use wafl_adapters::{
    ArchiveSource, Config, FsSource, LayoutSource, MetaSource, ParquetStore, SysProbe, WasmParser,
    load_plugins,
};
use wafl_core::{GameSource, HostProbe, SeriesStore, ingest_game, ingest_new};

const USAGE: &str = "usage: wafl-reporting ingest [GAME_ID...]   (no id = every game folder)\n       wafl-reporting probe-host [GAME_ID]   (writes hw.json in the game folder, or prints it)\n       wafl-reporting watch   (every interval_s: ingest the finished games missing from the journal; see README)
       ingest and watch accept --plugins a,b (WASM middlewares from the plugins folder, also WAFL_ENABLE_PLUGINS)
       wafl-reporting plugin-check <plugin.wasm> [--vectors DIR]   (contract conformance, exit code != 0 on failure)
       wafl-reporting triage <GAME_ID|game.log[.gz]> [-o report.md]   (per-thread Markdown triage of a game log; id = input_dir/<id>/game_<id>.log, report next to it)
       wafl-reporting fa-mem [--dir DIR]   (once a minute, memory of ForgedAlliance.exe: DIR/fa-mem-<game id>.log; Linux and Windows)
       wafl-reporting config-path";

fn main() -> Result<()> {
    let mut a = std::env::args().skip(1);
    let cmd = a.next().unwrap_or_default();
    let mut plugins: Option<Vec<String>> = None;
    let mut ids = Vec::new();
    let mut vectors: Option<std::path::PathBuf> = None;
    let mut out: Option<std::path::PathBuf> = None;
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
        } else if x == "-o" || x == "--dir" {
            out = Some(a.next().context("-o needs a file")?.into());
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
        "triage" => {
            let arg = ids
                .first()
                .context("triage needs a game id or a log path")?;
            let p = std::path::Path::new(arg);
            let (log, dir) = if p.is_file() {
                (p.to_path_buf(), None)
            } else {
                anyhow::ensure!(!arg.contains(['/', '\\']), "bad game id");
                let d = Config::load()?.input_dir.join(arg);
                let l = d.join(format!("game_{arg}.log"));
                (
                    if l.is_file() {
                        l
                    } else {
                        d.join(format!("game_{arg}.log.gz"))
                    },
                    Some(d),
                )
            };
            let bytes =
                std::fs::read(&log).with_context(|| format!("reading {}", log.display()))?;
            let text = if log.extension().is_some_and(|e| e == "gz") {
                let mut b = Vec::new();
                std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&bytes[..]), &mut b)?;
                String::from_utf8_lossy(&b).into_owned()
            } else {
                String::from_utf8_lossy(&bytes).into_owned()
            };
            let name = log.file_name().unwrap().to_string_lossy().into_owned();
            let stem = name
                .trim_end_matches(".gz")
                .trim_end_matches(".log")
                .to_string();
            let id = stem.strip_prefix("game_").unwrap_or(&stem).to_string();
            let mem = dir
                .as_ref()
                .filter(|d| d.join("fa-mem.log").is_file())
                .map(|_| "fa-mem.log");
            let md = wafl_triage::render(&wafl_triage::parse(text.lines()), &id, mem);
            let dest = out.unwrap_or_else(|| match &dir {
                Some(d) => d.join(format!("tri_{stem}.md")),
                None => format!("tri_{stem}.md").into(),
            });
            std::fs::write(&dest, &md).with_context(|| format!("writing {}", dest.display()))?;
            eprintln!(
                "report written: {} ({} KB)",
                dest.display(),
                md.len() / 1024
            );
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
                MetaSource {
                    inner: FsSource(cfg.input_dir.clone()),
                    meta_dir: cfg.meta_path(),
                    player: cfg.player.clone(),
                },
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
        "fa-mem" => wafl_adapters::mem::run(out)?,
        "watch" => {
            let cfg = Config::load()?;
            let meta_src = MetaSource {
                inner: LayoutSource {
                    game_logs: cfg.game_log_dir.clone().context("game_log_dir not set")?,
                    memlogs: cfg.memlog_dir.clone(),
                    audits: cfg.audit_dir.clone(),
                    hw_json: cfg.hw_json.clone(),
                    bridge_log: cfg.bridge_log.clone(),
                },
                meta_dir: cfg.meta_path(),
                player: cfg.player.clone(),
            };
            let src = ArchiveSource {
                inner: meta_src,
                dir: cfg.output_dir.join("archive"),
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
                if let Err(e) = src.prune(cfg.archive_keep) {
                    eprintln!("archive pruning failed: {e:#}");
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
