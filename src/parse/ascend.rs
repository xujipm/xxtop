//! npu-smi info is a paired-row table. A physical card can have several chips.
use super::*;

fn used_total(s: &str) -> (Metric, Metric) {
    let pairs = rx!(r"(?i)(\d+(?:\.\d+)?|n/?a|-+)\s*/\s*(\d+(?:\.\d+)?|n/?a|-+)")
        .captures_iter(s)
        .filter_map(|cap| Some((number(&cap[1]), Some(number(&cap[2]).filter(|t| *t > 0.)?))));
    // The last valid pool is HBM on training devices. Inference cards may only report DDR.
    pairs.last().unwrap_or_default()
}

fn chip_device(
    card: u32,
    chip: u32,
    model: &str,
    health: &str,
    bus: &str,
    power_temp: &str,
    metrics: &str,
) -> Device {
    let mut d = Device::new(Vendor::Ascend, card, Some(chip));
    d.name = value(model);
    d.health = value(health);
    d.pci_bus = pci(bus);
    let mut cols = power_temp.split_whitespace();
    d.power_w = cols.next().and_then(number);
    d.temp_c = cols.next().and_then(number);
    d.util_pct = pct(metrics.split_whitespace().next().and_then(number));
    (d.vram_used_mib, d.vram_total_mib) = used_total(metrics);
    d
}

pub fn report(raw: &str, processes: bool) -> Frame {
    let mut f = Frame::new("replay");
    let mut stack = Stack {
        source: "npu-smi".into(),
        id_space: "NPU.Chip".into(),
        process_source: if processes { "unavailable" } else { "disabled" }.into(),
        ..Default::default()
    };
    let raw = strip(raw);
    let mut parent: Option<(u32, &str, &str, &str)> = None;
    let mut procs = false;
    let mut pools = vec![8, 10];
    for line in raw.lines() {
        let Some((_, body)) = line.split_once('|') else {
            continue;
        };
        let cols: Vec<_> = body
            .trim()
            .trim_end_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        let label = cols[0];
        let low = label.to_ascii_lowercase();
        if low.starts_with("npu-smi") {
            stack.tool_version = version(label);
            if let Some((_, s)) = label.split_once("Version:") {
                stack.driver = version(s)
            }
            procs = false;
            parent = None;
            continue;
        }
        if body.to_ascii_lowercase().contains("process id") || low.contains("no running process") {
            procs = true;
            if processes {
                stack.process_source = "npu-smi".into()
            }
            continue;
        }
        if low.starts_with("npu") && body.contains("Health") {
            if cols.len() >= 9 {
                pools = cols
                    .iter()
                    .enumerate()
                    .filter_map(|(idx, label)| {
                        let label = label.to_ascii_lowercase();
                        (label.contains("memory-usage") || label.contains("hbm-usage"))
                            .then_some(idx)
                    })
                    .collect()
            }
            procs = false;
            parent = None;
            continue;
        }
        if procs {
            if !processes {
                continue;
            }
            let (pair, pid, name, mem) = match cols.as_slice() {
                [pair, pid, name, mem, ..] if pair.split_whitespace().count() >= 2 => (
                    pair.split_whitespace().collect::<Vec<_>>(),
                    *pid,
                    *name,
                    *mem,
                ),
                [card, chip, pid, name, mem, ..] => (vec![*card, *chip], *pid, *name, *mem),
                _ => continue,
            };
            if let (Ok(card), Ok(chip), Some(pid)) = (
                pair[0].parse::<u32>(),
                pair[1].parse::<u32>(),
                valid_pid(pid),
            ) {
                let mut p = Process {
                    pid,
                    name: proc_name(name),
                    ..Default::default()
                };
                p.add(&format!("NP:{card}.{chip}"), number(mem), false);
                f.merge_process(p);
            }
            continue;
        }
        let mut left = label.split_whitespace();
        let Some(id) = left.next().and_then(|x| x.parse::<u32>().ok()) else {
            continue;
        };
        if cols.len() >= 9
            && let Ok(chip) = cols[1].parse::<u32>()
        {
            // A nonzero Hugepages-Usage column counts pages, never MiB.
            let m = pools
                .iter()
                .filter_map(|&i| cols.get(i).copied())
                .collect::<Vec<_>>()
                .join(" ");
            let metrics = format!("{} {m}", cols[6]);
            let power = format!("{} {}", cols[5], cols[7]);
            f.devices.push(chip_device(
                id, chip, cols[2], cols[3], cols[4], &power, &metrics,
            ));
        } else if cols.len() >= 3 {
            let second = cols[1];
            if !pci(second).is_empty()
                || (parent.is_some()
                    && !valid(second)
                    && !cols[2].contains("Temp")
                    && cols[2].contains('/'))
            {
                if let Some((card, model, health, pt)) = parent {
                    f.devices
                        .push(chip_device(card, id, model, health, second, pt, cols[2]));
                }
            } else if let Some(model) = left.next() {
                parent = Some((id, model, second, cols[2]));
            }
        }
        if f.devices.len() > 512 {
            break;
        }
    }
    f.stacks.insert(Vendor::Ascend, stack);
    f
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flat_pool_columns_and_split_process_columns() {
        let data="| NPU | Chip | Name | Health | Bus-Id | Power(W) | AICore(%) | Temp(C) | Memory-Usage(MB) | Hugepages-Usage(page) | HBM-Usage(MB) |
| 3 | 1 | 910B4 | OK | 0000:45:00.0 | 201.2 | 62 | 64 | 0 / 0 | 42 / 42 | 13872 / 32768 |
| 4 | 0 | 310P | OK | 0000:50:00.0 | 24 | 6 | 37 | 856 / 10810 | 12 / 48 | N/A |
| NPU | Chip | Process id | Process name | Process memory(MB) |
| 3 | 1 | 42250 | worker | 13056 |";
        let frame = report(data, true);
        assert_eq!(frame.devices[0].vram_used_mib, Some(13872.));
        assert_eq!(frame.devices[1].vram_total_mib, Some(10810.));
        assert_eq!(frame.processes[0].allocated("NP:3.1"), Some(13056.));
    }
}
