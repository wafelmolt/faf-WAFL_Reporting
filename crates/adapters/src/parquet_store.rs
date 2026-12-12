use anyhow::Result;
use arrow_array::{ArrayRef, Float32Array, RecordBatch, StringArray, UInt32Array, UInt64Array};
use arrow_schema::{DataType, Field, Schema};
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use std::{path::PathBuf, sync::Arc};
use wafl_core::{Game, Host, Series, SeriesStore};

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
        let fields: Vec<Field> = cols.iter().map(|(n, a, nul)| Field::new(*n, dt(a), *nul)).collect();
        let batch = RecordBatch::try_new(
            Arc::new(Schema::new(fields)),
            cols.into_iter().map(|c| c.1).collect(),
        )?;
        let path = self.0.join(rel);
        std::fs::create_dir_all(path.parent().unwrap())?;
        let props = WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .build();
        let mut w = ArrowWriter::try_new(std::fs::File::create(path)?, batch.schema(), Some(props))?;
        w.write(&batch)?;
        w.close()?;
        Ok(())
    }
}

impl SeriesStore for ParquetStore {
    fn write_game(&self, g: &Game, s: &Series) -> Result<()> {
        let id = &g.game_id;
        anyhow::ensure!(!id.contains(['/', '\\']) && !id.starts_with('.'), "bad game id");
        self.put(
            &format!("games/{id}.parquet"),
            vec![
                ("game_id", strs([id.as_str()].into_iter()), false),
                ("duration_game_s", u32s([g.duration_game_s].into_iter()), false),
                ("player", opt([g.player.as_deref()].into_iter()), true),
                ("host_pc", opt([g.host_pc.as_deref()].into_iter()), true),
                ("exclude_reason", opt([g.exclude_reason.as_deref()].into_iter()), true),
            ],
        )?;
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
                ("t_session_s", u32s(s.speed.iter().map(|m| m.t_session_s)), false),
                ("t_game_s", u32s(s.speed.iter().map(|m| m.t_game_s)), false),
                (
                    "heap_mb",
                    Arc::new(Float32Array::from_iter_values(s.speed.iter().map(|m| m.heap_mb))),
                    false,
                ),
            ],
        )?;
        self.put(
            &p("log_events"),
            vec![
                ("game_minute", u32s(s.events.iter().map(|e| e.game_minute)), false),
                ("category", strs(s.events.iter().map(|e| e.category.as_str())), false),
                ("count", u32s(s.events.iter().map(|e| e.count)), false),
            ],
        )
    }

    fn write_host(&self, h: &Host) -> Result<()> {
        anyhow::ensure!(!h.host_pc.contains(['/', '\\']) && !h.host_pc.starts_with('.'), "bad host name");
        self.put(
            &format!("hosts/{}.parquet", h.host_pc),
            vec![
                ("host_pc", strs([h.host_pc.as_str()].into_iter()), false),
                ("os", strs([h.os.as_str()].into_iter()), false),
                ("cpu", strs([h.cpu.as_str()].into_iter()), false),
                ("cores", u32s([h.cores].into_iter()), false),
                ("ram_mb", Arc::new(UInt64Array::from_iter_values([h.ram_mb])), false),
                ("gpu", strs([h.gpu.as_str()].into_iter()), false),
                ("ram_speed_mhz", Arc::new(UInt32Array::from_iter([h.ram_speed_mhz])), true),
            ],
        )
    }
}
