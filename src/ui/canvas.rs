//! Geometry in terminal cells. No byte slicing of CJK text or combining marks.
use crate::model::{Metric, Vendor};
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Modifier, Style},
};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;
pub type Ink = Style;
pub const TEAL: Color = Color::Indexed(80);
pub const SKY: Color = Color::Indexed(111);
pub const GREEN: Color = Color::Indexed(114);
pub const GOLD: Color = Color::Indexed(221);
pub const RED: Color = Color::Indexed(210);
pub const VIOLET: Color = Color::Indexed(183);
pub const WHITE: Color = Color::Indexed(253);
pub const MUTED: Color = Color::Indexed(247);
pub const QUIET: Color = Color::Indexed(243);
pub const BAND: Color = Color::Indexed(236);
pub const SELECT: Color = Color::Indexed(24);
pub const SUBTLE: Color = Color::Indexed(235);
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
    }
}
pub fn heat(m: Metric) -> Color {
    match m {
        Some(q) if q >= 90. => RED,
        Some(q) if q >= 70. => GOLD,
        Some(_) => GREEN,
        None => QUIET,
    }
}
pub fn temp(m: Metric) -> Color {
    match m {
        Some(q) if q >= 85. => RED,
        Some(q) if q >= 70. => GOLD,
        Some(_) => WHITE,
        None => QUIET,
    }
}
pub fn width(s: &str) -> usize {
    UnicodeWidthStr::width(s)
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
        Self {
            buf: Buffer::empty(Rect::new(0, 0, w, h)),
            w: w as usize,
            h: h as usize,
            ascii,
            mono,
        }
    }
    fn style(&self, mut s: Ink) -> Ink {
        if self.mono {
            if s.bg == Some(SELECT) || s.bg == Some(BAND) {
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
    pub fn right(&mut self, x: usize, y: usize, w: usize, s: &str, style: Ink) {
        self.put(x + w.saturating_sub(width(s)), y, w, s, style)
    }
    pub fn bar(&mut self, x: usize, y: usize, w: usize, p: Metric, color: Color) {
        if w == 0 {
            return;
        }
        let filled = (p.unwrap_or(0.).clamp(0., 100.) * w as f64 / 100.).round() as usize;
        let (a, b) = if self.ascii {
            ("#", "-")
        } else {
            ("━", "─")
        };
        self.put(x, y, filled, &a.repeat(filled), ink(color));
        self.put(x + filled, y, w - filled, &b.repeat(w - filled), ink(QUIET))
    }
    /// Two samples per terminal column in Unicode mode. Missing data breaks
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
        if w == 0 || h == 0 {
            return;
        }
        let (dx, dy) = if self.ascii { (1, 1) } else { (2, 4) };
        let dots = [[1, 2, 4, 64], [8, 16, 32, 128]];
        let mut cells = vec![0u8; w * h];
        let last = h * dy - 1;
        let mut prev = None;
        let sample = &data[data.len().saturating_sub(w * dx)..];
        let left = w * dx - sample.len();
        for (i, &m) in sample.iter().enumerate() {
            let Some(v) = m else {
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
            ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█']
        };
        let chars: Vec<_> = vals
            .map(|val| {
                if let Some(v) = val {
                    blocks[(((v / cap.max(1.)).clamp(0., 1.) * 7.).round() as usize).min(7)]
                } else {
                    ' '
                }
            })
            .collect();
        let left = w.saturating_sub(chars.len());
        if left > 0 && self.h < 38 {
            let guide: String = (0..left)
                .map(|i| if i % 6 == 0 { '.' } else { ' ' })
                .collect();
            self.put(x, y, left, &guide, ink(QUIET))
        }
        let body: String = chars.iter().skip(chars.len().saturating_sub(w)).collect();
        self.put(x + left, y, w, &body, ink(c));
    }
}
