//! Read-only DRM/hwmon and KFD. A card number is not a KFD ID or a
//! management tool index. Join only on unambiguous PCI addresses/render minors.
use super::{command::Budget, read};
use crate::{
    model::*,
    parse::{number, pci, valid_pid},
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};

const KFD: &str = "/sys/class/kfd/kfd";
fn entries(path: impl AsRef<Path>) -> impl Iterator<Item = fs::DirEntry> {
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .take(8192)
}
fn suffix(e: &fs::DirEntry, prefix: &str) -> Option<u32> {
    e.file_name().to_str()?.strip_prefix(prefix)?.parse().ok()
}
fn field<'a>(s: &'a str, key: &str) -> &'a str {
    s.lines()
        .find_map(|l| l.strip_prefix(key))
        .unwrap_or("")
        .trim()
}
fn nested(path: &Path) -> String {
    fs::read_link(path)
        .ok()
        .and_then(|p| p.file_name()?.to_str().map(str::to_string))
        .unwrap_or_default()
}
fn scaled(p: impl AsRef<Path>, scale: f64) -> Metric {
    number(&read(p)).map(|n| n / scale)
}
pub fn inactive(state: &str) -> bool {
    matches!(state, "suspended" | "suspending" | "resuming" | "error")
}
pub fn power_guards(v: Vendor) -> Vec<PathBuf> {
    // Only a matching display, 3D/compute or accelerator function can gate a
    // vendor. Ignore e.g. NVIDIA audio controllers and Huawei network devices.
    entries("/sys/bus/pci/devices")
        .filter_map(|e| {
            let p = e.path();
            let vendor = read(p.join("vendor"));
            let m = match v {
                Vendor::Nvidia => "0x10de",
                Vendor::Ascend => "0x19e5",
                Vendor::Hygon => "0x1d94",
                Vendor::Amd => "0x1002",
                Vendor::Apple => return None,
            };
            if vendor != m {
                return None;
            }
            let class = read(p.join("class"));
            if ["0x03", "0x12", "0x0b"]
                .iter()
                .any(|prefix| class.starts_with(prefix))
            {
                Some(p.join("power/runtime_status"))
            } else {
                None
            }
        })
        .collect()
}

pub struct Card {
    base: PathBuf,
    meta: Device,
    minor: Option<u32>,
    gpu: Option<u32>,
    hwmon: Option<PathBuf>,
    sensors: [Option<PathBuf>; 4],
    prepared: bool,
}
impl Card {
    pub fn blocked(&self) -> bool {
        inactive(&read(self.base.join("power/runtime_status")))
    }
    fn prepare(&mut self) {
        self.prepared = true;
        self.meta.name = read(self.base.join("product_name"));
        if self.meta.name.is_empty() {
            let model = read(self.base.join("device"));
            if !model.is_empty() {
                self.meta.name = format!("{} {model}", self.meta.vendor.name())
            }
        }
        self.meta.vbios_version = read(self.base.join("vbios_version"));
        let fw = read(self.base.join("firmware_version"));
        if !fw.is_empty() {
            self.meta.firmware.insert("FW".into(), fw);
        }
        let Some(hw) = entries(self.base.join("hwmon"))
            .filter(|e| suffix(e, "hwmon").is_some())
            .map(|e| e.path())
            .max_by_key(|p| matches!(read(p.join("name")).as_str(), "hycu" | "hydcu" | "amdgpu"))
        else {
            return;
        };
        for n in 1..=12 {
            let path = hw.join(format!("temp{n}_input"));
            if !path.exists() {
                continue;
            }
            let label = read(hw.join(format!("temp{n}_label"))).to_lowercase();
            let sensor = match label.as_str() {
                "edge" | "gpu" => 0,
                "junction" | "hotspot" | "hot spot" => 1,
                "mem" | "memory" | "hbm" => 2,
                "core" => 3,
                "" if n <= 3 => n - 1,
                _ => continue,
            };
            if self.sensors[sensor].is_none() || !label.is_empty() {
                self.sensors[sensor] = Some(path)
            }
        }
        self.hwmon = Some(hw);
    }
    pub fn sample(&mut self) -> Device {
        let state = read(self.base.join("power/runtime_status"));
        if inactive(&state) {
            return Device {
                runtime_status: state,
                ..self.meta.clone()
            };
        }
        if !self.prepared {
            self.prepare()
        }
        let mut d = self.meta.clone();
        d.runtime_status = state;
        d.util_pct = pct(scaled(self.base.join("gpu_busy_percent"), 1.));
        d.vram_used_mib = scaled(self.base.join("mem_info_vram_used"), MIB);
        d.vram_total_mib = scaled(self.base.join("mem_info_vram_total"), MIB);
        if let Some(hw) = &self.hwmon {
            let temp = |i: usize| self.sensors[i].as_ref().and_then(|p| scaled(p, 1e3));
            d.temp_c = temp(0).or_else(|| temp(3));
            d.junction_c = temp(1);
            d.memory_c = temp(2);
            d.power_w = scaled(hw.join("power1_average"), 1e6)
                .or_else(|| scaled(hw.join("power1_input"), 1e6));
            d.power_cap_w = scaled(hw.join("power1_cap"), 1e6);
            d.sclk_mhz = scaled(hw.join("freq1_input"), 1e6);
            d.mclk_mhz = scaled(hw.join("freq2_input"), 1e6);
        }
        d.normalize();
        d
    }
}
pub fn discover(v: Vendor, processes: bool) -> Vec<Card> {
    let mut cards = Vec::new();
    for entry in entries("/sys/class/drm") {
        let Some(idx) = suffix(&entry, "card") else {
            continue;
        };
        let base = entry.path().join("device");
        let uevent = read(base.join("uevent"));
        let driver = nested(&base.join("driver"));
        let driver = if driver.is_empty() {
            field(&uevent, "DRIVER=")
        } else {
            &driver
        };
        let vendor = read(base.join("vendor")).to_ascii_lowercase();
        let kind = match (vendor.as_str(), driver) {
            ("0x1d94", _) | (_, "hycu" | "hydcu") => Vendor::Hygon,
            ("0x1002", _) | (_, "amdgpu") => Vendor::Amd,
            _ => continue,
        };
        if kind != v {
            continue;
        }
        let mut d = Device::new(v, idx, None);
        d.pci_bus = pci(field(&uevent, "PCI_SLOT_NAME="));
        if d.pci_bus.is_empty() {
            d.pci_bus = pci(&nested(&base))
        }
        if matches!(driver, "hycu" | "hydcu" | "amdgpu") {
            d.driver_version = read(format!("/sys/module/{driver}/version"))
        }
        let minor = if processes {
            entries(base.join("drm")).find_map(|e| suffix(&e, "renderD"))
        } else {
            None
        };
        cards.push(Card {
            base,
            meta: d,
            minor,
            gpu: None,
            hwmon: None,
            sensors: Default::default(),
            prepared: false,
        });
        if cards.len() >= 512 {
            break;
        }
    }
    cards.sort_by_key(|c| c.meta.index);
    if processes && !cards.is_empty() {
        map_kfd(&mut cards)
    }
    cards
}
fn map_kfd(cards: &mut [Card]) {
    let mut ambiguous = BTreeSet::new();
    for n in entries(format!("{KFD}/topology/nodes")) {
        let node = n.path();
        let Ok(id) = read(node.join("gpu_id")).parse::<u32>() else {
            continue;
        };
        if id == 0 {
            continue;
        }
        let props = read(node.join("properties"));
        let prop = |k: &str| field(&props, k).parse::<u32>().ok();
        let bus = prop("domain ")
            .zip(prop("location_id "))
            .filter(|(d, l)| *d <= 65535 && *l <= 65535)
            .map(|(d, l)| format!("{d:04x}:{:02x}:{:02x}.{:x}", l >> 8, (l >> 3) & 31, l & 7));
        let minor = prop("drm_render_minor ");
        let mut matches = cards.iter_mut().filter(|c| match &bus {
            Some(b) if !c.meta.pci_bus.is_empty() => &c.meta.pci_bus == b,
            _ => minor.is_some() && minor == c.minor,
        });
        if let Some(card) = matches.next()
            && matches.next().is_none()
            && card.gpu.replace(id).is_some()
        {
            ambiguous.insert(card.meta.index);
        }
    }
    for card in cards {
        if ambiguous.contains(&card.meta.index) {
            card.gpu = None
        }
    }
}

/// Returns the corresponding tool index for every card, or nothing at all.
pub fn alignment(cards: &[Device], tool: &[Device]) -> Option<Vec<u32>> {
    if cards.is_empty() || cards.len() != tool.len() {
        return None;
    }
    let by_bus: BTreeMap<_, _> = tool
        .iter()
        .filter(|d| !d.pci_bus.is_empty())
        .map(|d| (&d.pci_bus, d.index))
        .collect();
    if by_bus.len() != cards.len() {
        return None;
    }
    let ids: Vec<_> = cards
        .iter()
        .map(|c| by_bus.get(&c.pci_bus).copied())
        .collect::<Option<_>>()?;
    (ids.iter().collect::<BTreeSet<_>>().len() == cards.len()).then_some(ids)
}

/// The order of IDs reflects the order of DRM cards, after PCI matching.
/// A positive allocation is retained between queues. Zero is valid for a queued job.
pub fn processes(
    cards: &[Card],
    ids: &[String],
    budget: Budget<'_>,
) -> Option<(Vec<Process>, bool)> {
    let map: BTreeMap<_, _> = cards
        .iter()
        .zip(ids)
        .filter_map(|(c, id)| Some((c.gpu?, id)))
        .collect();
    if map.is_empty() || map.len() != cards.len() {
        return None;
    }
    let root = fs::read_dir(format!("{KFD}/proc")).ok()?;
    let mut jobs = Vec::new();
    let mut partial = false;
    for (i, entry) in root.enumerate() {
        if i >= 4096 || !budget.available() {
            partial = true;
            break;
        }
        let Ok(entry) = entry else {
            partial = true;
            continue;
        };
        let Some(pid) = entry.file_name().to_str().and_then(valid_pid) else {
            continue;
        };
        let path = entry.path();
        let mut queued = BTreeSet::new();
        match fs::read_dir(path.join("queues")) {
            Ok(q) => {
                for (j, e) in q.flatten().enumerate() {
                    if j >= 512 || !budget.available() {
                        partial = true;
                        break;
                    }
                    if let Ok(gpu) = read(e.path().join("gpuid")).parse::<u32>() {
                        queued.insert(gpu);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => partial = true,
            _ => {}
        }
        let mut p = Process {
            pid,
            ..Default::default()
        };
        let mut found = false;
        for (gpu, id) in &map {
            if !budget.available() {
                partial = true;
                break;
            }
            let mib = scaled(path.join(format!("vram_{gpu}")), MIB);
            found |= mib.is_some();
            let active = queued.contains(gpu);
            if !active && mib.unwrap_or(0.) <= 0. {
                continue;
            }
            p.add(id, mib, active);
        }
        if !found && queued.is_empty() && path.exists() {
            partial = true
        }
        if !p.allocations.is_empty() {
            jobs.push(p)
        }
    }
    Some((jobs, partial))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_bijection() {
        let dev = |index, bus: &str| Device {
            index,
            pci_bus: bus.into(),
            ..Default::default()
        };
        let a = [dev(7, "01"), dev(3, "21")];
        let b = [dev(0, "21"), dev(1, "01")];
        assert_eq!(alignment(&a, &b), Some(vec![1, 0]));
        assert_eq!(alignment(&a, &[dev(0, "21"), dev(1, "21")]), None);
        assert_eq!(alignment(&a, &[dev(0, "21"), dev(1, "")]), None);
        assert_eq!(alignment(&a, &[dev(0, "21"), dev(0, "01")]), None);
        assert_eq!(alignment(&[dev(7, "01"), dev(3, "01")], &b), None);
    }
}
