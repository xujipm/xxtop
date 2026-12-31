//! Own the alternate buffer and only the alternate buffer. Erase from home
//! to the end of the viewport. Never send ED 3 (erase shell history).
use super::{render, state::App};
use crossterm::{
    cursor::{Hide, MoveTo, Show},
    queue,
    style::{Attribute, ResetColor, SetAttribute},
    terminal::{
        self, Clear, ClearType, DisableLineWrap, EnableLineWrap, EnterAlternateScreen,
        LeaveAlternateScreen,
    },
};
use ratatui::{
    backend::{Backend, CrosstermBackend},
    buffer::{Buffer, Cell},
};
use std::io::{self, BufWriter, Stdout, Write};

fn changes<'a>(prev: &'a Buffer, next: &'a Buffer) -> impl Iterator<Item = (u16, u16, &'a Cell)> {
    // Redraw the vacated half of an old CJK glyph even if both buffers
    // describe it as a blank cell. Never print over a new wide glyph's tail.
    let w = next.area.width as usize;
    let mut covered = 0usize;
    let mut invalid = 0usize;
    prev.content
        .iter()
        .zip(&next.content)
        .enumerate()
        .filter_map(move |(i, (old, new))| {
            let dirty = i < invalid || old != new;
            if dirty && old.symbol().len() > 1 {
                invalid = invalid.max(i + super::canvas::width(old.symbol()))
            }
            if i < covered || !dirty {
                return None;
            }
            if new.symbol().len() > 1 {
                covered = i + super::canvas::width(new.symbol())
            }
            Some(((i % w) as u16, (i / w) as u16, new))
        })
}

pub struct Screen {
    backend: CrosstermBackend<BufWriter<Stdout>>,
    previous: Option<Buffer>,
    mouse: bool,
    entered: bool,
    size: (u16, u16),
}
impl Screen {
    pub fn enter(mouse: bool) -> io::Result<Self> {
        let mut screen = Self {
            backend: CrosstermBackend::new(BufWriter::with_capacity(65536, io::stdout())),
            previous: None,
            entered: false,
            mouse,
            size: terminal::size()?,
        };
        terminal::enable_raw_mode()?;
        screen.entered = true;
        let out = &mut screen.backend;
        queue!(
            out,
            EnterAlternateScreen,
            DisableLineWrap,
            Hide,
            SetAttribute(Attribute::Reset),
            ResetColor
        )?;
        // Clicks and wheel only. Avoid high-volume motion reports on remote links.
        if mouse {
            out.write_all(b"\x1b[?1000h\x1b[?1006h")?
        }
        Write::flush(out)?;
        Ok(screen)
    }
    pub fn resized(&self) -> bool {
        terminal::size().is_ok_and(|size| size != self.size)
    }
    pub fn draw(&mut self, app: &mut App, reset: bool) -> io::Result<()> {
        let size = terminal::size()?;
        if reset || size != self.size {
            self.previous = None;
            self.size = size;
        }
        if size.0 == 0 || size.1 == 0 {
            return Ok(());
        }
        let next = render::render(app, size.0, size.1);
        if self.previous.is_none() {
            queue!(
                self.backend,
                ResetColor,
                MoveTo(0, 0),
                Clear(ClearType::FromCursorDown)
            )?;
        }
        let prev = self
            .previous
            .get_or_insert_with(|| Buffer::empty(next.area));
        if *prev != next {
            self.backend.draw(changes(prev, &next))?
        }
        Write::flush(&mut self.backend)?;
        self.previous = Some(next);
        Ok(())
    }
}
impl Drop for Screen {
    fn drop(&mut self) {
        if self.entered {
            let out = &mut self.backend;
            if self.mouse {
                let _ = out.write_all(b"\x1b[?1006l\x1b[?1000l");
            }
            let _ = queue!(
                out,
                SetAttribute(Attribute::Reset),
                ResetColor,
                MoveTo(0, 0),
                Clear(ClearType::FromCursorDown),
                EnableLineWrap,
                Show,
                LeaveAlternateScreen,
                Show
            );
            let _ = Write::flush(out);
            let _ = terminal::disable_raw_mode();
        }
    }
}
