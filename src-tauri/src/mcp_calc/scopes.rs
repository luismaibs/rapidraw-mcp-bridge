// Colour-grading scopes (measure_regions with scopes): what a grading suite shows, read from the render and restricted
// to a region when weights are given. This computes the traces as pixel tiles and the figures behind two of them;
// the webview lays the tiles out and draws the labels, grid lines and histogram bars.

use super::js::{clamped_u8, luma, round, round1};
use super::ordered::Ordered;
use super::stats::weight_of;
use serde::Serialize;
use std::f64::consts::PI;

pub const SCOPE_NAMES: [&str; 7] = ["histogram", "rgb_histogram", "waveform", "parade", "vectorscope", "false_color", "luma"];

pub struct FalseColorBand {
    pub name: &'static str,
    pub from: f64,
    pub to: f64,
    pub rgb: [f64; 3],
}

pub const FALSE_COLOR_BANDS: [FalseColorBand; 9] = [
    FalseColorBand { name: "black clip (0-2 IRE)", from: 0.0, to: 2.0, rgb: [120.0, 40.0, 200.0] },
    FalseColorBand { name: "near black (2-10)", from: 2.0, to: 10.0, rgb: [40.0, 90.0, 220.0] },
    FalseColorBand { name: "shadows (10-38)", from: 10.0, to: 38.0, rgb: [0.0, 0.0, 0.0] },
    FalseColorBand { name: "middle grey (38-46)", from: 38.0, to: 46.0, rgb: [60.0, 190.0, 80.0] },
    FalseColorBand { name: "mids (46-52)", from: 46.0, to: 52.0, rgb: [0.0, 0.0, 0.0] },
    FalseColorBand { name: "light skin (52-62)", from: 52.0, to: 62.0, rgb: [240.0, 140.0, 170.0] },
    FalseColorBand { name: "highlights (62-90)", from: 62.0, to: 90.0, rgb: [0.0, 0.0, 0.0] },
    FalseColorBand { name: "near white (90-97)", from: 90.0, to: 97.0, rgb: [240.0, 220.0, 40.0] },
    FalseColorBand { name: "white clip (97-100)", from: 97.0, to: 101.0, rgb: [235.0, 40.0, 40.0] },
];

const SKIN_LINE_DEG: f64 = 123.0; // the skin-tone line of a vectorscope, counter-clockwise from the +Cb axis
pub const TW: usize = 360;
pub const TH: usize = 240;
pub const PW: usize = TW / 3;
pub const VS: usize = TH;

fn band_of(ire: f64) -> Option<usize> {
    FALSE_COLOR_BANDS.iter().position(|b| ire >= b.from && ire < b.to)
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Vectorscope {
    pub mean_angle_deg: f64,
    pub mean_chroma: f64,
    pub skin_line_offset_deg: f64,
    pub note: &'static str,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Hists {
    pub luma: Vec<f64>,
    pub r: Vec<f64>,
    pub g: Vec<f64>,
    pub b: Vec<f64>,
}

/// One picture the webview places: `width` x `height` RGBA, the blob of the same index.
#[derive(Serialize, Debug, PartialEq)]
pub struct Tile {
    pub name: String,
    pub width: usize,
    pub height: usize,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Scopes {
    pub false_color_share_pct: Ordered<f64>,
    pub vectorscope: Vectorscope,
    pub hists: Option<Hists>,
    pub tiles: Vec<Tile>,
}

// Density plots: brightness follows the square root of the count so thin traces stay visible.
fn density(arr: &[f32], rgb: [u8; 3]) -> Vec<u8> {
    let peak = arr.iter().fold(0f32, |p, v| if *v > p { *v } else { p }) as f64;
    let mut img = vec![0u8; arr.len() * 4];
    for (k, v) in arr.iter().enumerate() {
        if *v <= 0.0 {
            continue;
        }
        let a = (*v as f64 / (peak * 0.35)).sqrt().min(1.0);
        img[k * 4] = rgb[0];
        img[k * 4 + 1] = rgb[1];
        img[k * 4 + 2] = rgb[2];
        img[k * 4 + 3] = clamped_u8(round(a * 255.0));
    }
    img
}

/// `f32 += w` as a `Float32Array` does it.
#[inline]
fn add(arr: &mut [f32], i: usize, w: f64) {
    arr[i] = (arr[i] as f64 + w) as f32;
}

/// The scopes of a render. `which` lists the tiles in the order they are drawn; tiles that need pixels come back as
/// blobs in the same order. None when the region has no pixels.
pub fn scopes(data: &[u8], width: usize, height: usize, weights: Option<&[f32]>, invert: bool, which: &[String]) -> Option<(Scopes, Vec<Vec<u8>>)> {
    let w_ = width as f64;
    let mut luma_hist = vec![0f64; 256];
    let mut chan = [vec![0f64; 256], vec![0f64; 256], vec![0f64; 256]];
    let mut wave = vec![0f32; TW * TH];
    let mut parade = [vec![0f32; PW * TH], vec![0f32; PW * TH], vec![0f32; PW * TH]];
    let mut vec_n = vec![0f32; VS * VS];
    let mut vec_r = vec![0f32; VS * VS];
    let mut vec_g = vec![0f32; VS * VS];
    let mut vec_b = vec![0f32; VS * VS];
    let vec_scale = (VS as f64 / 2.0 - 6.0) / 0.4;
    let mut band_share = [0f64; FALSE_COLOR_BANDS.len()];
    let (mut total, mut sum_cb, mut sum_cr) = (0.0, 0.0, 0.0);
    let th1 = (TH - 1) as f64;
    for y in 0..height {
        for x in 0..width {
            let px = y * width + x;
            let w = weight_of(weights, invert, px);
            if w <= 0.01 {
                continue;
            }
            let i = px * 4;
            let (r, g, b) = (data[i] as f64, data[i + 1] as f64, data[i + 2] as f64);
            let yy = luma(r, g, b);
            let yi = round(yy).min(255.0) as usize;
            total += w;
            luma_hist[yi] += w;
            chan[0][data[i] as usize] += w;
            chan[1][data[i + 1] as usize] += w;
            chan[2][data[i + 2] as usize] += w;
            let row = TH - 1 - round((yy / 255.0) * th1) as usize;
            add(&mut wave, row * TW + (((x as f64 / w_) * TW as f64).floor() as usize).min(TW - 1), w);
            let pc = (((x as f64 / w_) * PW as f64).floor() as usize).min(PW - 1);
            add(&mut parade[0], (TH - 1 - round((r / 255.0) * th1) as usize) * PW + pc, w);
            add(&mut parade[1], (TH - 1 - round((g / 255.0) * th1) as usize) * PW + pc, w);
            add(&mut parade[2], (TH - 1 - round((b / 255.0) * th1) as usize) * PW + pc, w);
            let cb = (b - yy) / 255.0 / 1.8556;
            let cr = (r - yy) / 255.0 / 1.5748;
            sum_cb += cb * w;
            sum_cr += cr * w;
            let vx = round(VS as f64 / 2.0 + cb * vec_scale);
            let vy = round(VS as f64 / 2.0 - cr * vec_scale);
            if vx >= 0.0 && vx < VS as f64 && vy >= 0.0 && vy < VS as f64 {
                let v = vy as usize * VS + vx as usize;
                add(&mut vec_n, v, w);
                add(&mut vec_r, v, r * w);
                add(&mut vec_g, v, g * w);
                add(&mut vec_b, v, b * w);
            }
            let ire = (yy / 255.0) * 100.0;
            band_share[band_of(ire).unwrap_or(FALSE_COLOR_BANDS.len() - 1)] += w;
        }
    }
    if total == 0.0 {
        return None;
    }

    let mut tiles = Vec::new();
    let mut blobs = Vec::new();
    let mut want_hists = false;
    for name in which.iter().filter(|n| SCOPE_NAMES.contains(&n.as_str())) {
        let mut tile = |part: &str, w: usize, h: usize, blob: Vec<u8>| {
            tiles.push(Tile { name: part.to_string(), width: w, height: h });
            blobs.push(blob);
        };
        match name.as_str() {
            "histogram" | "rgb_histogram" => want_hists = true,
            "waveform" => tile("waveform", TW, TH, density(&wave, [120, 255, 140])),
            "parade" => {
                tile("parade_r", PW, TH, density(&parade[0], [255, 70, 70]));
                tile("parade_g", PW, TH, density(&parade[1], [70, 255, 70]));
                tile("parade_b", PW, TH, density(&parade[2], [90, 120, 255]));
            }
            "vectorscope" => {
                let peak = vec_n.iter().fold(0f32, |p, v| if *v > p { *v } else { p }) as f64;
                let mut img = vec![0u8; VS * VS * 4];
                for k in 0..vec_n.len() {
                    if vec_n[k] <= 0.0 {
                        continue;
                    }
                    let n = vec_n[k] as f64;
                    let (r, g, b) = (vec_r[k] as f64 / n, vec_g[k] as f64 / n, vec_b[k] as f64 / n);
                    let m = r.max(g).max(b).max(1.0);
                    img[k * 4] = clamped_u8((r / m) * 255.0);
                    img[k * 4 + 1] = clamped_u8((g / m) * 255.0);
                    img[k * 4 + 2] = clamped_u8((b / m) * 255.0);
                    img[k * 4 + 3] = clamped_u8(round((0.35 + (n / (peak * 0.3)).sqrt()).min(1.0) * 255.0));
                }
                tile("vectorscope", VS, VS, img);
            }
            "false_color" | "luma" => {
                let mut out = vec![0u8; width * height * 4];
                for px in 0..width * height {
                    let i = px * 4;
                    let yy = luma(data[i] as f64, data[i + 1] as f64, data[i + 2] as f64);
                    let mut rgb = [yy, yy, yy];
                    if name == "false_color" {
                        let band = &FALSE_COLOR_BANDS[band_of((yy / 255.0) * 100.0).unwrap_or(FALSE_COLOR_BANDS.len() - 1)];
                        rgb = if band.rgb[0] + band.rgb[1] + band.rgb[2] == 0.0 { [yy * 0.55, yy * 0.55, yy * 0.55] } else { band.rgb };
                    }
                    let dim = 0.2 + 0.8 * (weight_of(weights, invert, px) * 1.2).max(0.0).min(1.0);
                    out[i] = clamped_u8(rgb[0] * dim);
                    out[i + 1] = clamped_u8(rgb[1] * dim);
                    out[i + 2] = clamped_u8(rgb[2] * dim);
                    out[i + 3] = 255;
                }
                tile(name, width, height, out);
            }
            _ => {}
        }
    }

    let mean_cb = sum_cb / total;
    let mean_cr = sum_cr / total;
    let angle = ((mean_cr.atan2(mean_cb) * 180.0) / PI + 360.0) % 360.0;
    let mut shares = Ordered::default();
    for (k, b) in FALSE_COLOR_BANDS.iter().enumerate() {
        shares.push(b.name, round1((band_share[k] / total) * 100.0));
    }
    Some((
        Scopes {
            false_color_share_pct: shares,
            vectorscope: Vectorscope {
                mean_angle_deg: round1(angle),
                mean_chroma: round(mean_cb.hypot(mean_cr) * 1000.0) / 1000.0,
                skin_line_offset_deg: round1(((angle - SKIN_LINE_DEG + 540.0) % 360.0) - 180.0),
                note: "angle counter-clockwise from +Cb (blue); red sits near 103, yellow near 175, the skin line is drawn at 123; chroma 0 is neutral grey, 0.4 is the outer ring",
            },
            hists: want_hists.then(|| Hists { luma: luma_hist, r: chan[0].clone(), g: chan[1].clone(), b: chan[2].clone() }),
            tiles,
        },
        blobs,
    ))
}
