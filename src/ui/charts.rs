//! Node-wide summaries by default, the focused device when navigating cards.
use super::{canvas::*, state::*};
use crate::{model::*, output};
use ratatui::style::{Color, Style};

#[derive(Copy, Clone)]
enum Series {
    Util,
    Memory,
    Temperature,
    Power,
}
impl Series {
    fn value(self, p: &Point) -> Metric {
        match self {
            Self::Util => p.util,
            Self::Memory => p.vram,
            Self::Temperature => p.temp,
            Self::Power => p.power,
        }
    }
    fn properties(self, a: &App, card: Option<&Device>) -> (String, Color, &'static str) {
        let (name, color, suffix) = match self {
            Self::Util => (
                if card.is_some() {
                    a.tr("利用率", "Utilization")
                } else {
                    a.tr("平均利用率", "Mean utilization")
                },
                TEAL,
                "%",
            ),
            Self::Memory => (
                if card.is_some_and(|d| d.vendor == Vendor::Apple)
                    || a.frame.devices.iter().all(|d| d.vendor == Vendor::Apple)
                {
                    a.tr("GPU 占统一内存", "GPU / shared RAM")
                } else {
                    a.tr("显存占用", "VRAM used")
                },
                SKY,
                "%",
            ),
            Self::Temperature => (
                if card.is_some() {
                    a.tr("温度", "Temperature")
                } else {
                    a.tr("最高温度", "Peak temperature")
                },
                GOLD,
                "C",
            ),
            Self::Power => (
                if card.is_some() {
                    a.tr("功耗", "Power")
                } else {
                    a.tr("总功耗", "Total power")
                },
                VIOLET,
                " W",
            ),
        };
        (
            card.map_or_else(|| name.into(), |d| format!("{} {name}", d.id)),
            color,
            suffix,
        )
    }
}

fn duration(trace: &Trace) -> String {
    let start = trace.front().map_or(0, |p| p.time_ms);
    let end = trace.back().map_or(0, |p| p.time_ms);
    let secs = end.saturating_sub(start) / 1000;
    if start == 0 || secs == 0 {
        format!("n={}", trace.len())
    } else if secs >= 3600 {
        format!("{}h{:02}m", secs / 3600, secs / 60 % 60)
    } else if secs >= 60 {
        format!("{}m{:02}s", secs / 60, secs % 60)
    } else {
        format!("{secs}s")
    }
}

struct Plot<'a> {
    app: &'a App,
    card: Option<&'a Device>,
    trace: &'a Trace,
}
impl Plot<'_> {
    fn draw(&self, c: &mut Canvas, series: Series, at: (usize, usize), size: (usize, usize)) {
        let (x, y) = at;
        let (w, h) = size;
        let (name, color, suffix) = series.properties(self.app, self.card);
        let values: Vec<Metric> = self.trace.iter().map(|p| series.value(p)).collect();
        let now = unit(values.last().copied().flatten(), suffix);
        let free = w.saturating_sub(width(&now) + 2);
        c.elide(x, y, free, &name, bold(color));
        c.right(x, y, w, &now, bold(WHITE));
        let Some(max) = values.iter().flatten().copied().reduce(f64::max) else {
            c.label(
                x + 5,
                y + h / 2,
                self.app.tr("暂无读数", "No readings"),
                ink(MUTED),
            );
            return;
        };
        let min = values.iter().flatten().copied().fold(max, f64::min);
        let span = duration(self.trace);
        let range = if min.round() == max.round() {
            String::new()
        } else {
            format!("{min:.0}{}{max:.0}", c.glyph("–", "-"))
        };
        let mut start = width(&name) + 3;
        for label in [span, range] {
            if start + width(&label) <= free {
                c.label(x + start, y, &label, ink(MUTED))
            }
            start += width(&label) + 3;
        }
        let cap = match series {
            Series::Power => {
                let step = if max > 1000. { 500. } else { 100. };
                self.card
                    .and_then(|d| d.power_cap_w)
                    .filter(|v| *v > 0. && *v >= max)
                    .unwrap_or_else(|| (max / step).ceil().max(1.) * step)
            }
            Series::Temperature => (max / 10.).ceil().max(10.) * 10.,
            _ => 100.,
        };
        let limit = format!("{cap:.0}");
        let axis = width(&limit).clamp(4, 7);
        c.right(x, y + 1, axis, &limit, ink(MUTED));
        c.right(x, y + h - 1, axis, "0", ink(MUTED));
        c.curve(
            (x + axis + 1, y + 1),
            (w - axis - 1, h - 1),
            &values,
            cap,
            color,
        );
        if self.trace.len() == 1 {
            let hint = if self.app.frame.mode == "replay" {
                self.app.tr("单帧记录", "One sample")
            } else {
                self.app.tr("等待下次采样", "Awaiting next sample")
            };
            c.elide(x + axis + 2, y + h / 2, w - axis - 5, hint, ink(MUTED));
        }
    }
}

pub fn dashboard(c: &mut Canvas, a: &App, top: usize, height: usize) {
    let card = if a.card_focus { a.card() } else { None };
    let trace = card
        .and_then(|d| a.history.get(&d.identity()))
        .unwrap_or(&a.overall);
    let plot = Plot {
        app: a,
        card,
        trace,
    };
    let w = (c.w - 5) / 2;
    let rows = if height >= 13 { 2 } else { 1 };
    for (i, series) in [
        Series::Util,
        Series::Memory,
        Series::Temperature,
        Series::Power,
    ]
    .into_iter()
    .take(2 * rows)
    .enumerate()
    {
        let x = if i % 2 == 0 { 1 } else { c.w - 1 - w };
        let y = top + (i / 2) * (height / rows);
        let h = if i < 2 {
            height / rows
        } else {
            height - height / rows
        };
        plot.draw(c, series, (x, y), (w, h));
    }
}

// On tall consoles the spare rows show the selected job's allocation on
// each card. Totals from a vendor are never divided across unknown devices.
pub fn selection(c: &mut Canvas, a: &App, y: usize, end: usize) {
    if a.card_focus {
        if let Some(d) = a.card() {
            let line = format!(
                " {}   {}   PCI {}   VBIOS {}   {}",
                d.id,
                text(&d.name),
                text(&d.pci_bus),
                text(&d.vbios_version),
                text(&d.health)
            );
            c.fill(y, Style::new().bg(BAND));
            c.elide(0, y, c.w, &line, bold(vendor(d.vendor)));
            let freq = format!(
                " SCLK {}   MCLK {}   {} {}   {} {}   FAN {}",
                unit(d.sclk_mhz, " MHz"),
                unit(d.mclk_mhz, " MHz"),
                a.tr("结温", "Junction"),
                unit(d.junction_c, "C"),
                a.tr("显存温度", "Memory"),
                unit(d.memory_c, "C"),
                percent(d.fan_pct)
            );
            c.elide(0, y + 1, c.w, &freq, ink(WHITE))
        }
        return;
    }
    let Some(r) = a.row().filter(|r| !r.parent) else {
        return;
    };
    let p = r.process(&a.frame);
    let title = format!(
        " PID {}   {}   {} {} MiB    {}",
        p.pid,
        text(&p.user),
        a.tr("合计", "Total"),
        val(p.vram_mib, 0),
        offset(text(p.label()), a.cmd_offset)
    );
    c.fill(y, Style::new().bg(BAND));
    c.elide(0, y, c.w, &title, bold(SKY));
    let slots = end - (y + 1);
    let first = window(r.allocation, slots, p.allocations.len());
    for (n, alloc) in p.allocations.iter().skip(first).take(slots).enumerate() {
        let y = y + 1 + n;
        if r.allocation == n + first {
            c.label(0, y, c.glyph("▸", ">"), bold(TEAL))
        }
        c.put(2, y, 10, &alloc.device, bold(TEAL));
        c.right(12, y, 10, &unit(alloc.vram_mib, " MiB"), ink(SKY));
        let Some(d) = a.frame.devices.iter().find(|d| d.id == alloc.device) else {
            continue;
        };
        let share = ratio(alloc.vram_mib, d.vram_total_mib);
        let n = (c.w / 6).min(40);
        c.bar(24, y, n, share, SKY);
        c.right(25 + n, y, 4, &percent(share), bold(SKY));
        let info = format!(
            "{} {}   {} MiB   {}   {}   {}",
            a.tr("整卡", "Card"),
            percent(d.util_pct),
            output::memory(d),
            unit(d.temp_c, "C"),
            unit(d.power_w, "W"),
            text(&d.name)
        );
        c.elide(32 + n, y, c.w, &info, ink(WHITE));
    }
}
