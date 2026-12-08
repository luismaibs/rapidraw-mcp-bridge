// The maths behind match_style: what a photo looks like as a few numbers, and where a reference wants it.

use super::js::{clamp, lerp, luma, num, round, round1};
use super::palette::Chroma;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Luma {
    pub p5: f64,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p95: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Look {
    pub luma: Luma,
    /// Mean HSV saturation, percent.
    pub saturation: f64,
    /// Colour cast of the darkest quarter, the middle half and the lightest quarter of the pixels.
    pub shadows: Chroma,
    pub mids: Chroma,
    pub highlights: Chroma,
}

// One bright red object must not decide the cast of a whole tonal zone.
const PIXEL_CAP: Chroma = [45.0, 30.0];

pub fn look_of(data: &[u8], pixels: usize) -> Look {
    let mut hist = [0f64; 256];
    for i in 0..pixels {
        let o = i * 4;
        hist[round(luma(data[o] as f64, data[o + 1] as f64, data[o + 2] as f64)) as usize] += 1.0;
    }
    let total = pixels as f64;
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
    let luma_q = Luma { p5: quantile(0.05), p25: quantile(0.25), p50: quantile(0.5), p75: quantile(0.75), p95: quantile(0.95) };
    let mut zone = [[0f64; 3]; 3]; // u, v, n
    let mut sat = 0.0;
    for i in 0..pixels {
        let o = i * 4;
        let (r, g, b) = (data[o] as f64, data[o + 1] as f64, data[o + 2] as f64);
        let mx = r.max(g).max(b);
        sat += if mx == 0.0 { 0.0 } else { (mx - r.min(g).min(b)) / mx };
        let y = round(luma(r, g, b));
        // Clipped pixels carry no colour.
        if !(4.0..=251.0).contains(&y) {
            continue;
        }
        let z = &mut zone[if y <= luma_q.p25 {
            0
        } else if y >= luma_q.p75 {
            2
        } else {
            1
        }];
        z[0] += clamp(r - b, -PIXEL_CAP[0], PIXEL_CAP[0]);
        z[1] += clamp(g - (r + b) / 2.0, -PIXEL_CAP[1], PIXEL_CAP[1]);
        z[2] += 1.0;
    }
    let mean = |z: [f64; 3]| -> Chroma { if z[2] != 0.0 { [z[0] / z[2], z[1] / z[2]] } else { [0.0, 0.0] } };
    Look {
        luma: luma_q,
        saturation: if pixels != 0 { (sat / total) * 100.0 } else { 0.0 },
        shadows: mean(zone[0]),
        mids: mean(zone[1]),
        highlights: mean(zone[2]),
    }
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct CastNumbers {
    shadows: Chroma,
    midtones: Chroma,
    highlights: Chroma,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct LookNumbers {
    luminance: Luma,
    contrast_spread: f64,
    saturation_pct: f64,
    cast: CastNumbers,
}

/// The numbers an agent reads, rounded.
pub fn look_numbers(look: &Look) -> LookNumbers {
    let r = |c: Chroma| [round1(c[0]), round1(c[1])];
    LookNumbers {
        luminance: look.luma,
        contrast_spread: look.luma.p75 - look.luma.p25,
        saturation_pct: round1(look.saturation),
        cast: CastNumbers { shadows: r(look.shadows), midtones: r(look.mids), highlights: r(look.highlights) },
    }
}

fn cast_name(c: Chroma) -> String {
    let [warm, green] = c;
    let mut parts: Vec<&str> = Vec::new();
    if warm.abs() >= 3.0 {
        parts.push(if warm > 0.0 {
            if warm > 12.0 { "strongly warm" } else { "warm" }
        } else if warm < -12.0 {
            "strongly cool (blue)"
        } else {
            "cool (blue)"
        });
    }
    if green.abs() >= 2.5 {
        parts.push(if green > 0.0 { "green" } else { "magenta" });
    }
    if parts.is_empty() { "neutral".to_string() } else { parts.join(" and ") }
}

/// The look in words, so a model that cannot see the picture still knows what it is copying.
pub fn describe_look(look: &Look) -> Vec<String> {
    let Luma { p5, p25, p50, p75, p95 } = look.luma;
    let mut lines = Vec::new();
    lines.push(format!(
        "brightness: {} (median {}/255)",
        if p50 < 85.0 {
            "dark, low key"
        } else if p50 > 150.0 {
            "bright, high key"
        } else {
            "medium"
        },
        num(p50)
    ));
    let spread = p75 - p25;
    lines.push(format!(
        "contrast: {} (middle half spans {} levels)",
        if spread < 45.0 {
            "soft and flat"
        } else if spread > 95.0 {
            "punchy"
        } else {
            "moderate"
        },
        num(spread)
    ));
    lines.push(format!(
        "blacks: {} (darkest 5% at {})",
        if p5 > 28.0 {
            "lifted, matte or faded"
        } else if p5 < 8.0 {
            "deep and crushed"
        } else {
            "natural"
        },
        num(p5)
    ));
    lines.push(format!(
        "highlights: {} (lightest 5% at {})",
        if p95 < 225.0 {
            "soft, rolled off, never white"
        } else if p95 > 250.0 {
            "bright, reaching white"
        } else {
            "natural"
        },
        num(p95)
    ));
    lines.push(format!(
        "saturation: {} ({}%)",
        if look.saturation < 20.0 {
            "muted"
        } else if look.saturation > 45.0 {
            "vivid"
        } else {
            "moderate"
        },
        num(round1(look.saturation))
    ));
    lines.push(format!("overall colour: {}", cast_name(look.mids)));
    let d_s: Chroma = [look.shadows[0] - look.mids[0], look.shadows[1] - look.mids[1]];
    let d_h: Chroma = [look.highlights[0] - look.mids[0], look.highlights[1] - look.mids[1]];
    lines.push(format!(
        "shadows against the midtones: {}",
        if d_s[0].hypot(d_s[1]) < 3.0 { "same colour".to_string() } else { cast_name(d_s) }
    ));
    lines.push(format!(
        "highlights against the midtones: {}",
        if d_h[0].hypot(d_h[1]) < 3.0 { "same colour".to_string() } else { cast_name(d_h) }
    ));
    lines
}

/// Where one photo should end up. Colours are the midtone cast and the shadow and highlight casts RELATIVE to it.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Targets {
    pub p5: f64,
    pub p25: f64,
    pub p50: f64,
    pub p75: f64,
    pub p95: f64,
    pub saturation: f64,
    pub mids: Chroma,
    pub d_shadows: Chroma,
    pub d_highlights: Chroma,
}

/// How far each family moves toward the reference: 0 leaves the photo as it is, 1 copies the reference.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct Mix {
    pub tone: f64,
    pub color: f64,
    pub grading: f64,
    pub saturation: f64,
}

// A photo is never pushed further than this from its own light: a candle-lit dinner stays a candle-lit dinner.
const MAX_LEVEL_MOVE: f64 = 30.0;
const MAX_BLACK_MOVE: f64 = 15.0;
const MAX_MIDS_MOVE: Chroma = [28.0, 18.0];
// Shadow and highlight colours are the least reliable part of a reference (a bright sky decides the highlights), so
// they move little.
const MAX_SPLIT_MOVE: Chroma = [12.0, 9.0];
// Highlights are never asked to rise by much, and never to a level where they clip.
const MAX_HIGHLIGHT_RISE: f64 = 12.0;
const HIGHLIGHT_CEILING: f64 = 235.0;

fn relative(zone: Chroma, mids: Chroma) -> Chroma {
    [zone[0] - mids[0], zone[1] - mids[1]]
}

pub fn target_for(own: &Look, reference: &Look, mix: &Mix) -> Targets {
    let level = |a: f64, b: f64| clamp(lerp(a, b, mix.tone), a - MAX_LEVEL_MOVE, a + MAX_LEVEL_MOVE);
    let (o, r) = (own.luma, reference.luma);
    let mut p5 = clamp(lerp(o.p5, r.p5, mix.tone), o.p5 - MAX_BLACK_MOVE, o.p5 + MAX_BLACK_MOVE);
    let mut p25 = level(o.p25, r.p25);
    let mut p50 = level(o.p50, r.p50);
    let mut p75 = level(o.p75, r.p75);
    let mut p95 = clamp(lerp(o.p95, r.p95, mix.tone), o.p95 - MAX_LEVEL_MOVE, (o.p95 + MAX_HIGHLIGHT_RISE).min(HIGHLIGHT_CEILING));
    // Keep the order, and never ask for a white that would clip.
    p5 = clamp(p5, 0.0, 120.0);
    p25 = p25.max(p5 + 2.0);
    p50 = p50.max(p25 + 2.0);
    p75 = p75.max(p50 + 2.0);
    p95 = clamp(p95.max(p75 + 2.0), 0.0, HIGHLIGHT_CEILING);
    let mids = [0, 1].map(|i| own.mids[i] + clamp(mix.color * (reference.mids[i] - own.mids[i]), -MAX_MIDS_MOVE[i], MAX_MIDS_MOVE[i]));
    let split = |own_zone: Chroma, ref_zone: Chroma| -> Chroma {
        let a = relative(own_zone, own.mids);
        let b = relative(ref_zone, reference.mids);
        [0, 1].map(|i| a[i] + clamp(mix.grading * (b[i] - a[i]), -MAX_SPLIT_MOVE[i], MAX_SPLIT_MOVE[i]))
    };
    Targets {
        p5,
        p25,
        p50,
        p75,
        p95,
        saturation: lerp(own.saturation, reference.saturation, mix.saturation),
        mids,
        d_shadows: split(own.shadows, reference.shadows),
        d_highlights: split(own.highlights, reference.highlights),
    }
}

/// Pull every photo's target toward the average target of the set, so a folder shot in different rooms and
/// different light reads as one gallery. 0 keeps each photo's own target, 1 gives every photo the same.
pub fn coherent(targets: Vec<Targets>, amount: f64) -> Vec<Targets> {
    if targets.len() < 2 || amount <= 0.0 {
        return targets;
    }
    let n = targets.len() as f64;
    let mean = |f: &dyn Fn(&Targets) -> f64| targets.iter().fold(0.0, |s, t| s + f(t)) / n;
    let avg = Targets {
        p5: mean(&|t| t.p5),
        p25: mean(&|t| t.p25),
        p50: mean(&|t| t.p50),
        p75: mean(&|t| t.p75),
        p95: mean(&|t| t.p95),
        saturation: mean(&|t| t.saturation),
        mids: [mean(&|t| t.mids[0]), mean(&|t| t.mids[1])],
        d_shadows: [mean(&|t| t.d_shadows[0]), mean(&|t| t.d_shadows[1])],
        d_highlights: [mean(&|t| t.d_highlights[0]), mean(&|t| t.d_highlights[1])],
    };
    let c2 = |x: Chroma, a: Chroma| [lerp(x[0], a[0], amount), lerp(x[1], a[1], amount)];
    targets
        .iter()
        .map(|t| Targets {
            p5: lerp(t.p5, avg.p5, amount),
            p25: lerp(t.p25, avg.p25, amount),
            p50: lerp(t.p50, avg.p50, amount),
            p75: lerp(t.p75, avg.p75, amount),
            p95: lerp(t.p95, avg.p95, amount),
            saturation: lerp(t.saturation, avg.saturation, amount),
            mids: c2(t.mids, avg.mids),
            d_shadows: c2(t.d_shadows, avg.d_shadows),
            d_highlights: c2(t.d_highlights, avg.d_highlights),
        })
        .collect()
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Spread {
    brightness: f64,
    warmth: f64,
    green: f64,
    saturation: f64,
}

/// Spread (standard deviation) of the figures that make a gallery look consistent.
pub fn spread_of(looks: &[Look]) -> Spread {
    let sd = |values: Vec<f64>| {
        if values.len() < 2 {
            return 0.0;
        }
        let n = values.len() as f64;
        let m = values.iter().fold(0.0, |s, v| s + v) / n;
        (values.iter().fold(0.0, |s, v| s + (v - m).powi(2)) / n).sqrt()
    };
    Spread {
        brightness: round1(sd(looks.iter().map(|l| l.luma.p50).collect())),
        warmth: round1(sd(looks.iter().map(|l| l.mids[0]).collect())),
        green: round1(sd(looks.iter().map(|l| l.mids[1]).collect())),
        saturation: round1(sd(looks.iter().map(|l| l.saturation).collect())),
    }
}

/// The few figures match_style reports per photo.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Brief {
    shadows_p5: f64,
    brightness_p50: f64,
    highlights_p95: f64,
    warm: f64,
    green: f64,
    saturation_pct: f64,
}

fn brief_of(p5: f64, p50: f64, p95: f64, mids: Chroma, saturation: f64) -> Brief {
    Brief { shadows_p5: round(p5), brightness_p50: round(p50), highlights_p95: round(p95), warm: round1(mids[0]), green: round1(mids[1]), saturation_pct: round1(saturation) }
}

pub fn brief_look(l: &Look) -> Brief {
    brief_of(l.luma.p5, l.luma.p50, l.luma.p95, l.mids, l.saturation)
}

pub fn brief_targets(t: &Targets) -> Brief {
    brief_of(t.p5, t.p50, t.p95, t.mids, t.saturation)
}
