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
