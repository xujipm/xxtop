use super::{canvas::*, state::*};
use crate::{
    cli::{Layout, Sort},
    model::*,
    output,
};
use ratatui::style::{Color, Style};

#[derive(Clone, Copy)]
enum Col {
    Id,
    Model,
    Pid,
    User,
    JobMem,
    Share,
    CardMem,
    Util,
    Temp,
    Power,
    Cpu,
    Rss,
    Time,
    Command,
}
impl Col {
    fn title(self, zh: bool) -> &'static str {
        let (cn, en) = match self {
            Self::Id => ("卡号", "CARD"),
            Self::Model => ("型号", "MODEL"),
            Self::Pid => ("PID", "PID"),
            Self::User => ("用户", "USER"),
            Self::JobMem => ("进程MiB", "PID MiB"),
            Self::Share => ("占容量%", "SHARE%"),
            Self::CardMem => ("整卡 已用/总量", "CARD USED/TOT"),
            Self::Util => ("整卡%", "CARD%"),
            Self::Temp => ("温度", "TEMP"),
            Self::Power => ("功耗W", "WATTS"),
            Self::Cpu => ("CPU%", "CPU%"),
            Self::Rss => ("RSS MiB", "RSS MiB"),
            Self::Time => ("运行时间", "TIME"),
            Self::Command => ("命令", "COMMAND"),
        };
        if zh { cn } else { en }
    }
    fn sort(self) -> Option<Sort> {
        match self {
            Self::Id | Self::Model => Some(Sort::Device),
            Self::Pid => Some(Sort::Pid),
            Self::User => Some(Sort::User),
            Self::JobMem => Some(Sort::Vram),
            Self::Util => Some(Sort::Util),
            Self::Cpu => Some(Sort::Cpu),
            Self::Rss => Some(Sort::Rss),
            Self::Time => Some(Sort::Time),
            _ => None,
        }
    }
    fn left(self) -> bool {
        matches!(self, Self::Id | Self::Model | Self::User | Self::Command)
    }
}
fn columns(app: &App, w: usize) -> Vec<(Col, usize, usize)> {
    use Col::*;
    let compact = app.layout == Layout::Compact;
    let full = app.layout == Layout::Full;
    let mut x = 3;
    let mut cols = Vec::new();
    let mut add = |col: Col, n: usize| {
        cols.push((col, x, n));
        x += n + 1
    };
    let id_width = app
        .frame
        .devices
        .iter()
        .map(|d| d.id.len())
        .max()
        .unwrap_or(0);
    add(Id, id_width.clamp(if w >= 150 { 9 } else { 7 }, 12));
    if !compact && w >= if full { 120 } else { 133 } {
        add(Model, if w >= 160 { 19 } else { 14 })
    }
    add(Pid, 7);
    if w >= 67 {
        add(User, if w >= 137 { 12 } else { 8 })
    }
    add(JobMem, 8);
    if !compact && w >= 161 {
        add(Share, 7)
    }
    add(CardMem, 14);
    add(Util, 5);
    if w >= 90 && !compact {
        add(Temp, 4);
        add(Power, 5)
    }
    if w >= 82 {
        add(Cpu, 6)
    }
    if w >= 100 && !compact {
        add(Rss, 7)
    }
    if w >= 111 && !compact {
        add(Time, 8)
    }
    cols.push((Command, x, w.saturating_sub(x)));
    cols
}
fn draw_row(c: &mut Canvas, a: &App, y: usize, i: usize, cols: &[(Col, usize, usize)]) {
    let r = a.rows[i];
    let f = &a.frame;
    let p = r.process(f);
    let d = r.card(f);
    let selected = i == a.selected && !a.card_focus;
    let marked = !r.parent && a.marked(p);
    if selected {
        c.fill(y, Style::new().bg(SELECT));
        c.label(0, y, ">", bold(WHITE))
    } else if marked {
        c.fill(y, Style::new().bg(SUBTLE))
    }
    if marked {
        c.label(1, y, "*", bold(GOLD))
    } else if !r.parent && p.allocations.len() > 1 {
        c.label(1, y, "+", ink(SKY))
    }
    let row_color = if r.parent { MUTED } else { WHITE };
    let accent = if selected { WHITE } else { row_color };
    for &(col, x, w) in cols {
        let (s, fg) = match col {
            Col::Id => (
                if r.parent {
                    "parent".into()
                } else {
                    r.id(f).to_owned()
                },
                d.map(|x| vendor(x.vendor)).unwrap_or(MUTED),
            ),
            Col::Model => (d.map_or("", |x| text(&x.name)).to_string(), MUTED),
            Col::Pid => (p.pid.to_string(), accent),
            Col::User => (
                text(&p.user).to_string(),
                if r.parent { MUTED } else { VIOLET },
            ),
            Col::JobMem => (
                val(r.memory(f), 0),
                if r.memory(f).is_some() { SKY } else { MUTED },
            ),
            Col::Share => (
                val(ratio(r.memory(f), d.and_then(|x| x.vram_total_mib)), 1),
                SKY,
            ),
            Col::CardMem => (
                d.map(output::memory).unwrap_or_else(|| "--".into()),
                if d.is_some() { WHITE } else { MUTED },
            ),
            Col::Util => {
                let u = d.and_then(|x| x.util_pct);
                (val(u, 0), heat(u))
            }
            Col::Temp => {
                let t = d.and_then(|x| x.temp_c);
                (val(t, 0), temp(t))
            }
            Col::Power => (val(d.and_then(|x| x.power_w), 0), row_color),
            Col::Cpu => (val(p.cpu_pct, 1), row_color),
            Col::Rss => (val(p.rss_mib, 0), row_color),
            Col::Time => (age(p.elapsed_s), row_color),
            Col::Command => {
                let mut prefix = String::new();
                if r.depth > 0 {
                    prefix.push_str(
                        &"  ".repeat(r.depth.saturating_sub(1).min(w.saturating_sub(7) / 2)),
                    );
                    prefix.push_str(if a.ascii { "|-" } else { "└─" })
                }
                (prefix + offset(text(p.label()), a.cmd_offset), accent)
            }
        };
        let style = if selected && matches!(col, Col::JobMem | Col::Pid | Col::Id) {
            bold(fg)
        } else {
            ink(fg)
        };
        if col.left() {
            c.put(x, y, w, &s, style)
        } else {
            c.right(x, y, w, &s, style)
        }
    }
}
fn process_table(c: &mut Canvas, a: &mut App, start: usize, end: usize) -> usize {
    let cols = columns(a, c.w);
    let cap = end.saturating_sub(start + 2);
    let first = window(a.selected, cap, a.rows.len());
    let title = if a.view == View::Tree {
        a.tr("进程树", "PROCESS TREE")
    } else {
        a.tr("进程", "PROCESSES")
    };
    let count = if a.zh {
        format!("{} 个进程", a.jobs)
    } else {
        format!("{} PIDs", a.jobs)
    };
    let mut detail = format!(" {title}  {count}");
    if a.rows.len() > cap {
        detail.push_str(&format!(
            "  {}-{}/{}",
            first + 1,
            (first + cap).min(a.rows.len()),
            a.rows.len()
        ))
    }
    if let Some(dev) = &a.isolate {
        detail.push_str(&format!("  [{dev}]"))
    }
    if let Some(user) = &a.user {
        detail.push_str(&format!("  [{user}]"))
    }
    if !a.query.is_empty() {
        detail.push_str(&format!("  /{}", a.query))
    }
    if !a.marks.is_empty() {
        detail.push_str(&format!(
            "  * {}{}",
            a.marks.len(),
            if a.marked_only {
                a.tr(" 只看标记", " marked only")
            } else {
                ""
            }
        ))
    }
    let order = match a.sort {
        Sort::Util => "CARD%",
        Sort::Vram => "PID MiB",
        s => s.name(),
    };
    let ascending = matches!(a.sort, Sort::User | Sort::Device | Sort::Pid) ^ a.reverse;
    let dir = if ascending {
        a.tr("升序", "asc")
    } else {
        a.tr("降序", "desc")
    };
    let sort = format!("{} {order} {dir}  ", a.tr("排序", "Sort"));
    let room = c.w.saturating_sub(width(&sort));
    c.put(
        0,
        start,
        room,
        &detail,
        bold(if a.card_focus { MUTED } else { TEAL }),
    );
    c.label(room, start, &sort, ink(MUTED));
    let y = start + 1;
    c.fill(y, Style::new().bg(BAND));
    for &(col, x, w) in &cols {
        let s = col.title(a.zh);
        let mut style = ink(MUTED);
        if let Some(sort) = col.sort() {
            if sort == a.sort {
                style = bold(TEAL)
            }
            a.hits.push((x, x + w, y, Hit::Sort(sort)));
        }
        if col.left() {
            c.put(x, y, w, s, style)
        } else {
            c.right(x, y, w, s, style)
        }
    }
    a.page = cap.max(1);
    for (n, i) in (first..a.rows.len()).take(cap).enumerate() {
        let y = start + 2 + n;
        draw_row(c, a, y, i, &cols);
        a.hits.push((0, c.w, y, Hit::Row(i)))
    }
    if a.rows.is_empty() && cap > 0 {
        let message = if a
            .frame
            .stacks
            .values()
            .all(|s| s.process_source == "disabled")
        {
            a.tr("进程采集已关闭", "Process sampling disabled")
        } else if a
            .frame
            .stacks
            .values()
            .any(|s| s.process_source == "unavailable")
        {
            a.tr(
                "进程数据不可用，按 5 查看采集来源",
                "Process data unavailable. Press 5 to inspect sources.",
            )
        } else {
            a.tr("没有符合条件的进程", "No matching accelerator processes")
        };
        c.label(3, start + 2, message, ink(MUTED))
    }
    start + 2 + cap.min(a.rows.len().max(1))
}

struct DeviceLayout {
    model: usize,
    bar: usize,
    cap: bool,
    clock: bool,
    bus: bool,
    health: bool,
    trend: usize,
}
impl DeviceLayout {
    fn new(w: usize, compact: bool) -> Self {
        let model = if w >= 119 {
            20
        } else if w >= 87 {
            16
        } else if w >= 68 {
            12
        } else {
            8
        };
        let cap = w >= 87 && !compact;
        let clock = w >= 107 && !compact;
        let bus = w >= 130 && !compact;
        let health = w >= 150 && !compact;
        let fixed = 3
            + 8
            + model
            + 1
            + 6
            + 15
            + 6
            + 5
            + if cap { 10 } else { 6 }
            + if clock { 12 } else { 0 }
            + if bus { 15 } else { 0 }
            + if health { 10 } else { 0 };
        let left = w.saturating_sub(fixed);
        let bar = if compact {
            0
        } else {
            (left / 2).min(if w >= 155 { 15 } else { 11 })
        };
        let trend = left.saturating_sub(bar * 2);
        Self {
            model,
            bar,
            cap,
            clock,
            bus,
            health,
            trend,
        }
    }
}
fn devices(c: &mut Canvas, a: &mut App, start: usize, slots: usize, expanded: bool) {
    let f = &a.frame;
    let rows = f.devices.len();
    let cur = a.card_index();
    let first = window(cur, slots, rows);
    let l = DeviceLayout::new(c.w, a.layout == Layout::Compact);
    a.card_page = slots.max(1);
    c.fill(start, Style::new().bg(BAND));
    let head = if a.card_focus { TEAL } else { MUTED };
    c.label(1, start, a.tr("  卡号", "  CARD"), bold(head));
    let mut x = 11;
    c.put(x, start, l.model, a.tr("型号", "MODEL"), ink(MUTED));
    x += l.model + 1;
    c.right(x, start, l.bar + 5, a.tr("利用%", "UTIL%"), ink(MUTED));
    x += l.bar + 6;
    c.right(x, start, 14, a.tr("显存 MiB", "VRAM MiB"), ink(MUTED));
    x += 15;
    c.right(x, start, l.bar + 5, a.tr("显存%", "MEM%"), ink(MUTED));
    x += l.bar + 6;
    c.right(x, start, 4, a.tr("温度", "TEMP"), ink(MUTED));
    x += 5;
    let pw = if l.cap { 9 } else { 5 };
    c.right(
        x,
        start,
        pw,
        if l.cap {
            a.tr("功耗/上限", "PWR/CAP W")
        } else {
            a.tr("功耗W", "WATTS")
        },
        ink(MUTED),
    );
    x += pw + 1;
    if l.clock {
        c.right(x, start, 11, "S/MCLK MHz", ink(MUTED));
        x += 12
    }
    if l.bus {
        c.label(x + 1, start, "PCI BUS", ink(MUTED));
        x += 15
    }
    if l.health {
        c.label(x + 1, start, a.tr("状态", "STATE"), ink(MUTED));
        x += 10
    }
    if l.trend >= 9 {
        c.label(x + 1, start, a.tr("利用趋势", "HISTORY"), ink(MUTED))
    }
    for (i, d) in f.devices.iter().enumerate().skip(first).take(slots) {
        let y = start + 1 + (i - first) * if expanded { 2 } else { 1 };
        let key = vendor(d.vendor);
        if i == cur && a.card_focus {
            c.fill(y, Style::new().bg(SELECT));
            c.label(0, y, ">", bold(WHITE))
        } else if a.row().is_some_and(|r| !r.parent && r.process(f).on(&d.id)) {
            c.label(
                1,
                y,
                if a.row().and_then(|r| r.device) == Some(i) {
                    ">"
                } else {
                    "+"
                },
                bold(key),
            );
        }
        c.put(3, y, 7, &d.id, bold(key));
        c.put(11, y, l.model, text(&d.name), ink(WHITE));
        let mut xx = 11 + l.model + 1;
        if l.bar >= 3 {
            c.bar(xx, y, l.bar - 1, d.util_pct, heat(d.util_pct))
        }
        xx += l.bar;
        c.right(xx, y, 5, &val(d.util_pct, 0), bold(heat(d.util_pct)));
        xx += 6;
        c.right(xx, y, 14, &output::memory(d), ink(SKY));
        xx += 15;
        if l.bar >= 3 {
            c.bar(xx, y, l.bar - 1, d.vram_pct, SKY)
        }
        xx += l.bar;
        c.right(xx, y, 5, &val(d.vram_pct, 0), ink(SKY));
        xx += 6;
        c.right(xx, y, 4, &val(d.temp_c, 0), ink(temp(d.temp_c)));
        xx += 5;
        let power = if l.cap {
            format!("{}/{}", val(d.power_w, 0), val(d.power_cap_w, 0))
        } else {
            val(d.power_w, 0)
        };
        c.right(xx, y, pw, &power, ink(WHITE));
        xx += pw + 1;
        if l.clock {
            c.right(
                xx,
                y,
                11,
                &format!("{}/{}", val(d.sclk_mhz, 0), val(d.mclk_mhz, 0)),
                ink(MUTED),
            );
            xx += 12
        }
        if l.bus {
            c.put(xx + 1, y, 13, text(&d.pci_bus), ink(MUTED));
            xx += 15
        }
        if l.health {
            let state = if d.health.is_empty() {
                &d.runtime_status
            } else {
                &d.health
            };
            c.put(
                xx + 1,
                y,
                9,
                text(state),
                ink(if matches!(state.as_str(), "OK" | "active") {
                    GREEN
                } else {
                    MUTED
                }),
            );
            xx += 10;
        }
        if l.trend >= 9
            && let Some(trace) = a.history.get(&d.identity())
        {
            c.spark(
                xx + 1,
                y,
                l.trend - 2,
                trace.iter().map(|p| p.util),
                100.,
                key,
            )
        }
        a.hits.push((0, c.w, y, Hit::Device(i)));
        if expanded {
            let procs = f.processes.iter().filter(|p| p.on(&d.id)).count();
            let second = format!(
                "{} PID   {} {}   VBIOS {}   Junction {} C   Memory {} C   {}",
                procs,
                a.tr("驱动", "Driver"),
                text(&d.driver_version),
                text(&d.vbios_version),
                val(d.junction_c, 0),
                val(d.memory_c, 0),
                text(&d.uuid)
            );
            c.label(11, y + 1, &second, ink(MUTED));
            a.hits.push((0, c.w, y + 1, Hit::Device(i)));
        }
    }
}
pub fn host(c: &mut Canvas, a: &App, y: usize) {
    let h = &a.frame.host;
    let mut x = 1;
    let bar = if c.w >= 120 { 10 } else { 0 };
    let gib = |m: Metric| val(m.map(|v| v / 1024.), 1);
    let ram = ratio(h.ram_used_mib, h.ram_total_mib);
    let swap = ratio(h.swap_used_mib, h.swap_total_mib);
    let short = c.w < 86;
    for (label, reading, color, desc) in [
        ("CPU", h.cpu_pct, TEAL, format!("{}%", val(h.cpu_pct, 1))),
        (
            "RAM",
            ram,
            SKY,
            if short {
                format!("{}%", val(ram, 0))
            } else {
                format!("{}/{}G", gib(h.ram_used_mib), gib(h.ram_total_mib))
            },
        ),
        (
            "SWP",
            swap,
            VIOLET,
            if h.swap_total_mib == Some(0.) {
                "off".into()
            } else if short {
                format!("{}%", val(swap, 0))
            } else {
                format!("{}/{}G", gib(h.swap_used_mib), gib(h.swap_total_mib))
            },
        ),
    ] {
        c.label(x, y, label, bold(color));
        x += 4;
        if bar > 0 {
            c.bar(x, y, bar, reading, color);
            x += bar + 1
        }
        c.label(x, y, &desc, ink(WHITE));
        x += width(&desc) + 3;
    }
    if !h.load.is_empty() {
        let load = h
            .load
            .iter()
            .map(|x| format!("{x:.2}"))
            .collect::<Vec<_>>()
            .join(" ");
        c.label(x, y, &format!("LOAD {load}"), ink(MUTED));
    }
}
pub fn overview(c: &mut Canvas, a: &mut App, top: usize, end: usize) {
    let len = a.frame.devices.len();
    let room = end.saturating_sub(top);
    let disabled = a
        .frame
        .stacks
        .values()
        .all(|s| s.process_source == "disabled");
    let min_jobs = if disabled {
        0
    } else {
        a.rows.len().clamp(2, 4) + 2
    };
    let max_devices = room.saturating_sub(min_jobs + 2).max(1);
    let slots = len.min(max_devices);
    let expanded = a.layout != Layout::Compact
        && c.w >= 110
        && room >= len * 2 + 6 + a.rows.len().min(18)
        && (a.layout == Layout::Full || room >= len * 2 + 13 + a.rows.len());
    devices(c, a, top, slots, expanded);
    let y = top + 1 + slots * if expanded { 2 } else { 1 };
    host(c, a, y);
    let next = if !disabled && y + 3 < end {
        process_table(c, a, y + 1, end)
    } else {
        y + 1
    };
    if next + 2 <= end {
        super::views::inspector(c, a, next, end)
    }
}
pub fn plain_line(c: &mut Canvas, y: usize, s: &str, color: Color) {
    c.label(2, y, s, ink(color))
}
