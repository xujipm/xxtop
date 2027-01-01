//! Static software versions are collected once per session. CUDA reported
//! by the NVIDIA driver is a compatibility level, not the installed toolkit.
use super::read;
use crate::{
    model::*,
    parse::{value, version},
};
use std::{
    env, fs,
    path::{Path, PathBuf},
};

fn from_file(path: &Path, keys: &[&str]) -> String {
    let s = read(path);
    if keys.is_empty() {
        return version(s.lines().next().unwrap_or(""));
    }
    for line in s.lines() {
        if let Some((k, v)) = line.split_once(['=', ':'])
            && keys.iter().any(|key| key.eq_ignore_ascii_case(k.trim()))
        {
            let ver = version(v);
            if !ver.is_empty() {
                return ver;
            }
        }
    }
    String::new()
}
fn roots(keys: &[&str], defaults: &[&str]) -> Vec<PathBuf> {
    keys.iter()
        .filter_map(env::var_os)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .chain(defaults.iter().map(PathBuf::from))
        .collect()
}
fn installed(v: Vendor, root: &Path) -> String {
    let mut result = match v {
        Vendor::Hygon => from_file(&root.join(".dtk_version"), &[]),
        Vendor::Amd => from_file(&root.join(".info/version"), &[]),
        Vendor::Apple => String::new(),
        Vendor::Ascend => {
            let mut s = String::new();
            for name in [
                "version.cfg",
                "version.info",
                "ascend_toolkit_install.info",
                "aarch64-linux/ascend_toolkit_install.info",
                "x86_64-linux/ascend_toolkit_install.info",
            ] {
                s = from_file(
                    &root.join(name),
                    &[
                        "version",
                        "version_dir",
                        "commercialversion",
                        "runtimeversion",
                    ],
                );
                if !s.is_empty() {
                    break;
                }
            }
            s
        }
        Vendor::Nvidia => {
            let s = read(root.join("version.json"));
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&s)
                && let Some(ver) = json["cuda"]["version"].as_str()
            {
                version(ver)
            } else {
                from_file(&root.join("version.txt"), &[])
            }
        }
    };
    if result.is_empty()
        && let Ok(real) = fs::canonicalize(root)
        && let Some(name) = real.file_name().and_then(|n| n.to_str())
    {
        let name = name.to_lowercase();
        if name.starts_with(&format!("{}-", v.toolkit().to_lowercase()))
            || (v == Vendor::Ascend && name.starts_with(|c: char| c.is_ascii_digit()))
        {
            result = version(&name);
        }
    }
    result
}
pub fn stack(v: Vendor, tool: Option<&Path>) -> Stack {
    let mut s = Stack {
        path: tool.map(|p| p.display().to_string()).unwrap_or_default(),
        process_source: "unavailable".into(),
        ..Default::default()
    };
    let paths = match v {
        Vendor::Apple => Vec::new(),
        Vendor::Hygon => {
            for driver in ["hydcu", "hycu"] {
                s.driver = value(&read(format!("/sys/module/{driver}/version")));
                if !s.driver.is_empty() {
                    break;
                }
            }
            if let Ok(ver) = env::var("DTK_VERSION") {
                s.toolkit = version(&ver)
            }
            for base in roots(&["HYHAL_HOME", "HYHAL_ROOT"], &["/opt/hyhal"]) {
                s.hyhal = from_file(&base.join(".hyhal_version"), &[]);
                if s.hyhal.is_empty()
                    && let Ok(path) = fs::canonicalize(&base)
                    && let Some(name) = path.file_name().and_then(|n| n.to_str())
                    && name.starts_with("hyhal-")
                {
                    s.hyhal = version(name)
                }
                if !s.hyhal.is_empty() {
                    break;
                }
            }
            roots(
                &["DTK_HOME", "DTK_ROOT", "DTK_PATH"],
                &["/opt/dtk", "/usr/local/dtk"],
            )
        }
        Vendor::Ascend => {
            let base = Path::new("/usr/local/Ascend/driver/version.info");
            s.driver = from_file(base, &["Version", "DriverVersion"]);
            s.firmware = from_file(
                Path::new("/usr/local/Ascend/firmware/version.info"),
                &["Version", "FirmwareVersion"],
            );
            roots(
                &["ASCEND_HOME_PATH", "ASCEND_TOOLKIT_HOME", "ASCEND_HOME"],
                &[
                    "/usr/local/Ascend/ascend-toolkit/latest",
                    "/usr/local/Ascend/cann/latest",
                ],
            )
        }
        Vendor::Nvidia => {
            s.driver = value(&read("/sys/module/nvidia/version"));
            if s.driver.is_empty() {
                s.driver = version(
                    read("/proc/driver/nvidia/version")
                        .lines()
                        .next()
                        .unwrap_or(""),
                );
            }
            roots(&["CUDA_HOME", "CUDA_PATH"], &["/usr/local/cuda"])
        }
        Vendor::Amd => {
            s.driver = value(&read("/sys/module/amdgpu/version"));
            roots(&["ROCM_PATH", "ROCM_HOME"], &["/opt/rocm"])
        }
    };
    for p in paths {
        if !s.toolkit.is_empty() {
            break;
        }
        s.toolkit = installed(v, &p);
        if !s.toolkit.is_empty() {
            s.toolkit_path = p.display().to_string()
        }
    }
    s
}
