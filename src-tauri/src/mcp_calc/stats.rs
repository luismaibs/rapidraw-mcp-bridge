// Numeric descriptions of a render, for agents that cannot see pictures: overall statistics, a 3x3 light map, the
// histogram-level detail of a region, mask coverage, and the check for a render that did not finish.
// `weights` (0..1 per pixel) restricts a figure to a mask; none means the whole frame. `invert` measures its outside.

use super::js::{luma, round, round1};
use serde::{Deserialize, Serialize};
use std::sync::LazyLock;

pub static LINEAR_RGB: LazyLock<[f32; 256]> = LazyLock::new(|| {
    let mut table = [0f32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let c = i as f64 / 255.0;
        *t = (if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }) as f32;
    }
    table
});

/// CIE Lab of an sRGB pixel, stored as the webview stores it (f32).
pub fn lab_pixel(r: u8, g: u8, b: u8) -> [f32; 3] {
    let t = &*LINEAR_RGB;
    let (r, g, b) = (t[r as usize] as f64, t[g as usize] as f64, t[b as usize] as f64);
    let f = |t: f64| if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 };
    let fx = f((0.4124 * r + 0.3576 * g + 0.1805 * b) / 0.95047);
    let fy = f(0.2126 * r + 0.7152 * g + 0.0722 * b);
    let fz = f((0.0193 * r + 0.1192 * g + 0.9505 * b) / 1.08883);
    [(116.0 * fy - 16.0) as f32, (500.0 * (fx - fy)) as f32, (200.0 * (fy - fz)) as f32]
}

/// The weight of pixel `px`, or 1 when the whole frame counts.
#[inline]
pub fn weight_of(weights: Option<&[f32]>, invert: bool, px: usize) -> f64 {
    match weights {
        Some(w) => {
            let v = w[px] as f64;
            if invert { 1.0 - v } else { v }
        }
        None => 1.0,
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct LumaStats {
    pub mean: f64,
    pub p5: f64,
    pub p50: f64,
    pub p95: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Stats {
    pub mean_rgb: [f64; 3],
    pub luminance: LumaStats,
    pub clipped_shadows_pct: f64,
    pub clipped_highlights_pct: f64,
    pub saturation_pct: f64,
    pub warm_minus_cool: f64,
    pub note: String,
}

pub fn stats_of(data: &[u8], weights: Option<&[f32]>, invert: bool) -> Option<Stats> {
    let mut hist = [0f64; 256];
    let (mut total, mut r, mut g, mut b, mut sat) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for (px, p) in data.chunks_exact(4).enumerate() {
        let w = weight_of(weights, invert, px);
        if w <= 0.01 {
            continue;
        }
        let (rr, gg, bb) = (p[0] as f64, p[1] as f64, p[2] as f64);
        let y = round(luma(rr, gg, bb));
        hist[y as usize] += w;
        total += w;
        r += rr * w;
        g += gg * w;
        b += bb * w;
        let mx = rr.max(gg).max(bb);
        sat += (if mx == 0.0 { 0.0 } else { (mx - rr.min(gg).min(bb)) / mx }) * w;
    }
    if total == 0.0 {
        return None;
    }
    let quantile = |q: f64| {
        let mut acc = 0.0;
        for (k, h) in hist.iter().enumerate() {
            acc += h;
            if acc >= q * total {
                return k as f64;
            }
        }
        255.0
    };
    let (mut lum, mut dark, mut bright) = (0.0, 0.0, 0.0);
    for (k, h) in hist.iter().enumerate() {
        lum += k as f64 * h;
        if k <= 3 {
            dark += h;
        }
        if k >= 252 {
            bright += h;
        }
    }
    let mean = [r / total, g / total, b / total].map(|v| round(v * 10.0) / 10.0);
    let warm = round((mean[0] - mean[2]) * 10.0) / 10.0;
    let cast = if warm.abs() < 6.0 {
        "neutral"
    } else if warm > 0.0 {
        "warm (red above blue)"
    } else {
        "cool (blue above red)"
    };
    Some(Stats {
        mean_rgb: mean,
        luminance: LumaStats { mean: round(lum / total), p5: quantile(0.05), p50: quantile(0.5), p95: quantile(0.95) },
        clipped_shadows_pct: round((dark / total) * 1000.0) / 10.0,
        clipped_highlights_pct: round((bright / total) * 1000.0) / 10.0,
        saturation_pct: round((sat / total) * 1000.0) / 10.0,
        warm_minus_cool: warm,
        note: format!("color balance {cast}"),
    })
}

const GRID: usize = 3;

/// Mean luminance per cell of a 3x3 grid: a coarse map of where the light is. Pixels a cell reads past the edge of
/// the frame are black, as `getImageData` gives them.
pub fn luma_grid(data: &[u8], width: usize, height: usize) -> Vec<Vec<f64>> {
    let w = (width / GRID).max(1);
    let h = (height / GRID).max(1);
    let mut rows = Vec::with_capacity(GRID);
    for gy in 0..GRID {
        let mut row = Vec::with_capacity(GRID);
        for gx in 0..GRID {
            let mut sum = 0.0;
            for y in gy * h..gy * h + h {
                for x in gx * w..gx * w + w {
                    if x < width && y < height {
                        let i = (y * width + x) * 4;
                        sum += luma(data[i] as f64, data[i + 1] as f64, data[i + 2] as f64);
                    } else {
                        sum += 0.0;
                    }
                }
            }
            row.push(round(sum / (w * h) as f64));
        }
        rows.push(row);
    }
    rows
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Percentiles {
    pub p5: f64,
    pub p50: f64,
    pub p95: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Channels {
    pub r: Percentiles,
    pub g: Percentiles,
    pub b: Percentiles,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[allow(non_snake_case)]
pub struct MedianLab {
    pub L: f64,
    pub a: f64,
    pub b: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Detail {
    pub luma_hist_pct: Vec<f64>,
    pub luma_hist_note: String,
    pub channels: Channels,
    pub exposure_stops: f64,
    pub median_lab: MedianLab,
    pub chroma: f64,
    pub hue_deg: f64,
}

/// Histogram-level description of a region (measure_regions): luminance histogram, per-channel percentiles,
/// exposure in stops (linear light, 0 = middle grey) and the median colour in Lab with its hue angle.
pub fn region_detail(data: &[u8], weights: Option<&[f32]>, invert: bool) -> Option<Detail> {
    const BINS: usize = 32;
    let lin = &*LINEAR_RGB;
    let mut luma_hist = [0f64; BINS];
    let mut chan = [[0f64; 256]; 3];
    let mut lab_bins = [[0f64; 256]; 3]; // L 0..100, a and b -128..127
    let (mut total, mut linear) = (0.0, 0.0);
    for (px, p) in data.chunks_exact(4).enumerate() {
        let w = weight_of(weights, invert, px);
        if w <= 0.01 {
            continue;
        }
        let (r, g, b) = (p[0], p[1], p[2]);
        let y = luma(r as f64, g as f64, b as f64);
        luma_hist[(((y / 256.0) * BINS as f64).floor() as usize).min(BINS - 1)] += w;
        chan[0][r as usize] += w;
        chan[1][g as usize] += w;
        chan[2][b as usize] += w;
        linear += (0.2126 * lin[r as usize] as f64 + 0.7152 * lin[g as usize] as f64 + 0.0722 * lin[b as usize] as f64) * w;
        let lab = lab_pixel(r, g, b);
        let bin = |v: f64| v.clamp(0.0, 255.0) as usize;
        lab_bins[0][bin(round(lab[0] as f64 * 2.55))] += w;
        lab_bins[1][bin(round(lab[1] as f64) + 128.0)] += w;
        lab_bins[2][bin(round(lab[2] as f64) + 128.0)] += w;
        total += w;
    }
    if total == 0.0 {
        return None;
    }
    let quant = |hist: &[f64], q: f64| {
        let mut acc = 0.0;
        for (k, h) in hist.iter().enumerate() {
            acc += h;
            if acc >= q * total {
                return k as f64;
            }
        }
        (hist.len() - 1) as f64
    };
    let l = quant(&lab_bins[0], 0.5) / 2.55;
    let a = quant(&lab_bins[1], 0.5) - 128.0;
    let b = quant(&lab_bins[2], 0.5) - 128.0;
    let hue = (b.atan2(a) * 180.0) / std::f64::consts::PI;
    let channel = |h: &[f64]| Percentiles { p5: quant(h, 0.05), p50: quant(h, 0.5), p95: quant(h, 0.95) };
    Some(Detail {
        luma_hist_pct: luma_hist.iter().map(|v| round1((v / total) * 100.0)).collect(),
        luma_hist_note: format!("{BINS} equal bins from black to white, percent of the region"),
        channels: Channels { r: channel(&chan[0]), g: channel(&chan[1]), b: channel(&chan[2]) },
        exposure_stops: round1(((linear / total).max(1e-6) / 0.18).log2()),
        median_lab: MedianLab { L: round1(l), a, b },
        chroma: round1(a.hypot(b)),
        hue_deg: round1(if hue < 0.0 { hue + 360.0 } else { hue }),
    })
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Coverage {
    pub coverage_pct: f64,
    pub empty: bool,
    pub bbox: Option<Rect>,
    pub centroid: Option<Point>,
}

/// Mask coverage figures from the overlay drawn at the render's size (its alpha is half the mask intensity), and the
/// per-pixel weights that cut the mask out of the render. No overlay means an empty mask.
pub fn coverage_of(overlay: Option<&[u8]>, width: usize, height: usize) -> (Vec<f32>, Coverage) {
    let n = width * height;
    let mut weights = vec![0f32; n];
    let (mut sum, mut cx, mut cy, mut x0, mut y0, mut x1, mut y1) = (0.0, 0.0, 0.0, 1.0f64, 1.0f64, 0.0f64, 0.0f64);
    for px in 0..n {
        let alpha = overlay.map(|o| o[px * 4 + 3]).unwrap_or(0) as f64;
        let w = ((alpha * 2.0) / 255.0).min(1.0);
        weights[px] = w as f32;
        sum += w;
        if w > 0.5 {
            let x = (px % width) as f64 / width as f64;
            let y = (px / width) as f64 / height as f64;
            cx += x;
            cy += y;
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
    }
    let hard = weights.iter().filter(|w| **w > 0.5).count();
    let r = |v: f64| round(v * 1000.0) / 1000.0;
    let hf = hard as f64;
    let summary = Coverage {
        coverage_pct: round((sum / n as f64) * 1000.0) / 10.0,
        empty: hard == 0,
        bbox: (hard > 0).then(|| Rect { x: r(x0), y: r(y0), width: r(x1 - x0), height: r(y1 - y0) }),
        centroid: (hard > 0).then(|| Point { x: r(cx / hf), y: r(cy / hf) }),
    };
    (weights, summary)
}

/// A render that did not finish leaves a pure white block along the right or bottom edge while the rest of the
/// frame is normal. `data` is the render shrunk to 64 pixels on its long side.
pub fn looks_incomplete(data: &[u8], w: usize, h: usize) -> bool {
    let white = |x: usize, y: usize| {
        let i = (y * w + x) * 4;
        data[i] >= 253 && data[i + 1] >= 253 && data[i + 2] >= 253
    };
    let kx = ((w as f64 * 0.2).floor() as usize).max(2);
    let ky = ((h as f64 * 0.2).floor() as usize).max(2);
    let share = |x0: usize, x1: usize, y0: usize, y1: usize| {
        let mut n = 0usize;
        for y in y0..y1 {
            for x in x0..x1 {
                if white(x, y) {
                    n += 1;
                }
            }
        }
        n as f64 / ((x1.saturating_sub(x0)) * (y1.saturating_sub(y0))).max(1) as f64
    };
    // The strip is blank and the rest of the frame is not: a plain white photo is not a failed render.
    if share(w.saturating_sub(kx), w, 0, h) == 1.0 && share(0, w.saturating_sub(kx), 0, h) < 0.5 {
        return true;
    }
    share(0, w, h.saturating_sub(ky), h) == 1.0 && share(0, w, 0, h.saturating_sub(ky)) < 0.5
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct MaskReport {
    #[serde(flatten)]
    pub coverage: Coverage,
    pub inside_mask: Option<Stats>,
    pub outside_mask: Option<Stats>,
}
