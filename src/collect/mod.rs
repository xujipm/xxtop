//! Independent vendor probes share a single deadline. Sampling is serial
//! across frames, concurrent only across independent vendors.
#[cfg(any(target_os = "macos", test))]
mod apple;
mod command;
mod host;
mod metadata;
mod probe;
mod sysfs;
use crate::{
    cli::{Backend, Options},
    model::*,
};
use command::Budget;
use probe::Probe;
use std::{
    fs::OpenOptions, io::Read, os::unix::fs::OpenOptionsExt, path::Path, sync::atomic::AtomicBool,
    thread, time::Instant,
};

fn read(path: impl AsRef<Path>) -> String {
    read_limit(path, 64 * 1024)
}
fn read_limit(path: impl AsRef<Path>, limit: u64) -> String {
    let Ok(file) = OpenOptions::new()
        .read(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits() as i32)
        .open(path)
    else {
        return String::new();
    };
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return String::new();
    }
    let mut bytes = Vec::new();
    if file.take(limit).read_to_end(&mut bytes).is_err() {
        return String::new();
    }
    String::from_utf8_lossy(&bytes).trim().to_string()
}
pub struct Live {
    probes: Vec<Probe>,
    host: host::HostReader,
    missing: Vec<String>,
    #[cfg(target_os = "macos")]
    apple_cpu: apple::CpuSampler,
}
impl Live {
    pub fn new(o: &Options) -> Self {
        let mut probes = Vec::new();
        let mut missing = Vec::new();
        for v in Vendor::ALL {
            if cfg!(target_os = "macos") && o.allowed(Vendor::Apple) {
                break;
            }
            if !o.allowed(v) {
                continue;
            }
            let tool = if o.backend == Backend::Sysfs {
                None
            } else {
                command::locate(v, o)
            };
            let cards = if matches!(v, Vendor::Hygon | Vendor::Amd) {
                sysfs::discover(v, !o.no_processes)
            } else {
                Vec::new()
            };
            if tool.is_some() || !cards.is_empty() {
                probes.push(Probe::new(v, tool, cards));
            } else if !o.vendor.is_empty() || o.backend.vendor().is_some() || !o.devices.is_empty()
            {
                missing.push(format!(
                    "{}: no accessible {} source",
                    v.name(),
                    if v == Vendor::Amd || o.backend == Backend::Sysfs {
                        "sysfs"
                    } else {
                        v.tool()
                    }
                ));
            }
        }
        Self {
            probes,
            host: host::HostReader::new(
                !o.no_processes && !(cfg!(target_os = "macos") && o.allowed(Vendor::Apple)),
            ),
            missing,
            #[cfg(target_os = "macos")]
            apple_cpu: apple::CpuSampler::new(o.allowed(Vendor::Apple)),
        }
    }
    pub fn sample(&mut self, o: &Options, stop: &AtomicBool) -> Result<Frame, String> {
        #[cfg(target_os = "macos")]
        if o.allowed(Vendor::Apple) {
            return apple::sample(o, stop, &mut self.apple_cpu);
        }
        if self.probes.is_empty() {
            if o.vendor.contains(&Vendor::Apple) && !cfg!(target_os = "macos") {
                return Err("Apple Silicon live collection requires macOS; use --demo --vendor apple for offline preview".into());
            }
            return Err(if self.missing.is_empty() {
                "no accelerator source found. Check Linux DRM permissions or install hy-smi, npu-smi or nvidia-smi. Try --demo or --replay FILE offline".into()
            } else {
                self.missing.join(" • ")
            });
        }
        let mut frame = Frame::new("live");
        frame.warnings.clone_from(&self.missing);
        let start = Instant::now();
        let budget = Budget {
            deadline: start + o.timeout,
            cancel: stop,
        };
        let reports = if self.probes.len() == 1 {
            vec![self.probes[0].sample(o, budget)]
        } else {
            thread::scope(|scope| {
                let handles: Vec<_> = self
                    .probes
                    .iter_mut()
                    .map(|probe| scope.spawn(move || probe.sample(o, budget)))
                    .collect();
                handles
                    .into_iter()
                    .map(|h| {
                        h.join()
                            .unwrap_or_else(|_| Err("vendor collector stopped unexpectedly".into()))
                    })
                    .collect()
            })
        };
        for data in reports {
            match data {
                Ok(mut part) => {
                    frame.devices.append(&mut part.devices);
                    frame.stacks.append(&mut part.stacks);
                    for row in part.processes {
                        frame.merge_process(row)
                    }
                    for w in part.warnings {
                        frame.warn(w)
                    }
                }
                Err(e) => frame.warn(e),
            }
        }
        if frame.devices.is_empty() {
            return Err(frame.warnings.join(" • "));
        }
        self.host.update(&mut frame, o.args, budget);
        frame.sample_ms = start.elapsed().as_millis() as u64;
        frame.time_unix_ms = now_ms();
        Ok(frame)
    }
}
