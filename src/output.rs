//! Non-interactive formats never emit escape sequences.
use crate::model::*;
use std::fmt::Write;

pub fn versions(v: Vendor, s: &Stack) -> String {
    let mut header = format!(
        "{}  Driver {}  {} {}",
        v.code(),
        text(&s.driver),
        v.toolkit(),
        text(&s.toolkit)
    );
    if !matches!(v, Vendor::Amd | Vendor::Apple) {
        let _ = write!(header, "  {} {}", v.tool(), text(&s.tool_version));
    }
    if v == Vendor::Hygon {
        let _ = write!(header, "  HYHAL {}", text(&s.hyhal));
    }
    if v == Vendor::Nvidia {
        let _ = write!(header, "  CUDA max {}", text(&s.cuda_max));
    }
    if v == Vendor::Ascend && !s.firmware.is_empty() {
        let _ = write!(header, "  FW {}", s.firmware);
    }
    header
}
pub fn memory(d: &Device) -> String {
    format!("{}/{}", val(d.vram_used_mib, 0), val(d.vram_total_mib, 0))
}
pub fn snapshot(f: &Frame, doctor: bool, zh: bool) -> String {
    let mut out = String::new();
    let at = if f.time_unix_ms == 0 {
        "--".into()
    } else {
        clock(f.time_unix_ms)
    };
    let _ = writeln!(
        out,
        "xxtop {}  {}  {} UTC  {}  {} ms",
        env!("CARGO_PKG_VERSION"),
        text(&f.host.name),
        at,
        f.mode.to_uppercase(),
        f.sample_ms
    );
    let _ = writeln!(out, "Kernel {}  {}", text(&f.host.kernel), text(&f.host.os));
    for (v, s) in &f.stacks {
        let _ = writeln!(
            out,
            "{}  [{} / IDs {} / PID {}]",
            versions(*v, s),
            text(&s.source),
            text(&s.id_space),
            text(&s.process_source)
        );
        if doctor {
            let _ = writeln!(
                out,
                "   {}  {}={}  {}={}",
                v.name(),
                v.tool(),
                text(&s.path),
                v.toolkit(),
                text(&s.toolkit_path)
            );
        }
    }
    out.push_str("\nCARD     MODEL                  UTIL%   USED/TOTAL MiB   TEMP C  POWER W   PCI BUS        STATE\n");
    for d in &f.devices {
        let _ = writeln!(
            out,
            "{:<8} {:<22} {:>5} {:>16} {:>8} {:>8}   {:<14} {}",
            d.id,
            text(&d.name),
            val(d.util_pct, 0),
            memory(d),
            val(d.temp_c, 0),
            val(d.power_w, 1),
            text(&d.pci_bus),
            text(if d.health.is_empty() {
                &d.runtime_status
            } else {
                &d.health
            })
        );
        if doctor {
            if d.vendor == Vendor::Apple
                && let Some(cores) = d.compute_units
            {
                let _ = writeln!(out, "   GPU cores={cores}  memory_scope={}", d.memory_scope);
            }
            let _ = writeln!(
                out,
                "   driver={}  VBIOS={}  UUID={}  metrics={}  SCLK={} MHz  MCLK={} MHz",
                text(&d.driver_version),
                text(&d.vbios_version),
                text(&d.uuid),
                if d.complete() { "complete" } else { "partial" },
                val(d.sclk_mhz, 0),
                val(d.mclk_mhz, 0)
            );
            for (k, v) in &d.firmware {
                let _ = writeln!(out, "   FW {k} {v}");
            }
        }
    }
    let h = &f.host;
    let _ = writeln!(
        out,
        "\nCPU {}%   RAM {}/{} MiB   Swap {}/{} MiB   Uptime {}",
        val(h.cpu_pct, 1),
        val(h.ram_used_mib, 0),
        val(h.ram_total_mib, 0),
        val(h.swap_used_mib, 0),
        val(h.swap_total_mib, 0),
        age(h.uptime_s)
    );
    if f.devices.iter().any(|d| d.vendor == Vendor::Apple) {
        out.push_str(if zh { "\nApple GPU: 已用为驱动报告的 GPU 在用内存，总量为整机共享物理内存（非独立显存、非 GPU 可用上限）。\n" } else { "\nApple GPU: used is driver-reported GPU in-use memory; total is shared physical RAM, not dedicated VRAM or a GPU allocation limit.\n" });
    }
    if f.stacks.values().any(|s| s.process_source != "disabled") {
        out.push_str(if zh{"\n进程显存按卡列出，整卡利用率和显存包含同卡上的其他进程。\n"}else{"\nPID MiB is per card. CARD memory and utilization include all processes on that card.\n"});
        out.push_str("CARD         PID USER        PID MiB  CARD USED/TOTAL  CARD%   TEMP C  POWER W    CPU% RSS MiB     TIME COMMAND\n");
        for p in &f.processes {
            for a in &p.allocations {
                let d = f.devices.iter().find(|d| d.id == a.device);
                let _ = writeln!(
                    out,
                    "{:<8} {:>7} {:<10} {:>8} {:>16} {:>6} {:>8} {:>8} {:>7} {:>7} {:>8} {}",
                    a.device,
                    p.pid,
                    text(&p.user),
                    val(a.vram_mib, 0),
                    d.map(memory).unwrap_or_else(|| "--".into()),
                    val(d.and_then(|d| d.util_pct), 0),
                    val(d.and_then(|d| d.temp_c), 0),
                    val(d.and_then(|d| d.power_w), 1),
                    val(p.cpu_pct, 1),
                    val(p.rss_mib, 0),
                    age(p.elapsed_s),
                    text(p.label())
                );
            }
            if let Some(total) = p.all_cards_mib.or(p
                .vram_mib
                .filter(|_| p.allocations.iter().any(|a| a.vram_mib.is_none())))
            {
                let _ = writeln!(
                    out,
                    "         PID {}  all cards total {total:.0} MiB",
                    p.pid
                );
            }
        }
        if f.processes.is_empty() && f.stacks.values().any(|s| s.process_source == "unavailable") {
            out.push_str(if zh {
                "进程级 GPU 数据不可用\n"
            } else {
                "Per-process GPU data unavailable\n"
            });
        } else if f.processes.is_empty() {
            out.push_str(if zh {
                "没有可见的加速卡进程\n"
            } else {
                "No visible accelerator processes\n"
            });
        }
    }
    for w in &f.warnings {
        let _ = writeln!(out, "! {w}");
    }
    out
}
fn label(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}
pub fn prometheus(f: &Frame) -> String {
    let mut out = String::new();
    type MetricFn = fn(&Device) -> Metric;
    let fields: [(&str, &str, MetricFn); 9] = [
        (
            "utilization_percent",
            "Accelerator utilization, percent.",
            |d| d.util_pct,
        ),
        ("memory_used_bytes", "Device memory in use, bytes.", |d| {
            d.vram_used_mib.map(|n| n * MIB)
        }),
        (
            "memory_total_bytes",
            "Device memory capacity, bytes (Apple: shared system physical RAM).",
            |d| d.vram_total_mib.map(|n| n * MIB),
        ),
        (
            "temperature_celsius",
            "Device temperature, degrees Celsius.",
            |d| d.temp_c,
        ),
        ("power_watts", "Power draw, watts.", |d| d.power_w),
        ("power_limit_watts", "Configured power cap, watts.", |d| {
            d.power_cap_w
        }),
        ("clock_hertz", "Core clock, Hz.", |d| {
            d.sclk_mhz.map(|m| m * 1e6)
        }),
        ("memory_clock_hertz", "Memory clock, Hz.", |d| {
            d.mclk_mhz.map(|m| m * 1e6)
        }),
        (
            "memory_used_percent",
            "Device memory in use, percent.",
            |d| d.vram_pct,
        ),
    ];
    for (name, help, get) in fields {
        let _ = writeln!(out, "# HELP xxtop_{name} {help}\n# TYPE xxtop_{name} gauge");
        for d in &f.devices {
            if let Some(v) = get(d).filter(|x| x.is_finite()) {
                let _ = writeln!(
                    out,
                    "xxtop_{name}{{vendor=\"{}\",device=\"{}\",model=\"{}\",pci_bus=\"{}\",mode=\"{}\"}} {v}",
                    d.vendor.code(),
                    d.id,
                    label(&d.name),
                    label(&d.pci_bus),
                    label(&f.mode)
                );
            }
        }
    }
    let _ = writeln!(
        out,
        "# TYPE xxtop_sample_duration_seconds gauge\nxxtop_sample_duration_seconds {}\n# TYPE xxtop_warnings gauge\nxxtop_warnings {}",
        f.sample_ms as f64 / 1000.,
        f.warnings.len()
    );
    out
}
