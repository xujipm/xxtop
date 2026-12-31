use crate::model::*;
use std::borrow::Cow;

macro_rules! rx {
    ($s:literal) => {{
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        RE.get_or_init(|| regex::Regex::new($s).expect("constant regex"))
    }};
}

pub mod ascend;
pub mod hygon;
pub mod nvidia;

pub fn strip(s: &str) -> Cow<'_, str> {
    rx!(r"\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\u{7}\u{1b}]*(?:\x07|\x1b\\))").replace_all(s, "")
}
pub fn pci(s: &str) -> String {
    let Some(m) = rx!(r"(?i)\b(?:[0-9a-f]{4,8}:)?[0-9a-f]{2}:[01][0-9a-f]\.[0-7]\b").find(s) else {
        return String::new();
    };
    let val = m.as_str().to_ascii_lowercase();
    if val.len() == 7 {
        format!("0000:{val}")
    } else if val.len() == 16 && val.starts_with("0000") {
        val[4..].into()
    } else {
        val
    }
}
pub fn valid(s: &str) -> bool {
    !matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "" | "--"
            | "-"
            | "na"
            | "n/a"
            | "unknown"
            | "none"
            | "not supported"
            | "[not supported]"
            | "[n/a]"
            | "null"
    )
}
pub fn value(s: &str) -> String {
    if valid(s) {
        clean(s, 128)
    } else {
        String::new()
    }
}
pub fn number(s: &str) -> Metric {
    let raw = s.trim();
    if let Ok(n) = raw.parse::<f64>() {
        return measured(Some(n));
    }
    let x = rx!(
        r"(?i)^(\+?(?:\d+(?:\.\d*)?|\.\d+)(?:e[+-]?\d+)?)\s*(?:[%wc]|°c|mhz|[kmg]i?b|bytes?|b)?$"
    )
    .captures(raw)?;
    measured(x[1].parse().ok())
}
pub fn version(s: &str) -> String {
    rx!(r"(?i)\b[vV]?(\d+(?:\.[\da-z]+)+(?:[-+_][\da-z._-]+)?)")
        .captures(s)
        .map(|c| clean(&c[1], 96))
        .unwrap_or_default()
}
pub fn valid_pid(s: &str) -> Option<u32> {
    s.trim().parse().ok().filter(|x| (1..=4194304).contains(x))
}
pub fn proc_name(s: &str) -> String {
    value(
        s.split_whitespace()
            .next()
            .unwrap_or_default()
            .rsplit('/')
            .next()
            .unwrap_or_default(),
    )
}
