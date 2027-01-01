//! Geometry in terminal cells. No byte slicing of CJK text or combining marks.
use crate::model::{Device, Metric, Vendor, text};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
pub type Ink = Style;
// hcutop's dark palette keeps compute and memory visually distinct. High
// compute utilization is normal for a training job, not a thermal alarm.
pub const NIGHT: Color = Color::Rgb(0x10, 0x17, 0x21);
pub const BAND: Color = Color::Rgb(0x1a, 0x27, 0x36);
pub const SELECT: Color = Color::Rgb(0x21, 0x3e, 0x50);
pub const SUBTLE: Color = Color::Rgb(0x19, 0x2c, 0x3a);
pub const WHITE: Color = Color::Rgb(0xe4, 0xee, 0xf7);
pub const MUTED: Color = Color::Rgb(0x94, 0xaa, 0xbd);
pub const QUIET: Color = Color::Rgb(0x35, 0x48, 0x5b);
pub const TEAL: Color = Color::Rgb(0x69, 0xe4, 0xc2);
pub const SKY: Color = Color::Rgb(0x91, 0xb3, 0xff);
pub const VIOLET: Color = Color::Rgb(0xc2, 0xa1, 0xfa);
pub const GOLD: Color = Color::Rgb(0xff, 0xca, 0x76);
pub const RED: Color = Color::Rgb(0xff, 0x8d, 0x87);
pub const GREEN: Color = Color::Rgb(0x9f, 0xde, 0x80);
pub fn ink(c: Color) -> Ink {
    Style::new().fg(c)
}
pub fn bold(c: Color) -> Ink {
    ink(c).add_modifier(Modifier::BOLD)
}
pub fn vendor(v: Vendor) -> Color {
    match v {
        Vendor::Hygon => TEAL,
        Vendor::Ascend => VIOLET,
        Vendor::Nvidia => GREEN,
        Vendor::Amd => GOLD,
        Vendor::Apple => SKY,
    }
}
pub fn memory_color(m: Metric) -> Color {
    match m {
        Some(q) if q >= 98. => RED,
        Some(q) if q >= 90. => GOLD,
        Some(_) => SKY,
        None => MUTED,
    }
}
pub fn temp(m: Metric) -> Color {
    match m {
        Some(q) if q >= 88. => RED,
        Some(q) if q >= 78. => GOLD,
        Some(_) => WHITE,
        None => MUTED,
    }
}
pub fn unit(m: Metric, suffix: &str) -> String {
    m.map_or_else(|| "--".into(), |n| format!("{n:.0}{suffix}"))
}
pub fn percent(m: Metric) -> String {
    unit(m, "%")
}
pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
}
pub fn model_name(d: &Device, w: usize) -> &str {
    let mut name = text(&d.name);
    for prefix in [
        "NVIDIA ",
        "AMD ",
        "Instinct ",
        "Hygon ",
        "Huawei ",
        "Ascend ",
    ] {
        if width(name) <= w {
            break;
        }
        if let Some(short) = name.strip_prefix(prefix).filter(|s| !s.is_empty()) {
            name = short
        }
    }
    name
}
pub fn offset(s: &str, start: usize) -> &str {
    let mut n = 0;
    for (i, g) in s.grapheme_indices(true) {
        if n >= start {
            return &s[i..];
        }
        n += width(g)
    }
    ""
}
pub fn wrap(s: &str, cols: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut n = 0;
    for g in s.graphemes(true) {
        let k = width(g);
        if n + k > cols && !line.is_empty() {
            lines.push(std::mem::take(&mut line));
            n = 0;
        }
        line.push_str(g);
        n += k;
    }
    lines.push(line);
    lines
}
pub fn window(cur: usize, cap: usize, len: usize) -> usize {
    // Fixed pages keep neighboring rows still during keyboard navigation.
    (cur / cap.max(1) * cap).min(len.saturating_sub(cap))
}
pub struct Canvas {
    pub buf: Buffer,
    pub w: usize,
    pub h: usize,
    pub ascii: bool,
    pub mono: bool,
}
impl Canvas {
    pub fn new(width: u16, height: u16, ascii: bool, mono: bool) -> Self {
        let w = width.saturating_sub(1).clamp(1, 1024);
        let h = height.clamp(1, 300);
        let area = Rect::new(0, 0, w, h);
        let mut buf = Buffer::empty(area);
        if !mono {
            buf.set_style(area, ink(WHITE).bg(NIGHT));
        }
        Self {
            buf,
            w: w as usize,
            h: h as usize,
            ascii,
            mono,
        }
    }
    fn style(&self, mut s: Ink) -> Ink {
        if self.mono {
            if matches!(s.bg, Some(SELECT | BAND | TEAL)) {
                s = s.add_modifier(Modifier::REVERSED);
            }
            s.bg = None;
            s.fg = None;
        }
        s
    }
    pub fn fill(&mut self, y: usize, style: Ink) {
        if y >= self.h {
            return;
        }
        self.buf
            .set_style(Rect::new(0, y as u16, self.w as u16, 1), self.style(style))
    }
    pub fn put(&mut self, x: usize, y: usize, max: usize, s: &str, style: Ink) {
        if x >= self.w || y >= self.h || max == 0 || s.is_empty() {
            return;
        }
        self.buf.set_stringn(
            x as u16,
            y as u16,
            s,
            max.min(self.w - x),
            self.style(style),
        );
    }
    pub fn label(&mut self, x: usize, y: usize, s: &str, style: Ink) {
        self.put(x, y, self.w, s, style)
    }
    pub fn glyph<'a>(&self, unicode: &'a str, ascii: &'a str) -> &'a str {
        if self.ascii { ascii } else { unicode }
    }
    pub fn elide(&mut self, x: usize, y: usize, w: usize, s: &str, style: Ink) {
        let w = w.min(self.w.saturating_sub(x));
        if w > 0 && width(s) > w {
            self.put(x, y, w - 1, s, style);
            self.label(x + w - 1, y, self.glyph("…", "~"), style);
        } else {
            self.put(x, y, w, s, style)
        }
    }
    pub fn right(&mut self, x: usize, y: usize, w: usize, s: &str, style: Ink) {
        self.put(x + w.saturating_sub(width(s)), y, w, s, style)
    }
    pub fn bar(&mut self, x: usize, y: usize, w: usize, p: Metric, color: Color) {
        if w == 0 {
            return;
        }
        let Some(q) = p else {
            self.put(x, y, w, &self.glyph("·", ".").repeat(w), ink(QUIET));
            return;
        };
        let mut filled = (q.clamp(0., 100.) * w as f64 / 100.).round() as usize;
        if w > 1 && (1.0..=99.).contains(&q) {
            filled = filled.clamp(1, w - 1)
        }
        let a = self.glyph("▮", "#");
        let b = if self.mono {
            self.glyph("·", "-")
        } else {
            self.glyph("▮", "-")
        };
        self.put(x, y, filled, &a.repeat(filled), ink(color));
        self.put(x + filled, y, w - filled, &b.repeat(w - filled), ink(QUIET))
    }
    /// Two dots per terminal column in Unicode mode. Missing data breaks
    /// the line rather than connecting across gaps or plotting a zero.
    pub fn curve(
        &mut self,
        at: (usize, usize),
        size: (usize, usize),
        data: &[Metric],
        cap: f64,
        color: Color,
    ) {
        let (x, y) = at;
        let (w, h) = size;
        if w == 0 || h == 0 || data.is_empty() {
            return;
        }
        let (dx, dy) = if self.ascii { (1, 1) } else { (2, 4) };
        let dots = [[1, 2, 4, 64], [8, 16, 32, 128]];
        let mut cells = vec![0u8; w * h];
        let last = h * dy - 1;
        let mut prev = None;
        // A short trace expands up to four cells between measured points.
        // Keep it right-aligned so the newest reading is always at the edge.
        let columns = (w * dx).min(data.len().saturating_sub(1) * 4 * dx + 1);
        let left = w * dx - columns;
        for i in 0..columns {
            let Some(v) = plot_value(data, i, columns) else {
                prev = None;
                continue;
            };
            let y = last - ((v / cap.max(1.)).clamp(0., 1.) * last as f64).round() as usize;
            let col = left + i;
            let start = prev.unwrap_or(y);
            for r in y.min(start)..=y.max(start) {
                cells[r / dy * w + col / dx] |= dots[col % dx][r % dy];
            }
            prev = Some(y)
        }
        for (k, row) in cells.chunks(w).enumerate() {
            let body: String = row
                .iter()
                .map(|&bits| {
                    if bits == 0 {
                        ' '
                    } else if self.ascii {
                        '*'
                    } else {
                        char::from_u32(0x2800 + bits as u32).unwrap_or('.')
                    }
                })
                .collect();
            self.put(x, y + k, w, &body, ink(color));
            if h >= 3 && (k == h - 1 || k == h / 2) {
                for (i, &bits) in row.iter().enumerate() {
                    if bits == 0 {
                        self.put(x + i, y + k, 1, self.glyph("·", "."), ink(QUIET))
                    }
                }
            }
        }
    }
    pub fn spark(
        &mut self,
        x: usize,
        y: usize,
        w: usize,
        vals: impl Iterator<Item = Metric>,
        cap: f64,
        c: Color,
    ) {
        if w == 0 {
            return;
        }
        let blocks = if self.ascii {
            ['.', ':', '-', '=', '+', '*', '#', '@']
        } else {
            // Leave a little headroom so two saturated rows never touch.
            ['·', '▁', '▂', '▃', '▄', '▅', '▆', '▇']
        };
        let chars: Vec<_> = vals
            .map(|val| {
                if let Some(v) = val {
                    let level = (v / cap.max(1.)).clamp(0., 1.) * 7.;
                    blocks[if v > 0. {
                        (level.round() as usize).max(1)
                    } else {
                        0
                    }]
                } else {
                    ' '
                }
            })
            .collect();
        let left = w.saturating_sub(chars.len());
        if left > 0 {
            let guide: String = (0..left)
                .map(|i| if i % 6 == 0 { '.' } else { ' ' })
                .collect();
            self.put(x, y, left, &guide, ink(QUIET))
        }
        let body: String = chars.iter().skip(chars.len().saturating_sub(w)).collect();
        self.put(x + left, y, w, &body, ink(c));
    }
}

// The display uses equal horizontal spacing per sample. For long histories
// each interior bin represents its mean. Any hole breaks the segment.
fn plot_value(data: &[Metric], i: usize, n: usize) -> Metric {
    if i + 1 == n {
        return data[data.len() - 1];
    }
    if i == 0 {
        return data[0];
    }
    if data.len() >= n {
        let start = 1 + (i - 1) * (data.len() - 2) / (n - 2);
        let end = 1 + i * (data.len() - 2) / (n - 2);
        let bin = &data[start..end];
        return bin
            .iter()
            .copied()
            .sum::<Metric>()
            .map(|sum| sum / bin.len() as f64);
    }
    let pos = i * (data.len() - 1);
    let left = pos / (n - 1);
    let delta = pos % (n - 1);
    let a = data[left]?;
    if delta == 0 {
        return Some(a);
    }
    let b = data[left + 1]?;
    Some(a + (b - a) * (delta as f64) / (n - 1) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_endpoints_and_breaks_at_missing_samples() {
        let short = [Some(10.), None, Some(90.)];
        assert_eq!(plot_value(&short, 0, 9), Some(10.));
        assert_eq!(plot_value(&short, 8, 9), Some(90.));
        for i in 1..8 {
            assert_eq!(plot_value(&short, i, 9), None)
        }
        let long = [Some(1.), Some(8.), Some(12.), None, Some(99.), Some(51.)];
        assert_eq!(
            (0..4).map(|i| plot_value(&long, i, 4)).collect::<Vec<_>>(),
            [Some(1.), Some(10.), None, Some(51.)]
        );
        assert_eq!(plot_value(&[Some(7.)], 0, 1), Some(7.));
    }
}
