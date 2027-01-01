//! Overview is one adaptive column grid. Keep the device and process numbers
//! visible even on a small console, then spend spare space on history.
use super::{canvas::*, charts, state::*, table};
use crate::{cli::Layout, model::*, output};
use ratatui::style::Style;
use std::collections::HashMap;

fn capacity(used: Metric, total: Metric) -> String {
    let gib = |m: Metric| val(m.map(|x| x / 1024.), 0);
    format!("{}/{} GiB", gib(used), gib(total))
}

fn host(c: &mut Canvas, a: &App, y: usize) {
    let h = &a.frame.host;
    let ram = capacity(h.ram_used_mib, h.ram_total_mib);
    let mut tail = String::new();
    if c.w >= 102 {
        tail = format!("SWAP {}", capacity(h.swap_used_mib, h.swap_total_mib))
    }
    if c.w >= 70 && !h.load.is_empty() {
        let n = if c.w >= 86 { 3 } else { 1 };
        let vals = h
            .load
            .iter()
            .take(n)
            .map(|x| format!("{x:.2}"))
            .collect::<Vec<_>>()
            .join(" ");
        if !tail.is_empty() {
            tail.push_str("    ")
        }
        tail.push_str(&format!("Load {vals}"));
    }
    let limit = c.w.saturating_sub(width(&tail) + 1);
    let bar = (limit.saturating_sub(20 + width(&ram)) / 2).min(48);
    c.label(1, y, "CPU", bold(SKY));
    c.bar(5, y, bar, h.cpu_pct, SKY);
    c.right(6 + bar, y, 4, &percent(h.cpu_pct), ink(WHITE));
    let x = 13 + bar;
    c.label(x, y, "RAM", bold(VIOLET));
    c.bar(
        x + 4,
        y,
        bar,
        ratio(h.ram_used_mib, h.ram_total_mib),
        VIOLET,
    );
    let x = x + 5 + bar;
    c.put(x, y, limit.saturating_sub(x), &ram, ink(WHITE));
    c.label(limit, y, &tail, ink(MUTED));
}

fn section(c: &mut Canvas, a: &App, y: usize, first: usize, slots: usize) {
    let len = a.frame.devices.len();
    let arrow = if a.card_focus {
        c.glyph("▸", ">")
    } else {
        ""
    };
    let mut title = format!("{arrow} {}", a.tr("设备", "DEVICES"));
    if slots < len {
        title.push_str(&format!("  {}-{}/{}", first + 1, first + slots, len))
    }
    c.fill(y, Style::new().bg(BAND));
    c.label(0, y, &title, bold(TEAL));
    let s = a.summary;
    let mut avg = format!("Avg {}", percent(s.point.util));
    if s.active_readings > 0 && s.active_readings < len {
        avg.push_str(&format!(" ({}/{len})", s.active_readings))
    }
    let label = if a.frame.devices.iter().all(|d| d.vendor == Vendor::Apple) {
        "GPU RAM"
    } else {
        "VRAM"
    };
    let mem = format!("{label} {}", capacity(s.used, s.total));
    let power = match s.point.power {
        Some(w) if w >= 1000. => format!("{:.2} kW", w / 1000.),
        m => unit(m, " W"),
    };
    let temp = format!("Peak {}", unit(s.point.temp, "C"));
    let mut right = String::new();
    for field in [avg, mem, power, temp] {
        let gap = if right.is_empty() {
            ""
        } else if c.w >= 90 {
            "   "
        } else {
            "  "
        };
        if width(&title) + width(&right) + width(&field) + gap.len() + 3 <= c.w {
            right.push_str(gap);
            right.push_str(&field);
        }
    }
    c.right(0, y, c.w - 1, &right, ink(WHITE));
}

#[derive(Clone, Copy)]
struct Column {
    x: usize,
    w: usize,
}
impl Column {
    fn left(self, c: &mut Canvas, y: usize, s: &str, style: Ink) {
        c.elide(self.x, y, self.w, s, style)
    }
    fn right(self, c: &mut Canvas, y: usize, s: &str, style: Ink) {
        c.right(self.x, y, self.w, s, style)
    }
    fn meter(self, c: &mut Canvas, y: usize, m: Metric, color: ratatui::style::Color) {
        c.bar(self.x, y, self.w.saturating_sub(5), m, color);
        self.right(
            c,
            y,
            &percent(m),
            bold(if m.is_some() { color } else { MUTED }),
        );
    }
}
struct DeviceLayout {
    id: Column,
    model: Column,
    util: Column,
    spark: Column,
    mem: Column,
    mib: Column,
    temp: Column,
    power: Column,
    clock: Column,
    pids: Column,
    bus: Column,
    health: Column,
}

impl DeviceLayout {
    fn new(a: &App, w: usize) -> Self {
        let ds = &a.frame.devices;
        let rich = a.layout != Layout::Compact;
        let id = ds
            .iter()
            .map(|d| width(&d.id))
            .max()
            .unwrap_or(4)
            .clamp(4, 12);
        let model = ds.iter().map(|d| width(&d.name)).max().unwrap_or(8).clamp(
            if w >= 110 { 9 } else { 6 },
            match w {
                ..=66 => 8,
                67..=84 => 17,
                85..=104 => 21,
                105..=151 => 26,
                _ => 36,
            },
        );
        let mib = ds
            .iter()
            .map(|d| width(&output::memory(d)))
            .max()
            .unwrap_or(11)
            .clamp(11, 15);
        let power = if w >= 87 && rich && ds.iter().any(|d| d.power_cap_w.is_some()) {
            9
        } else {
            5
        };
        let clock = if rich && ds.iter().any(|d| d.sclk_mhz.is_some()) && w >= 112 {
            if w >= 148 && ds.iter().any(|d| d.mclk_mhz.is_some()) {
                10
            } else {
                5
            }
        } else {
            0
        };
        let pids = if w >= 94 { 4 } else { 0 };
        let bus = if w >= 161 && rich { 13 } else { 0 };
        let health = if w >= 184 && rich && ds.iter().any(|d| !d.health.is_empty()) {
            9
        } else {
            0
        };
        let spark = if w >= 99 && rich {
            (w / 8).clamp(10, 32)
        } else {
            0
        };
        let fixed = [id, spark, mib, 4, power, clock, pids, bus, health]
            .into_iter()
            .filter(|v| *v > 0)
            .map(|v| v + 1)
            .sum::<usize>();
        let gap = if w >= 139 { 2 } else { 1 };
        let pad = (gap - 1) * (3 + usize::from(spark > 0));
        let space = w.saturating_sub(1 + fixed + 3 + pad);
        let model = model.min(space.saturating_sub(10).max(5));
        let room = space.saturating_sub(model);
        let meter = (room / 2).max(4);
        let mut pos = 1;
        let mut col = |w: usize, space: usize| {
            let x = pos;
            if w > 0 {
                pos += w + space
            }
            Column { x, w }
        };
        Self {
            id: col(id, gap),
            model: col(model, gap),
            util: col(meter, 1),
            spark: col(spark, gap),
            mem: col(meter, gap),
            mib: col(mib, 1),
            temp: col(4, 1),
            power: col(power, 1),
            clock: col(clock, 1),
            pids: col(pids, 1),
            bus: col(bus, 1),
            health: col(health, 1),
        }
    }
    fn headings(&self, c: &mut Canvas, a: &App, y: usize) {
        let kind = if a.frame.stacks.len() == 1 {
            match a.frame.devices[0].vendor {
                Vendor::Hygon => "HCU",
                Vendor::Ascend => "NPU",
                _ => "GPU",
            }
        } else {
            "UTIL"
        };
        let apple = a.frame.devices.iter().all(|d| d.vendor == Vendor::Apple);
        for (col, title) in [
            (self.id, "ID"),
            (self.model, "MODEL"),
            (self.util, kind),
            (self.spark, "HISTORY"),
            (self.mem, if apple { "SHARED" } else { "VRAM" }),
            (self.bus, "PCI BUS"),
            (self.health, "HEALTH"),
        ] {
            col.left(c, y, title, ink(MUTED))
        }
        for (col, title) in [
            (self.mib, if apple { "GPU RAM MiB" } else { "VRAM MiB" }),
            (self.temp, "TEMP"),
            (self.power, if self.power.w > 5 { "W/CAP" } else { "W" }),
            (
                self.clock,
                if self.clock.w > 5 {
                    "S/MCLK MHz"
                } else {
                    "MHz"
                },
            ),
            (self.pids, "PIDS"),
        ] {
            col.right(c, y, title, ink(MUTED))
        }
    }
    fn row(&self, c: &mut Canvas, a: &App, y: usize, i: usize, pids: usize) {
        let d = &a.frame.devices[i];
        let related = a
            .row()
            .is_some_and(|r| !r.parent && r.process(&a.frame).on(&d.id));
        let selected = i == a.card_index() && (a.card_focus || related);
        if selected {
            if a.card_focus {
                c.fill(y, Style::new().bg(SELECT))
            }
            c.label(0, y, c.glyph("▸", ">"), bold(TEAL))
        } else if related && !a.card_focus {
            c.label(0, y, "+", bold(SKY))
        }
        self.id.left(c, y, &d.id, bold(vendor(d.vendor)));
        self.model.left(
            c,
            y,
            model_name(d, self.model.w),
            if selected { bold(WHITE) } else { ink(WHITE) },
        );
        self.util.meter(c, y, d.util_pct, TEAL);
        if self.spark.w > 0
            && let Some(trace) = a.history.get(&d.identity())
        {
            c.spark(
                self.spark.x,
                y,
                self.spark.w,
                trace
                    .iter()
                    .skip(trace.len().saturating_sub(self.spark.w))
                    .map(|p| p.util),
                100.,
                TEAL,
            )
        }
        self.mem.meter(c, y, d.vram_pct, memory_color(d.vram_pct));
        self.mib.right(c, y, &output::memory(d), ink(WHITE));
        self.temp
            .right(c, y, &unit(d.temp_c, "C"), ink(temp(d.temp_c)));
        let mut power = val(d.power_w, 0);
        if self.power.w > 5 {
            power.push_str(&format!("/{}", val(d.power_cap_w, 0)))
        }
        self.power.right(c, y, &power, ink(WHITE));
        if self.clock.w != 0 {
            let mut freq = val(d.sclk_mhz, 0);
            if self.clock.w > 5 {
                freq.push_str(&format!("/{}", val(d.mclk_mhz, 0)))
            }
            self.clock.right(c, y, &freq, ink(MUTED));
        }
        let known =
            a.frame.stacks.get(&d.vendor).is_some_and(|s| {
                !matches!(s.process_source.as_str(), "" | "disabled" | "unavailable")
            });
        let number = if known || pids > 0 {
            pids.to_string()
        } else {
            "--".into()
        };
        self.pids.right(c, y, &number, ink(MUTED));
        self.bus.left(c, y, text(&d.pci_bus), ink(MUTED));
        let ok = matches!(
            d.health.to_ascii_lowercase().as_str(),
            "ok" | "good" | "healthy" | "normal" | ""
        );
        self.health
            .left(c, y, text(&d.health), ink(if ok { MUTED } else { GOLD }));
    }
}

fn extra_line(c: &mut Canvas, d: &Device, y: usize, x: usize) {
    let mut fields = Vec::new();
    if !d.pci_bus.is_empty() {
        fields.push(format!("PCI {}", d.pci_bus))
    }
    for (name, value, unit_name) in [
        ("Junction", d.junction_c, "C"),
        ("Memory", d.memory_c, "C"),
        ("MCLK", d.mclk_mhz, " MHz"),
        ("Fan", d.fan_pct, "%"),
        ("Enc", d.encode_pct, "%"),
        ("Dec", d.decode_pct, "%"),
    ] {
        if value.is_some() {
            fields.push(format!("{name} {}", unit(value, unit_name)))
        }
    }
    for (name, value) in [
        ("VBIOS", &d.vbios_version),
        ("Driver", &d.driver_version),
        ("State", &d.runtime_status),
        ("UUID", &d.uuid),
    ] {
        if !value.is_empty() {
            fields.push(format!("{name} {value}"))
        }
    }
    if let Some(chip) = d.physical_id {
        fields.push(format!("Physical {chip}"))
    }
    if let Some(cu) = d.compute_units {
        fields.push(format!("{cu} CU"))
    }
    c.elide(x, y, c.w, &fields.join("   "), ink(MUTED))
}

fn devices(c: &mut Canvas, a: &mut App, y: usize, slots: usize, expanded: bool) {
    let layout = DeviceLayout::new(a, c.w);
    let first = window(a.card_index(), slots, a.frame.devices.len());
    a.card_page = slots;
    section(c, a, y, first, slots);
    layout.headings(c, a, y + 1);
    let mut counts = HashMap::new();
    for p in &a.frame.processes {
        for alloc in &p.allocations {
            *counts.entry(alloc.device.as_str()).or_insert(0) += 1;
        }
    }
    for (j, i) in (first..first + slots).enumerate() {
        let count = counts
            .get(a.frame.devices[i].id.as_str())
            .copied()
            .unwrap_or_default();
        let row = y + 2 + j * (1 + usize::from(expanded));
        layout.row(c, a, row, i, count);
        a.hits.push((0, c.w, row, Hit::Device(i)));
        if expanded {
            extra_line(c, &a.frame.devices[i], row + 1, layout.model.x);
            a.hits.push((0, c.w, row + 1, Hit::Device(i)))
        }
    }
}

pub fn overview(c: &mut Canvas, a: &mut App, mut top: usize, end: usize) {
    if c.h >= 16 && end.saturating_sub(top) >= 7 {
        host(c, a, top);
        top += 1;
    }
    if a.view == View::Tree {
        table::process_table(c, a, top, end);
        return;
    }
    let disabled = !a.frame.stacks.is_empty()
        && a.frame
            .stacks
            .values()
            .all(|s| s.process_source == "disabled");
    let room = end.saturating_sub(top);
    let len = a.frame.devices.len();
    let min_jobs = if disabled {
        0
    } else {
        // On an 80x24 mixed node, keep all eight cards and two job rows.
        let rows = if room >= len + 6 && room < len + 8 {
            room - len - 4
        } else {
            4
        };
        (a.rows.len().clamp(1, rows) + 2).min(room.saturating_sub(3))
    };
    let slots = len.min(room.saturating_sub(2 + min_jobs).max(1));
    let expanded = c.w >= 76
        && slots == len
        && match a.layout {
            Layout::Compact => false,
            Layout::Full => room >= 2 * len + min_jobs + 6,
            Layout::Auto => {
                room >= 2 * len + 24 + if disabled { 0 } else { 2 + a.rows.len().max(1) }
            }
        }
        && a.frame.devices.iter().any(|d| {
            !d.pci_bus.is_empty() || !d.vbios_version.is_empty() || d.junction_c.is_some()
        });
    devices(c, a, top, slots, expanded);
    top += 2 + slots * (1 + usize::from(expanded));
    if c.w >= 66 && a.layout != Layout::Compact {
        let remaining = end.saturating_sub(top);
        let reserve = if disabled {
            0
        } else if a.layout == Layout::Full {
            min_jobs
        } else {
            // Keep the top of a busy table stable as jobs start and exit.
            // Allocate extra rows to jobs before growing the charts.
            let rows = match remaining {
                ..=14 => remaining.saturating_sub(6).clamp(5, 9),
                15..=17 => 9,
                18 => 10,
                _ => 11,
            };
            2 + a.rows.len().clamp(1, rows)
        };
        let available = remaining.saturating_sub(reserve);
        if available >= 4 {
            let height = if available >= 13 && c.h >= 46 {
                available.min(22)
            } else {
                available.min(10)
            };
            charts::dashboard(c, a, top, height);
            top += height;
        }
    }
    if !disabled && top + 2 < end {
        let next = table::process_table(c, a, top, end);
        if end.saturating_sub(next) >= 2 {
            charts::selection(c, a, next, end)
        }
    }
}
