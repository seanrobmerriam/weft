//! Colors to 8-bit sRGB, through OKLab.

use weft_style::Color;

/// An 8-bit sRGB color with straight alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const WHITE: Rgba = Rgba([255, 255, 255, 255]);
}

/// OKLab lightness, a, b and alpha.
type Lab = [f64; 4];

fn oklch_to_lab(l: f64, c: f64, h: f64, a: f64) -> Lab {
    let h = h.to_radians();
    [l, c * h.cos(), c * h.sin(), a]
}

fn lab_to_linear(lab: Lab) -> [f64; 3] {
    let [l, a, b, _] = lab;
    let l_ = l + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = l - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = l - 0.089_484_177_5 * a - 1.291_485_548 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    [
        4.076_741_662_1 * l3 - 3.307_711_591_3 * m3 + 0.230_969_929_2 * s3,
        -1.268_438_004_6 * l3 + 2.609_757_401_1 * m3 - 0.341_319_396_5 * s3,
        -0.004_196_086_3 * l3 - 0.703_418_614_7 * m3 + 1.707_614_701 * s3,
    ]
}

fn linear_to_lab(rgb: [f64; 3], alpha: f64) -> Lab {
    let [r, g, b] = rgb;
    let l = 0.412_221_470_8 * r + 0.536_332_536_3 * g + 0.051_445_992_9 * b;
    let m = 0.211_903_498_2 * r + 0.680_699_545_1 * g + 0.107_396_956_6 * b;
    let s = 0.088_302_461_9 * r + 0.281_718_837_6 * g + 0.629_978_700_5 * b;
    let (l_, m_, s_) = (l.cbrt(), m.cbrt(), s.cbrt());
    [
        0.210_454_255_3 * l_ + 0.793_617_785 * m_ - 0.004_072_046_8 * s_,
        1.977_998_495_1 * l_ - 2.428_592_205 * m_ + 0.450_593_709_9 * s_,
        0.025_904_037_1 * l_ + 0.782_771_766_2 * m_ - 0.808_675_766 * s_,
        alpha,
    ]
}

fn to_linear(c: f64) -> f64 {
    let c = c / 255.0;
    if c <= 0.040_45 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn from_linear(c: f64) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let v = if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    };
    (v * 255.0).round().clamp(0.0, 255.0) as u8
}

fn lab(c: &Color) -> Lab {
    match c {
        Color::Oklch(l, ch, h, a) => oklch_to_lab(*l, *ch, *h, *a),
        Color::Rgb(r, g, b, a) => linear_to_lab([to_linear(*r), to_linear(*g), to_linear(*b)], *a),
        Color::Transparent => [0.0, 0.0, 0.0, 0.0],
        // `currentcolor` and `light-dark()` are resolved by the cascade; black is the
        // safe fallback if one gets here.
        Color::Current | Color::LightDark(..) => [0.0, 0.0, 0.0, 1.0],
        Color::Mix(a, b, pct) => {
            let (x, y, t) = (lab(a), lab(b), pct / 100.0);
            let mut out = [0.0; 4];
            for i in 0..4 {
                out[i] = x[i] * (1.0 - t) + y[i] * t;
            }
            out
        }
    }
}

/// Converts a computed color to 8-bit sRGB, clipping out-of-gamut channels.
pub fn to_rgba(c: &Color) -> Rgba {
    if let Color::Rgb(r, g, b, a) = c {
        let ch = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        return Rgba([
            ch(*r),
            ch(*g),
            ch(*b),
            (a * 255.0).round().clamp(0.0, 255.0) as u8,
        ]);
    }
    let l = lab(c);
    let [r, g, b] = lab_to_linear(l);
    Rgba([
        from_linear(r),
        from_linear(g),
        from_linear(b),
        (l[3] * 255.0).round().clamp(0.0, 255.0) as u8,
    ])
}
