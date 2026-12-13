use anyhow::{Context, Result};
use std::path::Path;
use wafl_core::{Kind, LogEvent, LogParser, MemSample, SimSpeed, Table};
use wasmtime::{Engine, Instance, Module, Store};

/// Runs the parsers module (`wafl-parsers` built for wasm32-unknown-unknown). A fresh instance per call.
pub struct WasmParser {
    engine: Engine,
    module: Module,
}

impl WasmParser {
    pub fn load(path: &Path) -> Result<Self> {
        let engine = Engine::default();
        let module = Module::from_file(&engine, path)
            .with_context(|| format!("cannot load {} (build it: see README)", path.display()))?;
        Ok(Self { engine, module })
    }

    fn call(&self, kind: Kind, text: &str) -> Result<String> {
        let mut store = Store::new(&self.engine, ());
        let inst = Instance::new(&mut store, &self.module, &[])?;
        let mem = inst
            .get_memory(&mut store, "memory")
            .context("no memory export")?;
        let alloc = inst.get_typed_func::<u32, u32>(&mut store, "alloc")?;
        let parse = inst.get_typed_func::<(u32, u32, u32), u64>(&mut store, "parse")?;
        let len = u32::try_from(text.len()).context("input over 4 GiB")?;
        let ptr = alloc.call(&mut store, len)?;
        mem.write(&mut store, ptr as usize, text.as_bytes())?;
        let r = parse.call(&mut store, (kind as u32, ptr, len))?;
        let (p, n) = ((r >> 32) as usize, (r & 0xffff_ffff) as usize);
        let mut buf = vec![0; n];
        mem.read(&store, p, &mut buf)?;
        Ok(String::from_utf8(buf)?)
    }
}

impl LogParser for WasmParser {
    fn parse_memlog(&self, text: &str) -> Result<Vec<MemSample>> {
        Ok(serde_json::from_str(&self.call(Kind::MemLog, text)?)?)
    }

    fn parse_gamelog(&self, text: &str) -> Result<(Vec<SimSpeed>, Vec<LogEvent>)> {
        Ok(serde_json::from_str(&self.call(Kind::GameLog, text)?)?)
    }

    fn parse_llmc_log(&self, text: &str) -> Result<Vec<Table>> {
        // a parsers module built before this kind answers with the game-log JSON, which is not a table list: no table
        let r: Result<Result<Vec<Table>, String>, _> =
            serde_json::from_str(&self.call(Kind::LlmcLog, text)?);
        Ok(r.ok().and_then(Result::ok).unwrap_or_default())
    }

    fn parse_lua_errors(&self, text: &str) -> Result<Vec<Table>> {
        // same tolerance as parse_llmc_log for a module built before this kind
        let r: Result<Result<Vec<Table>, String>, _> =
            serde_json::from_str(&self.call(Kind::LuaErrors, text)?);
        Ok(r.ok().and_then(Result::ok).unwrap_or_default())
    }

    fn parse_log_lines(&self, text: &str) -> Result<Vec<Table>> {
        let r: Result<Result<Vec<Table>, String>, _> =
            serde_json::from_str(&self.call(Kind::LogLines, text)?);
        Ok(r.ok().and_then(Result::ok).unwrap_or_default())
    }

    fn parse_bridge_lines(&self, text: &str) -> Result<Vec<Table>> {
        let r: Result<Result<Vec<Table>, String>, _> =
            serde_json::from_str(&self.call(Kind::BridgeLines, text)?);
        Ok(r.ok().and_then(Result::ok).unwrap_or_default())
    }

    fn parse_audit(&self, xml: &str) -> Result<Vec<Table>> {
        let r: Result<Vec<Table>, String> = serde_json::from_str(&self.call(Kind::Audit, xml)?)?;
        r.map_err(anyhow::Error::msg)
    }
}
