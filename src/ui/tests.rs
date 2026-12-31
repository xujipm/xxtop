use super::{input::Action, render, state::*};
use crate::{cli::Options, demo};
use clap::Parser;
use crossterm::event::{Event, KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;

fn app(zh: bool) -> App {
    let opts = Options::parse_from(["xxtop", "--demo", "--lang", if zh { "zh" } else { "en" }]);
    let mut app = App::new(&opts);
    let mut f = demo::sample(0, None);
    f.normalize(false).unwrap();
    opts.select(&mut f).unwrap();
    app.accept(f);
    app
}
fn press(app: &mut App, k: KeyCode) -> Action {
    app.handle(Event::Key(KeyEvent::new(k, KeyModifiers::NONE)))
}
fn keys(app: &mut App, s: &str) {
    for ch in s.chars() {
        press(app, KeyCode::Char(ch));
    }
}
fn lines(buf: &Buffer) -> Vec<String> {
    buf.content
        .chunks(buf.area.width as usize)
        .map(|row| {
            let mut result = String::new();
            let mut skip = false;
            for cell in row {
                if skip {
                    skip = false;
                    continue;
                }
                result.push_str(cell.symbol());
                skip = super::canvas::width(cell.symbol()) == 2;
            }
            result
        })
        .collect()
}
#[test]
fn dimensions_and_persistent_footer() {
    for zh in [false, true] {
        let mut a = app(zh);
        for (w, h) in [
            (80, 24),
            (124, 34),
            (256, 70),
            (56, 12),
            (164, 44),
            (80, 24),
            (57, 14),
            (137, 35),
        ] {
            let buf = render::render(&mut a, w, h);
            let rows = lines(&buf);
            assert_eq!(buf.area.width, w - 1);
            assert_eq!(rows.len(), h as usize);
            assert!(rows[0].contains("xxtop"));
            assert!(rows.last().unwrap().contains("q "));
            assert_eq!(rows.iter().filter(|r| r.contains("q ")).count(), 1);
            let all = rows.join("\n");
            for label in ["PID", "79360", "AMD:4", if zh { "整卡%" } else { "CARD%" }] {
                assert!(all.contains(label), "missing {label} in {w}x{h}\n{all}")
            }
            if w >= 80 && h >= 24 {
                for label in [
                    "HY:0",
                    "NP:0.0",
                    "NV:0",
                    "AMD:5",
                    "Kernel",
                    "Driver",
                    "DTK",
                    "hy-smi",
                    "CANN",
                    "nvidia-smi",
                    "ROCm",
                ] {
                    assert!(all.contains(label), "missing {label} in {w}x{h}")
                }
            }
        }
        for (w, h) in [(0, 0), (1, 1), (20, 8), (u16::MAX, u16::MAX)] {
            render::render(&mut a, w, h);
        }
    }
}
#[test]
fn multi_card_marks_and_pid_reuse() {
    let mut a = app(false);
    keys(&mut a, "s24816");
    press(&mut a, KeyCode::Enter);
    keys(&mut a, " v");
    assert!(a.marked_only);
    assert_eq!(a.marks.len(), 1);
    assert_eq!(a.rows.len(), 2);
    keys(&mut a, "i");
    assert_eq!(a.rows.len(), 1);
    assert_eq!(a.rows[0].memory(&a.frame), Some(48640.));
    keys(&mut a, "i");
    assert_eq!(a.rows.len(), 2);
    press(&mut a, KeyCode::Enter);
    let page = lines(&render::render(&mut a, 136, 25)).join("\n");
    for s in ["94720", "48640", "46080", "HY:0", "HY:1"] {
        assert!(page.contains(s))
    }
    let mut next = demo::sample(1, None);
    next.processes
        .iter_mut()
        .find(|p| p.pid == 24816)
        .unwrap()
        .start_ticks += 1;
    a.accept(next);
    assert!(a.marks.is_empty() && !a.marked_only);
    assert_eq!(a.overlay, Overlay::None);
}
#[test]
fn usage_per_pid_not_per_row() {
    let mut a = app(false);
    a.switch(View::Users);
    let u = a.users.iter().find(|u| u.name == "train").unwrap();
    assert_eq!(u.jobs, 2);
    assert_eq!(u.ids.len(), 2);
    assert_eq!(u.rss, Some(9168. + 3010.));
    assert_eq!(u.vram, Some(48640. + 46080. + 5120. + 2688.));
}
#[test]
fn all_views_many_sizes() {
    let mut a = app(true);
    for key in "12345??1".chars() {
        press(&mut a, KeyCode::Char(key));
        for (w, h) in [
            (56, 12),
            (60, 18),
            (80, 24),
            (96, 26),
            (108, 40),
            (124, 36),
            (180, 47),
            (260, 70),
        ] {
            let rows = lines(&render::render(&mut a, w, h));
            assert!(rows.last().unwrap().contains("q "));
            assert!(rows[0].contains("xxtop"));
        }
    }
    assert_eq!(a.history.values().next().unwrap().len(), 1);
    assert_eq!(press(&mut a, KeyCode::Char('r')), Action::Reset);
    assert!(matches!(press(&mut a, KeyCode::Char('q')), Action::Quit));
}
#[test]
fn selection_follows_row_on_refresh() {
    let mut a = app(true);
    keys(&mut a, "jj");
    let (pid, id) = {
        let row = a.row().unwrap();
        (row.process(&a.frame).pid, row.id(&a.frame).to_string())
    };
    let mut f = demo::sample(5, None);
    f.processes.reverse();
    a.accept(f);
    let row = a.row().unwrap();
    assert_eq!(row.process(&a.frame).pid, pid);
    assert_eq!(row.id(&a.frame), id);
    for n in 1..=305 {
        a.accept(demo::sample(n, None))
    }
    assert!(a.history.values().all(|trace| trace.len() == HISTORY));
}

fn hygon(extra: &[&str]) -> App {
    let opts = Options::parse_from(
        [
            "xxtop", "--lang", "zh", "--demo", "--vendor", "hygon", "--sort", "pid",
        ]
        .into_iter()
        .chain(extra.iter().copied()),
    );
    let mut app = App::new(&opts);
    app.load_demo_history(&opts);
    let mut frame = demo::sample(0, opts.demo_node());
    frame.normalize(false).unwrap();
    opts.select(&mut frame).unwrap();
    app.accept(frame);
    app
}

#[test]
fn overview_layout_card_link_and_filter() {
    use super::canvas::{BAND, NIGHT, SELECT, TEAL};
    let mut a = hygon(&[]);
    a.mono = false;
    keys(&mut a, " ");
    let b = render::render(&mut a, 138, 38);
    let screen = lines(&b);
    for field in ["Driver", "DTK", "hy-smi", "Kernel"] {
        assert!(screen[2].contains(field))
    }
    for field in ["OS", "HYHAL", "VBIOS", "Firmware"] {
        assert!(screen[3].contains(field))
    }
    for field in ["CPU", "RAM", "SWAP", "Load"] {
        assert!(screen[4].contains(field))
    }
    for field in ["设备", "Avg", "VRAM", "kW", "Peak"] {
        assert!(screen[5].contains(field))
    }
    for field in [
        "MODEL", "HCU", "HISTORY", "VRAM MiB", "W/CAP", "MHz", "PIDS",
    ] {
        assert!(screen[6].contains(field))
    }
    assert!(screen[7].starts_with("▸HY:0"));
    assert!(screen[8].starts_with("+HY:1"));
    assert!(screen[7].contains("94%") && screen[7].contains("55296/65520"));
    assert_eq!(b[(0, 0)].bg, TEAL);
    assert_eq!(b[(0, 5)].bg, BAND);
    assert_eq!(b[(0, 6)].bg, NIGHT);
    assert!(screen[15].contains("平均利用率") && screen[15].contains("显存占用"));
    let band = screen
        .iter()
        .position(|s| s.contains("进程 7 PID"))
        .unwrap();
    assert!(band >= 20 && screen[band].contains("94720 MiB"));
    assert_eq!(b[(0, (band + 2) as u16)].bg, SELECT);
    for (i, id, amount) in [(2, "HY:0", "48640"), (3, "HY:1", "46080")] {
        let line = &screen[band + i];
        for key in ["*", "24816", id, amount, "sglang"] {
            assert!(line.contains(key), "{key} in {line}")
        }
    }
    assert_eq!(a.page, 11);
    assert_eq!(a.overall.len(), HISTORY);
    keys(&mut a, "dj");
    let focus = lines(&render::render(&mut a, 138, 38));
    assert!(focus[15].contains("HY:1 利用率"), "{}", focus[15]);
    assert!(focus[15].contains("HY:1 显存占用"));
    keys(&mut a, "i");
    assert_eq!(a.isolate.as_deref(), Some("HY:1"));
    assert!(a.rows.iter().all(|r| r.id(&a.frame) == "HY:1"));
    keys(&mut a, "c");
    let compact = lines(&render::render(&mut a, 138, 38)).join("\n");
    assert!(!compact.contains("平均利用率"));
    assert!(compact.contains("46080") && compact.contains("整卡%"));
}

#[test]
fn small_ssh_windows_prioritize_versions_cards_and_allocations() {
    let mut a = hygon(&[]);
    for (w, h) in [(80, 24), (91, 24), (99, 25), (110, 25), (120, 26)] {
        let screen = lines(&render::render(&mut a, w, h)).join("\n");
        for key in [
            "6.3.31-V1.5.3",
            "25.04.2",
            "1.19.0",
            "5.14.0-503.el9.x86_64",
            "BW101",
            "24816",
            "48640",
            "46080",
            "进程MiB",
            "整卡%",
        ] {
            assert!(screen.contains(key), "missing {key} at {w}x{h}\n{screen}");
        }
        for i in 0..8 {
            assert!(screen.contains(&format!("HY:{i}")))
        }
        assert_eq!(a.card_page, 8);
        assert!(a.page >= 4);
    }
    for w in [
        56, 65, 67, 70, 78, 80, 85, 90, 93, 101, 113, 119, 121, 124, 133, 136, 140, 161, 175, 201,
        260,
    ] {
        for h in [12, 15, 16, 19, 20, 24, 28, 31, 34, 38, 46, 64] {
            let screen = lines(&render::render(&mut a, w, h));
            let task = screen
                .iter()
                .find(|s| s.contains("48640"))
                .unwrap_or_else(|| panic!("job absent {w}x{h}"));
            assert!(
                task.contains("HY:0")
                    && task.contains("24816")
                    && task.contains("94%")
                    && task.contains("55296/65520"),
                "{w}x{h}: {task}"
            );
            assert_eq!(screen.iter().filter(|s| s.starts_with(" q ")).count(), 1);
            assert!(screen[h as usize - 1].contains("退出"));
            assert!(a.hits.iter().all(|&(_, _, y, _)| y < h as usize - 2));
        }
    }
}

#[test]
fn node_totals_respect_capacity_missing_values_and_hotplug() {
    let mut a = app(false);
    let mut f = a.frame.clone();
    f.devices.truncate(2);
    let d = &mut f.devices[0];
    d.vram_total_mib = Some(100.);
    d.vram_used_mib = Some(10.);
    d.util_pct = Some(100.);
    d.power_w = Some(120.);
    let d = &mut f.devices[1];
    d.vram_total_mib = Some(300.);
    d.vram_used_mib = Some(150.);
    d.util_pct = Some(10.);
    d.power_w = Some(40.);
    a.accept(f.clone());
    assert_eq!(a.overall.len(), 1);
    assert_eq!(a.summary.point.vram, Some(40.));
    assert_eq!(a.summary.point.util, Some(55.));
    assert_eq!(a.summary.point.power, Some(160.));
    f.devices[1].vram_used_mib = None;
    f.devices[1].util_pct = None;
    f.devices[1].power_w = None;
    a.accept(f.clone());
    assert_eq!(a.overall.len(), 2);
    assert_eq!(a.summary.point.vram, None);
    assert_eq!(a.summary.point.power, None);
    assert_eq!(a.summary.point.util, Some(100.));
    assert_eq!(a.summary.active_readings, 1);
    let same = f.devices[0].identity();
    let old = f.devices[1].identity();
    f.devices[1].uuid = "replacement".into();
    a.accept(f);
    assert_eq!(a.overall.len(), 1);
    assert_eq!(a.history[&same].len(), 4);
    assert!(!a.history.contains_key(&old));
}

#[test]
fn mixed_and_filtered_previews_never_imply_unread_metrics() {
    let mut a = app(false);
    render::render(&mut a, 80, 24);
    assert_eq!(a.card_page, 8);
    let mut a = hygon(&["--no-processes", "-d", "HY:1-2", "--no-color", "--ascii"]);
    assert_eq!(a.history.len(), 2);
    assert_eq!(a.overall.len(), HISTORY);
    assert!(a.history.values().all(|t| t.len() == HISTORY));
    let b = render::render(&mut a, 124, 34);
    let screen = lines(&b).join("\n");
    assert!(!screen.contains("HY:0"));
    assert!(!screen.contains("进程MiB"));
    assert!(screen.contains("-- PID") && screen.contains("HY:1 利用率"));
    assert!(screen.contains('#') && screen.contains('*'));
    assert!(!screen.contains(['▮', '·', '▸', '█', '│']));
    assert!(
        b.content
            .iter()
            .all(|cell| cell.bg == ratatui::style::Color::Reset
                && cell.fg == ratatui::style::Color::Reset)
    );
}
