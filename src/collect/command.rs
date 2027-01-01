//! Run a fixed, read-only command without a shell. Use a private process
//! group so a timeout never sends a signal to a monitored process.
use crate::{cli::Options, model::Vendor};
use rustix::{
    fs::{OFlags, fcntl_getfl, fcntl_setfl},
    process::{Pid, Signal, kill_process_group},
};
use std::{
    env, fs,
    io::{self, Read},
    os::unix::{fs::PermissionsExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const MAX_BYTES: usize = 4 * 1024 * 1024;

pub fn locate(v: Vendor, opt: &Options) -> Option<PathBuf> {
    let override_path = match v {
        Vendor::Hygon => &opt.hy_smi_path,
        Vendor::Ascend => &opt.npu_smi_path,
        Vendor::Nvidia => &opt.nvidia_smi_path,
        Vendor::Amd | Vendor::Apple => return None,
    };
    if let Some(p) = override_path {
        return Some(p.clone());
    }
    let path = env::var_os("PATH").unwrap_or_default();
    env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .chain(
            [
                "/usr/bin",
                "/usr/local/bin",
                "/opt/hyhal/bin",
                "/opt/dtk/bin",
                "/usr/local/Ascend/driver/tools",
                "/usr/local/Ascend/driver/bin",
                "/usr/local/nvidia/bin",
            ]
            .map(PathBuf::from),
        )
        .map(|p| p.join(v.tool()))
        .find(|p| fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0))
}

/// Only an ordinary tool rejection can justify trying an older query format.
/// A timeout, oversized stream or permissions error stops this attempt.
pub enum Failure {
    Rejected(String),
    Stop(String),
}
impl From<String> for Failure {
    fn from(s: String) -> Self {
        Self::Stop(s)
    }
}
impl From<&str> for Failure {
    fn from(s: &str) -> Self {
        Self::Stop(s.to_owned())
    }
}
impl From<Failure> for String {
    fn from(e: Failure) -> Self {
        match e {
            Failure::Rejected(s) | Failure::Stop(s) => s,
        }
    }
}

#[derive(Clone, Copy)]
pub struct Budget<'a> {
    pub deadline: Instant,
    pub cancel: &'a AtomicBool,
}
impl Budget<'_> {
    pub fn available(&self) -> bool {
        !self.cancel.load(Ordering::Relaxed) && Instant::now() < self.deadline
    }
    pub fn check(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) {
            Err("interrupted".into())
        } else if Instant::now() >= self.deadline {
            Err("probe timed out".into())
        } else {
            Ok(())
        }
    }
    pub fn run(&self, file: &Path, args: &[&str]) -> Result<String, Failure> {
        self.check()?;
        let mut child = Command::new(file)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .env("LC_ALL", "C")
            .env("NO_COLOR", "1")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", file.display()))?;
        let result = self.collect(&mut child, args == ["--version"]);
        if result.is_err() && child.try_wait().ok() == Some(None) {
            // Only signal our own unreaped process group. A reaped PID may be reused.
            if let Some(id) = Pid::from_raw(child.id() as i32) {
                let _ = kill_process_group(id, Signal::KILL);
            }
            let _ = child.kill();
            let _ = child.wait();
        }
        result
    }
    fn collect(&self, child: &mut Child, include_stderr: bool) -> Result<String, Failure> {
        let mut out = child.stdout.take().ok_or("stdout unavailable")?;
        let mut err = child.stderr.take().ok_or("stderr unavailable")?;
        for fd in [
            std::os::fd::AsFd::as_fd(&out),
            std::os::fd::AsFd::as_fd(&err),
        ] {
            let flags = fcntl_getfl(fd).map_err(|e| e.to_string())?;
            fcntl_setfl(fd, flags | OFlags::NONBLOCK).map_err(|e| e.to_string())?;
        }
        let mut data = Vec::new();
        let mut errors = Vec::new();
        loop {
            self.check()?;
            drain(&mut out, &mut data)?;
            drain(&mut err, &mut errors)?;
            if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                // The child can write after the first drain. Never wait on a pipe
                // inherited by one of its descendants.
                drain(&mut out, &mut data)?;
                drain(&mut err, &mut errors)?;
                let diagnostic =
                    String::from_utf8_lossy(&errors[..errors.len().min(8192)]).to_ascii_lowercase();
                if diagnostic.contains("permission denied")
                    || diagnostic.contains("operation not permitted")
                {
                    return Err("permission denied".into());
                }
                if !status.success() {
                    let msg = format!("tool failed ({status})");
                    return Err(if status.code().is_some() {
                        Failure::Rejected(msg)
                    } else {
                        Failure::Stop(msg)
                    });
                }
                let body = if data.is_empty() && include_stderr {
                    errors
                } else {
                    data
                };
                return Ok(String::from_utf8_lossy(&body).into_owned());
            }
            thread::sleep(Duration::from_millis(6));
        }
    }
}

fn drain(input: &mut impl Read, data: &mut Vec<u8>) -> Result<(), String> {
    let mut buf = [0u8; 16384];
    loop {
        match input.read(&mut buf) {
            Ok(0) => return Ok(()),
            Ok(n) if data.len() + n <= MAX_BYTES => data.extend_from_slice(&buf[..n]),
            Ok(_) => return Err("probe output exceeds 4 MiB".into()),
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return Ok(()),
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
}
