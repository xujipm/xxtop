use super::{canvas::*, state::*, table::plain_line};
use crate::{model::*, output};
use ratatui::style::{Color, Style};

type Lines = Vec<(Color, String)>;
fn card_line(d: &Device) -> String {
    format!(
        "{}  {}   {}%   {} MiB   {} C   {} / {} W",
        d.id,
        text(&d.name),
        val(d.util_pct, 0),
        output::memory(d),
        val(d.temp_c, 0),
        val(d.power_w, 1),
        val(d.power_cap_w, 0)
    )
}
fn allocation(a: &App, p: &Process, alloc: &Allocation) -> String {
    let card = a.frame.devices.iter().find(|d| d.id == alloc.device);
    let stats = if let Some(d) = card {
        format!(
            "{}   {} {} MiB   {}%   {} C   {} W",
            text(&d.name),
            a.tr("整卡", "Card"),
            output::memory(d),
            val(d.util_pct, 0),
            val(d.temp_c, 0),
            val(d.power_w, 1)
        )
    } else {
        a.tr("无法确认卡号", "Device ID unavailable").to_string()
    };
    format!(
        "{}  PID {}  {} MiB   {}{}",
        alloc.device,
        p.pid,
        val(alloc.vram_mib, 0),
        stats,
        if alloc.has_queue { "  [queue]" } else { "" }
    )
}
fn card_info(lines: &mut Lines, d: &Device) {
    lines.push((vendor(d.vendor), card_line(d)));
    lines.push((
        WHITE,
        format!(
            "  PCI {}   Driver {}   VBIOS {}",
            text(&d.pci_bus),
            text(&d.driver_version),
            text(&d.vbios_version)
        ),
    ));
    lines.push((
        MUTED,
        format!(
            "  SCLK {} MHz   MCLK {} MHz   Fan {}%   Junction {} C   Memory {} C",
            val(d.sclk_mhz, 0),
            val(d.mclk_mhz, 0),
            val(d.fan_pct, 0),
            val(d.junction_c, 0),
            val(d.memory_c, 0)
        ),
    ));
    if !d.uuid.is_empty() {
        lines.push((MUTED, format!("  UUID {}", d.uuid)))
    }
    if !d.health.is_empty() || !d.runtime_status.is_empty() {
        lines.push((
            WHITE,
            format!(
                "  Health {}   Runtime {}",
                text(&d.health),
                text(&d.runtime_status)
            ),
        ))
    }
    if let Some(n) = d.physical_id {
        lines.push((
            WHITE,
            format!(
                "  Physical device {n}   Compute units {}",
                d.compute_units
                    .map(|x| x.to_string())
                    .unwrap_or_else(|| "--".into())
            ),
        ))
    }
    for (key, ver) in &d.firmware {
        lines.push((MUTED, format!("  FW  {key}  {ver}")))
    }
}
fn stack_info(lines: &mut Lines, v: Vendor, s: &Stack) {
    lines.push((vendor(v), output::versions(v, s)));
    lines.push((
        MUTED,
        format!(
            "  {}   IDs {}   PID {}",
            text(&s.source),
            text(&s.id_space),
            text(&s.process_source)
        ),
    ));
    if !s.path.is_empty() {
        lines.push((MUTED, format!("  {}  {}", v.tool(), s.path)))
    }
    if !s.toolkit_path.is_empty() {
        lines.push((MUTED, format!("  {}  {}", v.toolkit(), s.toolkit_path)))
    }
}
fn details(a: &App) -> Lines {
    let f = &a.frame;
    let mut lines = Lines::new();
    match a.overlay {
        Overlay::Help => {
            for (zh, en) in [
                (
                    "1 总览   2 趋势   3 进程树   4 用户   5 系统   Tab 切换",
                    "1 Overview   2 History   3 Tree   4 Users   5 System   Tab cycle",
                ),
                (
                    "↑/↓ 或 j/k 移动   PgUp/PgDn 翻页   Home/End 首尾",
                    "Up/Down or j/k select   PgUp/PgDn page   Home/End jump",
                ),
                (
                    "d 切换设备和进程   i 筛选本卡或取消   Enter 详情   Esc 返回",
                    "d toggle focus   i isolate card   Enter details   Esc back or clear",
                ),
                (
                    "Space 标记整个 PID，再按取消。v 只看标记，Esc 清除。",
                    "Space marks or unmarks a PID on all its cards. v shows marked only.",
                ),
                (
                    "标记只影响本次显示，进程退出后自动移除，不发送信号。",
                    "Marks are local to this session and expire with the PID. No signals are sent to jobs.",
                ),
                (
                    "s 或 F3 查找   Ctrl+U 清空   Enter 确定   Esc 取消",
                    "s or F3 search   Ctrl+U clear   Enter apply   Esc cancel",
                ),
                (
                    "o 再按 n 卡号、u 用户、p PID、g 进程显存、s 整卡利用率",
                    "o then n card, u user, p PID, g PID MiB, s card utilization",
                ),
                (
                    "c CPU、m 主存、t 运行时间。大写反序，逗号和句号换列，/ 反序。",
                    "c CPU, m RSS, t elapsed. Uppercase reverses. , . cycle sort, / reverse.",
                ),
                (
                    "←/→ 滚动命令   ^ 复位   a 自动   c 紧凑   f 完整",
                    "Left/Right scroll command   ^ reset   a auto   c compact   f full",
                ),
                (
                    "p 暂停采样   +/- 加快或减慢   r 或 F5 重绘   q 退出",
                    "p pause   +/- faster/slower   r or F5 redraw   q quit",
                ),
                (
                    "HY 海光   NP 昇腾 卡.芯片   NV 英伟达   AMD 使用 DRM 编号",
                    "HY Hygon   NP Ascend card.chip   NV NVIDIA   AMD DRM index",
                ),
                (
                    "+ 表示跨卡，* 表示标记。进程 MiB 只计这一张卡。",
                    " + multi-card   * marked   PID MiB counts this card only.",
                ),
                (
                    "整卡% 是整卡计算利用率。占容量% 是该进程显存占整卡容量的比例。",
                    "CARD% is device utilization. SHARE% is process memory / device capacity.",
                ),
                (
                    "不同卡上重复显示的 CPU 和 RSS 属于同一 PID，不要相加。",
                    "CPU and RSS belong to the PID. Do not sum them across card rows.",
                ),
                (
                    "-- 表示未知。只提供跨卡总量时按 Enter 查看，不均分到每张卡。",
                    "-- unavailable. Enter shows an aggregate if no per-card breakdown exists.",
                ),
                (
                    "默认隐藏参数，--args 可能显示敏感信息。",
                    "Arguments are hidden by default. --args may expose sensitive data.",
                ),
            ] {
                lines.push((
                    if lines.len() < 10 { WHITE } else { SKY },
                    a.tr(zh, en).to_string(),
                ))
            }
        }
        Overlay::Job => {
            if let Some(r) = a.row() {
                let p = r.process(f);
                lines.push((
                    TEAL,
                    format!(
                        "PID {}  {}   {}   PPID {}   {}",
                        p.pid,
                        text(&p.user),
                        text(&p.name),
                        p.ppid,
                        text(&p.state)
                    ),
                ));
                lines.push((
                    WHITE,
                    format!(
                        "CPU {}%    RSS {} MiB    {} {}",
                        val(p.cpu_pct, 1),
                        val(p.rss_mib, 0),
                        a.tr("已运行", "Elapsed"),
                        age(p.elapsed_s)
                    ),
                ));
                lines.push((
                    SKY,
                    format!(
                        "{} {} MiB   {} {}%",
                        a.tr("进程显存合计", "PID memory total"),
                        val(p.vram_mib, 0),
                        a.tr("厂商报告的进程利用率", "Reported process utilization"),
                        val(p.util_pct, 1)
                    ),
                ));
                if let Some(all) = p.all_cards_mib {
                    lines.push((
                        SKY,
                        format!(
                            "{} {all:.0} MiB",
                            a.tr("筛选前跨卡合计", "All cards before filtering")
                        ),
                    ))
                }
                if p.allocations.iter().any(|a| a.vram_mib.is_none()) && p.vram_mib.is_some() {
                    lines.push((
                        GOLD,
                        a.tr(
                            "仅有进程合计，单卡显存未知",
                            "Only the aggregate was reported. Per-card memory is unknown.",
                        )
                        .into(),
                    ))
                }
                lines.push((MUTED, offset(text(p.label()), a.cmd_offset).to_owned()));
                lines.push((WHITE, String::new()));
                for x in &p.allocations {
                    lines.push((
                        if x.device == r.id(f) { TEAL } else { WHITE },
                        allocation(a, p, x),
                    ))
                }
                if let Some(d) = r.card(f) {
                    lines.push((WHITE, String::new()));
                    card_info(&mut lines, d)
                }
            }
        }
        Overlay::Card => {
            if let Some(d) = a.card() {
                card_info(&mut lines, d);
                if let Some(stack) = f.stacks.get(&d.vendor) {
                    stack_info(&mut lines, d.vendor, stack)
                }
                lines.push((TEAL, a.tr("本卡进程", "Processes on this card").into()));
                for p in f.processes.iter().filter(|p| p.on(&d.id)) {
                    lines.push((
                        WHITE,
                        format!(
                            "  {:>7}   {:<12}  {:>8} MiB  {}",
                            p.pid,
                            text(&p.user),
                            val(p.allocated(&d.id), 0),
                            text(p.label())
                        ),
                    ))
                }
            }
        }
        Overlay::None => {
            lines.push((
                WHITE,
                format!(
                    "{}   {}   Kernel {}",
                    text(&f.host.name),
                    text(&f.host.os),
                    text(&f.host.kernel)
                ),
            ));
            for warning in &f.warnings {
                lines.push((GOLD, format!("! {warning}")))
            }
            for (&v, s) in &f.stacks {
                stack_info(&mut lines, v, s)
            }
            lines.push((WHITE, String::new()));
            for d in &f.devices {
                card_info(&mut lines, d)
            }
        }
    }
    lines
}
pub fn document(c: &mut Canvas, a: &mut App, top: usize, end: usize) {
    let title = match a.overlay {
        Overlay::Help => a.tr("键盘与指标", "KEYS & METRICS"),
        Overlay::Card => a.tr("设备详情", "DEVICE DETAIL"),
        Overlay::Job => a.tr("进程详情", "PROCESS DETAIL"),
        Overlay::None => a.tr("系统与固件", "SYSTEM & FIRMWARE"),
    };
    let lines: Vec<_> = details(a)
        .into_iter()
        .flat_map(|(color, s)| {
            wrap(&s, c.w.saturating_sub(4))
                .into_iter()
                .map(move |row| (color, row))
        })
        .collect();
    let room = end.saturating_sub(top + 1);
    a.page = room.max(1);
    a.max_scroll = lines.len().saturating_sub(room);
    a.scroll = a.scroll.min(a.max_scroll);
    c.fill(top, Style::new().bg(BAND));
    c.label(
        1,
        top,
        &format!(
            "{title}   {}-{}/{}   Esc {}",
            a.scroll + 1,
            (a.scroll + room).min(lines.len()),
            lines.len(),
            a.tr("返回", "back")
        ),
        bold(TEAL),
    );
    for (i, (color, s)) in lines.into_iter().skip(a.scroll).take(room).enumerate() {
        plain_line(c, top + 1 + i, &s, color)
    }
}
pub fn users(c: &mut Canvas, a: &mut App, top: usize, end: usize) {
    let cap = end.saturating_sub(top + 1);
    a.page = cap.max(1);
    let first = window(a.selected_user, cap, a.users.len());
    c.fill(top, Style::new().bg(BAND));
    c.label(
        3,
        top,
        a.tr(
            "用户             进程   显存 MiB     CPU%     RSS MiB    所用卡",
            "USER             PIDs   VRAM MiB     CPU%     RSS MiB    DEVICES",
        ),
        bold(TEAL),
    );
    for (i, u) in a.users.iter().enumerate().skip(first).take(cap) {
        let y = top + 1 + i - first;
        if i == a.selected_user {
            c.fill(y, Style::new().bg(SELECT));
            c.label(0, y, ">", bold(WHITE))
        }
        c.put(3, y, 15, text(&u.name), ink(VIOLET));
        c.right(19, y, 5, &u.jobs.to_string(), ink(WHITE));
        c.right(25, y, 10, &val(u.vram, 0), ink(SKY));
        c.right(36, y, 8, &val(u.cpu, 1), ink(WHITE));
        c.right(45, y, 11, &val(u.rss, 0), ink(WHITE));
        c.label(
            60,
            y,
            &u.ids.iter().cloned().collect::<Vec<_>>().join(" "),
            ink(TEAL),
        );
        a.hits.push((0, c.w, y, Hit::User(i)));
    }
    let y = top + 2 + a.users.len();
    if y < end {
        plain_line(
            c,
            y,
            a.tr(
                "Enter 按用户筛选。CPU 和 RSS 按 PID 去重。",
                "Enter filters by user. CPU and RSS count each PID once.",
            ),
            MUTED,
        )
    }
}
pub fn history(c: &mut Canvas, a: &mut App, top: usize, end: usize) {
    let slots = a
        .frame
        .devices
        .len()
        .min((end - top).saturating_sub(6).max(1));
    a.card_page = slots;
    let first = window(a.selected_card, slots, a.frame.devices.len());
    let sp = (c.w.saturating_sub(30)) / 2;
    c.fill(top, Style::new().bg(BAND));
    c.label(
        2,
        top,
        a.tr("卡号        利用率 %", "CARD        UTIL %"),
        bold(TEAL),
    );
    c.label(18 + sp, top, a.tr("显存 %", "MEM %"), bold(SKY));
    for (i, d) in a.frame.devices.iter().enumerate().skip(first).take(slots) {
        let y = top + 1 + i - first;
        if i == a.selected_card {
            c.fill(y, Style::new().bg(SELECT));
            c.label(0, y, ">", bold(WHITE))
        }
        c.put(2, y, 8, &d.id, bold(vendor(d.vendor)));
        c.right(10, y, 5, &val(d.util_pct, 0), ink(heat(d.util_pct)));
        c.right(18 + sp, y, 5, &val(d.vram_pct, 0), ink(SKY));
        if let Some(trace) = a.history.get(&d.identity()) {
            c.spark(16, y, sp, trace.iter().map(|p| p.util), 100., TEAL);
            c.spark(24 + sp, y, sp, trace.iter().map(|p| p.vram), 100., SKY);
        }
        a.hits.push((0, c.w, y, Hit::Device(i)));
    }
    inspector(c, a, top + slots + 2, end);
}

pub fn inspector(c: &mut Canvas, a: &App, top: usize, end: usize) {
    if top >= end {
        return;
    }
    let mut y = top;
    let card = a.card();
    if !a.card_focus
        && let Some(r) = a.row()
        && !r.parent
    {
        let p = r.process(&a.frame);
        let summary = format!(
            " PID {}   {}   {}   {} {} MiB   {}",
            p.pid,
            text(&p.user),
            text(&p.name),
            a.tr("合计", "Total"),
            val(p.vram_mib, 0),
            p.allocations
                .iter()
                .take(16)
                .map(|x| format!("{} {} MiB", x.device, val(x.vram_mib, 0)))
                .collect::<Vec<_>>()
                .join("   ")
        );
        c.fill(y, Style::new().bg(SUBTLE));
        c.label(0, y, &summary, ink(SKY));
        y += 1;
        if end - y >= 7 && !p.command.is_empty() {
            c.label(1, y, offset(&p.command, a.cmd_offset), ink(WHITE));
            y += 1
        }
    }
    let Some(d) = card else { return };
    if y >= end {
        return;
    }
    let info = format!(
        "{}   PCI {}   {}  VBIOS {}",
        card_line(d),
        text(&d.pci_bus),
        a.tr("固件", "FW"),
        text(&d.vbios_version)
    );
    c.label(1, y, &info, bold(vendor(d.vendor)));
    y += 1;
    if y >= end {
        return;
    }
    let Some(trace) = a.history.get(&d.identity()) else {
        return;
    };
    type Chart = (&'static str, fn(&Point) -> Metric, f64, Color);
    let items: [Chart; 4] = [
        ("UTIL %", |p| p.util, 100., TEAL),
        ("MEM %", |p| p.vram, 100., SKY),
        ("TEMP C", |p| p.temp, 110., GOLD),
        (
            "POWER W",
            |p| p.power,
            d.power_cap_w
                .unwrap_or_else(|| trace.iter().filter_map(|p| p.power).fold(1., f64::max)),
            VIOLET,
        ),
    ];
    if y + 6 <= end {
        c.label(
            1,
            y,
            &format!(
                "{} / {HISTORY} {}   {}",
                trace.len(),
                a.tr("样本", "samples"),
                a.tr("左旧右新", "oldest to newest")
            ),
            ink(MUTED),
        );
        y += 1;
    }
    let height = ((end - y) / 4).clamp(1, 10);
    let w =
        c.w.saturating_sub(18)
            .min(if a.ascii { HISTORY } else { HISTORY / 2 });
    for (name, get, cap, color) in items {
        if y + height > end {
            break;
        }
        c.put(1, y, 8, name, ink(color));
        c.right(9, y, 6, &val(trace.back().and_then(get), 1), ink(WHITE));
        let vals: Vec<_> = trace.iter().map(get).collect();
        if height >= 3 {
            let min = vals.iter().copied().flatten().reduce(f64::min);
            let max = vals.iter().copied().flatten().reduce(f64::max);
            for (i, (label, m)) in [("min", min), ("max", max)].into_iter().enumerate() {
                c.put(2, y + 1 + i, 6, label, ink(MUTED));
                c.right(9, y + 1 + i, 6, &val(m, 1), ink(MUTED));
            }
        }
        c.curve((17, y), (w, height), &vals, cap, color);
        y += height;
    }
}
