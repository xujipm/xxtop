use crate::model::{Device, Frame, Metric, Process, Vendor};
use clap::{Parser, ValueEnum};
use std::{cmp::Ordering, path::PathBuf, time::Duration};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Backend {
    Auto,
    Sysfs,
    HySmi,
    NvidiaSmi,
    NpuSmi,
}
impl Backend {
    pub fn vendor(self) -> Option<Vendor> {
        match self {
            Self::HySmi => Some(Vendor::Hygon),
            Self::NvidiaSmi => Some(Vendor::Nvidia),
            Self::NpuSmi => Some(Vendor::Ascend),
            _ => None,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Language {
    Auto,
    Zh,
    En,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Layout {
    Auto,
    Compact,
    Full,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Sort {
    Vram,
    Util,
    Cpu,
    Rss,
    Time,
    Device,
    User,
    Pid,
}
impl Sort {
    pub const ALL: [Self; 8] = [
        Self::Vram,
        Self::Util,
        Self::Cpu,
        Self::Rss,
        Self::Time,
        Self::Device,
        Self::User,
        Self::Pid,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Vram => "VRAM",
            Self::Util => "UTIL",
            Self::Cpu => "CPU",
            Self::Rss => "RSS",
            Self::Time => "TIME",
            Self::Device => "DEVICE",
            Self::User => "USER",
            Self::Pid => "PID",
        }
    }
    pub fn cmp(self, a: &Process, b: &Process, rev: bool) -> Ordering {
        let ord = |a: Metric, b: Metric| match (a, b) {
            (Some(a), Some(b)) => {
                if rev {
                    a.total_cmp(&b)
                } else {
                    b.total_cmp(&a)
                }
            }
            (None, None) => Ordering::Equal,
            (None, _) => Ordering::Greater,
            (_, None) => Ordering::Less,
        };
        let (l, r) = if rev { (b, a) } else { (a, b) };
        match self {
            Self::Vram => ord(a.vram_mib, b.vram_mib),
            Self::Util => ord(a.util_pct, b.util_pct),
            Self::Rss => ord(a.rss_mib, b.rss_mib),
            Self::Time => ord(a.elapsed_s, b.elapsed_s),
            Self::Cpu => ord(a.cpu_pct, b.cpu_pct),
            Self::User => l.user.cmp(&r.user),
            Self::Pid => l.pid.cmp(&r.pid),
            Self::Device => l
                .allocations
                .first()
                .map(|a| &a.device)
                .cmp(&r.allocations.first().map(|a| &a.device)),
        }
        .then(a.pid.cmp(&b.pid))
    }
}
fn duration(s: &str, lo: f64) -> Result<Duration, String> {
    let value = if let Some(ms) = s.strip_suffix("ms") {
        ms.parse::<f64>().ok().map(|x| x / 1000.)
    } else {
        s.strip_suffix('s').unwrap_or(s).parse::<f64>().ok()
    };
    value
        .filter(|n| (lo..=60.).contains(n))
        .map(Duration::from_secs_f64)
        .ok_or_else(|| format!("expected {lo}s to 60s"))
}
fn interval(s: &str) -> Result<Duration, String> {
    duration(s, 1.)
}
fn deadline(s: &str) -> Result<Duration, String> {
    duration(s, 0.1)
}
fn absolute(s: &str) -> Result<PathBuf, String> {
    let p = PathBuf::from(s);
    if p.is_absolute() {
        Ok(p)
    } else {
        Err("specify an absolute path to a trusted management program".into())
    }
}
#[derive(Debug, Clone)]
pub struct Selector {
    vendor: Option<Vendor>,
    start: u32,
    end: u32,
    chip: Option<u32>,
}
impl std::str::FromStr for Selector {
    type Err = String;
    fn from_str(input: &str) -> Result<Self, String> {
        let fail = || format!("invalid device '{input}' (try HY:0,NP:1.0,NV:0-3,AMD:1,AP:0)");
        let (vendor, number) = if let Some((v, n)) = input.split_once(':') {
            (
                Some(<Vendor as ValueEnum>::from_str(v, true).map_err(|_| fail())?),
                n,
            )
        } else {
            (None, input)
        };
        let parse = |s: &str| s.parse::<u32>().map_err(|_| fail());
        let (number, chip) = if let Some((n, c)) = number.split_once('.') {
            if vendor != Some(Vendor::Ascend) || n.contains('-') {
                return Err(fail());
            }
            (n, Some(parse(c)?))
        } else {
            (number, None)
        };
        let (a, b) = number.split_once('-').unwrap_or((number, number));
        let (start, end) = (parse(a)?, parse(b)?);
        if start > end || end > 65535 {
            return Err(fail());
        }
        Ok(Self {
            vendor,
            start,
            end,
            chip,
        })
    }
}
impl Selector {
    pub fn matches(&self, d: &Device) -> bool {
        self.vendor.is_none_or(|v| v == d.vendor)
            && (self.start..=self.end).contains(&d.index)
            && self.chip.is_none_or(|c| d.chip == Some(c))
    }
}

#[derive(Parser, Clone, Debug)]
#[command(
    name = "xxtop",
    version,
    about = "Read-only accelerator monitor · Hygon / Huawei Ascend / NVIDIA / AMD / Apple Silicon",
    after_help = "Keys: 1 overview  2 history  3 tree  4 users  5 system  d devices  Enter detail\n      Space mark  v marked only  s search  p pause  ? help  q quit\nPipes default to a single snapshot. No signaling or device configuration commands."
)]
pub struct Options {
    /// Select vendors: hygon,ascend,nvidia,amd,apple (aliases: hy,huawei,np,nv,rocm,metal)
    #[arg(
        long,
        alias = "vendors",
        value_enum,
        value_delimiter = ',',
        ignore_case = true
    )]
    pub vendor: Vec<Vendor>,
    /// Force one management tool, or use only sysfs for Hygon / AMD
    #[arg(long, value_enum, default_value = "auto")]
    pub backend: Backend,
    /// Trusted hy-smi executable
    #[arg(long,alias="smi-path",value_parser=absolute)]
    pub hy_smi_path: Option<PathBuf>,
    /// Trusted npu-smi executable
    #[arg(long,value_parser=absolute)]
    pub npu_smi_path: Option<PathBuf>,
    /// Trusted nvidia-smi executable
    #[arg(long,value_parser=absolute)]
    pub nvidia_smi_path: Option<PathBuf>,
    /// Shared probe time budget per sample
    #[arg(long,default_value="5s",value_parser=deadline)]
    pub timeout: Duration,
    /// Time to wait after a sample completes (1s to 60s)
    #[arg(short='i',long,default_value="1s",value_parser=interval)]
    pub interval: Duration,
    /// Skip separate process queries, /proc/PID reads and process output
    #[arg(long)]
    pub no_processes: bool,
    /// Include command arguments. May expose private data
    #[arg(long, conflicts_with = "no_processes")]
    pub args: bool,
    /// Accepted for compatibility. All modes are read-only
    #[arg(long)]
    pub readonly: bool,
    /// Device IDs, e.g. HY:0,NP:0.1,NV:2-3,AMD:1. Bare indices select all vendors
    #[arg(short = 'd', short_alias = 'o', long, value_delimiter = ',')]
    pub devices: Vec<Selector>,
    /// Only show tasks owned by USER (name or UID)
    #[arg(short = 'u', long)]
    pub user: Option<String>,
    /// Only show these process IDs
    #[arg(long,value_delimiter=',',value_parser=clap::value_parser!(u32).range(1..=4194304))]
    pub pid: Vec<u32>,
    /// Match user, device ID, PID or command
    #[arg(long, default_value = "")]
    pub filter: String,
    /// Initial process sort column
    #[arg(long, value_enum, default_value = "vram")]
    pub sort: Sort,
    #[arg(long)]
    pub reverse: bool,
    /// Print a text snapshot and exit
    #[arg(short='1',long,conflicts_with_all=["watch","count"])]
    pub once: bool,
    /// Emit JSON, one complete frame per line
    #[arg(long,conflicts_with_all=["doctor","prometheus"])]
    pub json: bool,
    /// Emit a Prometheus text snapshot without a listener
    #[arg(long,conflicts_with_all=["doctor","watch","count"])]
    pub prometheus: bool,
    /// Show input sources, tool versions and missing data
    #[arg(long,conflicts_with_all=["watch","count"])]
    pub doctor: bool,
    /// Repeat plain text or JSON until interrupted
    #[arg(long, conflicts_with = "count")]
    pub watch: bool,
    /// Emit exactly N snapshots, or stop at the end of a replay
    #[arg(long,value_parser=clap::value_parser!(u32).range(1..))]
    pub count: Option<u32>,
    #[arg(long, value_enum, default_value = "auto")]
    pub lang: Language,
    #[arg(long, value_enum, default_value = "auto")]
    pub layout: Layout,
    /// Use ASCII borders and charts
    #[arg(long)]
    pub ascii: bool,
    /// Monochrome display (also respects NO_COLOR)
    #[arg(long)]
    pub no_color: bool,
    /// Do not capture mouse input
    #[arg(long)]
    pub no_mouse: bool,
    /// Simulated data. Use --vendor hygon for a homogeneous eight-card node
    #[arg(long, conflicts_with = "replay")]
    pub demo: bool,
    /// Replay NDJSON, hcutop v1, hy-smi, npu-smi, or nvidia-smi output
    #[arg(long)]
    pub replay: Option<PathBuf>,
    /// Print project and dependency licenses
    #[arg(long)]
    pub licenses: bool,
}
impl Options {
    pub fn demo_node(&self) -> Option<Vendor> {
        if let [v] = self.vendor.as_slice() {
            Some(*v)
        } else {
            self.backend.vendor()
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        if self
            .backend
            .vendor()
            .is_some_and(|v| self.vendor.iter().any(|x| *x != v))
        {
            return Err("the requested vendor is incompatible with this backend".into());
        }
        if self.backend == Backend::Sysfs
            && self
                .vendor
                .iter()
                .any(|v| !matches!(v, Vendor::Hygon | Vendor::Amd))
        {
            return Err("sysfs currently supports Hygon and AMD".into());
        }
        Ok(())
    }
    pub fn zh(&self) -> bool {
        match self.lang {
            Language::Zh => true,
            Language::En => false,
            Language::Auto => ["LC_ALL", "LC_MESSAGES", "LANG"]
                .iter()
                .filter_map(|k| std::env::var(k).ok())
                .find(|s| !s.is_empty())
                .is_some_and(|v| v.starts_with("zh")),
        }
    }
    pub fn allowed(&self, v: Vendor) -> bool {
        (self.vendor.is_empty() || self.vendor.contains(&v))
            && self.backend.vendor().is_none_or(|b| b == v)
            && (self.backend != Backend::Sysfs || matches!(v, Vendor::Hygon | Vendor::Amd))
            && (self.devices.is_empty()
                || self.devices.iter().any(|d| d.vendor.is_none_or(|x| x == v)))
    }
    pub fn select(&self, f: &mut Frame) -> Result<(), String> {
        f.devices.retain(|d| {
            self.allowed(d.vendor)
                && (self.devices.is_empty() || self.devices.iter().any(|s| s.matches(d)))
        });
        f.stacks
            .retain(|v, _| f.devices.iter().any(|d| d.vendor == *v));
        if f.devices.is_empty() {
            return Err(if f.warnings.is_empty() {
                "no matching devices or readable accelerator metrics".to_string()
            } else {
                f.warnings.join(" • ")
            });
        }
        if self.no_processes {
            f.processes.clear();
            f.parents.clear();
            for s in f.stacks.values_mut() {
                s.process_source = "disabled".into()
            }
        }
        let q = self.filter.to_lowercase();
        for p in &mut f.processes {
            p.limit_to(|a| {
                f.devices.iter().any(|d| d.id == a.device)
                    || (a.device == "HY:?"
                        && self.devices.is_empty()
                        && self.allowed(Vendor::Hygon))
            });
        }
        f.processes.retain(|p| {
            !p.allocations.is_empty()
                && (self.pid.is_empty() || self.pid.contains(&p.pid))
                && self
                    .user
                    .as_ref()
                    .is_none_or(|u| u == &p.user || p.uid.is_some_and(|v| v.to_string() == *u))
                && matches_search(p, &q)
        });
        if matches!(self.sort, Sort::Util | Sort::Device) {
            // Machine-readable snapshots keep one object per PID. Group a
            // multi-card PID by its busiest card, or by its first numeric ID.
            let cards: std::collections::HashMap<_, _> = f
                .devices
                .iter()
                .enumerate()
                .map(|(i, d)| (d.id.as_str(), (i, d.util_pct)))
                .collect();
            let mut rank = std::collections::HashMap::new();
            for p in &mut f.processes {
                p.allocations.sort_by_key(|a| {
                    cards
                        .get(a.device.as_str())
                        .map(|v| v.0)
                        .unwrap_or(usize::MAX)
                });
                let score = p
                    .allocations
                    .iter()
                    .filter_map(|a| {
                        let &(i, util) = cards.get(a.device.as_str())?;
                        if self.sort == Sort::Device {
                            Some(-(i as f64))
                        } else {
                            util
                        }
                    })
                    .reduce(f64::max);
                rank.insert(p.key(), score);
            }
            f.processes.sort_by(|a, b| {
                let l = rank[&a.key()];
                let r = rank[&b.key()];
                match (l, r) {
                    (Some(x), Some(y)) => {
                        if self.reverse {
                            x.total_cmp(&y)
                        } else {
                            y.total_cmp(&x)
                        }
                    }
                    _ => r.is_some().cmp(&l.is_some()),
                }
                .then(a.pid.cmp(&b.pid))
            });
        } else {
            f.processes
                .sort_by(|a, b| self.sort.cmp(a, b, self.reverse));
        }
        f.prune_parents();
        Ok(())
    }
}
pub fn matches_search(p: &Process, q: &str) -> bool {
    q.is_empty()
        || p.user.to_lowercase().contains(q)
        || p.pid.to_string().contains(q)
        || p.ids().to_lowercase().contains(q)
        || p.label().to_lowercase().contains(q)
}
