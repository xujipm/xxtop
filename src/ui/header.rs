use super::{canvas::*, state::*};
use crate::model::*;
use ratatui::style::Style;

fn kind(v: Vendor) -> &'static str {
    match v {
        Vendor::Hygon => "HCU",
        Vendor::Ascend => "NPU",
        Vendor::Amd | Vendor::Nvidia | Vendor::Apple => "GPU",
    }
}

pub fn navbar(c: &mut Canvas, a: &mut App) {
    let f = &a.frame;
    let base = match f.mode.as_str() {
        "demo" => "DEMO",
        "replay" => "REPLAY",
        "live" => "LIVE",
        _ => "WAIT",
    };
    let (status, color) = if a.stale.is_some() {
        (a.tr("过期", "STALE"), RED)
    } else if a.paused {
        (a.tr("已暂停", "PAUSED"), GOLD)
    } else if a.finished {
        (a.tr("回放结束", "END"), VIOLET)
    } else {
        (
            base,
            match base {
                "LIVE" => TEAL,
                "DEMO" => GOLD,
                "REPLAY" => VIOLET,
                _ => MUTED,
            },
        )
    };
    let mode = if status != base && matches!(base, "DEMO" | "REPLAY") {
        format!("{base} {status}")
    } else {
        status.to_string()
    };
    let brand = if c.w >= 69 {
        format!(" xxtop {} ", env!("CARGO_PKG_VERSION"))
    } else {
        " xxtop ".into()
    };
    c.fill(0, Style::new().bg(BAND));
    c.label(0, 0, &brand, bold(NIGHT).bg(TEAL));
    let x = width(&brand) + 2;
    c.label(x, 0, &format!("{} {mode}", c.glyph("●", "*")), bold(color));
    let x = x + width(&mode) + 5;
    let mut right = format!(
        "{}   {}s",
        if c.w >= 69 { "READ ONLY" } else { "RO" },
        a.interval.as_secs_f64()
    );
    if f.time_unix_ms > 0 && c.w >= 64 {
        right.push_str(&format!("   {} UTC", clock(f.time_unix_ms)));
    }
    let edge = c.w.saturating_sub(width(&right) + 1);
    c.label(edge, 0, &right, bold(MUTED));
    let host = text(&f.host.name);
    let space = edge.saturating_sub(x + 2);
    c.elide(x, 0, space, host, ink(WHITE));
    if let Some(stack) = f.stacks.values().next().filter(|_| f.stacks.len() == 1) {
        let data = format!("{} / {}", text(&stack.source), text(&stack.process_source));
        if space >= width(host) + width(&data) + 4 {
            c.label(x + width(host) + 4, 0, &data, ink(MUTED));
        }
    }

    let mut x = 0;
    for (i, view) in View::ALL.iter().enumerate() {
        let active = *view == a.view;
        let title = format!(" {} {} ", i + 1, view.title(a.zh));
        let style = if active {
            bold(TEAL).bg(SELECT)
        } else {
            ink(MUTED)
        };
        c.label(x, 1, &title, style);
        let end = x + width(&title);
        a.hits.push((x, end, 1, Hit::Tab(*view)));
        x = end + 1;
    }
    if f.devices.is_empty() {
        return;
    }
    let label = if f.stacks.len() == 1 {
        kind(f.devices[0].vendor)
    } else {
        a.tr("设备", "devices")
    };
    let known = f
        .stacks
        .values()
        .any(|s| !matches!(s.process_source.as_str(), "" | "disabled" | "unavailable"));
    let count = if known || !f.processes.is_empty() {
        f.processes.len().to_string()
    } else {
        "--".into()
    };
    let mut detail = format!("{} {label}  /  {count} PID", f.devices.len());
    if f.mode == "live" && c.w >= 100 {
        detail.push_str(&format!("    {} ms", f.sample_ms))
    }
    if width(&detail) + x + 1 < c.w {
        c.right(x, 1, c.w - x - 1, &detail, ink(MUTED))
    }
}

type Field<'a> = (&'a str, &'a str);

// Give the values space before adding padding. The labels share one start
// position per column, even when a field on the other line is longer.
fn grid<const N: usize>(c: &mut Canvas, y: usize, rows: &[[Field<'_>; N]]) {
    let mut labels = [0usize; N];
    let mut values = [0usize; N];
    for row in rows {
        for (i, (key, v)) in row.iter().enumerate() {
            labels[i] = labels[i].max(width(key) + 1);
            values[i] = values[i].max(width(text(v)));
        }
    }
    let room =
        c.w.saturating_sub(2 + 3 * (N - 1) + labels.iter().sum::<usize>());
    while values.iter().sum::<usize>() > room {
        let Some((_, item)) = values.iter_mut().enumerate().max_by_key(|(_, v)| **v) else {
            break;
        };
        *item -= 1;
    }
    let extra = room.saturating_sub(values.iter().sum());
    for (r, row) in rows.iter().enumerate() {
        let mut x = 1;
        for (i, (key, v)) in row.iter().enumerate() {
            if i != 0 {
                c.label(x - 2, y + r, c.glyph("│", "|"), ink(QUIET))
            }
            c.label(x, y + r, key, ink(MUTED));
            x += labels[i];
            let n = values[i] + extra / N + usize::from(i < extra % N);
            c.elide(
                x,
                y + r,
                n,
                text(v),
                bold(if v.is_empty() { MUTED } else { WHITE }),
            );
            x += 3 + n;
        }
    }
}

fn common<'a>(a: &App, mut items: impl Iterator<Item = &'a str>) -> &'a str {
    let first = items.next().unwrap_or_default();
    for next in items {
        if next != first {
            return if next.is_empty() || first.is_empty() {
                a.tr("部分缺失", "partial")
            } else {
                a.tr("不同", "mixed")
            };
        }
    }
    first
}

fn versions(c: &mut Canvas, a: &App, v: Vendor, s: &Stack, top: usize) -> usize {
    let f = &a.frame;
    let driver = common(
        a,
        f.devices.iter().map(|d| {
            if d.driver_version.is_empty() {
                s.driver.as_str()
            } else {
                &d.driver_version
            }
        }),
    );
    let vbios = common(a, f.devices.iter().map(|d| d.vbios_version.as_str()));
    let fw = if !s.firmware.is_empty() {
        s.firmware.clone()
    } else if let Some(d) = f.devices.first() {
        if f.devices.iter().any(|other| other.firmware != d.firmware) {
            a.tr("不同", "mixed").to_string()
        } else if let Some((k, v)) = d
            .firmware
            .get_key_value("SMC")
            .or_else(|| d.firmware.first_key_value())
        {
            let mut name = format!("{k} {v}");
            if d.firmware.len() > 1 {
                name.push_str(&format!(" +{}", d.firmware.len() - 1))
            }
            name
        } else {
            String::new()
        }
    } else {
        String::new()
    };
    let driver = ("Driver", driver);
    let kit = (v.toolkit(), s.toolkit.as_str());
    let tool = if matches!(v, Vendor::Amd | Vendor::Apple) {
        ("Source", s.source.as_str())
    } else {
        (v.tool(), s.tool_version.as_str())
    };
    let kernel = ("Kernel", f.host.kernel.as_str());
    let os = ("OS", f.host.os.as_str());
    let extra = match v {
        Vendor::Hygon => ("HYHAL", s.hyhal.as_str()),
        Vendor::Nvidia => ("CUDA max", s.cuda_max.as_str()),
        _ => ("IDs", s.id_space.as_str()),
    };
    let uptime = age(f.host.uptime_s);
    let bios = if vbios.is_empty() && v == Vendor::Ascend {
        ("Uptime", uptime.as_str())
    } else {
        ("VBIOS", vbios)
    };
    let firmware = if fw.is_empty() && matches!(v, Vendor::Nvidia | Vendor::Amd) {
        ("Uptime", uptime.as_str())
    } else {
        ("Firmware", fw.as_str())
    };
    let wide = [[driver, kit, tool, kernel], [os, extra, bios, firmware]];
    let needed = 11
        + (0..4)
            .map(|i| {
                width(wide[0][i].0).max(width(wide[1][i].0))
                    + 1
                    + width(text(wide[0][i].1)).max(width(text(wide[1][i].1)))
            })
            .sum::<usize>();
    if c.w >= needed || (c.w >= 98 && c.h < 18) {
        grid(c, top, &wide);
        top + 2
    } else if c.w >= 70 && c.h >= 16 {
        grid(c, top, &[[driver, kit, tool, extra]]);
        grid(c, top + 1, &[[kernel, os], [bios, firmware]]);
        top + 3
    } else {
        grid(c, top, &[[driver, kit]]);
        grid(c, top + 1, &[[tool, kernel]]);
        if c.h >= 20 {
            grid(c, top + 2, &[[os, extra], [bios, firmware]]);
            top + 4
        } else {
            top + 2
        }
    }
}

pub fn metadata(c: &mut Canvas, a: &App) -> usize {
    let f = &a.frame;
    if f.stacks.len() == 1 {
        let (&v, s) = f.stacks.first_key_value().unwrap();
        return versions(c, a, v, s, 2);
    }
    grid(
        c,
        2,
        &[[
            ("Kernel", f.host.kernel.as_str()),
            ("OS", f.host.os.as_str()),
        ]],
    );
    let mut y = 3;
    if y + f.stacks.len() + 8 > c.h {
        return y;
    }
    for (&v, s) in &f.stacks {
        c.label(1, y, v.code(), bold(vendor(v)));
        let mut x = 6;
        let extra = match v {
            Vendor::Hygon => ("HYHAL", s.hyhal.as_str()),
            Vendor::Nvidia => ("CUDA max", s.cuda_max.as_str()),
            Vendor::Ascend => ("FW", s.firmware.as_str()),
            Vendor::Amd | Vendor::Apple => ("IDs", s.id_space.as_str()),
        };
        let tool = if matches!(v, Vendor::Amd | Vendor::Apple) {
            ("Source", s.source.as_str())
        } else {
            (v.tool(), s.tool_version.as_str())
        };
        for (k, value) in [
            ("Driver", s.driver.as_str()),
            (v.toolkit(), s.toolkit.as_str()),
            tool,
            extra,
            ("PID", s.process_source.as_str()),
        ] {
            if x + width(k) + 3 > c.w {
                break;
            }
            c.label(x, y, k, ink(MUTED));
            x += width(k) + 1;
            c.elide(x, y, c.w.saturating_sub(x), text(value), bold(WHITE));
            x += width(text(value)) + 2;
        }
        y += 1
    }
    y
}
