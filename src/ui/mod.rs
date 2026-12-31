mod canvas;
mod charts;
mod dashboard;
mod header;
mod input;
mod render;
mod state;
mod table;
mod terminal;
mod views;

use crate::{cli::Options, model::Frame, source::Source};
use crossterm::event;
use input::Action;
use state::App;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender, TryRecvError},
    },
    thread,
    time::{Duration, Instant},
};
use terminal::Screen;

type Sample = Result<Option<Frame>, String>;
struct Worker {
    request: Sender<()>,
    response: Receiver<Sample>,
    done: Receiver<()>,
    stop: Arc<AtomicBool>,
}
impl Worker {
    fn spawn(o: Options, stop: Arc<AtomicBool>) -> Result<Self, String> {
        let (request, rx) = mpsc::channel();
        let (tx, response) = mpsc::channel();
        let (end, done) = mpsc::channel();
        let cancel = stop.clone();
        thread::Builder::new()
            .name("sample".into())
            .spawn(move || {
                match Source::open(&o) {
                    Ok(mut src) => {
                        while rx.recv().is_ok() && !cancel.load(Ordering::Relaxed) {
                            if tx.send(src.next(&o, &cancel)).is_err() {
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e));
                    }
                };
                let _ = end.send(());
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            request,
            response,
            done,
            stop,
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        let _ = self.request.send(());
        let _ = self.done.recv_timeout(Duration::from_millis(400));
    }
}

pub fn run(o: Options, stop: Arc<AtomicBool>) -> Result<(), String> {
    let mut app = App::new(&o);
    if o.demo {
        app.load_demo_history(&o)
    }
    let replay = o.replay.is_some();
    let mouse = !o.no_mouse;
    let worker = Worker::spawn(o, stop.clone())?;
    let mut screen =
        Screen::enter(mouse).map_err(|e| format!("terminal setup failed: {e}. Try --once"))?;
    let mut pending = false;
    let mut last = None;
    let mut dirty = true;
    let mut reset = true;
    let mut poll_size = Instant::now();
    let mut failures = 0u32;
    while !stop.load(Ordering::Relaxed) {
        let wait = if failures == 0 {
            app.interval
        } else {
            app.interval
                .max(Duration::from_secs((1u64 << failures.min(6)).min(60)))
        };
        if !app.paused
            && !app.finished
            && !pending
            && last.is_none_or(|t| Instant::now().duration_since(t) >= wait)
        {
            let _ = worker.request.send(());
            pending = true;
        }
        if pending {
            match worker.response.try_recv() {
                Ok(data) => {
                    pending = false;
                    last = Some(Instant::now());
                    dirty = true;
                    if stop.load(Ordering::Relaxed) {
                        break;
                    }
                    match data {
                        Ok(Some(f)) => {
                            failures = 0;
                            app.accept(f)
                        }
                        Ok(None) => app.finished = true,
                        Err(e) if app.frame.devices.is_empty() => return Err(e),
                        Err(e) => {
                            app.stale = Some(e);
                            failures = failures.saturating_add(1);
                            if replay {
                                app.finished = true
                            }
                        }
                    }
                }
                Err(TryRecvError::Disconnected) => return Err("collector terminated".into()),
                Err(TryRecvError::Empty) => {}
            }
        }
        if poll_size.elapsed() >= Duration::from_millis(250) {
            if screen.resized() {
                reset = true;
                dirty = true
            }
            poll_size = Instant::now();
        }
        if dirty {
            screen.draw(&mut app, reset).map_err(|e| e.to_string())?;
            dirty = false;
            reset = false;
        }
        // Coalesce keyboard repeats and resize bursts. Drawing never runs a probe.
        for n in 0..64 {
            let delay = if n == 0 {
                Duration::from_millis(if pending { 20 } else { 70 })
            } else {
                Duration::ZERO
            };
            if !event::poll(delay).map_err(|e| e.to_string())? {
                break;
            }
            let action = app.handle(event::read().map_err(|e| e.to_string())?);
            match action {
                Action::Quit => return Ok(()),
                Action::Reset => {
                    reset = true;
                    dirty = true
                }
                Action::Draw => dirty = true,
                Action::None => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
