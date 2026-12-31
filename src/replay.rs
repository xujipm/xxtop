use crate::{
    model::*,
    parse::{ascend, hygon, nvidia},
};
use serde_json::{Value, json};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    path::Path,
};
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

const LIMIT: u64 = 16 * 1024 * 1024;
pub struct Replay {
    file: BufReader<File>,
    stream: Option<bool>,
    line_no: u64,
}
impl Replay {
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return Err("replay requires a regular file".into());
        }
        Ok(Self {
            file: BufReader::new(file),
            stream: None,
            line_no: 0,
        })
    }
    pub fn next(&mut self, processes: bool) -> Result<Option<Frame>, String> {
        if self.stream == Some(false) {
            return Ok(None);
        }
        let mut raw = String::new();
        loop {
            let count = (&mut self.file)
                .take(LIMIT + 1)
                .read_line(&mut raw)
                .map_err(|e| e.to_string())?;
            if count == 0 {
                return if self.stream.is_none() {
                    Err("empty replay".into())
                } else {
                    Ok(None)
                };
            }
            self.line_no += 1;
            if raw.len() as u64 > LIMIT {
                return Err("replay frame exceeds 16 MiB".into());
            }
            if !raw.trim().is_empty() {
                break;
            }
            raw.clear();
        }
        if self.stream.is_none() {
            self.stream = Some(
                raw.trim_start().starts_with('{')
                    && serde_json::from_str::<Value>(&raw).is_ok_and(|v| v.get("schema").is_some()),
            );
            if self.stream == Some(false) {
                (&mut self.file)
                    .take(LIMIT + 1 - raw.len() as u64)
                    .read_to_string(&mut raw)
                    .map_err(|e| e.to_string())?;
                if raw.len() as u64 > LIMIT {
                    return Err("replay frame exceeds 16 MiB".into());
                }
            }
        }
        parse(&raw, processes, self.stream == Some(true))
            .map(Some)
            .map_err(|e| format!("replay line {}: {e}", self.line_no))
    }
}
fn parse(raw: &str, processes: bool, require_schema: bool) -> Result<Frame, String> {
    let raw = raw.trim_start_matches('\u{feff}').trim_start();
    if raw.starts_with('{')
        && let Ok(mut data) = serde_json::from_str::<Value>(raw)
        && let Some(schema) = data["schema"].as_str()
    {
        match schema {
            SCHEMA => {}
            "hcutop/v1" => convert_hcutop(&mut data)?,
            other => return Err(format!("unsupported schema '{}'", clean(other, 64))),
        }
        let mut f: Frame =
            serde_json::from_value(data).map_err(|e| format!("invalid snapshot: {e}"))?;
        f.mode = "replay".into();
        return Ok(f);
    }
    if require_schema {
        return Err("expected a complete xxtop/v1 or hcutop/v1 record".into());
    }
    let mut f = if raw.contains("npu-smi") || raw.contains("AICore(%)") {
        ascend::report(raw, processes)
    } else if raw.contains("NVIDIA-SMI") || raw.contains("GPU-") {
        nvidia::report(raw, processes)
    } else {
        hygon::report(raw, processes)
    };
    if f.devices.is_empty() {
        return Err("unrecognized input, expected accelerator output or snapshot JSON".into());
    }
    f.time_unix_ms = 0; // No timestamp in a raw vendor report.
    Ok(f)
}
fn string(v: &Value) -> String {
    v.as_str().unwrap_or("").to_string()
}
fn convert_hcutop(data: &mut Value) -> Result<(), String> {
    data["schema"] = json!(SCHEMA);
    if let Some(t) = data["time"]
        .as_str()
        .and_then(|s| OffsetDateTime::parse(s, &Rfc3339).ok())
    {
        data["time_unix_ms"] = json!((t.unix_timestamp_nanos().max(0) / 1000000) as u64)
    }
    let sys = data["system"].take();
    let s = Stack {
        source: string(&data["source"]),
        id_space: string(&data["id_space"]),
        process_source: string(&data["process_source"]),
        driver: string(&sys["driver_version"]),
        toolkit: string(&sys["dtk_version"]),
        tool_version: string(&sys["hy_smi_version"]),
        hyhal: string(&sys["hyhal_version"]),
        ..Default::default()
    };
    data["stacks"] = json!({"hygon":s});
    if data["host"].is_null() {
        data["host"] = json!({})
    }
    if !data["host"].is_object() {
        return Err("invalid host".into());
    }
    data["host"]["kernel"] = json!(string(&sys["kernel"]));
    data["host"]["os"] = json!(string(&sys["os"]));
    for d in data["devices"]
        .as_array_mut()
        .ok_or("missing device list")?
    {
        let idx = d["id"].as_u64().ok_or("invalid hcutop card ID")?;
        d["index"] = json!(idx);
        d["id"] = json!(format!("HY:{idx}"));
        if d["firmware"].is_null() {
            d["firmware"] = json!({})
        }
    }
    for section in ["processes", "parents"] {
        if data[section].is_null() {
            data[section] = json!([])
        }
        for p in data[section].as_array_mut().ok_or("invalid process list")? {
            if !p.is_object() {
                return Err("invalid process".into());
            }
            if p["allocations"].as_array().is_none_or(|a| a.is_empty()) {
                let ids = p["devices"].as_array().cloned().unwrap_or_default();
                let single = ids.len() == 1;
                let mut alloc = Vec::new();
                for n in ids {
                    let id = n.as_u64().ok_or("invalid device number")?;
                    alloc.push(json!({"device":format!("HY:{id}"),"vram_mib":if single{p["vram_mib"].clone()}else{Value::Null}}))
                }
                if alloc.is_empty() && section == "processes" {
                    alloc.push(json!({"device":"HY:?"}))
                }
                p["allocations"] = Value::Array(alloc);
            } else if let Some(rows) = p["allocations"].as_array_mut() {
                for a in rows {
                    let id = a["device"].as_u64().ok_or("invalid allocation")?;
                    a["device"] = json!(format!("HY:{id}"));
                }
            }
        }
    }
    Ok(())
}
