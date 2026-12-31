use crate::{cli::Options, collect::Live, demo, model::Frame, replay::Replay};
use std::sync::atomic::AtomicBool;
pub enum Source {
    Live(Box<Live>),
    Replay(Replay),
    Demo(u64),
}
impl Source {
    pub fn open(o: &Options) -> Result<Self, String> {
        if o.demo {
            Ok(Self::Demo(0))
        } else if let Some(p) = &o.replay {
            Ok(Self::Replay(Replay::open(p)?))
        } else {
            Ok(Self::Live(Box::new(Live::new(o))))
        }
    }
    pub fn next(&mut self, o: &Options, cancel: &AtomicBool) -> Result<Option<Frame>, String> {
        let mut f = match self {
            Self::Live(live) => live.sample(o, cancel)?,
            Self::Replay(file) => match file.next(!o.no_processes)? {
                Some(f) => f,
                None => return Ok(None),
            },
            Self::Demo(n) => {
                let f = demo::sample(*n, o.demo_node());
                *n += 1;
                f
            }
        };
        f.normalize(o.args)?;
        o.select(&mut f)?;
        Ok(Some(f))
    }
}
