//! Normalized measurements. Never invent a numeric zero for an unavailable reading.
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::{SystemTime, UNIX_EPOCH},
};

pub const SCHEMA: &str = "xxtop/v1";
pub const MIB: f64 = 1048576.0;
pub type Metric = Option<f64>;

#[derive(
    Debug,
    Default,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Serialize,
    Deserialize,
    clap::ValueEnum,
)]
#[serde(rename_all = "lowercase")]
pub enum Vendor {
    #[default]
    #[value(alias = "hy", alias = "hcu", alias = "dcu")]
    Hygon,
    #[value(alias = "huawei", alias = "np", alias = "npu")]
    Ascend,
    #[value(alias = "nv", alias = "cuda")]
    Nvidia,
    #[value(alias = "rocm")]
    Amd,
    #[value(alias = "metal", alias = "ap")]
    Apple,
}
impl Vendor {
    pub const ALL: [Self; 4] = [Self::Hygon, Self::Ascend, Self::Nvidia, Self::Amd];
    pub fn code(self) -> &'static str {
        match self {
            Self::Hygon => "HY",
            Self::Ascend => "NP",
            Self::Nvidia => "NV",
            Self::Amd => "AMD",
            Self::Apple => "AP",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Hygon => "Hygon",
            Self::Ascend => "Huawei Ascend",
            Self::Nvidia => "NVIDIA",
            Self::Amd => "AMD",
            Self::Apple => "Apple Silicon",
        }
    }
    pub fn tool(self) -> &'static str {
        match self {
            Self::Hygon => "hy-smi",
            Self::Ascend => "npu-smi",
            Self::Nvidia => "nvidia-smi",
            Self::Amd => "hwmon",
            Self::Apple => "ioreg",
        }
    }
    pub fn toolkit(self) -> &'static str {
        match self {
            Self::Hygon => "DTK",
            Self::Ascend => "CANN",
            Self::Nvidia => "CUDA",
            Self::Amd => "ROCm",
            Self::Apple => "Metal",
        }
    }
}

pub fn clean(s: &str, limit: usize) -> String {
    s.chars()
        .filter(|c| {
            !c.is_control() && !matches!(*c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect::<String>()
        .trim()
        .to_string()
}
fn clean_fields(fields: &mut [&mut String]) {
    for value in fields {
        **value = clean(value, 160);
    }
}
pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
pub fn ratio(used: Metric, total: Metric) -> Metric {
    let total = total?;
    if total > 0.0 {
        Some(used? * 100. / total).filter(|v| v.is_finite())
    } else {
        None
    }
}
pub fn pct(m: Metric) -> Metric {
    m.filter(|v| (0.0..=100.0).contains(v))
}
pub fn measured(m: Metric) -> Metric {
    m.filter(|v| v.is_finite() && *v >= 0.)
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    pub vendor: Vendor,
    pub id: String,
    pub index: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chip: Option<u32>,
    pub name: String,
    pub pci_bus: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub uuid: String,
    pub driver_version: String,
    pub vbios_version: String,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub firmware: BTreeMap<String, String>,
    pub health: String,
    pub runtime_status: String,
    pub util_pct: Metric,
    pub vram_used_mib: Metric,
    pub vram_total_mib: Metric,
    pub vram_pct: Metric,
    /// Apple GPU uses shared physical memory, not dedicated VRAM.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub memory_scope: String,
    pub temp_c: Metric,
    pub junction_c: Metric,
    pub memory_c: Metric,
    pub power_w: Metric,
    pub power_cap_w: Metric,
    pub sclk_mhz: Metric,
    pub mclk_mhz: Metric,
    pub fan_pct: Metric,
    pub encode_pct: Metric,
    pub decode_pct: Metric,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub physical_id: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub compute_units: Option<u32>,
}
impl Device {
    pub fn new(vendor: Vendor, index: u32, chip: Option<u32>) -> Self {
        let mut x = Self {
            vendor,
            index,
            chip,
            ..Default::default()
        };
        x.rekey();
        x
    }
    pub fn rekey(&mut self) {
        self.id = format!("{}:{}", self.vendor.code(), self.index);
        if let Some(c) = self.chip {
            self.id.push_str(&format!(".{c}"));
        }
    }
    pub fn identity(&self) -> String {
        format!("{}|{}|{}", self.id, self.pci_bus, self.uuid)
    }
    pub fn has_data(&self) -> bool {
        [
            self.util_pct,
            self.vram_used_mib,
            self.vram_pct,
            self.power_w,
            self.temp_c,
            self.sclk_mhz,
            self.junction_c,
        ]
        .iter()
        .any(Option::is_some)
    }
    pub fn complete(&self) -> bool {
        self.util_pct.is_some()
            && self.vram_used_mib.is_some()
            && self.vram_total_mib.is_some_and(|x| x > 0.)
            && self.temp_c.is_some()
            && self.power_w.is_some()
    }
    pub fn normalize(&mut self) {
        self.rekey();
        clean_fields(&mut [
            &mut self.name,
            &mut self.pci_bus,
            &mut self.uuid,
            &mut self.driver_version,
            &mut self.vbios_version,
            &mut self.health,
            &mut self.runtime_status,
            &mut self.memory_scope,
        ]);
        self.firmware = std::mem::take(&mut self.firmware)
            .into_iter()
            .take(64)
            .map(|(k, v)| (clean(&k, 48), clean(&v, 96)))
            .collect();
        self.util_pct = pct(self.util_pct);
        self.vram_used_mib = measured(self.vram_used_mib);
        self.vram_total_mib = measured(self.vram_total_mib).filter(|n| *n > 0.);
        self.vram_pct = pct(ratio(self.vram_used_mib, self.vram_total_mib)).or(pct(self.vram_pct));
        self.temp_c = self.temp_c.or(self.junction_c);
    }
    pub fn enrich(&mut self, m: &Self) {
        if !m.name.is_empty() {
            self.name.clone_from(&m.name)
        }
        if self.pci_bus.is_empty() {
            self.pci_bus.clone_from(&m.pci_bus)
        }
        if self.vbios_version.is_empty() {
            self.vbios_version.clone_from(&m.vbios_version)
        }
        if self.driver_version.is_empty() {
            self.driver_version.clone_from(&m.driver_version)
        }
        if self.uuid.is_empty() {
            self.uuid.clone_from(&m.uuid)
        }
        for (k, v) in &m.firmware {
            self.firmware.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Stack {
    pub source: String,
    pub id_space: String,
    pub process_source: String,
    pub driver: String,
    pub toolkit: String,
    pub tool_version: String,
    pub cuda_max: String,
    pub firmware: String,
    pub hyhal: String,
    pub path: String,
    pub toolkit_path: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Host {
    pub name: String,
    pub os: String,
    pub kernel: String,
    pub cpu_pct: Metric,
    pub ram_used_mib: Metric,
    pub ram_total_mib: Metric,
    pub swap_used_mib: Metric,
    pub swap_total_mib: Metric,
    pub load: Vec<f64>,
    pub uptime_s: Metric,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Allocation {
    pub device: String,
    pub vram_mib: Metric,
    pub has_queue: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Process {
    pub pid: u32,
    pub ppid: u32,
    pub start_ticks: u64,
    pub user: String,
    pub uid: Option<u32>,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub command: String,
    pub state: String,
    pub cpu_pct: Metric,
    pub rss_mib: Metric,
    pub elapsed_s: Metric,
    pub util_pct: Metric,
    pub vram_mib: Metric,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub all_cards_mib: Metric,
    pub allocations: Vec<Allocation>,
}
impl Process {
    pub fn key(&self) -> (u32, u64) {
        (self.pid, self.start_ticks)
    }
    pub fn label(&self) -> &str {
        if self.command.is_empty() {
            &self.name
        } else {
            &self.command
        }
    }
    pub fn ids(&self) -> String {
        self.allocations
            .iter()
            .map(|a| a.device.as_str())
            .collect::<Vec<_>>()
            .join(",")
    }
    pub fn on(&self, id: &str) -> bool {
        self.allocations.iter().any(|a| a.device == id)
    }
    pub fn allocated(&self, id: &str) -> Metric {
        self.allocations.iter().find(|a| a.device == id)?.vram_mib
    }
    pub fn add(&mut self, id: &str, mib: Metric, queued: bool) {
        if let Some(old) = self.allocations.iter_mut().find(|a| a.device == id) {
            old.has_queue |= queued;
            old.vram_mib = mib.or(old.vram_mib);
        } else {
            self.allocations.push(Allocation {
                device: id.into(),
                vram_mib: mib,
                has_queue: queued,
            });
        }
        self.vram_mib = self.allocations.iter().map(|a| a.vram_mib).sum();
    }
    pub fn limit_to(&mut self, keep: impl Fn(&Allocation) -> bool) {
        let n = self.allocations.len();
        self.allocations.retain(keep);
        if self.allocations.len() != n {
            if self.all_cards_mib.is_none() {
                self.all_cards_mib = self.vram_mib;
            }
            self.vram_mib = self.allocations.iter().map(|a| a.vram_mib).sum();
            self.util_pct = None;
        }
    }
    pub fn sanitize(&mut self, show_args: bool) {
        clean_fields(&mut [&mut self.name, &mut self.state, &mut self.user]);
        self.command = if show_args {
            clean(&self.command, 4096)
        } else {
            String::new()
        };
        self.allocations.truncate(512);
        self.util_pct = pct(self.util_pct);
        self.vram_mib = measured(self.vram_mib);
        self.all_cards_mib = measured(self.all_cards_mib);
        for a in &mut self.allocations {
            a.device = clean(&a.device, 32);
            a.vram_mib = measured(a.vram_mib);
        }
        if !self.allocations.is_empty() {
            self.vram_mib = self
                .allocations
                .iter()
                .map(|a| a.vram_mib)
                .sum::<Metric>()
                .or(self.vram_mib);
        }
    }
}
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Frame {
    pub schema: String,
    pub time_unix_ms: u64,
    pub sample_ms: u64,
    pub mode: String,
    pub host: Host,
    pub stacks: BTreeMap<Vendor, Stack>,
    pub devices: Vec<Device>,
    pub processes: Vec<Process>,
    pub parents: Vec<Process>,
    pub warnings: Vec<String>,
}
impl Frame {
    pub fn new(mode: &str) -> Self {
        Self {
            schema: SCHEMA.into(),
            time_unix_ms: now_ms(),
            mode: mode.into(),
            ..Default::default()
        }
    }
    pub fn warn(&mut self, s: impl AsRef<str>) {
        let s = clean(s.as_ref(), 240);
        if !s.is_empty() && self.warnings.len() < 32 && !self.warnings.contains(&s) {
            self.warnings.push(s);
        }
    }
    pub fn merge_process(&mut self, mut job: Process) {
        if job.pid == 0 || job.pid > 4194304 || job.allocations.is_empty() {
            return;
        }
        if let Some(old) = self.processes.iter_mut().find(|p| p.pid == job.pid) {
            let total = old.vram_mib.zip(job.vram_mib).map(|(a, b)| a + b);
            let disjoint = job.allocations.iter().all(|a| !old.on(&a.device));
            for a in job.allocations.drain(..) {
                old.add(&a.device, a.vram_mib, a.has_queue)
            }
            if disjoint {
                old.vram_mib = total;
            }
            if old.name.is_empty() {
                old.name = job.name;
            }
        } else if self.processes.len() < 4096 {
            self.processes.push(job);
        }
    }
    pub fn normalize(&mut self, show_args: bool) -> Result<(), String> {
        if self.devices.len() > 512 || self.processes.len() > 4096 || self.parents.len() > 4096 {
            return Err("snapshot exceeds device or process limits".into());
        }
        let h = &mut self.host;
        clean_fields(&mut [&mut h.name, &mut h.kernel, &mut h.os]);
        h.load.truncate(3);
        for s in self.stacks.values_mut() {
            clean_fields(&mut [
                &mut s.source,
                &mut s.id_space,
                &mut s.process_source,
                &mut s.driver,
                &mut s.toolkit,
                &mut s.tool_version,
                &mut s.cuda_max,
                &mut s.hyhal,
                &mut s.firmware,
                &mut s.path,
                &mut s.toolkit_path,
            ]);
        }
        self.devices.sort_by_key(|d| (d.vendor, d.index, d.chip));
        let mut known = BTreeSet::new();
        for d in &mut self.devices {
            d.normalize();
            if !known.insert(d.id.clone()) {
                return Err(format!("duplicate device {}", d.id));
            }
            let s = self.stacks.entry(d.vendor).or_default();
            if s.driver.is_empty() {
                s.driver.clone_from(&d.driver_version)
            }
            if d.driver_version.is_empty() {
                d.driver_version.clone_from(&s.driver)
            }
        }
        let mut pids = BTreeSet::new();
        for p in self.processes.iter_mut().chain(self.parents.iter_mut()) {
            if !(1..=4194304).contains(&p.pid) || !pids.insert(p.pid) {
                return Err(format!("invalid or duplicate PID {}", p.pid));
            }
            if p.allocations.len() > 512 {
                return Err(format!("too many allocations for PID {}", p.pid));
            }
            p.sanitize(show_args);
            p.limit_to(|a| {
                known.contains(&a.device)
                    || (a.device == "HY:?" && self.stacks.contains_key(&Vendor::Hygon))
            });
            let mut ids = BTreeSet::new();
            if p.allocations.iter().any(|a| !ids.insert(&a.device)) {
                return Err(format!("duplicate device for PID {}", p.pid));
            }
        }
        self.processes
            .retain(|p| p.pid > 0 && !p.allocations.is_empty());
        self.warnings.truncate(32);
        for warning in &mut self.warnings {
            *warning = clean(warning, 240);
        }
        Ok(())
    }
}
pub fn val(v: Metric, dec: usize) -> String {
    v.map(|n| format!("{n:.dec$}"))
        .unwrap_or_else(|| "--".into())
}
pub fn text(s: &str) -> &str {
    if s.is_empty() { "--" } else { s }
}
pub fn age(s: Metric) -> String {
    let Some(s) = s else { return "--".into() };
    let n = s as u64;
    if n >= 86400 {
        format!("{}d{:02}h", n / 86400, (n % 86400) / 3600)
    } else {
        format!("{:02}:{:02}:{:02}", n / 3600, n % 3600 / 60, n % 60)
    }
}
pub fn clock(t: u64) -> String {
    let s = t / 1000 % 86400;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

impl Frame {
    pub fn prune_parents(&mut self) {
        let mut needed: BTreeSet<_> = self
            .processes
            .iter()
            .map(|p| p.ppid)
            .filter(|p| *p > 0)
            .collect();
        let lookup: BTreeMap<_, _> = self.parents.iter().map(|p| (p.pid, p.ppid)).collect();
        let mut pending: Vec<_> = needed.iter().copied().collect();
        while let Some(next) = pending.pop() {
            if let Some(&parent) = lookup.get(&next)
                && parent != 0
                && needed.insert(parent)
            {
                pending.push(parent)
            }
        }
        self.parents.retain(|p| needed.contains(&p.pid));
    }
}
