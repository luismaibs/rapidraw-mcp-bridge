// What a photographer reads off a picture before copying its look: how the whites and the blacks are coloured,
// and how each family of colours behaves (how much of the frame it takes, how saturated, how light, which hue).
// Whites and blacks are measured on near-neutral pixels, so the cast of the light shows and the colour of the
// objects does not: a field of grass makes the midtones green, but it does not make the grade green.

use super::js::{clamp, luma, num, round, round1};
use super::ordered::Ordered;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;

pub const BAND_NAMES: [&str; 8] = ["reds", "oranges", "yellows", "greens", "aquas", "blues", "purples", "magentas"];
// The centres of the editor's HSL bands, in degrees.
const BAND_CENTERS: [f64; 8] = [358.0, 25.0, 60.0, 115.0, 180.0, 225.0, 280.0, 330.0];
// One unit of an HSL hue slider moves a hue this many degrees (0.3 in the editor, doubled by the shader).
const DEGREES_PER_HUE_UNIT: f64 = 0.6;

/// [warm, green]: warm = R - B, green = G - (R + B) / 2, on the 0-255 scale.
pub type Chroma = [f64; 2];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Band {
    pub share: f64,
    pub sat: f64,
    pub lum: f64,
    pub hue: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Ends {
    pub level: f64,
    pub rgb: [f64; 3],
    pub cast: Chroma,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Palette {
    pub whites: Option<Ends>,
    pub blacks: Option<Ends>,
    pub bands: Ordered<Band>,
    /// Percent of the frame that is clearly coloured (not grey, not clipped).
    pub colored: f64,
}

fn circular(a: f64, b: f64) -> f64 {
    ((a - b + 540.0) % 360.0) - 180.0
}

#[derive(Default)]
struct EndSum {
    r: f64,
    g: f64,
    b: f64,
    y: f64,
    n: f64,
}

#[derive(Default, Clone, Copy)]
struct BandSum {
    n: f64,
    sat: f64,
    lum: f64,
    x: f64,
    y: f64,
}

pub fn palette_of(data: &[u8], pixels: usize) -> Palette {
    let px = |o: usize| (data[o] as f64, data[o + 1] as f64, data[o + 2] as f64);
    let luma_at = |o: usize| {
        let (r, g, b) = px(o);
        round(luma(r, g, b))
    };
    let mut hist = [0f64; 256];
    for i in 0..pixels {
        hist[luma_at(i * 4) as usize] += 1.0;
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
    let low = quantile(0.08);
    let high = quantile(0.92);
    let mut white = EndSum::default();
    let mut black = EndSum::default();
    let mut bands = [BandSum::default(); 8];
    let mut colored = 0f64;
    for i in 0..pixels {
        let o = i * 4;
        let (r, g, b) = px(o);
        let mx = r.max(g).max(b);
        let mn = r.min(g).min(b);
        let d = mx - mn;
        let sat = if mx == 0.0 { 0.0 } else { d / mx };
        let y = luma_at(o);
        if y >= high && y <= 252.0 && sat < 0.3 {
            white.r += r;
            white.g += g;
            white.b += b;
            white.y += y;
            white.n += 1.0;
        } else if y <= low && y >= 1.0 && sat < 0.5 {
            black.r += r;
            black.g += g;
            black.b += b;
            black.y += y;
            black.n += 1.0;
        }
        if sat < 0.15 || y < 12.0 || y > 245.0 {
            continue;
        }
        let mut hue = 0.0;
        if d > 0.0 {
            hue = if mx == r {
                ((g - b) / d) % 6.0
            } else if mx == g {
                (b - r) / d + 2.0
            } else {
                (r - g) / d + 4.0
            };
            hue = (hue * 60.0 + 360.0) % 360.0;
        }
        let mut band = 0;
        let mut best = 999.0;
        for (k, c) in BAND_CENTERS.iter().enumerate() {
            let dist = circular(hue, *c).abs();
            if dist < best {
                best = dist;
                band = k;
            }
        }
        let acc = &mut bands[band];
        acc.n += 1.0;
        acc.sat += sat;
        acc.lum += y;
        acc.x += (hue * PI / 180.0).cos();
        acc.y += (hue * PI / 180.0).sin();
        colored += 1.0;
    }
    let end_of = |e: &EndSum, min_share: f64| -> Option<Ends> {
        if e.n < total * min_share {
            return None;
        }
        let (r, g, b) = (e.r / e.n, e.g / e.n, e.b / e.n);
        Some(Ends { level: round(e.y / e.n), rgb: [round(r), round(g), round(b)], cast: [round1(r - b), round1(g - (r + b) / 2.0)] })
    };
    let mut out = Ordered::default();
    for (k, name) in BAND_NAMES.iter().enumerate() {
        let a = bands[k];
        if a.n == 0.0 {
            continue;
        }
        out.push(
            *name,
            Band {
                share: round1((a.n / colored.max(1.0)) * 100.0),
                sat: round1((a.sat / a.n) * 100.0),
                lum: round(a.lum / a.n),
                hue: round(((a.y.atan2(a.x) * 180.0) / PI + 360.0) % 360.0),
            },
        );
    }
    Palette { whites: end_of(&white, 0.01), blacks: end_of(&black, 0.01), bands: out, colored: round1((colored / total.max(1.0)) * 100.0) }
}

fn cast_words(c: Chroma) -> String {
    let [warm, green] = c;
    let mut parts: Vec<&str> = Vec::new();
    if warm.abs() >= 2.0 {
        parts.push(if warm > 0.0 {
            if warm > 10.0 { "clearly warm" } else { "slightly warm" }
        } else if warm < -10.0 {
            "clearly cool/blue"
        } else {
            "slightly cool/blue"
        });
    }
    if green.abs() >= 1.5 {
        parts.push(if green > 0.0 {
            if green > 6.0 { "clearly green" } else { "slightly green" }
        } else if green < -6.0 {
            "clearly magenta"
        } else {
            "slightly magenta"
        });
    }
    if parts.is_empty() { "neutral".to_string() } else { parts.join(", ") }
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct EndsNumbers {
    level: f64,
    rgb: [f64; 3],
    cast: Chroma,
    reads_as: String,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct ColourNumbers {
    share_pct: f64,
    saturation_pct: f64,
    luminance: f64,
    hue_deg: f64,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct PaletteNumbers {
    whites: Option<EndsNumbers>,
    blacks: Option<EndsNumbers>,
    coloured_pct_of_frame: f64,
    colours: Ordered<ColourNumbers>,
}

/// The numbers an agent reads. Colours that take under 1% of the coloured area are left out.
pub fn palette_numbers(p: &Palette) -> PaletteNumbers {
    let ends = |e: &Option<Ends>| e.as_ref().map(|e| EndsNumbers { level: e.level, rgb: e.rgb, cast: e.cast, reads_as: cast_words(e.cast) });
    let mut colours = Ordered::default();
    for (name, b) in p.bands.iter() {
        if b.share >= 1.0 {
            colours.push(name.clone(), ColourNumbers { share_pct: b.share, saturation_pct: b.sat, luminance: b.lum, hue_deg: b.hue });
        }
    }
    PaletteNumbers { whites: ends(&p.whites), blacks: ends(&p.blacks), coloured_pct_of_frame: p.colored, colours }
}

fn cast_text(c: Chroma) -> String {
    format!("{} / {}", num(c[0]), num(c[1]))
}

/// The palette in words: how the whites and blacks are made, and how each colour is handled.
pub fn describe_palette(p: &Palette) -> Vec<String> {
    let mut lines = Vec::new();
    match &p.whites {
        Some(w) => lines.push(format!(
            "whites: level {}/255 ({}), {} (cast {})",
            num(w.level),
            if w.level > 235.0 {
                "bright, close to white"
            } else if w.level > 205.0 {
                "soft, not clipped"
            } else {
                "dull, grey"
            },
            cast_words(w.cast),
            cast_text(w.cast)
        )),
        None => lines.push("whites: no neutral bright area to read".to_string()),
    }
    match &p.blacks {
        Some(k) => lines.push(format!(
            "blacks: level {}/255 ({}), {} (cast {})",
            num(k.level),
            if k.level > 32.0 {
                "lifted, faded, matte"
            } else if k.level < 10.0 {
                "deep, crushed"
            } else {
                "natural"
            },
            cast_words(k.cast),
            cast_text(k.cast)
        )),
        None => lines.push("blacks: no dark neutral area to read".to_string()),
    }
    let mut ordered: Vec<&(String, Band)> = p.bands.iter().filter(|(_, b)| b.share >= 3.0).collect();
    ordered.sort_by(|a, b| (b.1.share - a.1.share).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
    for (name, b) in ordered {
        lines.push(format!(
            "{name}: {}% of the colour, saturation {}% ({}), luminance {}, hue {} degrees",
            num(b.share),
            num(b.sat),
            if b.sat < 22.0 {
                "muted"
            } else if b.sat > 55.0 {
                "vivid"
            } else {
                "moderate"
            },
            num(b.lum),
            num(b.hue)
        ));
    }
    lines
}

/// What would bring this photo's palette closer to the reference, in terms of the editor's controls. These are
/// measurements turned into suggestions: the agent decides, looking at the picture, which ones make sense for this
/// photo's light and subject.
pub fn advice_for(photo: &Palette, reference: &Palette) -> Vec<String> {
    let mut tips = Vec::new();
    let mut ends = |name: &str, mine: &Option<Ends>, theirs: &Option<Ends>, tip_level: &dyn Fn(f64) -> Option<String>| {
        let (Some(mine), Some(theirs)) = (mine, theirs) else { return };
        let d_level = theirs.level - mine.level;
        let d_warm = theirs.cast[0] - mine.cast[0];
        let d_green = theirs.cast[1] - mine.cast[1];
        let mut parts = vec![format!(
            "{name}: this photo {} and {}; the reference {} and {}",
            num(mine.level),
            cast_words(mine.cast),
            num(theirs.level),
            cast_words(theirs.cast)
        )];
        if let Some(level) = tip_level(d_level) {
            parts.push(level);
        }
        if d_warm.abs() >= 3.0 {
            parts.push(if d_warm > 0.0 {
                format!("make the {name} warmer by about {} (warm grading in that zone, or temperature if it is the whole light)", num(round(d_warm)))
            } else {
                format!("make the {name} cooler/bluer by about {}", num(round(-d_warm)))
            });
        }
        if d_green.abs() >= 2.0 {
            parts.push(if d_green > 0.0 {
                format!("add green to the {name} by about {}", num(round1(d_green)))
            } else {
                format!("add magenta to the {name} by about {} (tint toward magenta)", num(round1(-d_green)))
            });
        }
        tips.push(parts.join("; "));
    };
    ends("whites", &photo.whites, &reference.whites, &|d| {
        if d < -12.0 {
            Some("the whites are brighter than the reference: lower highlights/whites so they sit softer".to_string())
        } else if d > 12.0 {
            Some("the whites are duller than the reference: raise exposure or whites a little".to_string())
        } else {
            None
        }
    });
    let ref_black = reference.blacks.as_ref().map(|b| b.level).unwrap_or(0.0);
    ends("blacks", &photo.blacks, &reference.blacks, &|d| {
        if d > 12.0 {
            Some(format!(
                "lift the blacks about {} levels for the faded look (blacks slider up, or the first point of the luma curve up to y of about {})",
                num(d),
                num(ref_black)
            ))
        } else if d < -12.0 {
            Some("the blacks are more lifted than the reference: deepen them".to_string())
        } else {
            None
        }
    });
    for (name, mine) in photo.bands.iter() {
        if mine.share < 4.0 {
            continue;
        }
        let theirs = reference.bands.get(name);
        let Some(theirs) = theirs.filter(|t| t.share >= 1.5) else {
            tips.push(format!(
                "{name}: {}% of this photo's colour but almost none of the reference's ({}%): it will stand out; reduce its saturation hard (about -40 to -70) and darken it a little",
                num(mine.share),
                num(theirs.map(|t| t.share).unwrap_or(0.0))
            ));
            continue;
        };
        let mut parts = Vec::new();
        let ratio = theirs.sat / mine.sat.max(1.0);
        if ratio < 0.8 {
            parts.push(format!(
                "more muted in the reference ({}% against {}%): saturation about {}",
                num(theirs.sat),
                num(mine.sat),
                num(round((ratio - 1.0) * 70.0))
            ));
        } else if ratio > 1.25 {
            parts.push(format!(
                "richer in the reference ({}% against {}%): saturation about +{}",
                num(theirs.sat),
                num(mine.sat),
                num(round(clamp((ratio - 1.0) * 70.0, 0.0, 60.0)))
            ));
        }
        let d_hue = circular(theirs.hue, mine.hue);
        if d_hue.abs() >= 8.0 {
            parts.push(format!(
                "hue {} -> {} degrees: about {} on the hue slider (check the direction in the preview)",
                num(mine.hue),
                num(theirs.hue),
                num(round(clamp(d_hue / DEGREES_PER_HUE_UNIT, -60.0, 60.0)))
            ));
        }
        let d_lum = theirs.lum - mine.lum;
        if d_lum.abs() >= 15.0 {
            parts.push(format!(
                "{} in the reference: luminance about {}",
                if d_lum > 0.0 { "lighter" } else { "darker" },
                num(round(clamp(d_lum * 0.4, -40.0, 40.0)))
            ));
        }
        if !parts.is_empty() {
            tips.push(format!("{name} ({}% of the colour): {}", num(mine.share), parts.join("; ")));
        }
    }
    if tips.is_empty() {
        tips.push("the palette is already close to the reference by these measures".to_string());
    }
    tips
}
