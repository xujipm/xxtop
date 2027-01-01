use super::{
    command::{Budget, Failure},
    metadata, read, sysfs,
};
use crate::{
    cli::{Backend, Options},
    model::*,
    parse::{ascend, hygon, nvidia, version},
};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};

const HY_INFO: &[&str] = &[
    "--showbus",
    "--showproductname",
    "--showdriverversion",
    "--showvbios",
    "--showfwinfo",
];
const HY_QUERY: &[&[&str]] = &[
    &[
        "--showuse",
        "--showmeminfo",
        "vram",
        "--showtemp",
        "--showpower",
        "--showmaxpower",
        "--showclocks",
        "--showbus",
        "--showproductname",
        "--json",
    ],
    &[
        "--showuse",
        "--showmeminfo",
        "vram",
        "--showtemp",
        "--showpower",
        "--showmaxpower",
        "--showclocks",
        "--showbus",
        "--showproductname",
    ],
    &[
        "--showuse",
        "--showmeminfo",
        "vram",
        "--showtemp",
        "--showpower",
    ],
    &[],
];
pub struct Probe {
    vendor: Vendor,
    tool: Option<PathBuf>,
    cards: Vec<sysfs::Card>,
    guards: Vec<PathBuf>,
    stack: Stack,
    metadata: Vec<Device>,
    initialized: bool,
    variant: Option<usize>,
    compute_query: Option<&'static str>,
    failures: u32,
    retry: Option<(Instant, String)>,
    job_retry: Option<Instant>,
    partial_retry: Option<(Instant, String)>,
}
impl Probe {
    pub fn new(vendor: Vendor, tool: Option<PathBuf>, cards: Vec<sysfs::Card>) -> Self {
        Self {
            vendor,
            stack: metadata::stack(vendor, tool.as_deref()),
            guards: if tool.is_some() {
                sysfs::power_guards(vendor)
            } else {
                Vec::new()
            },
            tool,
            cards,
            metadata: Vec::new(),
            initialized: false,
            variant: None,
            compute_query: None,
            failures: 0,
            retry: None,
            job_retry: None,
            partial_retry: None,
        }
    }
    fn blocked(&self) -> bool {
        self.cards.iter().any(sysfs::Card::blocked)
            || self.guards.iter().any(|p| sysfs::inactive(&read(p)))
    }
    fn run(&self, b: Budget<'_>, args: &[&str]) -> Result<String, Failure> {
        if self.blocked() {
            return Err("skipping management query: device not active".into());
        }
        b.run(
            self.tool.as_deref().ok_or("management tool unavailable")?,
            args,
        )
    }
    pub fn sample(&mut self, o: &Options, b: Budget<'_>) -> Result<Frame, String> {
        if let Some((until, reason)) = &self.retry
            && Instant::now() < *until
        {
            return Err(reason.clone());
        }
        let result = match self.vendor {
            Vendor::Ascend => self.ascend(o, b),
            Vendor::Nvidia => self.nvidia(o, b),
            Vendor::Hygon | Vendor::Amd => self.drm(o, b),
            Vendor::Apple => Err("Apple Silicon requires macOS".into()),
        };
        match result {
            Ok(mut f) => {
                self.failures = 0;
                self.retry = None;
                if o.no_processes {
                    for s in f.stacks.values_mut() {
                        s.process_source = "disabled".into();
                    }
                }
                if f.devices
                    .iter()
                    .any(|d| !d.has_data() && !sysfs::inactive(&d.runtime_status))
                {
                    f.warn(format!(
                        "{}: missing live device metrics",
                        self.vendor.name()
                    ));
                }
                Ok(f)
            }
            Err(error) => {
                let message = format!("{}: {error}", self.vendor.name());
                self.failures = (self.failures + 1).min(6);
                self.retry = Some((
                    Instant::now() + Duration::from_secs((1u64 << self.failures).min(60)),
                    message.clone(),
                ));
                Err(message)
            }
        }
    }
    fn ascend(&mut self, o: &Options, b: Budget<'_>) -> Result<Frame, String> {
        let raw = self.run(b, &["info"])?;
        let mut f = ascend::report(&raw, !o.no_processes);
        if f.devices.is_empty() {
            return Err("npu-smi info: no recognized NPU rows".into());
        }
        let s = f.stacks.entry(self.vendor).or_default();
        if s.driver.is_empty() {
            s.driver.clone_from(&self.stack.driver)
        }
        s.path.clone_from(&self.stack.path);
        s.toolkit.clone_from(&self.stack.toolkit);
        s.toolkit_path.clone_from(&self.stack.toolkit_path);
        s.firmware.clone_from(&self.stack.firmware);
        if s.process_source == "unavailable" {
            f.warn("npu-smi: no process table")
        }
        Ok(f)
    }
    fn nvidia(&mut self, o: &Options, b: Budget<'_>) -> Result<Frame, String> {
        let mut f = Frame::new("live");
        let mut problem = "unrecognized GPU table".to_string();
        for (i, query) in [nvidia::GPU_QUERY, nvidia::BASIC_QUERY].iter().enumerate() {
            if self.variant.is_some_and(|v| v != i) {
                continue;
            }
            match self.run(b, &[query, nvidia::FORMAT]) {
                Ok(raw) => {
                    f.devices = nvidia::csv_devices(&raw);
                    if !f.devices.is_empty() {
                        self.variant = Some(i);
                        break;
                    }
                }
                Err(Failure::Stop(e)) => return Err(e),
                Err(Failure::Rejected(e)) => {
                    problem = e;
                    if !b.available() {
                        break;
                    }
                }
            }
        }
        if f.devices.is_empty() {
            self.variant = None;
            return Err(format!("nvidia-smi: {problem}"));
        }
        if !self.initialized && b.available() {
            if let Ok(raw) = self.run(b, &["--version"]) {
                nvidia::versions(&raw, &mut self.stack)
            }
            self.initialized = true;
        }
        let mut stack = self.stack.clone();
        stack.source = "nvidia-smi".into();
        stack.id_space = "index".into();
        if stack.driver.is_empty() {
            stack.driver.clone_from(&f.devices[0].driver_version)
        }
        if !o.no_processes {
            if self.job_ready()
                && let Some(raw) = self.nvidia_jobs(b)
            {
                let (jobs, partial) = nvidia::jobs(&raw, &f.devices);
                f.processes = jobs;
                if partial {
                    f.warn("NVIDIA: some compute rows have an unknown UUID or PID (e.g. MIG)")
                }
                stack.process_source = "compute-apps".into();
                self.job_retry = None;
            } else {
                self.job_failed();
                f.warn("NVIDIA: compute-apps unavailable, retry in 30s")
            }
        }
        f.stacks.insert(self.vendor, stack);
        Ok(f)
    }
    fn nvidia_jobs(&mut self, b: Budget<'_>) -> Option<String> {
        for query in [nvidia::COMPUTE_QUERY, nvidia::COMPAT_COMPUTE_QUERY] {
            if self.compute_query.is_some_and(|previous| previous != query) {
                continue;
            }
            match self.run(b, &[query, nvidia::FORMAT]) {
                Ok(raw) => {
                    self.compute_query = Some(query);
                    return Some(raw);
                }
                Err(Failure::Stop(_)) => break,
                Err(Failure::Rejected(_)) => continue,
            }
        }
        self.compute_query = None;
        None
    }
    fn job_ready(&self) -> bool {
        self.job_retry.is_none_or(|t| Instant::now() >= t)
    }
    fn job_failed(&mut self) {
        if self.job_ready() {
            self.job_retry = Some(Instant::now() + Duration::from_secs(30))
        }
    }
    fn hy_sample(&mut self, b: Budget<'_>) -> Result<Frame, String> {
        let mut err = "no recognized hy-smi metrics".to_string();
        for (i, query) in HY_QUERY.iter().enumerate() {
            if self.variant.is_some_and(|v| v != i) {
                continue;
            }
            match self.run(b, query) {
                Ok(raw) => {
                    let f = hygon::report(&raw, false);
                    if !f.devices.is_empty() && f.devices.iter().any(Device::has_data) {
                        self.variant = Some(i);
                        return Ok(f);
                    }
                }
                Err(Failure::Stop(e)) => return Err(e),
                Err(Failure::Rejected(e)) => {
                    err = e;
                    if !b.available() {
                        break;
                    }
                }
            }
        }
        self.variant = None;
        Err(err)
    }
    fn hy_metadata(&mut self, b: Budget<'_>) {
        if self.initialized || self.tool.is_none() || !b.available() {
            return;
        }
        self.initialized = true;
        for query in [HY_INFO, &["--showbus", "--showproductname"]] {
            let raw = match self.run(b, query) {
                Ok(data) => data,
                Err(Failure::Rejected(_)) => continue,
                Err(Failure::Stop(_)) => return,
            };
            let f = hygon::report(&raw, false);
            self.metadata = f.devices;
            if let Some(s) = f.stacks.get(&self.vendor)
                && !s.driver.is_empty()
            {
                self.stack.driver.clone_from(&s.driver)
            }
            if !self.metadata.is_empty() {
                break;
            }
        }
        if self.stack.driver.is_empty()
            && b.available()
            && let Ok(raw) = self.run(b, &["--showdriverversion"])
            && let Some(s) = hygon::report(&raw, false).stacks.get(&self.vendor)
        {
            self.stack.driver.clone_from(&s.driver);
        }
        if b.available()
            && let Ok(raw) = self.run(b, &["--version"])
        {
            self.stack.tool_version = version(&raw)
        }
    }
    fn drm(&mut self, o: &Options, b: Budget<'_>) -> Result<Frame, String> {
        let mut f = Frame::new("live");
        let forced = o.backend == Backend::HySmi;
        if forced && self.tool.is_none() {
            return Err("hy-smi not found".into());
        }
        let drm: Vec<_> = if forced {
            Vec::new()
        } else {
            self.cards.iter_mut().map(|c| c.sample()).collect()
        };
        let protected = self.tool.is_some() && self.blocked()
            || drm.iter().any(|d| sysfs::inactive(&d.runtime_status));
        let mut report = None;
        if protected {
            if drm.is_empty() {
                return Err("device inactive, skipping management tool".into());
            }
            f.warn(format!(
                "{}: suspended or inactive device, skipping management tool and sleeping sensors",
                self.vendor.name()
            ));
        } else if self.tool.is_some() {
            if drm.is_empty() || drm.iter().any(|d| !d.complete()) {
                if let Some((until, msg)) = &self.partial_retry
                    && Instant::now() < *until
                {
                    f.warn(msg)
                } else {
                    match self.hy_sample(b) {
                        Ok(r) => {
                            report = Some(r);
                            self.partial_retry = None;
                        }
                        Err(e) if drm.is_empty() => return Err(format!("hy-smi: {e}")),
                        Err(e) => {
                            let msg = format!("hy-smi: {e}, using partial sysfs readings");
                            f.warn(&msg);
                            self.partial_retry =
                                Some((Instant::now() + Duration::from_secs(30), msg));
                        }
                    }
                }
            }
            if self.partial_retry.is_none() {
                self.hy_metadata(b);
            }
        }
        let mut stack = self.stack.clone();
        stack.source = "sysfs".into();
        stack.id_space = "drm".into();
        let mut ids: Vec<String> = drm.iter().map(|d| d.id.clone()).collect();
        if let Some(mut tool) = report {
            stack.source = "hy-smi".into();
            let s = tool.stacks.remove(&self.vendor).unwrap_or_default();
            stack.id_space = s.id_space;
            if !s.driver.is_empty() {
                stack.driver = s.driver
            }
            if !s.tool_version.is_empty() {
                stack.tool_version = s.tool_version
            }
            f.devices = tool.devices;
            for d in &mut f.devices {
                if let Some(meta) = self.metadata.iter().find(|m| {
                    m.index == d.index
                        && (d.pci_bus.is_empty() || m.pci_bus.is_empty() || m.pci_bus == d.pci_bus)
                }) {
                    d.enrich(meta)
                }
            }
            ids.clear();
            if stack.id_space == "hy-smi"
                && let Some(indices) = sysfs::alignment(&drm, &f.devices)
            {
                for (sys, idx) in drm.iter().zip(indices) {
                    let d = f
                        .devices
                        .iter_mut()
                        .find(|d| d.index == idx)
                        .expect("matched PCI");
                    ids.push(d.id.clone());
                    fill_missing(d, sys);
                }
            }
        } else {
            f.devices = drm;
            if let Some(indices) = sysfs::alignment(&f.devices, &self.metadata) {
                stack.id_space = "hy-smi".into();
                for ((d, idx), id) in f.devices.iter_mut().zip(indices).zip(&mut ids) {
                    let m = self
                        .metadata
                        .iter()
                        .find(|d| d.index == idx)
                        .expect("matched PCI");
                    d.enrich(m);
                    d.index = idx;
                    d.rekey();
                    id.clone_from(&d.id);
                }
            } else if !self.metadata.is_empty() {
                f.warn("Hygon: PCI mapping ambiguous, keeping DRM card IDs")
            }
        }
        if f.devices.is_empty() {
            return Err("no visible devices".into());
        }
        if !o.no_processes {
            if !ids.is_empty()
                && let Some((jobs, partial)) = sysfs::processes(&self.cards, &ids, b)
            {
                stack.process_source = "KFD".into();
                f.processes = jobs;
                if partial {
                    f.warn(format!("{}: partial KFD accounting", self.vendor.name()))
                }
            } else if !protected && stack.id_space == "hy-smi" && self.tool.is_some() {
                if self.job_ready()
                    && let Ok(data) = self.run(b, &["--showpids"])
                    && let Some(jobs) = hygon::jobs(&data)
                {
                    f.processes = jobs;
                    stack.process_source = "hy-smi".into();
                    self.job_retry = None;
                } else {
                    self.job_failed();
                    f.warn("hy-smi: process accounting unavailable, retry in 30s")
                }
            } else if !protected {
                f.warn(format!(
                    "{}: KFD process accounting or PCI mapping unavailable",
                    self.vendor.name()
                ))
            }
        }
        f.stacks.insert(self.vendor, stack);
        Ok(f)
    }
}
fn fill_missing(target: &mut Device, fallback: &Device) {
    if target.name.is_empty() {
        target.name.clone_from(&fallback.name)
    }
    if target.driver_version.is_empty() {
        target.driver_version.clone_from(&fallback.driver_version)
    }
    if target.vbios_version.is_empty() {
        target.vbios_version.clone_from(&fallback.vbios_version)
    }
    target.util_pct = target.util_pct.or(fallback.util_pct);
    target.vram_used_mib = target.vram_used_mib.or(fallback.vram_used_mib);
    target.vram_total_mib = target.vram_total_mib.or(fallback.vram_total_mib);
    target.temp_c = target.temp_c.or(fallback.temp_c);
    target.junction_c = target.junction_c.or(fallback.junction_c);
    target.memory_c = target.memory_c.or(fallback.memory_c);
    target.power_w = target.power_w.or(fallback.power_w);
    target.power_cap_w = target.power_cap_w.or(fallback.power_cap_w);
    target.sclk_mhz = target.sclk_mhz.or(fallback.sclk_mhz);
    target.mclk_mhz = target.mclk_mhz.or(fallback.mclk_mhz);
}
