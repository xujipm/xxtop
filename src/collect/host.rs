//! Linux host counters and enrichment only for PIDs reported by a backend
//! and their parent chains. No task enumeration.
use super::{read, read_limit};
use crate::model::*;
use std::{
    collections::{BTreeSet, HashMap},
    fs,
    os::unix::fs::MetadataExt,
    time::Instant,
};

#[derive(Default)]
pub struct HostReader {
    info: Host,
    names: HashMap<u32, String>,
    cpu: Option<(u64, u64)>,
    last: Option<Instant>,
    prev: HashMap<(u32, u64), u64>,
}
fn cpu_ticks(s: &str) -> Option<(u64, u64)> {
    let vals = s
        .lines()
        .next()?
        .strip_prefix("cpu ")?
        .split_whitespace()
        .take(8)
        .map(str::parse::<u64>)
        .collect::<Result<Vec<_>, _>>()
        .ok()?;
    Some((
        vals.iter().sum(),
        vals.get(3)? + vals.get(4).copied().unwrap_or(0),
    ))
}
fn memory(host: &mut Host, s: &str) {
    let entries: HashMap<_, _> = s
        .lines()
        .filter_map(|line| {
            let (k, v) = line.split_once(':')?;
            Some((k, v.split_whitespace().next()?.parse::<f64>().ok()? / 1024.))
        })
        .collect();
    let get = |k: &str| entries.get(k).copied();
    let usage = |total: Metric, free: Metric| total.zip(free).map(|(t, f)| (t - f).max(0.));
    host.ram_total_mib = get("MemTotal");
    host.ram_used_mib = usage(
        host.ram_total_mib,
        get("MemAvailable").or_else(|| Some(get("MemFree")? + get("Buffers")? + get("Cached")?)),
    );
    host.swap_total_mib = get("SwapTotal");
    host.swap_used_mib = usage(host.swap_total_mib, get("SwapFree"));
}
#[cfg(target_os = "linux")]
fn ticks_per_sec() -> f64 {
    rustix::param::clock_ticks_per_second() as f64
}
#[cfg(not(target_os = "linux"))]
fn ticks_per_sec() -> f64 {
    100.
}

fn stat(p: &mut Process, s: &str, uptime: Metric, hz: f64) -> Option<u64> {
    // comm may itself contain a closing parenthesis or a space.
    let (head, rest) = s.rsplit_once(')')?;
    let comm = head.split_once('(')?.1;
    let fields: Vec<_> = rest.split_whitespace().take(22).collect();
    let field = |i: usize| fields.get(i)?.parse::<u64>().ok();
    p.ppid = field(1)? as u32;
    p.start_ticks = field(19)?;
    if p.name.is_empty() || comm.len() > p.name.len() {
        p.name = clean(comm, 128)
    }
    p.state = fields.first()?.to_string();
    p.elapsed_s = uptime.map(|up| (up - p.start_ticks as f64 / hz).max(0.));
    p.rss_mib = field(21).map(|pages| pages as f64 * rustix::param::page_size() as f64 / MIB);
    field(11)?.checked_add(field(12)?)
}
impl HostReader {
    pub fn new(processes: bool) -> Self {
        let info = Host {
            name: read("/proc/sys/kernel/hostname"),
            kernel: read("/proc/sys/kernel/osrelease"),
            os: read("/etc/os-release")
                .lines()
                .find_map(|l| l.strip_prefix("PRETTY_NAME="))
                .unwrap_or("")
                .trim_matches(['"', '\''])
                .to_string(),
            ..Default::default()
        };
        let mut names = HashMap::new();
        if processes {
            for line in read_limit("/etc/passwd", 2 * 1024 * 1024).lines() {
                let mut c = line.split(':');
                if let Some(name) = c.next()
                    && let Some(uid) = c.nth(1).and_then(|s| s.parse().ok())
                {
                    names.insert(uid, name.to_owned());
                }
            }
        }
        Self {
            info,
            names,
            ..Default::default()
        }
    }
    pub fn update(&mut self, f: &mut Frame, args: bool, budget: super::command::Budget<'_>) {
        let now = Instant::now();
        f.host = self.info.clone();
        let host = &mut f.host;
        host.uptime_s = read("/proc/uptime")
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok());
        host.load = read("/proc/loadavg")
            .split_whitespace()
            .take(3)
            .filter_map(|v| v.parse().ok())
            .collect();
        memory(host, &read("/proc/meminfo"));
        let current = cpu_ticks(&read_limit("/proc/stat", 512));
        if let Some(((total, idle), (prev, prev_idle))) = current.zip(self.cpu)
            && total > prev
            && idle >= prev_idle
        {
            host.cpu_pct = pct(Some(
                (1. - (idle - prev_idle) as f64 / (total - prev) as f64) * 100.,
            ))
        }
        self.cpu = current;
        let hz = ticks_per_sec().max(1.);
        let elapsed = self.last.map(|t| now.duration_since(t).as_secs_f64());
        let mut next = HashMap::new();
        let mut seen: BTreeSet<_> = f.processes.iter().map(|p| p.pid).collect();
        let mut pending = Vec::new();
        let mut fill = |p: &mut Process, with_args: bool| {
            let path = format!("/proc/{}", p.pid);
            let s = read(format!("{path}/stat"));
            let ticks = stat(p, &s, host.uptime_s, hz)?;
            if let Some((&before, dt)) = self.prev.get(&p.key()).zip(elapsed)
                && dt > 0.
                && ticks >= before
            {
                p.cpu_pct = Some((ticks - before) as f64 * 100. / (hz * dt))
            }
            next.insert(p.key(), ticks);
            if let Ok(meta) = fs::metadata(&path) {
                p.uid = Some(meta.uid());
                p.user = self
                    .names
                    .get(&meta.uid())
                    .cloned()
                    .unwrap_or_else(|| meta.uid().to_string());
            }
            if with_args {
                p.command = read_limit(format!("{path}/cmdline"), 4096).replace('\0', " ");
            }
            Some(p.ppid)
        };
        let mut incomplete = false;
        for p in &mut f.processes {
            if !budget.available() {
                incomplete = true;
                break;
            }
            if let Some(parent) = fill(p, args)
                && parent != 0
                && seen.insert(parent)
            {
                pending.push(parent)
            }
        }
        while let Some(pid) = pending.pop() {
            if !budget.available() || f.parents.len() >= 4096 {
                incomplete = true;
                break;
            }
            let mut proc = Process {
                pid,
                ..Default::default()
            };
            if let Some(parent) = fill(&mut proc, false) {
                if parent != 0 && seen.insert(parent) {
                    pending.push(parent)
                }
                f.parents.push(proc);
            }
        }
        self.prev = next;
        self.last = Some(now);
        if incomplete {
            f.warn("partial /proc metadata: sample budget exhausted")
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stat_positions() {
        let mut p = Process::default();
        let ticks = stat(
            &mut p,
            "183 (sg) worker) S 46 0 0 0 0 0 0 0 0 0 820 110 0 0 0 0 0 0 5000 8388608 32",
            Some(101.),
            100.,
        );
        assert_eq!(
            (p.ppid, p.name.as_str(), ticks, p.elapsed_s),
            (46, "sg) worker", Some(930), Some(51.))
        );
    }
    #[test]
    fn cpu_excludes_guest() {
        assert_eq!(
            cpu_ticks("cpu  10 12 9 20 5 0 0 4 7 1\ncpu0 1"),
            Some((60, 25))
        );
    }
}
