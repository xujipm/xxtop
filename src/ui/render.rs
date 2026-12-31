use super::{canvas::*, state::*, table, views};
use crate::{model::*, output};
use ratatui::{buffer::Buffer, style::Style};

fn navbar(c: &mut Canvas, a: &mut App) {
    let f = &a.frame;
    let mode = if a.stale.is_some() {
        a.tr("过期", "STALE")
    } else if a.paused {
        a.tr("已暂停", "PAUSED")
    } else if a.finished {
        a.tr("回放结束", "END")
    } else {
        match f.mode.as_str() {
            "demo" => "DEMO",
            "replay" => "REPLAY",
            "live" => "LIVE",
            _ => "...",
        }
    };
    let status = if f.mode == "live" && a.stale.is_none() && !a.paused {
        GREEN
    } else {
        GOLD
    };
    let at = if f.time_unix_ms == 0 {
        "--:--:--".into()
    } else {
        clock(f.time_unix_ms)
    };
    let mut right = format!(" {mode}   {}s  ", a.interval.as_secs_f64());
    if f.mode == "demo" && mode != "DEMO" {
        right.insert_str(0, " DEMO")
    }
    if f.mode == "replay" && mode != "REPLAY" {
        right.insert_str(0, " REPLAY")
    }
    if c.w >= 90 {
        right.push_str(&format!("{at} UTC "))
    }
    let limit = c.w.saturating_sub(width(&right));
    c.fill(0, Style::new().bg(BAND));
    c.label(1, 0, "xxtop", bold(TEAL));
    let mut x = 8;
    if c.w >= 99 {
        c.label(x, 0, env!("CARGO_PKG_VERSION"), ink(MUTED));
        x += 7
    }
    if c.w >= 123 && !f.host.name.is_empty() {
        let w = width(&f.host.name).min((c.w - 110).min(28));
        c.put(x, 0, w, &f.host.name, bold(WHITE));
        x += w + 3;
    }
    let long = x + if a.zh { 41 } else { 49 } <= limit;
    for (i, view) in View::ALL.iter().enumerate() {
        let active = *view == a.view;
        let title = if long || active {
            format!(" {} {} ", i + 1, view.title(a.zh))
        } else {
            format!(" {} ", i + 1)
        };
        let style = if active {
            bold(WHITE).bg(SELECT)
        } else {
            ink(MUTED)
        };
        if x + width(&title) > limit {
            break;
        }
        c.label(x, 0, &title, style);
        let end = x + width(&title);
        a.hits.push((x, end, 0, Hit::Tab(*view)));
        x = end;
    }
    c.label(limit, 0, &right, bold(status))
}
fn host_line(c: &mut Canvas, a: &App, y: usize) {
    let f = &a.frame;
    let h = &f.host;
    let host = if c.w < 123 && !h.name.is_empty() {
        format!("{}   ", h.name)
    } else {
        String::new()
    };
    let desc = format!(
        "{host}Kernel {}   OS {}   {} {}   {} ms",
        text(&h.kernel),
        text(&h.os),
        a.tr("运行", "Up"),
        age(h.uptime_s),
        f.sample_ms
    );
    c.label(1, y, &desc, ink(WHITE));
}
fn stack_lines(c: &mut Canvas, a: &App, mut y: usize) -> usize {
    for (&v, s) in &a.frame.stacks {
        let desc = output::versions(v, s);
        let rest = desc.strip_prefix(v.code()).unwrap_or(&desc).trim_start();
        c.label(1, y, v.code(), bold(vendor(v)));
        c.label(6, y, rest, ink(WHITE));
        let base = width(rest) + 9;
        if base < c.w {
            let more = format!(
                "{}  IDs {}  PID {}",
                text(&s.source),
                text(&s.id_space),
                text(&s.process_source)
            );
            if width(&more) + base < c.w {
                c.label(base, y, &more, ink(MUTED))
            }
        }
        y += 1
    }
    y
}
fn footer(c: &mut Canvas, a: &App) {
    let y = c.h - 2;
    let f = &a.frame;
    let (message, color) = if let Some(q) = &a.searching {
        (
            format!("{}  /{q}_   Enter  Esc", a.tr("查找", "Search")),
            TEAL,
        )
    } else if a.sorting {
        (a.tr("排序  n 卡  u 用户  p PID  g 显存  s 整卡%  c CPU  m 主存  t 时间  大写反序",
            "Sort  n card  u user  p PID  g PID MiB  s CARD%  c CPU  m RSS  t time  SHIFT reverse").into(),GOLD)
    } else if let Some(err) = &a.stale {
        (
            format!("{}  {err}", a.tr("保留上次结果", "Showing last sample")),
            RED,
        )
    } else if let Some(warning) = f.warnings.first() {
        (format!("! {warning}   [5] +{}", f.warnings.len() - 1), GOLD)
    } else if a.overlay != Overlay::None || a.view == View::System {
        (
            a.tr(
                "Esc 返回   ↑↓ 滚动   -- 未提供   只读模式",
                "Esc back   Up/Down scroll   -- unavailable   Read only",
            )
            .into(),
            SKY,
        )
    } else if a.view == View::History {
        (
            a.tr(
                "按采样顺序显示最近 300 个点   ↑↓ 选择卡   i 只看本卡进程",
                "Last 300 samples   Up/Down select a device   i isolate card",
            )
            .into(),
            SKY,
        )
    } else if a.card_focus {
        let ix = a.selected_card + 1;
        (
            format!(
                "{} {ix}/{}   {}",
                a.tr("设备", "Devices"),
                f.devices.len(),
                a.tr(
                    "↑↓ 选择   i 只看本卡进程   d 返回进程",
                    "Up/Down select   i isolate card   d focus processes"
                )
            ),
            TEAL,
        )
    } else if let Some(r) = a.row()
        && let Some(alloc) = r.alloc(f)
        && alloc.vram_mib.is_none()
        && r.process(f).vram_mib.is_some()
    {
        (
            format!(
                "PID {}   {} {} MiB   {}",
                r.process(f).pid,
                a.tr("跨卡合计", "Total"),
                val(r.process(f).vram_mib, 0),
                a.tr("无单卡明细", "No per-card breakdown")
            ),
            GOLD,
        )
    } else {
        let ids = f
            .stacks
            .iter()
            .map(|(v, s)| format!("{}:{}", v.code(), text(&s.id_space)))
            .collect::<Vec<_>>()
            .join(" ");
        let legend = a.tr(
            "+ 跨卡  * 标记  -- 未提供",
            "+ multi-card  * marked  -- unavailable",
        );
        let mut desc = format!(
            "{} {}    {legend}",
            f.devices.len(),
            a.tr("张卡", "devices")
        );
        if width(&desc) + width(&ids) + 9 < c.w {
            desc.push_str(&format!("    IDs {ids}"))
        } else if let Some(d) = a.card()
            && let Some(s) = f.stacks.get(&d.vendor)
        {
            let val = format!("    IDs {}:{}", d.vendor.code(), text(&s.id_space));
            if width(&desc) + width(&val) < c.w {
                desc.push_str(&val)
            }
        }
        (desc, MUTED)
    };
    c.label(1, y, &message, ink(color));
    c.fill(y + 1, Style::new().bg(BAND));
    let keys = if a.overlay != Overlay::None {
        &[
            ("Esc", "返回", "back"),
            ("PgUp/Dn", "翻页", "page"),
            ("?", "帮助", "help"),
            ("q", "退出", "quit"),
        ][..]
    } else {
        &[
            ("q", "退出", "quit"),
            ("?", "帮助", "help"),
            ("Enter", "详情", "details"),
            ("Space", "标记", "mark"),
            ("s", "查找", "find"),
            ("p", "暂停", "pause"),
            ("d", "设备", "cards"),
            ("i", "本卡", "isolate"),
            ("o", "排序", "sort"),
            ("v", "已标记", "marked"),
            ("+/-", "频率", "rate"),
            ("r", "重绘", "redraw"),
        ][..]
    };
    let mut x = 1;
    for &(key, zh, en) in keys {
        let desc = a.tr(zh, en);
        if x + width(key) + 1 + width(desc) > c.w {
            break;
        }
        c.label(x, y + 1, key, bold(TEAL));
        x += width(key) + 1;
        c.label(x, y + 1, desc, ink(WHITE));
        x += width(desc) + 2;
    }
}
pub fn render(a: &mut App, width: u16, height: u16) -> Buffer {
    let mut c = Canvas::new(width, height, a.ascii, a.mono);
    a.hits.clear();
    if c.h < 12 || c.w < 55 {
        c.label(0, 0, "xxtop  q quit", bold(TEAL));
        c.label(
            0,
            1,
            a.tr("请将终端扩大到 56x12", "Resize to at least 56x12"),
            ink(GOLD),
        );
        return c.buf;
    }
    navbar(&mut c, a);
    let end = c.h - 2;
    if a.overlay != Overlay::None || a.view == View::System {
        views::document(&mut c, a, 2, end);
    } else if a.frame.devices.is_empty() {
        c.label(
            1,
            3,
            a.tr("正在读取设备信息…", "Reading accelerator metrics..."),
            ink(TEAL),
        );
    } else {
        host_line(&mut c, a, 1);
        let mut top = 2;
        if a.frame.stacks.len() + 9 <= end {
            top = stack_lines(&mut c, a, top)
        }
        match a.view {
            View::Overview | View::Tree => table::overview(&mut c, a, top, end),
            View::History => views::history(&mut c, a, top, end),
            View::Users => views::users(&mut c, a, top, end),
            View::System => unreachable!(),
        }
    }
    footer(&mut c, a);
    c.buf
}
