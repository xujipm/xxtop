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
            Self::Rss => ("RSS GiB", "RSS GiB"),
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
    let mut widths = Vec::new();
    let mut add = |col: Col, n| widths.push((col, n));
    let id_width = app
        .frame
        .devices
        .iter()
        .map(|d| d.id.len())
        .max()
        .unwrap_or(0);
    add(Id, id_width.clamp(if w >= 118 { 7 } else { 5 }, 12));
    if !compact && w >= if full { 120 } else { 135 } {
        let max = if w >= 163 { 24 } else { 15 };
        let model = app
            .frame
            .devices
            .iter()
            .map(|d| width(model_name(d, max)))
            .max()
            .unwrap_or(8);
        add(Model, model.clamp(8, max))
    }
    add(Pid, 7);
    if w >= 65 {
        add(
            User,
            if w >= 149 {
                13
            } else if w >= 117 {
                10
            } else {
                8
            },
        )
    }
    add(JobMem, 8);
    if !compact && w >= 161 {
        add(Share, 7)
    }
    add(CardMem, 14);
    add(Util, 5);
    if w >= 92 && !compact {
        add(Temp, 4);
        add(Power, 5)
    }
    if w >= 77 {
        add(Cpu, 6)
    }
    if w >= 100 && !compact {
        add(Rss, 7)
    }
    if w >= 111 && !compact {
        add(Time, 8)
    }
    let mut x = 3;
    let text_width: usize = widths.iter().map(|(_, n)| n).sum();
    let gap = w
        .saturating_sub(x + text_width + 17)
        .checked_div(widths.len())
        .unwrap_or(1)
        .clamp(1, if w >= 200 { 3 } else { 2 });
    let mut cols = Vec::with_capacity(widths.len() + 1);
    for (col, n) in widths {
        cols.push((col, x, n));
        x += n + gap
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
        c.label(0, y, c.glyph("▸", ">"), bold(TEAL))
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
            Col::Model => (d.map_or("", |x| model_name(x, w)).to_string(), MUTED),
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
                (percent(u), if u.is_some() { TEAL } else { MUTED })
            }
            Col::Temp => {
                let t = d.and_then(|x| x.temp_c);
                (unit(t, "C"), temp(t))
            }
            Col::Power => (unit(d.and_then(|x| x.power_w), "W"), row_color),
            Col::Cpu => (percent(p.cpu_pct), row_color),
            Col::Rss => (val(p.rss_mib.map(|m| m / 1024.), 1), row_color),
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
        let style = if selected && matches!(col, Col::JobMem | Col::Pid | Col::Id | Col::Command) {
            bold(fg)
        } else {
            ink(fg)
        };
        if col.left() {
            c.elide(x, y, w, &s, style)
        } else {
            c.right(x, y, w, &s, style)
        }
    }
}
pub fn process_table(c: &mut Canvas, a: &mut App, start: usize, end: usize) -> usize {
    let cols = columns(a, c.w);
    let cap = end.saturating_sub(start + 2);
    let first = window(a.selected, cap, a.rows.len());
    let title = if a.view == View::Tree {
        a.tr("进程树", "PROCESS TREE")
    } else {
        a.tr("进程", "PROCESSES")
    };
    let arrow = if a.card_focus {
        " "
    } else {
        c.glyph("▸", ">")
    };
    let mut detail = format!("{arrow} {title} {} PID", a.jobs);
    c.fill(start, Style::new().bg(BAND));
    if a.rows.len() > cap {
        detail.push_str(&format!(
            "  {}-{}/{} {}",
            first + 1,
            (first + cap).min(a.rows.len()),
            a.rows.len(),
            a.tr("行", "rows")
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
    }
    .to_uppercase();
    let ascending = matches!(a.sort, Sort::User | Sort::Device | Sort::Pid) ^ a.reverse;
    let dir = if ascending {
        c.glyph("↑", "^")
    } else {
        c.glyph("↓", "v")
    };
    let sort = format!("{order} {dir} ");
    let room = c.w.saturating_sub(width(&sort) + 1);
    c.elide(
        0,
        start,
        room,
        &detail,
        bold(if a.card_focus { MUTED } else { TEAL }),
    );
    if !a.card_focus
        && let Some(r) = a.row()
        && !r.parent
    {
        let p = r.process(&a.frame);
        if p.allocations.len() > 1 {
            let note = format!(
                "PID {}   {} {}   {} MiB",
                p.pid,
                p.allocations.len(),
                a.tr("张卡", "cards"),
                val(p.vram_mib, 0)
            );
            if width(&detail) + width(&note) + 7 < room {
                c.right(0, start, room - 3, &note, ink(WHITE));
            }
        }
    }
    c.label(room + 1, start, &sort, bold(TEAL));
    let y = start + 1;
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

pub fn plain_line(c: &mut Canvas, y: usize, s: &str, color: Color) {
    c.label(2, y, s, ink(color))
}
