// The Rust figures against the TypeScript's: fixtures/*.json were written by fixtures/generate.mjs from the bridge's
// TypeScript, on the images built here from the same seeds.

use super::js::{clamp, round};
use super::*;
use serde_json::{Value, json};

fn fixture(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mcp_calc/fixtures").join(name);
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))).unwrap()
}

fn to_value<T: serde::Serialize>(v: &T) -> Value {
    serde_json::to_value(v).unwrap()
}

/// Equal as JSON, numbers within a relative 1e-9 (the webview's and Rust's libm may differ in the last bit).
fn same(got: &Value, want: &Value, at: &str) {
    match (got, want) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap(), b.as_f64().unwrap());
            assert!((a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0), "{at}: {a} != {b}");
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{at}: lengths differ");
            for (i, (x, y)) in a.iter().zip(b).enumerate() {
                same(x, y, &format!("{at}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let ka: Vec<_> = a.keys().collect();
            let kb: Vec<_> = b.keys().collect();
            assert_eq!(ka, kb, "{at}: keys differ");
            for (k, v) in a {
                same(v, &b[k], &format!("{at}.{k}"));
            }
        }
        _ => assert_eq!(got, want, "{at}"),
    }
}

/// Keys in order, as the webview would list them.
fn keys_in_order(json: &str) -> Vec<String> {
    let mut out = Vec::new();
    let v: ordered::Ordered<Value> = serde_json::from_str(json).unwrap();
    for (k, _) in v.0 {
        out.push(k);
    }
    out
}

fn fnv(bytes: &[u8]) -> u64 {
    let mut h: u32 = 0x811c9dc5;
    for b in bytes {
        h = (h ^ *b as u32).wrapping_mul(16777619);
    }
    h as u64
}

// ---------- the images of generate.mjs ----------
struct Mulberry(u32);
impl Mulberry {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x6d2b79f5);
        let s = self.0;
        let mut t = (s ^ (s >> 15)).wrapping_mul(1 | s);
        t = t.wrapping_add((t ^ (t >> 7)).wrapping_mul(61 | t)) ^ t;
        (t ^ (t >> 14)) as f64 / 4294967296.0
    }
}

fn in_ellipse(fx: f64, fy: f64, cx: f64, cy: f64, rx: f64, ry: f64) -> bool {
    let dx = (fx - cx) / rx;
    let dy = (fy - cy) / ry;
    dx * dx + dy * dy <= 1.0
}

const STRIPE: [[f64; 3]; 8] = [[220., 40., 40.], [230., 140., 30.], [220., 210., 40.], [40., 190., 60.], [40., 200., 200.], [50., 80., 220.], [150., 60., 210.], [210., 50., 160.]];

fn scene(seed: u32, w: usize, h: usize, warm: f64) -> Vec<u8> {
    let mut rnd = Mulberry(seed);
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let fx = x as f64 / w as f64;
            let fy = y as f64 / h as f64;
            let (mut r, mut g, mut b);
            if fy < 0.4 {
                r = 90.0 + 80.0 * fy;
                g = 120.0 + 60.0 * fy;
                b = 200.0 - 40.0 * fy;
            } else {
                r = 50.0 + 30.0 * fx;
                g = 110.0 + 40.0 * fy;
                b = 40.0 + 20.0 * fx;
            }
            if (0.42..0.5).contains(&fy) {
                [r, g, b] = STRIPE[(fx * 8.0).floor() as usize];
            }
            if in_ellipse(fx, fy, 0.5, 0.65, 0.2, 0.3) {
                r = 235.0 - 25.0 * fy;
                g = 236.0 - 20.0 * fy;
                b = 240.0 - 10.0 * fx;
            }
            if in_ellipse(fx, fy, 0.5, 0.25, 0.07, 0.09) {
                (r, g, b) = (205.0, 150.0, 120.0);
            }
            if in_ellipse(fx, fy, 0.5, 0.17, 0.09, 0.05) {
                (r, g, b) = (30.0, 22.0, 18.0);
            }
            if in_ellipse(fx, fy, 0.8, 0.6, 0.06, 0.08) {
                (r, g, b) = (200.0, 30.0, 40.0);
            }
            if fx < 0.12 && fy > 0.85 {
                (r, g, b) = (3.0, 3.0, 4.0);
            }
            if fx > 0.9 && fy < 0.1 {
                (r, g, b) = (255.0, 255.0, 255.0);
            }
            let n1 = rnd.next() - 0.5;
            let n2 = rnd.next() - 0.5;
            let o = (y * w + x) * 4;
            data[o] = round(clamp(r + n1 * 24.0 + warm, 0.0, 255.0)) as u8;
            data[o + 1] = round(clamp(g + n1 * 19.0 + n2 * 6.0, 0.0, 255.0)) as u8;
            data[o + 2] = round(clamp(b + n1 * 24.0 - warm + n2 * 8.0, 0.0, 255.0)) as u8;
            data[o + 3] = 255;
        }
    }
    data
}

fn overlay(w: usize, h: usize) -> Vec<u8> {
    let mut data = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let dx = (x as f64 / w as f64 - 0.5) / 0.3;
            let dy = (y as f64 / h as f64 - 0.6) / 0.35;
            let d = dx * dx + dy * dy;
            let o = (y * w + x) * 4;
            data[o] = 255;
            data[o + 3] = if d <= 1.0 { (127.0 * (1.0 - d)).floor() as u8 + if d < 0.3 { 128 } else { 0 } } else { 0 };
        }
    }
    data
}

fn ellipses(w: usize, h: usize, list: &[[f64; 4]]) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            if list.iter().any(|e| in_ellipse(x as f64 / w as f64, y as f64 / h as f64, e[0], e[1], e[2], e[3])) {
                out[y * w + x] = 255;
            }
        }
    }
    out
}

const FACES: [[f64; 4]; 2] = [[0.5, 0.25, 0.08, 0.1], [0.25, 0.3, 0.05, 0.06]];
const SILHOUETTE: [[f64; 4]; 2] = [[0.5, 0.55, 0.25, 0.42], [0.85, 0.75, 0.06, 0.1]];

fn weights_of(w: usize, h: usize) -> Vec<f32> {
    stats::coverage_of(Some(&overlay(w, h)), w, h).0
}

// ---------- look and palette ----------
#[test]
fn look_and_palette_match_the_webview() {
    let f = fixture("look_palette.json");
    let (w, h) = (f["width"].as_u64().unwrap() as usize, f["height"].as_u64().unwrap() as usize);
    let mut looks = Vec::new();
    let mut palettes = Vec::new();
    for (n, shot) in f["shots"].as_array().unwrap().iter().enumerate() {
        let data = scene(shot["seed"].as_u64().unwrap() as u32, w, h, shot["warm"].as_f64().unwrap());
        let l = look::look_of(&data, w * h);
        let p = palette::palette_of(&data, w * h);
        same(&to_value(&l), &shot["look"], &format!("shot {n} look"));
        same(&to_value(&p), &shot["palette"], &format!("shot {n} palette"));
        same(&to_value(&look::look_numbers(&l)), &shot["look_numbers"], &format!("shot {n} look_numbers"));
        same(&to_value(&look::describe_look(&l)), &shot["look_words"], &format!("shot {n} look_words"));
        same(&to_value(&palette::palette_numbers(&p)), &shot["palette_numbers"], &format!("shot {n} palette_numbers"));
        same(&to_value(&palette::describe_palette(&p)), &shot["palette_words"], &format!("shot {n} palette_words"));
        // Colour families keep the webview's order, which decides the order of the advice.
        let bands: Vec<String> = shot["palette"]["bands"].as_object().unwrap().keys().cloned().collect();
        let mut sorted_names: Vec<String> = p.bands.iter().map(|(k, _)| k.clone()).collect();
        sorted_names.sort();
        assert_eq!(sorted_names, bands);
        looks.push(l);
        palettes.push(p);
    }
    for a in f["advice"].as_array().unwrap() {
        let (i, j) = (a["photo"].as_u64().unwrap() as usize, a["reference"].as_u64().unwrap() as usize);
        same(&to_value(&palette::advice_for(&palettes[i], &palettes[j])), &a["tips"], &format!("advice {i}->{j}"));
    }
    for t in f["targets"].as_array().unwrap() {
        let mix: look::Mix = serde_json::from_value(t["mix"].clone()).unwrap();
        let each = looks[1..].iter().map(|own| look::target_for(own, &looks[0], &mix)).collect();
        same(&to_value(&look::coherent(each, t["coherence"].as_f64().unwrap())), &t["targets"], "targets");
    }
    same(&to_value(&look::spread_of(&looks)), &f["spread"], "spread");
}

#[test]
fn palette_bands_keep_their_order_through_json() {
    let data = scene(2, 96, 72, 18.0);
    let p = palette::palette_of(&data, 96 * 72);
    let text = serde_json::to_string(&p.bands).unwrap();
    let back: ordered::Ordered<palette::Band> = serde_json::from_str(&text).unwrap();
    assert_eq!(back, p.bands);
    let names: Vec<&str> = palette::BAND_NAMES.iter().copied().filter(|n| p.bands.get(n).is_some()).collect();
    assert_eq!(keys_in_order(&text), names);
}

// ---------- statistics ----------
#[test]
fn stats_match_the_webview() {
    let f = fixture("stats.json");
    let (w, h) = (96, 72);
    let data = scene(7, w, h, 5.0);
    let (weights, cov) = stats::coverage_of(Some(&overlay(w, h)), w, h);
    same(&to_value(&cov), &f["coverage"], "coverage");
    assert_eq!(fnv(&wire::f32_bytes(&weights)), f["weights_hash"].as_u64().unwrap(), "weights");
    same(&to_value(&stats::coverage_of(None, 8, 6).1), &f["coverage_empty"], "coverage_empty");
    same(&to_value(&stats::stats_of(&data, None, false)), &f["stats"], "stats");
    same(&to_value(&stats::stats_of(&data, Some(&weights), false)), &f["stats_inside"], "stats_inside");
    same(&to_value(&stats::stats_of(&data, Some(&weights), true)), &f["stats_outside"], "stats_outside");
    same(&to_value(&stats::region_detail(&data, None, false)), &f["detail"], "detail");
    same(&to_value(&stats::region_detail(&data, Some(&weights), false)), &f["detail_inside"], "detail_inside");
    same(&to_value(&stats::region_detail(&data, Some(&weights), true)), &f["detail_outside"], "detail_outside");
    same(&to_value(&stats::luma_grid(&data, w, h)), &f["grid"], "grid");
    same(&to_value(&stats::luma_grid(&scene(8, 2, 2, 0.0), 2, 2)), &f["grid_tiny"], "grid_tiny");
    for (n, case) in f["incomplete"].as_array().unwrap().iter().enumerate() {
        let kind = case["kind"].as_str().unwrap();
        let (w2, h2) = if n == 4 { (48, 64) } else { (64, 48) };
        let mut d = scene(9, w2, h2, 0.0);
        for y in 0..h2 {
            for x in 0..w2 {
                let white = kind == "all"
                    || (kind == "right" && x >= w2 - ((w2 as f64 * 0.2).floor() as usize).max(2))
                    || (kind == "bottom" && y >= h2 - ((h2 as f64 * 0.2).floor() as usize).max(2));
                if white {
                    d[(y * w2 + x) * 4..(y * w2 + x) * 4 + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        assert_eq!(stats::looks_incomplete(&d, w2, h2), case["incomplete"].as_bool().unwrap(), "incomplete {kind} {w2}x{h2}");
    }
}

#[test]
fn mask_report_lists_coverage_first() {
    let (w, h) = (32, 24);
    let report = stats::MaskReport {
        coverage: stats::coverage_of(Some(&overlay(w, h)), w, h).1,
        inside_mask: stats::stats_of(&scene(3, w, h, 0.0), Some(&weights_of(w, h)), false),
        outside_mask: None,
    };
    assert_eq!(keys_in_order(&serde_json::to_string(&report).unwrap()), ["coverage_pct", "empty", "bbox", "centroid", "inside_mask", "outside_mask"]);
}

// ---------- scopes ----------
#[test]
fn scopes_match_the_webview() {
    let f = fixture("scopes.json");
    let (w, h) = (64, 48);
    let data = scene(11, w, h, 8.0);
    for (n, run) in f["runs"].as_array().unwrap().iter().enumerate() {
        let which: Vec<String> = serde_json::from_value(run["which"].clone()).unwrap();
        let weights = run["weighted"].as_bool().unwrap().then(|| weights_of(w, h));
        let (s, blobs) = scopes::scopes(&data, w, h, weights.as_deref(), run["invert"].as_bool().unwrap(), &which).unwrap();
        same(&to_value(&s.false_color_share_pct), &run["false_color_share_pct"], &format!("run {n} shares"));
        same(&to_value(&s.vectorscope), &run["vectorscope"], &format!("run {n} vectorscope"));
        let puts = run["puts"].as_array().unwrap();
        assert_eq!(blobs.len(), puts.len(), "run {n}: tiles");
        for (k, (tile, blob)) in s.tiles.iter().zip(&blobs).enumerate() {
            assert_eq!((tile.width as u64, tile.height as u64), (puts[k]["width"].as_u64().unwrap(), puts[k]["height"].as_u64().unwrap()), "run {n} tile {k} size");
            assert_eq!(fnv(blob), puts[k]["hash"].as_u64().unwrap(), "run {n} tile {} pixels", tile.name);
        }
        // The webview draws the bars from the histograms; the bars it drew must come out of these.
        let mut bars = Vec::new();
        if let Some(hists) = &s.hists {
            for name in which.iter() {
                let set: Vec<&Vec<f64>> = match name.as_str() {
                    "histogram" => vec![&hists.luma],
                    "rgb_histogram" => vec![&hists.r, &hists.g, &hists.b],
                    _ => continue,
                };
                for hist in set {
                    let cap = hist[2..254].iter().fold(0f64, |m, v| m.max(*v));
                    let cap = if cap == 0.0 { 1.0 } else { cap };
                    bars.extend(hist.iter().map(|v| (v / cap).sqrt().min(1.0) * (scopes::TH as f64 - 4.0)));
                }
            }
        }
        let want: Vec<Value> = run["bars"].as_array().unwrap().iter().map(|b| b["h"].clone()).collect();
        same(&to_value(&bars), &Value::Array(want), &format!("run {n} bars"));
    }
}

// ---------- dress ----------
#[test]
fn dress_cleaning_matches_the_webview() {
    let f = fixture("dress.json");
    let (w, h) = (96, 80);
    let rgba = scene(21, w, h, -6.0);
    let gray = ellipses(w, h, &SILHOUETTE);
    for (n, run) in f["runs"].as_array().unwrap().iter().enumerate() {
        let options: dress::CleanOptions = serde_json::from_value(run["options"].clone()).unwrap();
        let (keep, report) = dress::clean_dress(&gray, &rgba, w, h, &options);
        same(&to_value(&report), &run["report"], &format!("run {n} report"));
        assert_eq!(fnv(&keep), run["keep_hash"].as_u64().unwrap(), "run {n} keep map");
    }
    let (keep, report) = dress::clean_dress(&vec![0; w * h], &rgba, w, h, &Default::default());
    same(&to_value(&report), &f["empty"]["report"], "empty report");
    assert_eq!(fnv(&keep), f["empty"]["keep_hash"].as_u64().unwrap());
}

// ---------- assess ----------
#[test]
fn assessment_matches_the_webview() {
    let f = fixture("assess.json");
    let (w, h) = (120, 90);
    for m in f["measured"].as_array().unwrap() {
        let data = scene(m["seed"].as_u64().unwrap() as u32, w, h, m["warm"].as_f64().unwrap());
        let faces = m["faces"].as_bool().unwrap();
        let gray = faces.then(|| ellipses(w, h, &FACES));
        let got = to_value(&assess::measure(&data, w, h, gray.as_deref()));
        // The row also carries what the webview adds itself (path, ok, a note about face detection).
        let mut want = m["row"].clone();
        let obj = want.as_object_mut().unwrap();
        obj.remove("path");
        obj.remove("ok");
        if !faces {
            obj.remove("note");
        }
        same(&got, &want, &format!("measured {}", m["seed"]));
    }
    for key in ["rank", "rank_small"] {
        let r = &f[key];
        let rows: Vec<assess::Row> = serde_json::from_value(r["input"].clone()).unwrap();
        let ranking = assess::rank(&rows, r["side"].as_f64().unwrap());
        same(&to_value(&ranking.reference), &r["reference"], &format!("{key} reference"));
        same(&to_value(&ranking.by_group), &r["by_group"], &format!("{key} by_group"));
        assert_eq!(ranking.enough, r["enough"].as_bool().unwrap());
        let want = r["rows"].as_array().unwrap();
        assert_eq!(ranking.rows.len(), want.len());
        for (i, (got, row)) in ranking.rows.iter().zip(want).enumerate() {
            let g = to_value(got);
            for field in ["reference", "group", "noisy", "z", "quality", "suspect_blurry", "stars"] {
                same(&g[field], &row[field], &format!("{key} row {i} {field}"));
            }
            assert_eq!(g["reason"], row.get("reason").cloned().unwrap_or(Value::Null), "{key} row {i} reason");
        }
    }
}

// ---------- masks ----------
#[test]
fn mask_coordinates_match_the_webview() {
    let f = fixture("masks.json");
    let dim: masks::Dim = serde_json::from_value(f["dim"].clone()).unwrap();
    for c in f["cases"].as_array().unwrap() {
        let params = c["params"].as_object().unwrap();
        let scaled = masks::to_pixel_params(c["type"].as_str().unwrap(), params, dim);
        // The webview merges the scaled keys over the parameters it sent.
        let mut merged = params.clone();
        for (k, v) in scaled {
            merged.insert(k, json!(v));
        }
        same(&Value::Object(merged), &c["out"], c["type"].as_str().unwrap());
    }
    let lines: Vec<Value> = serde_json::from_value(f["lines"].clone()).unwrap();
    same(&to_value(&masks::to_lines(&lines, dim).unwrap()), &f["lines_out"], "lines");
    let failure = masks::to_lines(&[json!({ "points": [] })], dim).unwrap_err();
    assert_eq!(failure, f["failure"].as_str().unwrap());
    let text = serde_json::to_string(&masks::to_lines(&lines[1..2], dim).unwrap()[0]).unwrap();
    assert_eq!(keys_in_order(&text), ["tool", "brushSize", "feather", "flow", "points"]);
}

// ---------- match_style ----------
struct Base {
    p5: f64,
    p25: f64,
    p50: f64,
    p75: f64,
    p95: f64,
    sat: f64,
    mids: [f64; 2],
    dsh: [f64; 2],
    dhi: [f64; 2],
}

/// generate.mjs `styleModel`: how the modelled photo responds to its sliders.
fn style_model(b: &Base, a: &Value) -> look::Look {
    let num = |v: &Value| v.as_f64().unwrap_or(0.0);
    let e = num(&a["exposure"]);
    let c = num(&a["contrast"]) / 100.0;
    let shift = (40.0 * e) / (1.0 + e.abs());
    let lum = |v: f64| round(clamp(v, 0.0, 255.0));
    let grade = |zone: &str| {
        let z = &a["colorGrading"][zone];
        let t = (num(&z["hue"]) * std::f64::consts::PI) / 180.0;
        let s = num(&z["saturation"]);
        [s * 0.9 * t.cos(), s * 0.6 * t.sin()]
    };
    let mids = [b.mids[0] + num(&a["temperature"]) * 1.1 + e * 0.8, b.mids[1] - num(&a["tint"]) * 0.7];
    let (sh, hi) = (grade("shadows"), grade("highlights"));
    look::Look {
        luma: look::Luma {
            p5: lum(b.p5 + shift * 0.5 - c * 10.0 + num(&a["blacks"]) * 0.25),
            p25: lum(b.p25 + shift * 0.9 - c * 18.0),
            p50: lum(b.p50 + shift),
            p75: lum(b.p75 + shift * 1.1 + c * 18.0),
            p95: lum(b.p95 + shift * 1.2 + c * 8.0 + num(&a["highlights"]) * 0.3),
        },
        saturation: b.sat + num(&a["saturation"]) * 0.22 + num(&a["vibrance"]) * 0.05 + e * 1.5,
        shadows: [mids[0] + b.dsh[0] + sh[0], mids[1] + b.dsh[1] + sh[1]],
        mids,
        highlights: [mids[0] + b.dhi[0] + hi[0], mids[1] + b.dhi[1] + hi[1]],
    }
}

#[test]
fn style_loop_matches_the_webview() {
    let f = fixture("style.json");
    for (n, run) in f["runs"].as_array().unwrap().iter().enumerate() {
        let b = &run["base"];
        let pair = |v: &Value| [v[0].as_f64().unwrap(), v[1].as_f64().unwrap()];
        let base = Base {
            p5: b["p5"].as_f64().unwrap(),
            p25: b["p25"].as_f64().unwrap(),
            p50: b["p50"].as_f64().unwrap(),
            p75: b["p75"].as_f64().unwrap(),
            p95: b["p95"].as_f64().unwrap(),
            sat: b["sat"].as_f64().unwrap(),
            mids: pair(&b["mids"]),
            dsh: pair(&b["dsh"]),
            dhi: pair(&b["dhi"]),
        };
        let groups: Vec<String> = serde_json::from_value(run["groups"].clone()).unwrap();
        let target: look::Targets = serde_json::from_value(run["target"].clone()).unwrap();
        same(&to_value(&look::brief_targets(&target)), &run["brief_target"], &format!("run {n} target brief"));
        // The webview's loop: render the solver's patch, measure, step.
        let mut solver = control::StyleSolver::new(target, control::Groups::from_names(&groups));
        let mut trace = Vec::new();
        let done = loop {
            let patch = to_value(&solver.patch);
            let measured = style_model(&base, &patch);
            trace.push(patch);
            match solver.step(measured) {
                control::StyleStep::Next { solver: next } => solver = next,
                done @ control::StyleStep::Done { .. } => break done,
            }
        };
        same(&Value::Array(trace), &run["trace"], &format!("run {n} trace"));
        let control::StyleStep::Done { patch, look, rounds, missed } = done else { unreachable!() };
        same(&json!({ "patch": patch, "look": look, "rounds": rounds, "missed": missed }), &run["solved"], &format!("run {n} solved"));
        same(&to_value(&look::brief_look(&look)), &run["brief_look"], &format!("run {n} look brief"));
    }
    let mut knob = control::Knob::new(0.0, -50.0, 50.0, -0.8, 10.0);
    let steps = [(12.0, 0.0, 0.65, true), (9.0, 0.0, 0.65, true), (7.5, 0.0, 0.65, false), (2.0, 0.0, 0.5, true), (-1.0, 0.0, 0.65, true)];
    let values: Vec<f64> = steps.iter().map(|&(m, t, d, l)| knob.step(m, t, d, l)).collect();
    same(&to_value(&values), &f["knob_trace"], "knob");
    let mut grade = control::Grade::new(0.1, 20.0);
    let moves = [([0.0, 0.0], [5.0, -3.0]), ([0.3, -0.2], [5.0, -3.0]), ([2.0, -1.0], [5.0, -3.0]), ([4.5, -2.8], [5.0, -3.0])];
    let trace: Vec<Value> = moves
        .iter()
        .map(|&(m, t)| {
            grade.step(m, t, 0.65);
            json!({ "hue": grade.hue(), "saturation": grade.saturation(), "x": grade.x, "y": grade.y })
        })
        .collect();
    same(&Value::Array(trace), &f["grade_trace"], "grade wheel");
}

#[test]
fn style_steps_survive_json() {
    let target = look::Targets { p5: 10.0, p25: 60.0, p50: 120.0, p75: 170.0, p95: 220.0, saturation: 25.0, mids: [4.0, -1.0], d_shadows: [-2.0, 1.0], d_highlights: [3.0, 0.0] };
    let solver = control::StyleSolver::new(target, control::Groups::from_names(&["tone".into(), "grading".into()]));
    let text = serde_json::to_string(&solver).unwrap();
    let back: control::StyleSolver = serde_json::from_str(&text).unwrap();
    assert_eq!(back, solver);
    assert!(serde_json::to_string(&solver.patch).unwrap().starts_with(r#"{"exposure":0.0,"contrast":0.0,"highlights":0.0,"blacks":0.0,"colorGrading""#));
}

// ---------- auto_grade ----------
/// generate.mjs `gradeModel`: (luma_p50, stops, warm, green, saturation) of a region under these sliders.
fn grade_model(global: &[f64; 4], m1: &[f64; 3], face: bool) -> [f64; 5] {
    let [g_exp, g_temp, g_tint, g_sat] = *global;
    let [m_exp, m_temp, m_sat] = *m1;
    let e = g_exp + m_exp * if face { 0.9 } else { 0.1 };
    let t = g_temp + m_temp * if face { 0.8 } else { 0.1 };
    let s = g_sat + if face { m_sat } else { 0.0 };
    let lum = if face { 90.0 } else { 120.0 } + (120.0 * e) / (1.0 + e.abs());
    let r1 = |v: f64| round(v * 10.0) / 10.0;
    let mean = [r1(lum + t * 0.9 + 6.0), r1(lum + 1.0 - g_tint * 0.5), r1(lum - t * 0.7 - 2.0)];
    [round(clamp(lum, 0.0, 255.0)), r1((lum - 118.0) / 40.0), round((mean[0] - mean[2]) * 10.0) / 10.0, mean[1] - (mean[0] + mean[2]) / 2.0, r1(18.0 + s * 0.3 + e * 2.0)]
}

#[derive(Clone)]
struct Slot {
    key: &'static str,
    mask: bool,
    digits: i32,
    start: f64,
    knob: control::Knob,
}

struct Goal {
    metric: usize, // index into grade_model's reading
    slot: usize,
    want: Option<f64>,
    vs: Option<(usize, f64)>,
    tol: f64,
}

struct Step {
    face: bool,
    slots: Vec<Slot>,
    goals: Vec<Goal>,
    deps: Vec<usize>,
}

fn round_to(v: f64, digits: i32) -> f64 {
    round(v * 10f64.powi(digits)) / 10f64.powi(digits)
}

/// The sliders the loop holds now, rounded as the webview's candidate() rounds them: global (exposure, temperature,
/// tint, saturation) and mask m1 (exposure, temperature, saturation).
fn candidate(steps: &[Step]) -> ([f64; 4], [f64; 3]) {
    let (mut global, mut m1) = ([0.0; 4], [0.0; 3]);
    for slot in steps.iter().flat_map(|s| &s.slots) {
        let v = round_to(slot.knob.value, slot.digits);
        match (slot.mask, slot.key) {
            (false, "exposure") => global[0] = v,
            (false, "temperature") => global[1] = v,
            (false, "saturation") => global[3] = v,
            (true, "exposure") => m1[0] = v,
            (true, "temperature") => m1[1] = v,
            (true, "saturation") => m1[2] = v,
            _ => unreachable!(),
        }
    }
    (global, m1)
}

#[test]
fn grade_loop_matches_the_webview() {
    let f = fixture("grade.json");
    let slot = |key: &'static str, mask: bool, gain: f64, limit: (f64, f64), max_step: f64, digits: i32| Slot {
        key,
        mask,
        digits,
        start: 0.0,
        knob: serde_json::from_value(json!({ "value": 0.0, "min": limit.0, "max": limit.1, "gain": gain, "max_step": max_step })).unwrap(),
    };
    let scenarios: Vec<Vec<Step>> = vec![
        vec![
            Step {
                face: true,
                slots: vec![slot("exposure", true, 35.0, (-3.0, 3.0), 1.2, 2), slot("temperature", true, 1.2, (-60.0, 60.0), 10.0, 0)],
                goals: vec![Goal { metric: 0, slot: 0, want: Some(140.0), vs: None, tol: 3.0 }, Goal { metric: 2, slot: 1, want: Some(8.0), vs: None, tol: 3.0 }],
                deps: vec![],
            },
            Step {
                face: false,
                slots: vec![slot("exposure", false, 1.0, (-3.0, 3.0), 1.2, 2), slot("saturation", false, 0.25, (-60.0, 60.0), 12.0, 0)],
                goals: vec![Goal { metric: 1, slot: 0, want: None, vs: Some((0, -1.0)), tol: 0.08 }, Goal { metric: 4, slot: 1, want: Some(20.0), vs: None, tol: 3.0 }],
                deps: vec![0],
            },
        ],
        vec![Step {
            face: false,
            slots: vec![slot("exposure", false, 1.0, (-3.0, 3.0), 1.2, 2), slot("saturation", false, 0.25, (-60.0, 60.0), 12.0, 0)],
            goals: vec![Goal { metric: 1, slot: 0, want: Some(2.5), vs: None, tol: 0.08 }, Goal { metric: 4, slot: 1, want: Some(10.0), vs: None, tol: 3.0 }],
            deps: vec![],
        }],
    ];
    for (run, mut steps) in f["runs"].as_array().unwrap().iter().zip(scenarios) {
        let max_rounds = run["max_rounds"].as_u64().unwrap() as u32;
        let mut trace = Vec::new();
        let mut spent = vec![0u32; steps.len()];
        let mut reached = vec![false; steps.len()];
        for _pass in 0..2 {
            for p in 0..steps.len() {
                let mut best = None;
                for round_no in 0..max_rounds {
                    let (global, m1) = candidate(&steps);
                    // One render per frame kind, as the webview's measure() does.
                    let needs: Vec<usize> = std::iter::once(p).chain(steps[p].deps.iter().copied()).collect();
                    let mut kinds: Vec<bool> = Vec::new();
                    for &q in &needs {
                        if !kinds.contains(&steps[q].face) {
                            kinds.push(steps[q].face);
                            trace.push(json!({ "exposure": global[0], "temperature": global[1], "saturation": global[3], "m1": { "exposure": m1[0], "temperature": m1[1], "saturation": m1[2] } }));
                        }
                    }
                    let reading = |q: usize| grade_model(&global, &m1, steps[q].face);
                    spent[p] += 1;
                    let mine = reading(p);
                    let goals: Vec<control::GradeGoal> = steps[p]
                        .goals
                        .iter()
                        .map(|g| control::GradeGoal { slot: g.slot, got: mine[g.metric], want: g.want.unwrap_or_else(|| reading(g.vs.unwrap().0)[1] + g.vs.unwrap().1), tol: g.tol })
                        .collect();
                    let out = control::grade_round(control::GradeRound {
                        slots: steps[p].slots.iter().map(|s| control::GradeSlot { key: s.key.to_string(), knob: s.knob.clone() }).collect(),
                        goals,
                        best,
                        round: round_no,
                        max_rounds,
                    });
                    for (s, o) in steps[p].slots.iter_mut().zip(out.slots) {
                        s.knob = o.knob;
                    }
                    best = out.best;
                    if out.done {
                        reached[p] = out.reached;
                        break;
                    }
                }
            }
        }
        same(&Value::Array(trace.clone()), &Value::Array(run["trace"].as_array().unwrap()[..trace.len()].to_vec()), &format!("{} trace", run["name"]));
        for (p, step) in steps.iter().enumerate() {
            let want = &run["steps"][p];
            assert_eq!(spent[p] as u64, want["rounds"].as_u64().unwrap(), "{} step {p} rounds", run["name"]);
            let sets: Vec<Value> = step
                .slots
                .iter()
                .map(|s| json!({ "slider": if s.mask { format!("mask m1 {}", s.key) } else { s.key.to_string() }, "from": round_to(s.start, s.digits), "to": round_to(s.knob.value, s.digits) }))
                .collect();
            same(&Value::Array(sets), &want["sets"], &format!("{} step {p} sets", run["name"]));
        }
        // The webview measured the saved photo once more at the end: one more render per frame kind.
        let kinds = steps.iter().fold(Vec::new(), |mut k, s| {
            if !k.contains(&s.face) {
                k.push(s.face);
            }
            k
        });
        assert_eq!(run["trace"].as_array().unwrap().len(), trace.len() + kinds.len());
        let _ = reached;
    }
}

// ---------- the command ----------
fn call(args: Value, blobs: &[&[u8]]) -> (Value, Vec<Vec<u8>>) {
    let mut args = args;
    args["_blobs"] = json!(blobs.iter().map(|b| b.len()).collect::<Vec<_>>());
    let json = serde_json::to_vec(&args).unwrap();
    let mut body = (json.len() as u32).to_le_bytes().to_vec();
    body.extend_from_slice(&json);
    for b in blobs {
        body.extend_from_slice(b);
    }
    let out = run(&body).unwrap();
    let packet = wire::decode(&out).unwrap();
    let v: Value = packet.args().unwrap();
    (v["value"].clone(), packet.blobs.iter().map(|b| b.to_vec()).collect())
}

#[test]
fn the_command_answers_every_op() {
    let (w, h) = (40, 30);
    let data = scene(5, w, h, 0.0);
    let weights = wire::f32_bytes(&weights_of(w, h));
    let (read, _) = call(json!({ "op": "read", "width": w, "height": h }), &[&data]);
    assert_eq!(keys_in_order(&read.to_string()).len(), 7);
    let (measured, _) = call(json!({ "op": "measure", "width": w, "height": h, "invert": true, "detail": true, "grid": true }), &[&data, &weights]);
    same(&measured["stats"], &to_value(&stats::stats_of(&data, Some(&weights_of(w, h)), true)), "measure stats");
    assert!(measured["grid"].is_array() && measured["detail"].is_object());
    let (plain, _) = call(json!({ "op": "measure", "width": w, "height": h }), &[&data, &[]]);
    assert!(plain.get("detail").is_none() && plain.get("grid").is_none());
    let (cov, blobs) = call(json!({ "op": "coverage", "width": w, "height": h }), &[&overlay(w, h)]);
    assert_eq!(blobs[0], weights);
    assert_eq!(cov["empty"], json!(false));
    let (report, _) = call(json!({ "op": "mask_report", "width": w, "height": h }), &[&data, &[]]);
    assert_eq!(report["empty"], json!(true));
    assert_eq!(report["inside_mask"], Value::Null);
    let (scoped, blobs) = call(json!({ "op": "scopes", "width": w, "height": h, "which": ["waveform", "luma"] }), &[&data]);
    assert_eq!(scoped["tiles"].as_array().unwrap().len(), 2);
    assert_eq!(blobs[1].len(), w * h * 4);
    let (none, _) = call(json!({ "op": "scopes", "width": w, "height": h, "which": ["luma"] }), &[&data, &wire::f32_bytes(&vec![0.0; w * h])]);
    assert_eq!(none, Value::Null);
    let (_, keep) = call(json!({ "op": "clean_dress", "width": w, "height": h, "options": { "chroma_scale": null } }), &[&ellipses(w, h, &SILHOUETTE), &data]);
    assert_eq!(keep[0].len(), w * h);
    let (assessed, _) = call(json!({ "op": "assess", "width": w, "height": h }), &[&data]);
    assert_eq!(assessed["faces"], json!(0));
    let (incomplete, _) = call(json!({ "op": "incomplete", "width": w, "height": h }), &[&data]);
    assert_eq!(incomplete, json!(false));
    let look = read["look"].clone();
    let (targets, _) = call(json!({ "op": "targets", "owns": [look.clone()], "reference": look.clone(), "mix": { "tone": 1, "color": 1, "grading": 0.5, "saturation": 1 }, "coherence": 0.5 }), &[]);
    assert_eq!(targets["briefs"].as_array().unwrap().len(), 1);
    let (begun, _) = call(json!({ "op": "style_begin", "target": targets["targets"][0], "groups": ["tone"] }), &[]);
    let (stepped, _) = call(json!({ "op": "style_step", "solver": begun, "look": look }), &[]);
    assert!(stepped["state"] == "next" || stepped["state"] == "done", "{stepped}");
    let (advice, _) = call(json!({ "op": "advice", "photo": read["palette"], "reference": read["palette"] }), &[]);
    assert!(advice.is_array());
    let (spread, _) = call(json!({ "op": "spread", "looks": [read["look"], read["look"]] }), &[]);
    assert_eq!(spread["brightness"], json!(0.0));
    let (params, _) = call(json!({ "op": "mask_params", "type": "linear", "params": { "startX": 0.5, "endY": 1 }, "dim": { "width": 100, "height": 50, "long": 100 } }), &[]);
    assert_eq!(params, json!({ "startX": 50.0, "endY": 50.0 }));
    let (round_out, _) = call(
        json!({ "op": "grade_round", "slots": [{ "key": "exposure", "knob": { "value": 0, "min": -3, "max": 3, "gain": 35, "max_step": 1.2 } }], "goals": [{ "slot": 0, "got": 100, "want": 140, "tol": 3 }], "best": null, "round": 0, "max_rounds": 6 }),
        &[],
    );
    assert_eq!(round_out["done"], json!(false));
    assert!(round_out["slots"][0]["knob"]["value"].as_f64().unwrap() > 0.0);
    let body = {
        let j = br#"{"op":"nope"}"#;
        let mut b = (j.len() as u32).to_le_bytes().to_vec();
        b.extend_from_slice(j);
        b
    };
    assert!(run(&body).unwrap_err().contains("unknown op"));
}
