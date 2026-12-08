// Dress selection. The AI silhouette often takes more than the dress (the bride's face, hair and arms, a
// bridesmaid's gown, the groom's shirt). It is cleaned with the photo's own pixels so that only the dress stays:
// colours that differ from the dress, dark hair, stray islands and anything the caller excluded are dropped.

use super::js::round;
use super::stats::lab_pixel;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct BoxF {
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct CleanOptions {
    #[serde(default)]
    pub region: Option<BoxF>,
    #[serde(default)]
    pub exclude: Option<Vec<BoxF>>,
    #[serde(default)]
    pub chroma_scale: Option<f64>,
    #[serde(default)]
    pub dark_ratio: Option<f64>,
}

/// The value at fraction `p` of the values, sorted as a `Float32Array` sorts them.
pub fn percentile_of(values: impl Iterator<Item = f64>, p: f64) -> f32 {
    let mut sorted: Vec<f32> = values.map(|v| v as f32).collect();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    if sorted.is_empty() {
        0.0
    } else {
        sorted[((sorted.len() as f64 * p).floor() as usize).min(sorted.len() - 1)]
    }
}

/// 3x3 grow or shrink; neighbours outside the frame are ignored so a dress touching the edge keeps its edge.
pub fn morph3(src: &[u8], w: usize, h: usize, grow: bool) -> Vec<u8> {
    let mut out = vec![0u8; src.len()];
    for y in 0..h {
        for x in 0..w {
            let mut v = !grow;
            'scan: for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let s = src[yy * w + xx] != 0;
                    if grow && s {
                        v = true;
                        break 'scan;
                    }
                    if !grow && !s {
                        v = false;
                        break 'scan;
                    }
                }
            }
            out[y * w + x] = v as u8;
        }
    }
    out
}

pub struct Components {
    pub labels: Vec<i32>,
    pub areas: Vec<usize>,
    pub boxes: Vec<BoxF>,
    pub count: usize,
}

pub fn label_components(bin: &[u8], w: usize, h: usize) -> Components {
    let mut labels = vec![0i32; bin.len()];
    let mut areas = vec![0usize];
    let mut boxes = vec![BoxF { x1: 0.0, y1: 0.0, x2: 0.0, y2: 0.0 }];
    let mut stack: Vec<usize> = Vec::new();
    let mut n = 0i32;
    for start in 0..bin.len() {
        if bin[start] == 0 || labels[start] != 0 {
            continue;
        }
        n += 1;
        let (mut area, mut x1, mut y1, mut x2, mut y2) = (0usize, w, h, 0usize, 0usize);
        stack.push(start);
        labels[start] = n;
        while let Some(p) = stack.pop() {
            let (x, y) = (p % w, p / w);
            area += 1;
            x1 = x1.min(x);
            x2 = x2.max(x);
            y1 = y1.min(y);
            y2 = y2.max(y);
            let mut visit = |q: usize| {
                if bin[q] != 0 && labels[q] == 0 {
                    labels[q] = n;
                    stack.push(q);
                }
            };
            if x > 0 {
                visit(p - 1);
            }
            if x < w - 1 {
                visit(p + 1);
            }
            if y > 0 {
                visit(p - w);
            }
            if y < h - 1 {
                visit(p + w);
            }
        }
        areas.push(area);
        boxes.push(BoxF { x1: x1 as f64 / w as f64, y1: y1 as f64 / h as f64, x2: (x2 + 1) as f64 / w as f64, y2: (y2 + 1) as f64 / h as f64 });
    }
    Components { labels, areas, boxes, count: n as usize }
}

fn inside_box(x: f64, y: f64, b: &BoxF) -> bool {
    x >= b.x1 && x <= b.x2 && y >= b.y1 && y <= b.y2
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(untagged)]
pub enum CleanReport {
    Empty {
        silhouette_px: usize,
        empty: bool,
    },
    Cleaned {
        silhouette_px: usize,
        kept_pct: f64,
        removed_by_color_pct: f64,
        removed_by_skin_pct: f64,
        removed_by_dark_pct: f64,
        removed_by_box_pct: f64,
        pieces_kept: usize,
        pieces_dropped: usize,
        pieces_dropped_by_shade: usize,
        color_threshold: f64,
        empty: bool,
    },
}

struct Colour {
    a: f64,
    b: f64,
    l: f64,
    spread: f64,
}

/// `gray`: the AI silhouette (0-255, one byte a pixel); `rgba`: the photo at the same size. Returns a soft 0-255
/// "keep" map and what was removed.
pub fn clean_dress(gray: &[u8], rgba: &[u8], w: usize, h: usize, opts: &CleanOptions) -> (Vec<u8>, CleanReport) {
    let n = w * h;
    let mut picked = vec![0u8; n];
    let mut total = 0usize;
    for i in 0..n {
        if gray[i] > 127 {
            picked[i] = 1;
            total += 1;
        }
    }
    if total == 0 {
        return (vec![0u8; n], CleanReport::Empty { silhouette_px: 0, empty: true });
    }

    let mut lab = vec![0f32; n * 3];
    let mut idx: Vec<usize> = Vec::new();
    for i in 0..n {
        if picked[i] == 0 {
            continue;
        }
        let v = lab_pixel(rgba[i * 4], rgba[i * 4 + 1], rgba[i * 4 + 2]);
        lab[i * 3..i * 3 + 3].copy_from_slice(&v);
        idx.push(i);
    }
    let lab_l = |i: usize| lab[i * 3] as f64;
    let lab_a = |i: usize| lab[i * 3 + 1] as f64;
    let lab_b = |i: usize| lab[i * 3 + 2] as f64;

    let scale = opts.chroma_scale.unwrap_or(1.0);
    let chroma = |i: usize| lab_a(i).hypot(lab_b(i));
    // The dress colour is read from the calm, lit half of a set of pixels: robust to skin and hair inside it.
    let colour_of = |pixels: &[usize]| -> Colour {
        let light_floor = percentile_of(pixels.iter().map(|&i| lab_l(i)), 0.25) as f64;
        let lit: Vec<usize> = pixels.iter().copied().filter(|&i| lab_l(i) >= light_floor).collect();
        let chroma_mid = percentile_of(lit.iter().map(|&i| chroma(i)), 0.5) as f64;
        let calm: Vec<usize> = lit.iter().copied().filter(|&i| chroma(i) <= chroma_mid).collect();
        let reference = if calm.is_empty() { &lit } else { &calm };
        let a = percentile_of(reference.iter().map(|&i| lab_a(i)), 0.5) as f64;
        let b = percentile_of(reference.iter().map(|&i| lab_b(i)), 0.5) as f64;
        let l = percentile_of(reference.iter().map(|&i| lab_l(i)), 0.5) as f64;
        let spread = percentile_of(reference.iter().map(|&i| (lab_a(i) - a).hypot(lab_b(i) - b)), 0.9) as f64;
        Colour { a, b, l, spread }
    };
    let exclude = opts.exclude.clone().unwrap_or_default();
    let (mut by_color, mut by_dark, mut by_skin, mut by_box) = (0usize, 0usize, 0usize, 0usize);
    let mut pass = |c: Colour| -> (Vec<u8>, f64) {
        let mut keep = vec![0u8; n];
        // Lighting changes across a dress (warm on one side, cool on the other), so colour is only used to
        // drop real outliers. Skin is judged by its own hue, not by distance from the dress.
        let threshold = 22f64.max(3.0 * c.spread) * scale;
        let dark_limit = opts.dark_ratio.unwrap_or(0.4) * c.l;
        by_color = 0;
        by_dark = 0;
        by_skin = 0;
        by_box = 0;
        for &i in &idx {
            let x = (i % w) as f64 / w as f64;
            let y = (i / w) as f64 / h as f64;
            if opts.region.is_some_and(|r| !inside_box(x, y, &r)) || exclude.iter().any(|b| inside_box(x, y, b)) {
                by_box += 1;
                continue;
            }
            let (l, a, b) = (lab_l(i), lab_a(i), lab_b(i));
            if l < dark_limit {
                by_dark += 1;
                continue;
            }
            let hue = (b.atan2(a) * 180.0) / std::f64::consts::PI;
            if (28.0..=80.0).contains(&hue) && a.hypot(b) >= 13.0 * scale && l <= 78.0 {
                by_skin += 1;
                continue;
            }
            // A blue cast on the dress is what the caller wants to treat, so bluish pixels are never "outliers".
            if (a - c.a).hypot(b - c.b) > threshold && b > -2.0 {
                by_color += 1;
                continue;
            }
            keep[i] = 1;
        }
        (keep, threshold)
    };
    let open_and_label = |keep: &[u8]| -> Components {
        // Cut hair strands and the thin bridges made by hands and arms before looking for pieces.
        let mut opened = keep.to_vec();
        for _ in 0..2 {
            opened = morph3(&opened, w, h, false);
        }
        for _ in 0..2 {
            opened = morph3(&opened, w, h, true);
        }
        label_components(&opened, w, h)
    };
    let largest = |comps: &Components| {
        let mut best = 0usize;
        for c in 1..=comps.count {
            if best == 0 || comps.areas[c] > comps.areas[best] {
                best = c;
            }
        }
        best
    };

    // Pass 1 finds the biggest piece (the dress); pass 2 re-reads the colour from that piece alone.
    let first = pass(colour_of(&idx));
    let first_pieces = open_and_label(&first.0);
    let anchor = largest(&first_pieces);
    let anchor_pixels: Vec<usize> = if anchor != 0 { idx.iter().copied().filter(|&i| first_pieces.labels[i] == anchor as i32).collect() } else { idx.clone() };
    let (keep0, threshold) = pass(colour_of(if anchor_pixels.len() > 200 { &anchor_pixels } else { &idx }));

    let comps = open_and_label(&keep0);
    let biggest = comps.areas[1..].iter().fold(0usize, |m, a| m.max(*a));
    let min_area = (biggest as f64 * 0.02).max(n as f64 * 0.0003);
    let main = largest(&comps);
    // Pieces of the same dress are small and sit next to the main piece (the bodice above the bouquet,
    // lace on the train). A big separate piece is another person's gown, or something else entirely.
    // "Belongs to the dress" = centred inside the main piece's width and not hanging below it.
    let touches = |b: &BoxF| {
        if main == 0 {
            return false;
        }
        let m = &comps.boxes[main];
        let cx = (b.x1 + b.x2) / 2.0;
        cx >= m.x1 - 0.02 && cx <= m.x2 + 0.02 && b.y2 <= m.y2 + 0.02
    };
    let mut keep_label = vec![0u8; comps.count + 1];
    let (mut kept, mut dropped_by_shade) = (0usize, 0usize);
    for c in 1..=comps.count {
        if (comps.areas[c] as f64) < min_area {
            continue;
        }
        if c != main && (comps.areas[c] as f64 > comps.areas[main] as f64 * 0.4 || !touches(&comps.boxes[c])) {
            dropped_by_shade += 1;
            continue;
        }
        keep_label[c] = 1;
        kept += 1;
    }
    let mut body = vec![0u8; n];
    for i in 0..n {
        if keep_label[comps.labels[i] as usize] != 0 {
            body[i] = 1;
        }
    }
    let mut fin = morph3(&body, w, h, true);
    for i in 0..n {
        if keep0[i] == 0 && picked[i] != 0 && body[i] == 0 {
            fin[i] = 0;
        }
    }

    // Soften the edge by one pixel so the cut is not a hard staircase.
    let mut soft = vec![0u8; n];
    for y in 0..h {
        for x in 0..w {
            let (mut sum, mut cnt) = (0.0, 0.0);
            for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
                for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    sum += fin[yy * w + xx] as f64;
                    cnt += 1.0;
                }
            }
            soft[y * w + x] = round((sum / cnt) * 255.0) as u8;
        }
    }
    let kept_px = (0..n).filter(|&i| fin[i] != 0 && picked[i] != 0).count();
    let pct = |v: usize| round((v as f64 / total as f64) * 1000.0) / 10.0;
    (
        soft,
        CleanReport::Cleaned {
            silhouette_px: total,
            kept_pct: pct(kept_px),
            removed_by_color_pct: pct(by_color),
            removed_by_skin_pct: pct(by_skin),
            removed_by_dark_pct: pct(by_dark),
            removed_by_box_pct: pct(by_box),
            pieces_kept: kept,
            pieces_dropped: comps.count - kept,
            pieces_dropped_by_shade: dropped_by_shade,
            color_threshold: round(threshold * 10.0) / 10.0,
            empty: kept_px == 0,
        },
    )
}
