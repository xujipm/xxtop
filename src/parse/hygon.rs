//! Parsing hy-smi. Recognize units explicitly and reject guesses about bare VRAM numbers.
use super::*;
use serde_json::Value;
use std::collections::BTreeMap;

fn key(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '%')
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
fn memory(k: &str, raw: &str) -> Metric {
    let x = raw.split('(').next()?.trim();
    let n = number(x)?;
    let label = key(x);
    let unit = if label.ends_with(|c: char| c.is_ascii_digit()) {
        k
    } else {
        &label
    };
    let m = match () {
        _ if unit.ends_with("gib") => 1024.,
        _ if unit.ends_with("mib") => 1.,
        _ if unit.ends_with("kib") => 1. / 1024.,
        _ if unit.ends_with("gb") => 1e9 / MIB,
        _ if unit.ends_with("mb") => 1e6 / MIB,
        _ if unit.ends_with("kb") => 1e3 / MIB,
        _ if unit.ends_with("bytes") || unit.ends_with("byte") || unit.ends_with('b') => 1. / MIB,
        _ => return None,
    };
    measured(Some(n * m))
}
fn mhz(s: &str) -> Metric {
    rx!(r"(?i)(\d+(?:\.\d+)?)\s*mhz")
        .captures(s)
        .and_then(|c| number(&c[1]))
        .or_else(|| number(s))
}
fn set(d: &mut Device, raw: &str, v: &str) {
    let v = v.trim();
    if !valid(v) {
        return;
    }
    let k = key(raw);
    match k.as_str() {
        "cardseries" => d.name = value(v),
        "name" | "productname" | "cardmodel" | "devicename" | "model" if d.name.is_empty() => {
            d.name = value(v)
        }
        "bus" | "pcibus" | "pcibusid" | "busid" | "bdf" | "pcibdf" | "pcibusaddress" => {
            d.pci_bus = pci(v)
        }
        "driverversion" | "hcudriverversion" | "dcudriverversion" => d.driver_version = value(v),
        "vbios" | "vbiosversion" => d.vbios_version = value(v),
        "temp"
        | "tempc"
        | "temperaturec"
        | "temperature"
        | "temperaturesensoredgec"
        | "temperatureedgec"
        | "edgetemperaturec"
        | "gputemperaturec" => d.temp_c = number(v),
        "temperaturesensorcorec" if d.temp_c.is_none() => d.temp_c = number(v),
        "temperaturesensorjunctionc" | "junctiontemperaturec" | "hotspotc" => {
            d.junction_c = number(v)
        }
        "temperaturesensormemc" | "temperaturesensormemoryc" | "memorytemperaturec" => {
            d.memory_c = number(v)
        }
        "avgpwr"
        | "power"
        | "powerw"
        | "averagepowerw"
        | "averagegraphicspackagepowerw"
        | "currentgraphicspackagepowerw"
        | "graphicspackagepowerw" => d.power_w = number(v),
        "pwrcap" | "powercapw" | "maxpowerw" | "maxgraphicspackagepowerw" | "maxpackagepowerw" => {
            d.power_cap_w = number(v)
        }
        "sclk" | "sclkmhz" | "sclkclocklevel" | "gfxclkclocklevel" | "sclkclockspeedmhz" => {
            d.sclk_mhz = mhz(v)
        }
        "mclk" | "mclkmhz" | "mclkclocklevel" | "mclkclockspeedmhz" => d.mclk_mhz = mhz(v),
        "dec%" | "decoderuse%" => d.decode_pct = pct(number(v)),
        "enc%" | "encoderuse%" => d.encode_pct = pct(number(v)),
        "fan%" | "fan" => d.fan_pct = pct(number(v)),
        "health" | "healthstatus" | "healthstate" => d.health = value(v),
        "vram%" | "vramutilization%" | "vramuse%" | "vramusage%" | "hcumemoryuse%"
        | "dcumemoryuse%" | "gpumemoryuse%" => d.vram_pct = pct(number(v)),
        "globalmemory" => d.vram_total_mib = memory(&k, v),
        "usagememory" => d.vram_used_mib = memory(&k, v),
        "physicaldevice" => d.physical_id = v.parse().ok(),
        "computeunits" => d.compute_units = v.parse().ok(),
        _ if k.ends_with("firmwareversion") => {
            d.firmware.insert(
                k.trim_end_matches("firmwareversion").to_ascii_uppercase(),
                value(v),
            );
        }
        _ if k.starts_with("vramtotalused")
            || k.starts_with("usedvram")
            || k.starts_with("vramused") =>
        {
            d.vram_used_mib = memory(&k, v)
        }
        _ if k.starts_with("vramtotal") || k.starts_with("totalvram") => {
            d.vram_total_mib = memory(&k, v)
        }
        _ if rx!(r"^(?:(?:hcu|dcu|gpu)(?:use|usage|util|utilization|busy)?%?|utilization%)$")
            .is_match(&k)
            && number(v).is_some() =>
        {
            d.util_pct = pct(number(v))
        }
        _ => {}
    }
}
type Cards = BTreeMap<u32, Device>;
fn card(ds: &mut Cards, id: u32) -> &mut Device {
    ds.entry(id)
        .or_insert_with(|| Device::new(Vendor::Hygon, id, None))
}
fn walk(v: &Value, ds: &mut Cards, s: &mut Stack, hint: Option<u32>, depth: u8) {
    if depth > 8 || ds.len() > 512 {
        return;
    }
    match v {
        Value::Array(arr) => {
            for x in arr.iter().take(1024) {
                walk(x, ds, s, hint, depth + 1)
            }
        }
        Value::Object(o) => {
            let idx = hint.or_else(|| {
                o.iter()
                    .find(|(k, _)| {
                        matches!(
                            key(k).as_str(),
                            "deviceindex" | "cardindex" | "hcuindex" | "dcuindex"
                        )
                    })
                    .and_then(|(_, v)| {
                        v.as_str()
                            .map(str::to_string)
                            .unwrap_or_else(|| v.to_string())
                            .parse::<u32>()
                            .ok()
                    })
            });
            for (k, v) in o {
                if v.is_object() || v.is_array() {
                    let hint = rx!(r"(?i)^(?:card|hcu|dcu|gpu)[ _\[-]*(\d+)\]?$")
                        .captures(k)
                        .and_then(|c| c[1].parse::<u32>().ok())
                        .or(idx);
                    walk(v, ds, s, hint, depth + 1);
                } else {
                    let t = v
                        .as_str()
                        .map(str::to_owned)
                        .unwrap_or_else(|| v.to_string());
                    if let Some(id) = idx {
                        set(card(ds, id), k, &t)
                    } else if key(k) == "driverversion" {
                        s.driver = value(&t)
                    }
                }
            }
        }
        _ => {}
    }
}
pub fn report(raw: &str, processes: bool) -> Frame {
    let raw = strip(raw);
    let mut f = Frame::new("replay");
    let mut stack = Stack {
        source: "hy-smi".into(),
        id_space: "hy-smi".into(),
        process_source: "unavailable".into(),
        ..Default::default()
    };
    let mut cards = Cards::new();
    if let Some(start) = raw
        .lines()
        .find(|l| l.trim_start().starts_with(['{', '[']) && !l.trim_start().starts_with("[WARN"))
        && let Some(offset) = raw.find(start)
        && let Some(Ok(root)) = serde_json::Deserializer::from_str(&raw[offset..])
            .into_iter::<Value>()
            .next()
    {
        walk(&root, &mut cards, &mut stack, None, 0);
    }
    let mut header = Vec::<&str>::new();
    let mut virt = None;
    for rawline in raw.lines() {
        let line = rawline.trim();
        if cards.len() > 512 {
            break;
        }
        if let Some(c) = rx!(r"(?i)^(?:HCU|DCU|GPU|card)\s*\[\s*(\d+)\s*\]\s*:?\s*([^:]+):\s*(.*)$")
            .captures(line)
        {
            if let Ok(id) = c[1].parse() {
                set(card(&mut cards, id), &c[2], &c[3])
            }
            continue;
        }
        if let Some(c) = rx!(r"(?i)^device\s+(\d+):$").captures(line) {
            virt = c[1].parse::<u32>().ok();
            stack.id_space = "virtual".into();
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            match key(k).as_str() {
                "driverversion" | "hcudriverversion" | "dcudriverversion" => {
                    stack.driver = value(v)
                }
                "hysmiversion" | "smiversion" => stack.tool_version = version(v),
                _ => {
                    if let Some(id) = virt {
                        set(card(&mut cards, id), k, v)
                    }
                }
            }
        }
        let cols: Vec<_> = line.split_whitespace().collect();
        if cols.is_empty() {
            continue;
        }
        if matches!(cols[0], "HCU" | "DCU" | "GPU") && (line.contains("Temp") || line.contains('%'))
        {
            header = cols;
            continue;
        }
        if !header.is_empty() {
            if let Ok(id) = cols[0].parse::<u32>() {
                if cols.len() == header.len() {
                    for (k, v) in header.iter().zip(cols).skip(1) {
                        set(card(&mut cards, id), k, v)
                    }
                }
            } else {
                header.clear()
            }
        }
    }
    f.devices = cards
        .into_values()
        .filter(|d| {
            d.has_data()
                || !d.pci_bus.is_empty()
                || !d.name.is_empty()
                || !d.firmware.is_empty()
                || !d.vbios_version.is_empty()
                || d.vram_total_mib.is_some()
        })
        .collect();
    if processes && let Some(rows) = jobs(&raw) {
        stack.process_source = "hy-smi".into();
        f.processes = rows
    }
    f.stacks.insert(Vendor::Hygon, stack);
    f
}

pub fn jobs(raw: &str) -> Option<Vec<Process>> {
    let mut jobs = BTreeMap::<u32, Process>::new();
    let (mut pid, mut table, mut idle) = (None, String::new(), false);
    for line in raw.lines().map(str::trim) {
        if jobs.len() > 4096 {
            break;
        }
        if rx!(r"(?i)\bno (?:running |active |kfd )?(?:processes|pids)\b").is_match(line) {
            idle = true
        }
        if let Some(c) = rx!(r"(?i)^pid\s*[:=]\s*(\d+)$").captures(line) {
            pid = valid_pid(&c[1]);
            table.clear();
            if let Some(id) = pid {
                jobs.entry(id).or_insert_with(|| Process {
                    pid: id,
                    ..Default::default()
                });
            }
            continue;
        }
        if rx!(r"(?i)^pid\s+.*\bvram\b").is_match(line) {
            pid = None;
            table = line
                .split_whitespace()
                .map(str::to_ascii_uppercase)
                .collect::<Vec<_>>()
                .join(" ");
            continue;
        }
        if let Some(job) = pid.and_then(|id| jobs.get_mut(&id))
            && let Some((rawkey, v)) = line.split_once(':')
        {
            let k = key(rawkey);
            match k.as_str() {
                "hcuindex" | "dcuindex" | "gpuindex" | "hcuindices" | "dcuindices"
                | "gpuindices" | "hcuids" | "dcuids" => {
                    for id in v
                        .split([',', '[', ']', '\'', '"', ' ', '\t'])
                        .take(512)
                        .filter_map(|m| m.parse::<u32>().ok())
                    {
                        let dev = format!("HY:{id}");
                        if !job.on(&dev) {
                            job.allocations.push(Allocation {
                                device: dev,
                                ..Default::default()
                            })
                        }
                    }
                }
                "hcu%" | "dcu%" | "gpu%" | "hcuuse%" | "dcuuse%" => {
                    job.util_pct = pct(number(v.trim_matches([' ', '[', ']', '\'', '"'])))
                }
                "processname" | "name" | "comm" => job.name = proc_name(v),
                _ if k.starts_with("vramused") || k.starts_with("vramusage") => {
                    job.vram_mib = memory(&k, v)
                }
                _ => {}
            }
        } else if !table.is_empty() {
            let cols: Vec<_> = line.split_whitespace().collect();
            if cols.len() >= 2
                && let Some(id) = valid_pid(cols[0])
            {
                let job = jobs.entry(id).or_insert_with(|| Process {
                    pid: id,
                    ..Default::default()
                });
                if table.contains("PROCESS NAME") {
                    job.name = proc_name(cols[1])
                }
                if cols.len() >= 5
                    && table.contains("SDMA")
                    && table.contains("OCCUPANCY")
                    && let Some(c) = rx!(r"(?i)VRAM\s+USED\s*\(([^)]+)\)").captures(&table)
                {
                    job.vram_mib = memory(&key(&c[1]), cols[cols.len() - 3])
                }
            }
        }
    }
    if jobs.is_empty() && !idle {
        return None;
    }
    for p in jobs.values_mut() {
        if p.allocations.is_empty() {
            p.allocations.push(Allocation {
                device: "HY:?".into(),
                ..Default::default()
            });
        } else if p.allocations.len() == 1 {
            p.allocations[0].vram_mib = p.vram_mib;
        }
    }
    Some(jobs.into_values().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn count_is_not_an_id() {
        let data = "PID\tPROCESS NAME\tGPU(s) VRAM USED (B) SDMA OCCUPANCY\n41299 python worker 3 2147483648 0 8";
        let rows = jobs(data).unwrap();
        assert_eq!(rows[0].ids(), "HY:?");
        assert_eq!(rows[0].vram_mib, Some(2048.));
        assert_eq!(rows[0].allocated("HY:?"), None);
        assert_eq!(jobs("PID: 33\n HCU Index: [-1]").unwrap()[0].ids(), "HY:?");
        assert!(jobs("permission denied").is_none());
        assert!(jobs("No KFD PIDs currently running").unwrap().is_empty());
    }
}
