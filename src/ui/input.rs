use super::state::*;
use crate::cli::{Layout, Sort};
use crossterm::event::{
    Event, KeyCode as K, KeyEventKind, KeyModifiers as M, MouseButton, MouseEventKind as Mouse,
};
use std::time::Duration;

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    None,
    Draw,
    Reset,
    Quit,
}
fn shift(n: usize, delta: isize, length: usize) -> usize {
    n.saturating_add_signed(delta).min(length.saturating_sub(1))
}
impl App {
    fn step(&mut self, delta: isize) {
        if self.overlay != Overlay::None || self.view == View::System {
            self.scroll = shift(self.scroll, delta, self.max_scroll + 1)
        } else if self.view == View::Users {
            self.selected_user = shift(self.selected_user, delta, self.users.len())
        } else if self.card_focus || self.view == View::History {
            self.selected_card = shift(self.selected_card, delta, self.frame.devices.len())
        } else {
            self.selected = shift(self.selected, delta, self.rows.len())
        }
    }
    fn change_sort(&mut self, sort: Sort, reverse: bool) {
        self.sort = sort;
        self.reverse = reverse;
        self.selected = 0;
        self.sorting = false;
        self.card_focus = false;
        self.rebuild();
    }
    fn escape(&mut self) {
        if self.overlay != Overlay::None {
            self.overlay = Overlay::None;
            self.scroll = 0;
            return;
        }
        if self.sorting {
            self.sorting = false;
            return;
        }
        if self.searching.take().is_some() {
            self.rebuild();
            return;
        }
        if self.marked_only {
            self.marked_only = false
        } else if !self.query.is_empty() {
            self.query.clear()
        } else if self.isolate.is_some() {
            self.isolate = None
        } else if self.user.is_some() {
            self.user = None
        } else if self.view != View::Overview {
            self.switch(View::Overview);
            return;
        } else if self.card_focus {
            self.card_focus = false
        } else {
            self.marks.clear()
        }
        self.rebuild()
    }
    fn open(&mut self) {
        self.scroll = 0;
        if self.overlay != Overlay::None {
            self.overlay = Overlay::None
        } else if self.view == View::Users {
            if let Some(u) = self.users.get(self.selected_user) {
                self.user = Some(u.name.clone());
                self.switch(View::Overview)
            }
        } else if self.view == View::System {
            self.switch(View::Overview)
        } else if self.card_focus || self.view == View::History || self.rows.is_empty() {
            if !self.frame.devices.is_empty() {
                self.overlay = Overlay::Card
            }
        } else {
            self.overlay = Overlay::Job
        }
    }
    fn isolate(&mut self) {
        if let Some(d) = self.card() {
            let dev = d.id.clone();
            self.isolate = if self.isolate.as_ref() == Some(&dev) {
                None
            } else {
                Some(dev)
            };
            self.selected_card = self.card_index();
            self.card_focus = false;
            self.selected = 0;
            if self.view == View::History {
                self.switch(View::Overview)
            } else {
                self.rebuild()
            }
        }
    }
    fn toggle_focus(&mut self) {
        if self.view == View::Tree {
            let card = self.card_index();
            self.switch(View::Overview);
            self.selected_card = card;
            self.card_focus = true;
            return;
        }
        if self.view == View::History {
            self.switch(View::Overview);
            self.card_focus = true;
            return;
        }
        if self.view != View::Overview {
            return;
        }
        if !self.card_focus {
            self.selected_card = self.card_index()
        }
        self.card_focus = !self.card_focus;
    }
    fn click(&mut self, x: usize, y: usize) {
        if self.overlay != Overlay::None {
            return;
        }
        let item = self
            .hits
            .iter()
            .rev()
            .find(|(lo, hi, row, _)| *row == y && (*lo..*hi).contains(&x))
            .map(|h| h.3);
        match item {
            Some(Hit::Tab(v)) => self.switch(v),
            Some(Hit::Row(i)) => {
                self.selected = i;
                self.card_focus = false
            }
            Some(Hit::Device(i)) => {
                self.selected_card = i;
                self.card_focus = true
            }
            Some(Hit::Sort(s)) => self.change_sort(s, self.sort == s && !self.reverse),
            Some(Hit::User(i)) => self.selected_user = i,
            None => {}
        }
    }
    fn search(&mut self, k: K, mods: M) {
        if k == K::Esc {
            self.escape();
            return;
        }
        if let Some(q) = &mut self.searching {
            match k {
                K::Enter => self.query = self.searching.take().unwrap_or_default(),
                K::Char('u') if mods.contains(M::CONTROL) => q.clear(),
                K::Char(c) if !c.is_control() && q.len() < 240 => q.push(c),
                K::Backspace => {
                    q.pop();
                }
                _ => {}
            }
        }
        self.selected = 0;
        self.rebuild()
    }
    fn mark(&mut self) {
        if self.card_focus || !matches!(self.view, View::Overview | View::Tree) {
            return;
        }
        let Some(row) = self.row().filter(|r| !r.parent) else {
            return;
        };
        let key = row.process(&self.frame).key();
        if !self.marks.remove(&key) {
            self.marks.insert(key);
        }
        if self.marks.is_empty() {
            self.marked_only = false
        }
        self.rebuild()
    }
    pub fn handle(&mut self, event: Event) -> Action {
        let key = match event {
            Event::Resize(..) => return Action::Reset,
            Event::Mouse(m) => {
                match m.kind {
                    Mouse::Down(MouseButton::Left) => self.click(m.column.into(), m.row.into()),
                    Mouse::ScrollUp => self.step(-3),
                    Mouse::ScrollDown => self.step(3),
                    _ => return Action::None,
                }
                return Action::Draw;
            }
            Event::Key(k) if k.kind != KeyEventKind::Release => k,
            _ => return Action::None,
        };
        let k = key.code;
        if key.modifiers.contains(M::CONTROL) {
            if matches!(k, K::Char('c' | 'd' | '\\')) {
                return Action::Quit;
            }
            if k == K::Char('l') {
                return Action::Reset;
            }
        }
        if self.searching.is_some() {
            self.search(k, key.modifiers);
            return Action::Draw;
        }
        if k == K::Char('q') {
            return Action::Quit;
        }
        if k == K::Esc {
            self.escape();
            return Action::Draw;
        }
        if self.sorting {
            self.sorting = false;
            if let K::Char(c) = k
                && let Some(sort) = match c.to_ascii_lowercase() {
                    'n' => Some(Sort::Device),
                    'u' => Some(Sort::User),
                    'p' => Some(Sort::Pid),
                    'g' => Some(Sort::Vram),
                    's' => Some(Sort::Util),
                    'c' => Some(Sort::Cpu),
                    'm' => Some(Sort::Rss),
                    't' => Some(Sort::Time),
                    _ => None,
                }
            {
                self.change_sort(sort, c.is_ascii_uppercase())
            }
            return Action::Draw;
        }
        let page = if self.overlay == Overlay::None && self.card_focus {
            self.card_page
        } else {
            self.page
        }
        .max(1) as isize;
        match k {
            K::Char('r') | K::F(5) => return Action::Reset,
            K::Char('?') | K::F(1) => {
                self.overlay = if self.overlay == Overlay::Help {
                    Overlay::None
                } else {
                    Overlay::Help
                };
                self.scroll = 0
            }
            K::Up | K::Char('k') => self.step(-1),
            K::Down | K::Char('j') => self.step(1),
            K::PageDown => self.step(page),
            K::PageUp => self.step(-page),
            K::Home => self.step(-isize::MAX),
            K::End => self.step(isize::MAX),
            K::Enter => self.open(),
            K::Char('p') => self.paused = !self.paused,
            K::Char('+' | '=') => {
                self.interval = self
                    .interval
                    .saturating_sub(Duration::from_secs(1))
                    .max(Duration::from_secs(1))
            }
            K::Char('-' | '_') => {
                self.interval =
                    (self.interval + Duration::from_secs(1)).min(Duration::from_secs(60))
            }
            K::Left => self.cmd_offset = self.cmd_offset.saturating_sub(8),
            K::Right => self.cmd_offset = (self.cmd_offset + 8).min(4096),
            K::Char('^') => self.cmd_offset = 0,
            _ if self.overlay != Overlay::None => return Action::None,
            K::Char(c @ '1'..='5') => self.switch(View::ALL[c as usize - '1' as usize]),
            K::Char('g') => self.switch(View::History),
            K::Char('t') => self.switch(if self.view == View::Tree {
                View::Overview
            } else {
                View::Tree
            }),
            K::Char('u') => self.switch(if self.view == View::Users {
                View::Overview
            } else {
                View::Users
            }),
            K::Tab => self.switch(View::ALL[(self.view as usize + 1) % 5]),
            K::BackTab => self.switch(View::ALL[(self.view as usize + 4) % 5]),
            K::Char('a') => self.layout = Layout::Auto,
            K::Char('c') => self.layout = Layout::Compact,
            K::Char('f') => self.layout = Layout::Full,
            K::Char('s') | K::F(3) => {
                if !matches!(self.view, View::Overview | View::Tree | View::Users) {
                    self.switch(View::Overview)
                }
                self.searching = Some(self.query.clone());
                self.card_focus = false
            }
            K::Char(' ') => self.mark(),
            K::Char('v') if !self.marks.is_empty() => {
                self.marked_only = !self.marked_only;
                self.selected = 0;
                self.rebuild()
            }
            K::Char('d') => self.toggle_focus(),
            K::Char('i') => self.isolate(),
            K::Char('o') => self.sorting = true,
            K::Char(',') => self.change_sort(
                Sort::ALL[(self.sort as usize + Sort::ALL.len() - 1) % Sort::ALL.len()],
                false,
            ),
            K::Char('.') => {
                self.change_sort(Sort::ALL[(self.sort as usize + 1) % Sort::ALL.len()], false)
            }
            K::Char('/') => self.change_sort(self.sort, !self.reverse),
            _ => return Action::None,
        }
        Action::Draw
    }
}
