//! Display lists and the deterministic software rasterizer.
//!
//! [`display_list`] turns a layout tree into paint items in paint order: each box's
//! background, then its border, then its children, with text at its lines. [`paint`]
//! rasterizes them onto a [`Canvas`] with exact area coverage, and [`encode_png`] writes
//! the canvas as a PNG. Nothing depends on the machine, so pixel snapshots match
//! everywhere. Text uses a built-in 5 by 7 pixel font, scaled to the fixed metrics'
//! cell (each character is half the font size wide), until real fonts arrive.

mod color;
mod font;
mod png;

pub use color::{Rgba, to_rgba};
pub use png::encode_png;

use weft_layout::LayoutBox;
use weft_style::{Color, Computed, Edges};

/// One thing to paint, in pixels.
#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Fill {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        color: Rgba,
    },
    /// A border drawn inside the box's edge, with each side's width.
    Border {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        width: Edges,
        color: Rgba,
    },
    /// One line of text; `y` is the top of the line box.
    Text {
        x: f32,
        y: f32,
        line_height: f32,
        size: f32,
        text: String,
        color: Rgba,
    },
}

fn resolve(c: &Color, style: &Computed) -> Rgba {
    match c {
        Color::Current => to_rgba(&style.color),
        other => to_rgba(other),
    }
}

fn faded(mut c: Rgba, opacity: f32) -> Rgba {
    c.0[3] = (f32::from(c.0[3]) * opacity).round().clamp(0.0, 255.0) as u8;
    c
}

/// The paint items for a layout tree, in paint order.
pub fn display_list(root: &LayoutBox) -> Vec<Item> {
    let mut out = Vec::new();
    walk(root, 1.0, &mut out);
    out
}

fn walk(b: &LayoutBox, opacity: f32, out: &mut Vec<Item>) {
    let Some(style) = &b.style else {
        return;
    };
    if let Some(text) = &b.text {
        if style.visible && !text.is_empty() {
            out.push(Item::Text {
                x: b.x,
                y: b.y,
                line_height: b.h,
                size: style.font_size,
                text: text.clone(),
                color: faded(to_rgba(&style.color), opacity),
            });
        }
        return;
    }
    let opacity = opacity * style.opacity.clamp(0.0, 1.0);
    if style.visible {
        if let Some(bg) = &style.background {
            let color = faded(resolve(bg, style), opacity);
            if color.0[3] > 0 {
                out.push(Item::Fill {
                    x: b.x,
                    y: b.y,
                    w: b.w,
                    h: b.h,
                    radius: style.radius,
                    color,
                });
            }
        }
        let e = style.border;
        if e.block_start + e.block_end + e.inline_start + e.inline_end > 0.0 {
            let color = faded(resolve(&style.border_color, style), opacity);
            if color.0[3] > 0 {
                out.push(Item::Border {
                    x: b.x,
                    y: b.y,
                    w: b.w,
                    h: b.h,
                    width: e,
                    color,
                });
            }
        }
    }
    for c in &b.children {
        walk(c, opacity, out);
    }
}

/// Scales display items from layout pixels to device pixels.
pub fn scale_items(items: &mut [Item], s: f32) {
    if s == 1.0 {
        return;
    }
    for item in items {
        match item {
            Item::Fill {
                x, y, w, h, radius, ..
            } => {
                for v in [x, y, w, h, radius] {
                    *v *= s;
                }
            }
            Item::Border {
                x, y, w, h, width, ..
            } => {
                for v in [x, y, w, h] {
                    *v *= s;
                }
                width.block_start *= s;
                width.block_end *= s;
                width.inline_start *= s;
                width.inline_end *= s;
            }
            Item::Text {
                x,
                y,
                line_height,
                size,
                ..
            } => {
                for v in [x, y, line_height, size] {
                    *v *= s;
                }
            }
        }
    }
}

/// An RGBA pixel buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Canvas {
    pub width: usize,
    pub height: usize,
    px: Vec<Rgba>,
}

impl Canvas {
    pub fn new(width: usize, height: usize, fill: Rgba) -> Self {
        Canvas {
            width,
            height,
            px: vec![fill; width * height],
        }
    }

    pub fn pixel(&self, x: usize, y: usize) -> Rgba {
        self.px[y * self.width + x]
    }

    /// Blends `color` over a pixel with the given coverage, 0 to 1.
    fn blend(&mut self, x: usize, y: usize, color: Rgba, coverage: f32) {
        let a = f32::from(color.0[3]) / 255.0 * coverage.clamp(0.0, 1.0);
        if a <= 0.0 {
            return;
        }
        let p = &mut self.px[y * self.width + x];
        let da = f32::from(p.0[3]) / 255.0;
        let out_a = a + da * (1.0 - a);
        for i in 0..3 {
            let s = f32::from(color.0[i]);
            let d = f32::from(p.0[i]);
            let v = if out_a > 0.0 {
                (s * a + d * da * (1.0 - a)) / out_a
            } else {
                0.0
            };
            p.0[i] = v.round().clamp(0.0, 255.0) as u8;
        }
        p.0[3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Fills a rectangle, covering edge pixels by the area they overlap.
    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Rgba) {
        self.fill_round_rect(x, y, w, h, 0.0, color);
    }

    /// Fills a rectangle with rounded corners.
    pub fn fill_round_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, color: Rgba) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let (x1, y1) = (x + w, y + h);
        let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
        let px0 = x.floor().max(0.0) as usize;
        let py0 = y.floor().max(0.0) as usize;
        let px1 = (x1.ceil() as usize).min(self.width);
        let py1 = (y1.ceil() as usize).min(self.height);
        for py in py0..py1 {
            for px in px0..px1 {
                let (fx, fy) = (px as f32, py as f32);
                let cover_x = (x1.min(fx + 1.0) - x.max(fx)).max(0.0);
                let cover_y = (y1.min(fy + 1.0) - y.max(fy)).max(0.0);
                let mut cover = cover_x * cover_y;
                if r > 0.0 {
                    // Corner pixels: sample 4 by 4 inside the pixel.
                    let near = |v: f32, lo: f32, hi: f32| v < lo + r + 1.0 || v > hi - r - 1.0;
                    if near(fx, x, x1) && near(fy, y, y1) {
                        let mut hits = 0;
                        for sy in 0..4 {
                            for sx in 0..4 {
                                let (qx, qy) =
                                    (fx + (sx as f32 + 0.5) / 4.0, fy + (sy as f32 + 0.5) / 4.0);
                                if inside_round(qx, qy, x, y, x1, y1, r) {
                                    hits += 1;
                                }
                            }
                        }
                        cover = hits as f32 / 16.0;
                    }
                }
                self.blend(px, py, color, cover);
            }
        }
    }

    /// Draws one line of text in the fallback font. `y` is the line box's top; each
    /// character takes half the font size, like the fixed metrics.
    pub fn text(&mut self, x: f32, y: f32, line_height: f32, size: f32, text: &str, color: Rgba) {
        let advance = size * 0.5;
        // The 5 by 7 glyph sits in a 6 by 8 grid: a gap column and a gap row.
        let unit = advance / 6.0;
        let top = y + (line_height - unit * 7.0) / 2.0;
        for (i, ch) in text.chars().enumerate() {
            let gx = x + advance * i as f32 + unit * 0.5;
            for (row, bits) in font::glyph(ch).iter().enumerate() {
                for col in 0..5 {
                    if bits & (0x10 >> col) != 0 {
                        self.fill_rect(
                            gx + unit * col as f32,
                            top + unit * row as f32,
                            unit,
                            unit,
                            color,
                        );
                    }
                }
            }
        }
    }
}

fn inside_round(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> bool {
    if px < x0 || px > x1 || py < y0 || py > y1 {
        return false;
    }
    let cx = px.clamp(x0 + r, x1 - r);
    let cy = py.clamp(y0 + r, y1 - r);
    let (dx, dy) = (px - cx, py - cy);
    dx * dx + dy * dy <= r * r
}

/// Paints display items in order.
pub fn paint(c: &mut Canvas, items: &[Item]) {
    for item in items {
        match item {
            Item::Fill {
                x,
                y,
                w,
                h,
                radius,
                color,
            } => c.fill_round_rect(*x, *y, *w, *h, *radius, *color),
            Item::Border {
                x,
                y,
                w,
                h,
                width,
                color,
            } => {
                let (x, y, w, h) = (*x, *y, *w, *h);
                c.fill_rect(x, y, w, width.block_start, *color);
                c.fill_rect(x, y + h - width.block_end, w, width.block_end, *color);
                let inner_h = h - width.block_start - width.block_end;
                c.fill_rect(
                    x,
                    y + width.block_start,
                    width.inline_start,
                    inner_h,
                    *color,
                );
                c.fill_rect(
                    x + w - width.inline_end,
                    y + width.block_start,
                    width.inline_end,
                    inner_h,
                    *color,
                );
            }
            Item::Text {
                x,
                y,
                line_height,
                size,
                text,
                color,
            } => c.text(*x, *y, *line_height, *size, text, *color),
        }
    }
}

/// Paints a layout tree onto a white canvas as tall as the tree.
pub fn render(root: &LayoutBox) -> Canvas {
    let w = root.w.ceil().max(1.0) as usize;
    let h = root.h.ceil().max(1.0) as usize;
    let mut c = Canvas::new(w, h, Rgba::WHITE);
    paint(&mut c, &display_list(root));
    c
}
