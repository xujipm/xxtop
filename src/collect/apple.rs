//! Native Apple Silicon GPU metrics from the AGX IORegistry service.
//! The counters are private driver properties and may change between macOS
//! versions. Missing or ambiguous values are unknown, never manufactured zeros.
use crate::model::*;

fn property<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let (key, value) = line
        .trim_start_matches(|c: char| c.is_whitespace() || c == '|')
        .split_once(" = ")?;
    (key == format!("\"{name}\"")).then_some(value.trim())
}

fn counter(stats: &str, name: &str) -> Metric {
    // Exact field name; e.g. "In use system memory (driver)" is not the
    // same reading as "In use system memory".
    let body = stats.strip_prefix('{')?.strip_suffix('}')?;
    let key = format!("\"{name}\"");
    let n = body.split(',').find_map(|item| {
        let (k, v) = item.split_once('=')?;
        (k.trim() == key)
            .then(|| v.trim().parse::<u64>().ok())
            .flatten()
    })?;
    Some(n as f64)
}
fn parse_gpu(report: &str, ram_total_mib: Metric) -> Result<Device, String> {
    let values = |key| {
        report
            .lines()
            .filter_map(|line| property(line, key))
            .collect::<Vec<_>>()
    };
    let models = values("model");
    let stats = values("PerformanceStatistics");
    if models.len() != 1 || stats.len() != 1 {
        return Err("Apple GPU: missing or ambiguous IOAccelerator properties".into());
    }
    let model = models[0].trim_matches('"');
    if !model.starts_with("Apple ") {
        return Err("Apple GPU: only Apple Silicon AGX devices are supported".into());
    }
    let mut d = Device::new(Vendor::Apple, 0, None);
    d.name = model.into();
    d.memory_scope = "unified_system".into();
    d.util_pct = pct(counter(stats[0], "Device Utilization %"));
    d.vram_used_mib = counter(stats[0], "In use system memory").map(|n| n / MIB);
    d.vram_total_mib = ram_total_mib;
    d.compute_units = values("gpu-core-count")
        .first()
        .and_then(|s| s.parse().ok());
    if !d.has_data() {
        return Err("Apple GPU: no readable utilization or memory metric".into());
    }
    Ok(d)
}
fn ram_used(report: &str, total: Metric) -> Metric {
    let page = report
        .lines()
        .next()?
        .split("page size of ")
        .nth(1)?
        .split_whitespace()
        .next()?
        .parse::<u64>()
        .ok()?;
    let pages = |key: &str| {
        report.lines().find_map(|line| {
            let (k, v) = line.split_once(':')?;
            (k == key)
                .then(|| v.trim().trim_end_matches('.').parse::<u64>().ok())
                .flatten()
        })
    };
    // Physical RAM minus free and speculative pages: includes reclaimable
    // cache, not Activity Monitor's application memory or GPU allocation limit.
    let free = pages("Pages free")?.checked_add(pages("Pages speculative")?)?;
    let used = total? - (free as f64 * page as f64 / MIB);
    measured(Some(used))
}

// A client is an open AGX connection, not proof of current GPU work.
// Deduplicate multiple connections from one PID. Never infer GPU bytes from RSS.
fn clients(report: &str) -> std::collections::BTreeMap<u32, String> {
    let mut out = std::collections::BTreeMap::new();
    let mut agx = false;
    for line in report.lines() {
        if let Some((_, node)) = line.split_once("+-o ") {
            agx = node.starts_with("AGXDeviceUserClient ");
        }
        if !agx {
            continue;
        }
        if let Some((pid, name)) = property(line, "IOUserClientCreator")
            .and_then(|v| v.strip_prefix("\"pid "))
            .and_then(|v| v.strip_suffix('"'))
            .and_then(|v| v.split_once(", "))
            && let Ok(pid) = pid.parse::<u32>()
            && pid > 0
            && pid <= 4194304
            && !name.is_empty()
            && (out.len() < 4096 || out.contains_key(&pid))
        {
            out.entry(pid).or_insert_with(|| name.to_string());
        }
    }
    out
}
fn elapsed(s: &str) -> Metric {
    let (days, rest) = s.split_once('-').unwrap_or(("0", s));
    let mut seconds = days.parse::<u64>().ok()?.checked_mul(86400)?;
    let mut multiplier = 1u64;
    for part in rest.rsplit(':') {
        seconds = seconds.checked_add(part.parse::<u64>().ok()?.checked_mul(multiplier)?)?;
        multiplier = multiplier.checked_mul(60)?;
    }
    Some(seconds as f64)
}
fn ps_row(line: &str, clients: &std::collections::BTreeMap<u32, String>) -> Option<Process> {
    use std::hash::{Hash, Hasher};
    // lstart occupies five C-locale tokens. The remainder is the executable name,
    // not argv. Retain only basename and registry-reported client label.
    let mut fields = line.split_whitespace();
    let pid = fields.next()?.parse::<u32>().ok()?;
    let creator = clients.get(&pid)?;
    let ppid = fields.next()?.parse().ok()?;
    let uid = fields.next()?.parse().ok()?;
    let user = fields.next()?.to_string();
    let cpu_pct = measured(fields.next()?.parse().ok());
    let rss_mib = measured(fields.next()?.parse::<f64>().ok().map(|k| k / 1024.));
    let start = fields.by_ref().take(5).collect::<Vec<_>>();
    if start.len() != 5 {
        return None;
    }
    let elapsed_s = elapsed(fields.next()?);
    let command = fields.collect::<Vec<_>>().join(" ");
    let basename = command.rsplit('/').next()?;
    // IOUserClientCreator may truncate comm to 16 chars. Do not attribute an
    // old client to a recycled PID with a different executable.
    if !(basename.starts_with(creator.as_str()) || creator.starts_with(basename))
        || basename.is_empty()
    {
        return None;
    }
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    start.hash(&mut hash);
    let mut p = Process {
        pid,
        ppid,
        uid: Some(uid),
        user,
        cpu_pct,
        rss_mib,
        elapsed_s,
        start_ticks: hash.finish(),
        name: basename.into(),
        ..Default::default()
    };
    p.add("AP:0", None, false);
    Some(p)
}
fn swap_usage(s: &str, key: &str) -> Metric {
    let raw = s
        .split_once(&format!("{key} = "))?
        .1
        .split_whitespace()
        .next()?;
    let unit = raw.chars().last()?;
    let amount = raw.strip_suffix(unit)?;
    let unit = unit.to_string();
    let factor = match unit.as_str() {
        "K" => 1. / 1024.,
        "M" => 1.,
        "G" => 1024.,
        _ => return None,
    };
    measured(amount.parse::<f64>().ok().map(|x| x * factor))
}

// sysinfo wraps Darwin's native host_processor_info. Keep one instance for
// the lifetime of a live source so samples use counter deltas, not process CPU.
#[cfg(target_os = "macos")]
pub struct CpuSampler {
    system: Option<sysinfo::System>,
    last: Option<std::time::Instant>,
}
#[cfg(target_os = "macos")]
impl CpuSampler {
    pub fn new(enabled: bool) -> Self {
        let mut system = enabled.then(sysinfo::System::new).and_then(Result::ok);
        let last = system.as_mut().map(|s| {
            s.refresh_cpu_usage();
            std::time::Instant::now()
        });
        Self { system, last }
    }
    fn read(&mut self, budget: super::command::Budget<'_>) -> Metric {
        use std::{
            thread,
            time::{Duration, Instant},
        };
        let s = self.system.as_mut()?;
        let last = self.last?;
        // The first counter reading is not a CPU percentage. Wait only when
        // necessary, and never sleep past the shared deadline or cancellation.
        let ready = last + sysinfo::MINIMUM_CPU_UPDATE_INTERVAL;
        while Instant::now() < ready {
            if !budget.available() {
                return None;
            }
            thread::sleep(
                ready
                    .saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(5))
                    .min(budget.deadline.saturating_duration_since(Instant::now())),
            );
        }
        if !budget.available() {
            return None;
        }
        s.refresh_cpu_usage();
        self.last = Some(Instant::now());
        if s.cpus().is_empty() {
            return None;
        }
        pct(Some(f64::from(s.global_cpu_usage())))
    }
}

#[cfg(target_os = "macos")]
pub fn sample(
    o: &crate::cli::Options,
    stop: &std::sync::atomic::AtomicBool,
    cpu: &mut CpuSampler,
) -> Result<Frame, String> {
    use super::command::Budget;
    use std::{path::Path, time::Instant};
    let start = Instant::now();
    let budget = Budget {
        deadline: start + o.timeout,
        cancel: stop,
    };
    if !cfg!(target_arch = "aarch64") {
        return Err("Apple GPU live collection requires an Apple Silicon Mac".into());
    }
    let run = |file, args: &[&str]| {
        budget
            .run(Path::new(file), args)
            .map(|s| s.trim().to_owned())
            .map_err(String::from)
    };
    let mut f = Frame::new("live");
    let total = run("/usr/sbin/sysctl", &["-n", "hw.memsize"])
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .map(|n| n as f64 / MIB);
    let report = run(
        "/usr/sbin/ioreg",
        &["-r", "-c", "IOAccelerator", "-l", "-w0", "-d", "1"],
    )?;
    let gpu = parse_gpu(&report, total)?;
    f.host.name = run("/bin/hostname", &[]).unwrap_or_default();
    f.host.kernel = run("/usr/bin/uname", &["-r"]).unwrap_or_default();
    let version = run("/usr/bin/sw_vers", &["-productVersion"]).unwrap_or_default();
    f.host.os = if version.is_empty() {
        "macOS".into()
    } else {
        format!("macOS {version}")
    };
    f.host.ram_total_mib = total;
    f.host.ram_used_mib = run("/usr/bin/vm_stat", &[])
        .ok()
        .and_then(|s| ram_used(&s, total));
    let mut proc_source = if o.no_processes {
        "disabled"
    } else {
        "unavailable"
    };
    if !o.no_processes {
        // No enumeration of system process list: query only IORegistry client PIDs.
        if let Ok(client_report) = run(
            "/usr/sbin/ioreg",
            &["-r", "-c", "IOAccelerator", "-l", "-w0", "-d", "2"],
        ) {
            let ids = clients(&client_report);
            if !ids.is_empty() {
                let pid_strings = ids.keys().map(u32::to_string).collect::<Vec<_>>();
                let mut complete = true;
                for chunk in pid_strings.chunks(128) {
                    match run(
                        "/bin/ps",
                        &[
                            "-p",
                            &chunk.join(","),
                            "-o",
                            "pid=,ppid=,uid=,user=,pcpu=,rss=,lstart=,etime=,comm=",
                        ],
                    ) {
                        Ok(rows) => {
                            for row in rows.lines().filter_map(|row| ps_row(row, &ids)) {
                                f.merge_process(row);
                            }
                        }
                        Err(_) => {
                            complete = false;
                            break;
                        }
                    }
                }
                if f.processes.len() != ids.len() {
                    f.warn(format!("Apple: {} of {} observed AGX client PIDs matched current process metadata.", f.processes.len(), ids.len()));
                }
                if complete && !f.processes.is_empty() {
                    proc_source = "AGX clients (not active jobs)";
                } else {
                    f.warn("Apple: client list incomplete or process metadata inaccessible.");
                }
            }
        }
        f.warn("Apple: observed AGX clients may be idle; per-PID GPU memory/utilization unknown (RSS is host memory).");
        if o.args {
            f.warn("Apple: executable names only; argv collection not supported.");
        }
    }
    if let Ok(swap) = run("/usr/sbin/sysctl", &["-n", "vm.swapusage"]) {
        f.host.swap_total_mib = swap_usage(&swap, "total");
        f.host.swap_used_mib = swap_usage(&swap, "used");
    }
    if let Ok(load) = run("/usr/sbin/sysctl", &["-n", "vm.loadavg"]) {
        f.host.load = load
            .trim_matches(|c| c == '{' || c == '}')
            .split_whitespace()
            .filter_map(|n| n.parse::<f64>().ok())
            .take(3)
            .collect();
    }
    f.host.cpu_pct = cpu.read(budget);
    if f.host.cpu_pct.is_none() {
        f.warn("Apple: host CPU utilization unavailable or sample budget exhausted.");
    }
    f.devices.push(gpu);
    f.stacks.insert(
        Vendor::Apple,
        Stack {
            source: "IORegistry AGX".into(),
            id_space: "integrated GPU / shared RAM".into(),
            process_source: proc_source.into(),
            path: "/usr/sbin/ioreg".into(),
            ..Default::default()
        },
    );
    f.warn("Apple: GPU in-use/shared physical RAM; not dedicated VRAM or allocation limit. Host RAM includes cache.");
    f.warn("Apple: GPU temperature and power unavailable in this backend.");
    f.sample_ms = start.elapsed().as_millis() as u64;
    f.time_unix_ms = now_ms();
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;
    const SAMPLE: &str = r#"
      "model" = "Apple M6"
      "gpu-core-count" = 12
      "PerformanceStatistics" = {"In use system memory (driver)"=0,"Alloc system memory"=3290103808,"Device Utilization %"=25,"In use system memory"=1283014656}
"#;
    #[test]
    fn apple_counters_have_distinct_meaning() {
        let mut d = parse_gpu(SAMPLE, Some(16384.)).unwrap();
        d.normalize();
        assert_eq!(d.id, "AP:0");
        assert_eq!(d.util_pct, Some(25.));
        assert_eq!(d.vram_used_mib, Some(1283014656. / MIB));
        assert_eq!(d.vram_total_mib, Some(16384.));
        assert_eq!(d.compute_units, Some(12));
        assert_eq!(d.memory_scope, "unified_system");
        assert_eq!(d.power_w, None);
        assert_eq!(d.temp_c, None);
    }
    #[test]
    fn missing_and_ambiguous_are_not_zero() {
        let d = parse_gpu(
            &SAMPLE.replace("\"In use system memory\"=1283014656", "\"other\"=1"),
            None,
        )
        .unwrap();
        assert_eq!(d.vram_used_mib, None);
        assert_eq!(d.vram_total_mib, None);
        assert!(parse_gpu(&format!("{SAMPLE}{SAMPLE}"), None).is_err());
        assert!(parse_gpu(&SAMPLE.replace("Apple M6", "AMD GPU"), None).is_err());
    }
    #[test]
    fn clients_are_deduplicated_and_pid_reuse_rejected() {
        let report = r#"
  +-o AGXDeviceUserClient <class AGXDeviceUserClient>
  | "IOUserClientCreator" = "pid 42, Finder"
  +-o AGXDeviceUserClient <class AGXDeviceUserClient>
  | "IOUserClientCreator" = "pid 42, Finder"
  +-o unrelated <class Other>
  | "IOUserClientCreator" = "pid 99, NotGPU"
"#;
        // Actual registry property lines use a space before and after '='.
        let ids = clients(report);
        assert_eq!(ids.len(), 1);
        let row = ps_row(
            "42 1 501 example 3.1 10240 Wed Dec 16 20:39:32 2026 01:21 /System/Finder",
            &ids,
        )
        .unwrap();
        assert_eq!(row.rss_mib, Some(10.));
        assert_eq!(row.vram_mib, None);
        assert_eq!(row.util_pct, None);
        assert_eq!(row.allocations[0].device, "AP:0");
        assert!(
            ps_row(
                "42 1 501 example 3.1 10240 Wed Dec 16 20:39:32 2026 01:21 /System/Other",
                &ids
            )
            .is_none()
        );
    }
    #[test]
    fn host_memory_units() {
        let report = "Mach Virtual Memory Statistics: (page size of 16384 bytes)\nPages free: 128.\nPages speculative: 64.\n";
        assert_eq!(ram_used(report, Some(16384.)), Some(16381.));
        assert_eq!(ram_used("invalid", Some(16384.)), None);
        assert_eq!(
            swap_usage("total = 5.00G  used = 1024.00M", "total"),
            Some(5120.)
        );
        assert_eq!(
            swap_usage("total = 5.00G  used = 1024.00M", "used"),
            Some(1024.)
        );
    }
}
