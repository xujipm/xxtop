#![forbid(unsafe_code)]
mod cli;
mod collect;
mod demo;
mod model;
mod output;
mod parse;
mod replay;
mod source;
mod ui;

use clap::Parser;
use cli::Options;
use signal_hook::{
    consts::{SIGHUP, SIGINT, SIGQUIT, SIGTERM},
    flag,
};
use source::Source;
use std::{
    io::{self, IsTerminal, Write},
    process::ExitCode,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

fn main() -> ExitCode {
    let o = Options::parse();
    let result = run(o);
    if let Err(err) = result {
        let _ = writeln!(io::stderr(), "xxtop: {}", model::clean(&err, 720));
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    }
}
fn run(o: Options) -> Result<(), String> {
    o.validate()?;
    if o.licenses {
        return send(
            concat!(
                include_str!("../LICENSE"),
                "\n",
                include_str!("../THIRD_PARTY_NOTICES.txt")
            )
            .as_bytes(),
        )
        .map(|_| ());
    }
    let stop = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM, SIGHUP, SIGQUIT] {
        flag::register(signal, stop.clone()).map_err(|e| e.to_string())?;
    }
    let interactive = !o.once
        && !o.json
        && !o.prometheus
        && !o.doctor
        && !o.watch
        && o.count.is_none()
        && io::stdout().is_terminal()
        && io::stdin().is_terminal()
        && std::env::var("TERM").as_deref() != Ok("dumb");
    if interactive {
        return ui::run(o, stop);
    }
    let count = o.count.unwrap_or(if o.watch { u32::MAX } else { 1 });
    let mut src = Source::open(&o)?;
    for i in 0..count {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let data = src.next(&o, &stop);
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let Some(f) = data? else { break };
        let bytes = if o.json {
            let mut buf = serde_json::to_vec(&f).map_err(|e| e.to_string())?;
            buf.push(b'\n');
            buf
        } else if o.prometheus {
            output::prometheus(&f).into_bytes()
        } else {
            output::snapshot(&f, o.doctor, o.zh()).into_bytes()
        };
        if !send(&bytes)? || i + 1 >= count {
            break;
        }
        let end = Instant::now() + o.interval;
        while !stop.load(Ordering::Relaxed) && Instant::now() < end {
            thread::sleep(
                end.saturating_duration_since(Instant::now())
                    .min(Duration::from_millis(50)),
            )
        }
    }
    Ok(())
}
fn send(bytes: &[u8]) -> Result<bool, String> {
    let mut out = io::stdout().lock();
    match out.write_all(bytes).and_then(|()| out.flush()) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::BrokenPipe => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}
