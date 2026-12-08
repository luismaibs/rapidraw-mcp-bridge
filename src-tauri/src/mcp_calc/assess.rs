// Photo quality measurement (assess_photos). Sharpness is the mean squared Laplacian of the luminance of a 1200 px
// frame: the more fine detail, the higher. The values only compare photos measured the same way. When faces are
// measured the frame is 2000 px, so a small face still has enough pixels to tell sharp from soft.

use super::dress::{label_components, morph3};
use super::js::{luma, round, round1};
use super::stats::stats_of;
use serde::{Deserialize, Serialize};

pub const ASSESS_SIDE: f64 = 1200.0;
// A camera (told apart by file type here) needs this many photos before it is ranked against its own kind;
// RAW files of different sensors render with very different amounts of fine detail at the same size.
const ASSESS_MIN_GROUP: usize = 8;

pub fn luma_plane(rgba: &[u8], pixels: usize) -> Vec<f32> {
    (0..pixels).map(|i| luma(rgba[i * 4] as f64, rgba[i * 4 + 1] as f64, rgba[i * 4 + 2] as f64) as f32).collect()
}

/// Energy over a region, or only over the pixels set in `keep`.
pub fn laplacian_energy(l: &[f32], w: usize, h: usize, keep: Option<&[u8]>, x0: usize, y0: usize, x1: usize, y1: usize) -> (f64, usize) {
    let (mut sum, mut count) = (0.0, 0usize);
    for y in y0.max(1)..y1.min(h.saturating_sub(1)) {
        for x in x0.max(1)..x1.min(w.saturating_sub(1)) {
            let i = y * w + x;
            if keep.is_some_and(|k| k[i] == 0) {
                continue;
            }
            let v = 4.0 * l[i] as f64 - l[i - 1] as f64 - l[i + 1] as f64 - l[i - w] as f64 - l[i + w] as f64;
            sum += v * v;
            count += 1;
        }
    }
    (if count > 0 { sum / count as f64 } else { 0.0 }, count)
}

/// Energy of each tile of a 6x6 grid, ascending. The flattest tiles show how much of the energy is noise; the
/// sharpest ones show the detail of the subject.
pub fn tile_energies(l: &[f32], w: usize, h: usize) -> Vec<f64> {
    const G: usize = 6;
    let mut energies = Vec::new();
    for gy in 0..G {
        for gx in 0..G {
            let (energy, count) = laplacian_energy(l, w, h, None, gx * w / G, gy * h / G, (gx + 1) * w / G, (gy + 1) * h / G);
            if count > 0 {
                energies.push(energy);
            }
        }
    }
    energies.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    energies
}

pub struct Face {
    pub area_pct: f64,
    pub sharp: f64,
}

/// Sharpness of each face in a face mask (white = face), largest first. The mask is shrunk a few pixels so the
/// border against the background does not pass for detail.
pub fn face_sharpness(gray: &[u8], l: &[f32], w: usize, h: usize) -> Vec<Face> {
    let mut bin: Vec<u8> = gray.iter().map(|g| (*g > 127) as u8).collect();
    let shrink = round((3 * w.max(h)) as f64 / ASSESS_SIDE).max(3.0) as usize;
    for _ in 0..shrink {
        bin = morph3(&bin, w, h, false);
    }
    let comps = label_components(&bin, w, h);
    let mut faces = Vec::new();
    for c in 1..=comps.count {
        if (comps.areas[c] as f64) < (w * h) as f64 * 0.0015 {
            continue;
        }
        let keep: Vec<u8> = comps.labels.iter().map(|x| (*x == c as i32) as u8).collect();
        faces.push(Face {
            area_pct: round((comps.areas[c] as f64 / (w * h) as f64) * 1000.0) / 10.0,
            sharp: laplacian_energy(l, w, h, Some(&keep), 0, 0, w, h).0,
        });
    }
    faces.sort_by(|a, b| b.area_pct.partial_cmp(&a.area_pct).unwrap_or(std::cmp::Ordering::Equal));
    faces
}

pub fn quantile_of(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() { 0.0 } else { sorted[((sorted.len() as f64 * q).floor() as usize).min(sorted.len() - 1)] }
}

/// What assess_photos measures on one frame, in the order the row lists it.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Measured {
    pub noise_floor: f64,
    pub sharp_global: f64,
    pub sharp_region: f64,
    pub luma_mean: f64,
    pub clipped_shadows_pct: f64,
    pub clipped_highlights_pct: f64,
    pub faces: usize,
    pub sharp_face: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face_area_pct: Option<f64>,
    /// Present (maybe null) when a face was measured.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub face_vs_frame: Option<Option<f64>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Noise looks like detail to a Laplacian, so the flattest tiles set a floor that is taken off every figure.
/// `gray` is the face mask at the frame's size, when faces were found.
pub fn measure(rgba: &[u8], w: usize, h: usize, gray: Option<&[u8]>) -> Measured {
    let l = luma_plane(rgba, w * h);
    let stats = stats_of(rgba, None, false);
    let tiles = tile_energies(&l, w, h);
    let floor = quantile_of(&tiles, 0.1);
    let sharp_region = round1((quantile_of(&tiles, 0.9) - floor).max(0.0));
    let mut out = Measured {
        noise_floor: round1(floor),
        sharp_global: round1((laplacian_energy(&l, w, h, None, 0, 0, w, h).0 - floor).max(0.0)),
        sharp_region,
        luma_mean: stats.as_ref().map(|s| s.luminance.mean).unwrap_or(0.0),
        clipped_shadows_pct: stats.as_ref().map(|s| s.clipped_shadows_pct).unwrap_or(0.0),
        clipped_highlights_pct: stats.as_ref().map(|s| s.clipped_highlights_pct).unwrap_or(0.0),
        faces: 0,
        sharp_face: None,
        face_area_pct: None,
        face_vs_frame: None,
        note: None,
    };
    if let Some(gray) = gray {
        let faces = face_sharpness(gray, &l, w, h);
        out.faces = faces.len();
        if let Some(face) = faces.first() {
            let sharp_face = round1((face.sharp - floor).max(0.0));
            out.sharp_face = Some(sharp_face);
            out.face_area_pct = Some(face.area_pct);
            // Faces far softer than the rest of the frame mean the focus landed elsewhere.
            out.face_vs_frame = Some((sharp_region > 1.0).then(|| round((sharp_face / sharp_region) * 100.0) / 100.0));
        } else {
            out.note = Some("the face found is too small to measure; ranked on the sharpest region".to_string());
        }
    }
    out
}

/// A measured photo as rankAssessments reads it.
#[derive(Deserialize, Debug, Clone)]
pub struct Row {
    pub path: String,
    pub ok: bool,
    #[serde(default)]
    pub faces: Option<f64>,
    #[serde(default)]
    pub face_vs_frame: Option<f64>,
    #[serde(default)]
    pub noise_floor: Option<f64>,
    #[serde(default)]
    pub sharp_face: Option<f64>,
    #[serde(default)]
    pub sharp_region: Option<f64>,
    #[serde(default)]
    pub sharp_global: Option<f64>,
    #[serde(default)]
    pub luma_mean: Option<f64>,
    #[serde(default)]
    pub clipped_shadows_pct: Option<f64>,
    #[serde(default)]
    pub clipped_highlights_pct: Option<f64>,
}

/// What ranking adds to each measured row, in the order the row gets it.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Ranked {
    pub reference: f64,
    pub group: String,
    pub noisy: bool,
    pub z: f64,
    pub quality: f64,
    pub suspect_blurry: bool,
    pub reason: Option<String>,
    pub stars: u8,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct Reference {
    pub median: f64,
    pub p10: f64,
    pub p90: f64,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
pub struct GroupReference {
    pub photos: usize,
    #[serde(flatten)]
    pub reference: Reference,
}

#[derive(Serialize, Debug, PartialEq)]
pub struct Ranking {
    /// One entry per row with `ok`, in their order.
    pub rows: Vec<Ranked>,
    pub reference: Reference,
    pub by_group: super::ordered::Ordered<GroupReference>,
    pub enough: bool,
}

fn group_of(path: &str) -> String {
    match path.rfind('.') {
        Some(dot) if dot + 1 < path.len() && !path[dot + 1..].contains('/') => path[dot + 1..].to_lowercase(),
        _ => String::new(),
    }
}

struct GroupStats {
    sorted: Vec<f64>,
    median: f64,
    spread: f64,
    globals: Vec<f64>,
    median_floor: f64,
}

fn sort_asc(mut v: Vec<f64>) -> Vec<f64> {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v
}

/// Rank a set of measured photos. Sharpness decides most of the score; exposure and overall detail the rest.
/// A photo is a blur suspect when its reference sharpness (main face, else sharpest region) is far below that of its
/// own kind: photos of one file type (one camera) are compared with each other, so a sensor that renders less fine
/// detail is not flagged for being itself. A type with too few photos is compared with the whole set.
/// `side` is the frame size the photos were measured at; the absolute noise limit grows with it.
pub fn rank(rows: &[Row], side: f64) -> Ranking {
    let ok: Vec<&Row> = rows.iter().filter(|r| r.ok).collect();
    let reference_of = |r: &Row| r.sharp_face.or(r.sharp_region).unwrap_or(0.0);
    let groups_of: Vec<String> = ok.iter().map(|r| group_of(&r.path)).collect();
    let group_stats = |set: &[usize]| -> GroupStats {
        let sorted = sort_asc(set.iter().map(|&i| reference_of(ok[i]).ln_1p()).collect());
        let median = quantile_of(&sorted, 0.5);
        let spread = quantile_of(&sort_asc(sorted.iter().map(|v| (v - median).abs()).collect()), 0.5) * 1.4826;
        GroupStats {
            median,
            spread: if spread == 0.0 || spread.is_nan() { 0.1 } else { spread },
            globals: set.iter().map(|&i| ok[i].sharp_global.unwrap_or(0.0)).collect(),
            median_floor: quantile_of(&sort_asc(set.iter().map(|&i| ok[i].noise_floor.unwrap_or(0.0)).collect()), 0.5),
            sorted,
        }
    };
    let all: Vec<usize> = (0..ok.len()).collect();
    let overall = group_stats(&all);
    let mut names: Vec<&String> = Vec::new();
    for g in &groups_of {
        if !names.contains(&g) {
            names.push(g);
        }
    }
    let mut groups: Vec<(String, GroupStats)> = Vec::new();
    for g in names {
        let members: Vec<usize> = all.iter().copied().filter(|&i| groups_of[i] == *g).collect();
        if members.len() >= ASSESS_MIN_GROUP && members.len() < ok.len() {
            groups.push((g.clone(), group_stats(&members)));
        }
    }
    let below = |values: &[f64], v: f64| values.iter().filter(|x| **x < v).count() as f64 / (values.len().saturating_sub(1)).max(1) as f64;
    let enough = ok.len() >= 8;
    let noise_limit = 60.0 * (side / ASSESS_SIDE);
    let mut ranked: Vec<Ranked> = Vec::with_capacity(ok.len());
    for (i, r) in ok.iter().enumerate() {
        let st = groups.iter().find(|(g, _)| *g == groups_of[i]).map(|(_, s)| s).unwrap_or(&overall);
        let reference = reference_of(r);
        let noisy = enough && r.noise_floor.unwrap_or(0.0) > noise_limit.max(4.0 * st.median_floor);
        let mut reason = noisy.then(|| "unusually noisy or patterned: look at it before trusting any figure".to_string());
        let z = round(((reference.ln_1p() - st.median) / st.spread) * 100.0) / 100.0;
        let clipped = r.clipped_shadows_pct.unwrap_or(0.0) + r.clipped_highlights_pct.unwrap_or(0.0);
        let mut exposure = 1.0 - (clipped / 30.0).min(1.0);
        if r.luma_mean.unwrap_or(128.0) < 35.0 {
            exposure *= 0.6;
        }
        if r.luma_mean.unwrap_or(128.0) > 215.0 {
            exposure *= 0.7;
        }
        let quality = round(100.0 * (0.65 * below(&st.sorted, reference.ln_1p()) + 0.15 * below(&st.globals, r.sharp_global.unwrap_or(0.0)) + 0.2 * exposure));
        // A face far softer than the frame is only a suspect when it is also soft for its kind: a chandelier or a
        // lamp makes the frame's sharpest region huge and any ordinary face look soft next to it.
        let soft_face = r.faces.unwrap_or(0.0) > 0.0 && r.face_vs_frame.is_some_and(|f| f < 0.12) && z < -1.0;
        // Inside one kind roughly one photo in ten sits 1.2 spreads below the middle without being blurry, so a plain
        // z limit is not enough: the photo must also hold under half of the typical sharpness of its kind.
        let far_below = z < -2.0 && reference < 0.5 * st.median.exp_m1();
        let suspect_blurry = enough && (far_below || soft_face);
        if suspect_blurry && !noisy {
            reason = Some(if soft_face { "the face is far softer than the rest of the frame" } else { "far softer than the rest of its kind" }.to_string());
        }
        ranked.push(Ranked { reference, group: groups_of[i].clone(), noisy, z, quality, suspect_blurry, reason, stars: 0 });
    }
    let mut order: Vec<usize> = (0..ranked.len()).collect();
    order.sort_by(|a, b| ranked[*b].quality.partial_cmp(&ranked[*a].quality).unwrap_or(std::cmp::Ordering::Equal));
    for (pos, &i) in order.iter().enumerate() {
        let f = pos as f64 / order.len() as f64;
        let r = &mut ranked[i];
        r.stars = if f < 0.08 {
            5
        } else if f < 0.25 {
            4
        } else if f < 0.6 {
            3
        } else if f < 0.85 {
            2
        } else {
            1
        };
        if r.suspect_blurry {
            r.stars = 1;
        }
        // A photo whose flattest areas are far noisier than the rest of the set is not a sharp photo, however much
        // "detail" it seems to have: cap it and ask for a look.
        if r.noisy {
            r.stars = r.stars.min(2);
        }
    }
    let reference = |st: &GroupStats| Reference {
        median: round1(st.median.exp_m1()),
        p10: round1(quantile_of(&st.sorted, 0.1).exp_m1()),
        p90: round1(quantile_of(&st.sorted, 0.9).exp_m1()),
    };
    let mut by_group = super::ordered::Ordered::default();
    for (g, st) in &groups {
        by_group.push(g.clone(), GroupReference { photos: st.sorted.len(), reference: reference(st) });
    }
    Ranking { rows: ranked, reference: reference(&overall), by_group, enough }
}
