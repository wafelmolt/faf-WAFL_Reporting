use anyhow::{Context, Result};
use arrow_array::{
    ArrayRef, BooleanArray, Float32Array, Float64Array, Int64Array, RecordBatch, StringArray,
    UInt32Array, UInt64Array,
};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use std::{path::PathBuf, sync::Arc};
use wafl_core::{Cell, Game, Host, Series, SeriesStore, Table};

/// Layout (DuckDB: `read_parquet('out/mem_samples/*/*.parquet', hive_partitioning=true)`):
/// `games/<id>.parquet`, `hosts/<host_pc>.parquet`, `<series>/game_id=<id>/data.parquet`.
pub struct ParquetStore(pub PathBuf);

fn u32s(v: impl Iterator<Item = u32>) -> ArrayRef {
    Arc::new(UInt32Array::from_iter_values(v))
}
fn strs<'a>(v: impl Iterator<Item = &'a str>) -> ArrayRef {
    Arc::new(StringArray::from_iter_values(v))
}
fn opt<'a>(v: impl Iterator<Item = Option<&'a str>>) -> ArrayRef {
    Arc::new(StringArray::from_iter(v))
}

fn dt(a: &ArrayRef) -> DataType {
    a.data_type().clone()
}

impl ParquetStore {
    fn put(&self, rel: &str, cols: Vec<(&str, ArrayRef, bool)>) -> Result<()> {
        let fields: Vec<Field> = cols
            .iter()
            .map(|(n, a, nul)| Field::new(*n, dt(a), *nul))
            .collect();
        let batch = RecordBatch::try_new(
            Arc::new(Schema::new(fields)),
            cols.into_iter().map(|c| c.1).collect(),
        )?;
        let path = self.0.join(rel);
        let dir = path.parent().unwrap();
        std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
        let props = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .build();
        let mut w = ArrowWriter::try_new(
            std::fs::File::create(&path).with_context(|| format!("write {}", path.display()))?,
            batch.schema(),
            Some(props),
        )?;
        w.write(&batch)?;
        w.close()?;
        Ok(())
    }
}

/// Column type = narrowest of the non-null cells: bool, int, float, else text.
fn column(t: &Table, c: usize) -> ArrayRef {
    let cells = || t.rows.iter().map(move |r| &r[c]);
    let all = |f: fn(&Cell) -> bool| {
        cells().all(|x| matches!(x, Cell::Null) || f(x))
            && cells().any(|x| !matches!(x, Cell::Null))
    };
    if all(|x| matches!(x, Cell::Bool(_))) {
        Arc::new(BooleanArray::from_iter(cells().map(|x| {
            if let Cell::Bool(b) = x {
                Some(*b)
            } else {
                None
            }
        })))
    } else if all(|x| matches!(x, Cell::Int(_))) {
        Arc::new(Int64Array::from_iter(
            cells().map(|x| if let Cell::Int(i) = x { Some(*i) } else { None }),
        ))
    } else if all(|x| matches!(x, Cell::Int(_) | Cell::Num(_))) {
        Arc::new(Float64Array::from_iter(cells().map(|x| match x {
            Cell::Int(i) => Some(*i as f64),
            Cell::Num(f) => Some(*f),
            _ => None,
        })))
    } else {
        Arc::new(StringArray::from_iter(cells().map(|x| match x {
            Cell::Null => None,
            Cell::Bool(b) => Some(b.to_string()),
            Cell::Int(i) => Some(i.to_string()),
            Cell::Num(f) => Some(f.to_string()),
            Cell::Str(s) => Some(s.clone()),
        })))
    }
}

impl SeriesStore for ParquetStore {
    fn write_game(&self, g: &Game, s: &Series) -> Result<()> {
        let id = &g.game_id;
        anyhow::ensure!(
            !id.contains(['/', '\\']) && !id.starts_with('.'),
            "bad game id"
        );
        let p = |t: &str| format!("{t}/game_id={id}/data.parquet");
        self.put(
            &p("mem_samples"),
            vec![
                ("t_s", u32s(s.mem.iter().map(|m| m.t_s)), false),
                ("rss_mb", u32s(s.mem.iter().map(|m| m.rss_mb)), false),
                ("addr32_mb", u32s(s.mem.iter().map(|m| m.addr32_mb)), false),
            ],
        )?;
        self.put(
            &p("sim_speed"),
            vec![
                (
                    "t_session_s",
                    u32s(s.speed.iter().map(|m| m.t_session_s)),
                    false,
                ),
                ("t_game_s", u32s(s.speed.iter().map(|m| m.t_game_s)), false),
                (
                    "heap_mb",
                    Arc::new(Float32Array::from_iter_values(
                        s.speed.iter().map(|m| m.heap_mb),
                    )),
                    false,
                ),
            ],
        )?;
        for t in s.audit.iter().filter(|t| !t.rows.is_empty()) {
            let cols = t
                .columns
                .iter()
                .enumerate()
                .map(|(i, n)| (n.as_str(), column(t, i), true))
                .collect();
            self.put(&p(&format!("audit_{}", t.name)), cols)?;
        }
        for t in s.extra.iter().filter(|t| !t.rows.is_empty()) {
            let cols = t
                .columns
                .iter()
                .enumerate()
                .map(|(i, n)| (n.as_str(), column(t, i), true))
                .collect();
            self.put(&p(&t.name), cols)?;
        }
        self.put(
            &p("log_events"),
            vec![
                (
                    "game_minute",
                    u32s(s.events.iter().map(|e| e.game_minute)),
                    false,
                ),
                (
                    "category",
                    strs(s.events.iter().map(|e| e.category.as_str())),
                    false,
                ),
                ("count", u32s(s.events.iter().map(|e| e.count)), false),
            ],
        )?;
        // written last: its presence means the game is complete (see has_game)
        self.put(
            &format!("games/{id}.parquet"),
            vec![
                ("game_id", strs([id.as_str()].into_iter()), false),
                (
                    "duration_game_s",
                    u32s([g.duration_game_s].into_iter()),
                    false,
                ),
                ("player", opt([g.player.as_deref()].into_iter()), true),
                ("host_pc", opt([g.host_pc.as_deref()].into_iter()), true),
                (
                    "exclude_reason",
                    opt([g.exclude_reason.as_deref()].into_iter()),
                    true,
                ),
                (
                    "group_label",
                    opt([g.group_label.as_deref()].into_iter()),
                    true,
                ),
                (
                    "log_bytes",
                    Arc::new(UInt64Array::from_iter([g.log_bytes])),
                    true,
                ),
            ],
        )
    }

    fn write_host(&self, h: &Host) -> Result<()> {
        anyhow::ensure!(
            !h.host_pc.contains(['/', '\\']) && !h.host_pc.starts_with('.'),
            "bad host name"
        );
        self.put(
            &format!("hosts/{}.parquet", h.host_pc),
            vec![
                ("host_pc", strs([h.host_pc.as_str()].into_iter()), false),
                ("os", strs([h.os.as_str()].into_iter()), false),
                ("cpu", strs([h.cpu.as_str()].into_iter()), false),
                ("cores", u32s([h.cores].into_iter()), false),
                (
                    "ram_mb",
                    Arc::new(UInt64Array::from_iter_values([h.ram_mb])),
                    false,
                ),
                ("gpu", strs([h.gpu.as_str()].into_iter()), false),
                (
                    "ram_speed_mhz",
                    Arc::new(UInt32Array::from_iter([h.ram_speed_mhz])),
                    true,
                ),
            ],
        )
    }

    fn has_game(&self, id: &str) -> Result<bool> {
        anyhow::ensure!(
            !id.contains(['/', '\\']) && !id.starts_with('.'),
            "bad game id"
        );
        Ok(self.0.join(format!("games/{id}.parquet")).is_file())
    }
}
