use super::{canvas::*, dashboard, header, state::*, views};
use crate::model::*;
use ratatui::{buffer::Buffer, style::Style};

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
    let message = if c.ascii {
        message.replace("↑↓", "Up/Dn")
    } else {
        message
    };
    c.elide(1, y, c.w - 1, &message, ink(color));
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
            if a.paused {
                ("p", "继续", "resume")
            } else {
                ("p", "暂停", "pause")
            },
            if a.card_focus {
                ("d", "进程", "jobs")
            } else {
                ("d", "设备", "cards")
            },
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
    header::navbar(&mut c, a);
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
        let top = header::metadata(&mut c, a);
        match a.view {
            View::Overview | View::Tree => dashboard::overview(&mut c, a, top, end),
            View::History => views::history(&mut c, a, top, end),
            View::Users => views::users(&mut c, a, top, end),
            View::System => unreachable!(),
        }
    }
    footer(&mut c, a);
    c.buf
}
