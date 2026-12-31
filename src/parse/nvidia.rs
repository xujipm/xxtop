use super::*;
use std::collections::BTreeMap;
pub const GPU_QUERY: &str = "--query-gpu=index,uuid,pci.bus_id,name,driver_version,utilization.gpu,memory.used,memory.total,temperature.gpu,power.draw,power.limit,clocks.current.sm,clocks.current.memory,fan.speed,vbios_version";
pub const BASIC_QUERY: &str = "--query-gpu=index,uuid,pci.bus_id,name,driver_version,utilization.gpu,memory.used,memory.total,temperature.gpu";
pub const COMPUTE_QUERY: &str = "--query-compute-apps=gpu_uuid,pid,used_gpu_memory,process_name";
pub const COMPAT_COMPUTE_QUERY: &str = "--query-compute-apps=gpu_uuid,pid,used_memory,process_name";
pub const FORMAT: &str = "--format=csv,noheader,nounits";

// nvidia-smi commonly inserts spaces after separators. CSV quote detection
// precedes field trimming, so skip that padding *outside* quoted fields.
fn csv_input(raw: &str) -> Cow<'_, str> {
    if !raw.contains('"') {
        return Cow::Borrowed(raw);
    }
    let mut s = String::with_capacity(raw.len());
    let mut quoted = false;
    let mut start = true;
    for ch in raw.chars() {
        if start && matches!(ch, ' ' | '\t') {
            continue;
        }
        if ch == '"' {
            quoted = !quoted
        }
        start = !quoted && matches!(ch, ',' | '\n' | '\r');
        s.push(ch)
    }
    Cow::Owned(s)
}
fn reader(raw: &str) -> csv::Reader<&[u8]> {
    csv::ReaderBuilder::new()
        .has_headers(false)
        .trim(csv::Trim::All)
        .flexible(true)
        .from_reader(raw.as_bytes())
}
pub fn csv_devices(raw: &str) -> Vec<Device> {
    let mut rows = Vec::new();
    let cleaned = csv_input(raw);
    for r in reader(&cleaned).records().flatten().take(1024) {
        if !(9..=15).contains(&r.len()) {
            continue;
        }
        let Ok(index) = r[0].parse::<u32>() else {
            continue;
        };
        if !r[1].starts_with("GPU-") && pci(&r[2]).is_empty() {
            continue;
        }
        let mut d = Device::new(Vendor::Nvidia, index, None);
        d.uuid = value(&r[1]);
        d.pci_bus = pci(&r[2]);
        d.name = value(&r[3]);
        d.driver_version = value(&r[4]);
        d.util_pct = pct(number(&r[5]));
        d.vram_used_mib = number(&r[6]);
        d.vram_total_mib = number(&r[7]);
        d.temp_c = number(&r[8]);
        d.power_w = r.get(9).and_then(number);
        d.power_cap_w = r.get(10).and_then(number);
        d.sclk_mhz = r.get(11).and_then(number);
        d.mclk_mhz = r.get(12).and_then(number);
        d.fan_pct = pct(r.get(13).and_then(number));
        d.vbios_version = r.get(14).map(value).unwrap_or_default();
        rows.push(d);
    }
    rows
}
pub fn jobs(raw: &str, devices: &[Device]) -> (Vec<Process>, bool) {
    let mut jobs = BTreeMap::new();
    let mut partial = false;
    let cleaned = csv_input(raw);
    for row in reader(&cleaned).records().take(8192) {
        let Ok(r) = row else {
            partial = true;
            continue;
        };
        if r.get(0).is_some_and(|s| s.starts_with("gpu_uuid")) {
            continue;
        }
        let Some(pid) = r.get(1).and_then(valid_pid) else {
            partial = true;
            continue;
        };
        let Some(dev) = devices
            .iter()
            .find(|d| !d.uuid.is_empty() && d.uuid == r[0])
        else {
            partial = true;
            continue;
        };
        let p = jobs.entry(pid).or_insert_with(|| Process {
            pid,
            name: r.get(3).map(proc_name).unwrap_or_default(),
            ..Default::default()
        });
        p.add(&dev.id, r.get(2).and_then(number), false);
    }
    (jobs.into_values().collect(), partial)
}
pub fn versions(raw: &str, s: &mut Stack) {
    for line in raw.lines() {
        let Some((k, v)) = line.split_once(':') else {
            continue;
        };
        let k = k.to_ascii_lowercase();
        if k.contains("nvidia-smi") {
            s.tool_version = version(v)
        } else if k.contains("driver") {
            s.driver = version(v)
        } else if k.contains("cuda") {
            s.cuda_max = version(v)
        }
    }
}

/// Human-readable default nvidia-smi reports are accepted for offline diagnostics.
pub fn report(raw: &str, processes: bool) -> Frame {
    let mut f = Frame::new("replay");
    let mut s = Stack {
        source: "nvidia-smi".into(),
        id_space: "index".into(),
        process_source: "unavailable".into(),
        ..Default::default()
    };
    let raw = strip(raw);
    f.devices = csv_devices(&raw);
    let mut in_processes = false;
    for line in raw.lines() {
        if let Some(c) =
            rx!(r"(?i)NVIDIA-SMI\s+([\w.-]+)\s+Driver Version:\s*([\w.-]+)").captures(line)
        {
            s.tool_version = value(&c[1]);
            s.driver = value(&c[2]);
            if let Some(cuda) = rx!(r"CUDA (?:UMD )?Version:\s*([\d.]+)").captures(line) {
                s.cuda_max = value(&cuda[1]);
            }
        }
        if line.contains("Processes:") {
            in_processes = true;
            if processes {
                s.process_source = "nvidia-smi".into()
            }
            continue;
        }
        if in_processes {
            if processes && let Some(c)=rx!(r"^\|\s*(\d+)\s+(?:(?:N/A|\d+)\s+(?:N/A|\d+)\s+)?(\d+)\s+(?:C|G|C\+G|M)\s+(.+?)\s+(\d+MiB|N/A)\s*\|").captures(line)
                && let Some(pid)=valid_pid(&c[2]){
                let mut p=Process{pid,name:proc_name(&c[3]),..Default::default()};
                p.add(&format!("NV:{}",&c[1]),number(&c[4]),false);f.merge_process(p);
            }
            continue;
        }
        let cols: Vec<_> = line.split('|').map(str::trim).collect();
        if cols.len() < 4 {
            continue;
        }
        let bus = pci(cols[2]);
        if !bus.is_empty() {
            if let Some(c) = rx!(r"^(\d+)\s+(.+?)(?:\s+(?:Off|On|TCC|WDDM))?$").captures(cols[1])
                && let Ok(id) = c[1].parse()
            {
                let mut d = Device::new(Vendor::Nvidia, id, None);
                d.pci_bus = bus;
                d.name = value(&c[2]);
                f.devices.push(d)
            }
        } else if let Some(c) = rx!(r"(\d+)\s*MiB\s*/\s*(\d+)\s*MiB").captures(cols[2])
            && let Some(d) = f.devices.last_mut()
        {
            d.vram_used_mib = number(&c[1]);
            d.vram_total_mib = number(&c[2]);
            d.util_pct = pct(cols[3].split_whitespace().next().and_then(number));
            d.fan_pct = pct(cols[1]
                .split_whitespace()
                .next()
                .filter(|v| v.ends_with('%'))
                .and_then(number));
            d.temp_c = rx!(r"(\d+)C\b")
                .captures(cols[1])
                .and_then(|c| number(&c[1]));
            if let Some(c) = rx!(r"([\d.]+)W\s*/\s*([\d.]+)W").captures(cols[1]) {
                d.power_w = number(&c[1]);
                d.power_cap_w = number(&c[2]);
            }
        }
    }
    f.stacks.insert(Vendor::Nvidia, s);
    f
}
