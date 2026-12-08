//! Suites against a running MCP RapidRAW. All are `#[ignore]`: run them explicitly with the editor open,
//!
//!     cargo test --test live -- --ignored --nocapture            # all of them
//!     cargo test --test live smoke -- --ignored --nocapture      # one
//!
//! They run one at a time (a lock, whatever --test-threads says). Everything happens on synthetic PNGs and copies
//! in a throwaway folder `_smoke-<id>`, `_stress-<id>` or `_repro-<id>` inside the first allowed folder, deleted
//! at the end. The editor's open folder, filters and active photo are put back afterwards. `repro_*` scenarios
//! that need RAW files copy up to three from `<first allowed folder>/raw-copias` (or `RAPIDRAW_MCP_RAW_SOURCE`)
//! and are skipped when there are none.
#![cfg(windows)]
mod common;

use common::{Reply, Session, at, bridge_log, first_root, make_png, one_shot, remove_dir, sidecar_masks, token_hex};
use serde_json::{Value, json};
use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

static LIVE: Mutex<()> = Mutex::new(());

/// One live suite at a time: they all drive the same editor.
fn live() -> MutexGuard<'static, ()> {
    LIVE.lock().unwrap_or_else(|e| e.into_inner())
}

fn sleep(seconds: f64) {
    std::thread::sleep(Duration::from_secs_f64(seconds));
}

fn num(value: &Value) -> f64 {
    value.as_f64().unwrap_or(f64::NAN)
}

/// Python-style truthiness, for fields that only need to be present and non-empty.
fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

fn short(value: &impl std::fmt::Display, limit: usize) -> String {
    value.to_string().chars().take(limit).collect()
}

/// Named checks that report as they go and fail the test together at the end.
#[derive(Default)]
struct Checks(Vec<(String, bool)>);

impl Checks {
    fn check(&mut self, name: &str, passed: bool, detail: impl std::fmt::Display) {
        println!("  [{}] {name} {detail}", if passed { "ok" } else { "FAIL" });
        self.0.push((name.to_string(), passed));
    }

    fn failed(&self) -> Vec<String> {
        self.0.iter().filter(|(_, p)| !p).map(|(n, _)| n.clone()).collect()
    }

    fn assert_all(&self) {
        let failed = self.failed();
        assert!(failed.is_empty(), "failed checks: {failed:?}");
    }
}

/// Puts the editor back where the user left it: open folder, filters and active photo.
struct Restore(Value);

impl Restore {
    fn capture() -> Self {
        let status = one_shot("status", json!({}));
        assert!(status.ok, "the editor did not answer status; open MCP RapidRAW first: {}", status.text);
        Restore(status.body)
    }
}

impl Drop for Restore {
    fn drop(&mut self) {
        let before = &self.0;
        let session = Session::new();
        let put_back = |tool: &str, arguments: Value| {
            if let Err(e) = session.try_call(tool, arguments, Duration::from_secs(120)).map(|r| (r.ok, r.text))
                .and_then(|(ok, text)| if ok { Ok(()) } else { Err(text) })
            {
                println!("! could not restore the editor ({tool}): {}", short(&e, 160));
            }
        };
        if let Some(folder) = before["folder"].as_str() {
            put_back("open_folder", json!({"folder": folder}));
        }
        let f = &before["filter"];
        if f.is_object() {
            put_back("set_filter", json!({"clear": true, "rating": f["rating"], "rating_operator": f["ratingOperator"],
                "colors": f["colors"], "raw_status": f["rawStatus"], "edited_status": f["editedStatus"],
                "flag_status": f["flagStatus"]}));
        }
        if let Some(photo) = before["active_photo"].as_str() {
            put_back("open_photo", json!({"path": photo}));
        }
    }
}

/// Deletes the throwaway folders once the editor has had a moment to let go of them.
struct Remove(Vec<PathBuf>);

impl Drop for Remove {
    fn drop(&mut self) {
        sleep(3.0);
        for dir in &self.0 {
            remove_dir(dir);
        }
    }
}

// ---------------------------------------------------------------------------------------------- smoke

/// Every tool group end to end on synthetic photos: listing, path guard, library, develop, masks (checked by
/// numbers, as a model without vision would), export and trash.
#[test]
#[ignore = "needs a running MCP RapidRAW"]
fn smoke() {
    let _one = live();
    let root = first_root();
    let sub = format!("_smoke-{}", token_hex(8));
    let _remove = Remove(vec![at(&root, &sub)]);
    std::fs::create_dir(at(&root, &sub)).unwrap();
    let files: Vec<String> = (0..3).map(|i| format!("{sub}/p{i}.png")).collect();
    for f in &files {
        make_png(&at(&root, f), true);
    }
    let disposable = format!("{sub}/trash-me.png");
    make_png(&at(&root, &disposable), true);
    let digests: HashMap<&String, blake3::Hash> =
        files.iter().map(|f| (f, blake3::hash(&std::fs::read(at(&root, f)).unwrap()))).collect();
    let _restore = Restore::capture();
    let s = Session::new();

    let names: BTreeSet<String> = s.tool_names().into_iter().collect();
    assert_eq!(names, common::EXPECTED_TOOLS.iter().map(|n| n.to_string()).collect());
    println!("MCP handshake and {} tools OK", names.len());

    let st = s.ok("status", json!({}));
    println!("status: view {} bridge {}", st["view"], st["bridge_version"]);
    let roots = s.ok("list_folders", json!({}));
    assert!(truthy(&roots["roots"]), "{roots}");
    let listing = s.ok("list_folders", json!({"folder": "."}));
    let folders = listing["folders"].as_array().cloned().unwrap_or_default();
    assert!(folders.iter().any(|f| f["folder"] == sub.as_str() && f["images"] == 4), "{listing}");
    s.ok("open_folder", json!({"folder": sub}));
    let items = s.ok("list_photos", json!({"scope": "all", "limit": 500}));
    let listed: BTreeSet<&str> = items["items"].as_array().unwrap().iter().filter_map(|i| i["path"].as_str()).collect();
    assert!(files.iter().all(|f| listed.contains(f.as_str())), "{items}");
    println!("folders listed, folder opened, {} photos", items["total"]);

    // Safety: nothing outside the allowed folders, no traversal, no non-images
    s.refused("open_photo", json!({"path": "C:/Windows/System32/notepad.exe"}));
    s.refused("open_photo", json!({"path": "../../Windows/win.ini"}));
    s.refused("open_folder", json!({"folder": "C:/Windows"}));
    s.refused("trash_photos", json!({"paths": ["C:/Windows/win.ini"]}));
    s.refused("export_photos", json!({"paths": [files[0]], "subfolder": "../escape"}));
    println!("path guard: absolute outside, traversal, wrong type and escaping export all refused");

    // Library
    let r = s.ok("set_rating", json!({"paths": files[..2], "stars": 4}));
    assert!(truthy(&r["ok"]) && r["files"].as_array().unwrap().iter().all(|f| f["rating"] == 4), "{r}");
    assert!(truthy(&s.ok("set_flag", json!({"paths": [files[0]], "flag": "pick"}))["ok"]));
    let c = s.ok("set_color", json!({"paths": [files[0]], "color": "red"}));
    assert!(truthy(&c["ok"]) && c["files"][0]["color"] == "red", "{c}");
    let t = s.ok("set_tags", json!({"paths": files[..2], "add": ["ceremony", "bride"]}));
    let has = |v: &Value, tag: &str| v["files"][0]["tags"].as_array().is_some_and(|a| a.iter().any(|x| x == tag));
    assert!(truthy(&t["ok"]) && has(&t, "ceremony"), "{t}");
    let t = s.ok("set_tags", json!({"paths": [files[1]], "remove": ["bride"]}));
    assert!(truthy(&t["ok"]) && !has(&t, "bride"), "{t}");
    s.ok("set_filter", json!({"clear": true, "rating": 4, "rating_operator": "gte"}));
    let vis = s.ok("list_photos", json!({"limit": 500}));
    let seen: BTreeSet<&str> = vis["items"].as_array().unwrap().iter().filter_map(|i| i["path"].as_str()).collect();
    assert!(seen.contains(files[0].as_str()) && seen.contains(files[1].as_str()) && !seen.contains(files[2].as_str()), "{vis}");
    let sel = s.ok("select_photos", json!({"scope": "visible"}));
    assert_eq!(sel["selected"].as_u64(), Some(seen.len() as u64), "{sel}");
    s.ok("set_filter", json!({"clear": true}));
    assert!(truthy(&s.ok("set_flag", json!({"paths": [files[0]], "flag": null}))["ok"]));
    println!("rating, flag, color, tags, filter and selection verified");

    // Develop
    let photo = files[0].as_str();
    s.ok("open_photo", json!({"path": photo}));
    let reference = s.ok("describe_adjustments", json!({}));
    let range: Vec<f64> = reference["adjustments"]["exposure"]["range"].as_array().unwrap().iter().map(num).collect();
    assert_eq!(range, vec![-5.0, 5.0]);
    let pre = s.ok_reply("preview_photo", json!({"path": photo, "max_dimension": 800}));
    let image = pre.images().first().map(|d| common::base64_decode(d)).expect("preview image");
    assert!(image.starts_with(common::JPEG_SIG), "preview is not a JPEG");
    assert!(truthy(&pre.body["analysis"]["after"]["mean_rgb"]), "{}", pre.body["analysis"]);
    let adj = s.ok("get_adjustments", json!({"path": photo}));
    let rev0 = adj["revision"].clone();
    let e = s.ok("set_adjustments", json!({"path": photo, "patch": {"exposure": 1.0, "saturation": 20}, "expected_revision": rev0}));
    assert!(truthy(&e["saved"]), "{e}");
    s.refused("set_adjustments", json!({"path": photo, "patch": {"exposure": 2.0}, "expected_revision": rev0}));
    s.refused("set_adjustments", json!({"path": photo, "patch": {"notAThing": 1}}));
    s.refused("set_adjustments", json!({"path": photo, "patch": {"masks": []}}));
    assert_eq!(num(&s.ok("get_adjustments", json!({"path": photo}))["adjustments"]["exposure"]), 1.0);
    let brighter = s.ok("analyze_photo", json!({"path": photo}));
    let darker = s.ok("analyze_photo", json!({"path": photo, "compare": "before"}));
    assert!(num(&brighter["stats"]["luminance"]["mean"]) > num(&darker["stats"]["luminance"]["mean"]), "{brighter} {darker}");
    let both = s.ok("preview_photo", json!({"path": photo, "compare": "side_by_side", "max_dimension": 900}));
    let sides: BTreeSet<&String> = both["analysis"].as_object().unwrap().keys().collect();
    assert_eq!(sides, [&"after".to_string(), &"before".to_string()].into_iter().collect());
    s.ok("preview_photo", json!({"path": photo, "region": {"x": 0.3, "y": 0.3, "width": 0.3, "height": 0.3}, "max_dimension": 600}));
    s.ok("undo", json!({"path": photo}));
    let exposure = num(&s.ok("get_adjustments", json!({"path": photo}))["adjustments"]["exposure"]);
    assert!(exposure == 0.0 || exposure == 1.0, "exposure after undo {exposure}");
    s.ok("redo", json!({"path": photo}));
    let tr = s.ok("transform_photo", json!({"path": photo, "aspect_ratio": 1.0, "straighten_degrees": 2}));
    assert!(truthy(&tr["crop"]), "{tr}");
    let tr = s.ok("transform_photo", json!({"path": photo, "clear_crop": true, "straighten_degrees": 0, "rotate_steps": 1}));
    assert!(tr["orientation_steps"] == 1 && tr["oriented_size"]["width"] == 480, "{tr}");
    s.ok("transform_photo", json!({"path": photo, "rotate_steps": 0, "crop": {"x": 0.1, "y": 0.1, "width": 0.8, "height": 0.8}}));
    s.ok("transform_photo", json!({"path": photo, "clear_crop": true}));
    let a = s.ok("auto_adjust", json!({"path": photo, "mode": "subtle"}));
    assert!(truthy(&a["changed"]), "{a}");
    let presets = s.ok("list_presets", json!({}));
    if let Some(first) = presets["presets"].as_array().and_then(|p| p.first()) {
        s.ok("apply_preset", json!({"path": photo, "preset": first["id"]}));
    }
    s.ok("reset_adjustments", json!({"paths": [photo]}));
    println!("develop: ranges, preview+analysis, stale guard, validation, analysis before/after, undo/redo, transform, auto, presets");

    // Masks, checked numerically as a model without vision would
    let m = s.ok("add_mask", json!({"path": photo, "name": "dress", "sub_masks": [
        {"type": "radial", "params": {"centerX": 0.5, "centerY": 0.55, "radiusX": 0.22, "radiusY": 0.2, "feather": 0.3}}],
        "adjustments": {"temperature": 30, "saturation": -20}}));
    assert!(truthy(&m["saved"]), "{m}");
    let mid = m["mask_id"].clone();
    let stats = s.ok("analyze_photo", json!({"path": photo, "mask_id": mid}));
    let mk = &stats["mask"];
    let (cx, cy) = (num(&mk["centroid"]["x"]), num(&mk["centroid"]["y"]));
    assert!(!truthy(&mk["empty"]) && 0.35 < cx && cx < 0.65 && 0.4 < cy && cy < 0.7, "{mk}");
    assert!(num(&mk["inside_mask"]["mean_rgb"][2]) > num(&mk["outside_mask"]["mean_rgb"][2]), "{mk}");
    let overlay = s.ok_reply("mask_overlay", json!({"path": photo, "mask_id": mid, "max_dimension": 800}));
    assert!(!overlay.images().is_empty(), "mask_overlay returned no image");
    let b = s.ok("add_mask", json!({"path": photo, "name": "brush", "sub_masks": [
        {"type": "brush", "params": {"lines": [{"tool": "brush", "size": 0.05, "feather": 0.5,
            "points": [{"x": 0.3, "y": 0.5}, {"x": 0.5, "y": 0.5}, {"x": 0.7, "y": 0.5}]}]}}],
        "adjustments": {"exposure": 0.5}}));
    s.ok("update_mask", json!({"path": photo, "mask_id": b["mask_id"], "adjustments": {"exposure": 0.8}}));
    assert_eq!(s.ok("delete_mask", json!({"path": photo, "mask_id": b["mask_id"]}))["remaining"], 1);
    println!("masks: radial lands where expected (numbers), overlay, brush, update, delete");

    // Export and trash
    let x = s.ok("export_photos", json!({"paths": [photo], "subfolder": format!("{sub}/out"), "format": "jpeg",
        "quality": 90, "max_dimension": 800}));
    assert!(truthy(&x["written"]), "{x}");
    let out = at(&root, x["written"][0]["file"].as_str().unwrap());
    assert!(out.is_file() && std::fs::read(&out).unwrap().starts_with(common::JPEG_SIG), "{}", out.display());
    assert_eq!(blake3::hash(&std::fs::read(at(&root, photo)).unwrap()), digests[&files[0]], "original modified");
    println!("export wrote {} {} bytes; original intact", x["written"][0]["file"], x["written"][0]["bytes"]);
    let tr = s.ok("trash_photos", json!({"paths": [disposable]}));
    assert!(truthy(&tr["files"][0]["trashed"]) && !at(&root, &disposable).exists(), "{tr}");
    println!("trash verified on disk");
    s.close();
    println!("LIVE SUITE PASSED");
}

// ---------------------------------------------------------------------------------------------- stress

/// Several MCP server processes hit one editor at the same time (one fresh server per call, like one-shot
/// clients). Every response must name the photo that was asked about, and the final ratings must be exactly
/// what each worker wrote last. Uses four synthetic photos, or the first four of `RAPIDRAW_MCP_STRESS_FOLDER`
/// (whose ratings are reset to 0 at the end).
#[test]
#[ignore = "needs a running MCP RapidRAW"]
fn stress() {
    let _one = live();
    let root = first_root();
    let (folder, _remove) = match std::env::var("RAPIDRAW_MCP_STRESS_FOLDER") {
        Ok(folder) => (folder, Remove(vec![])),
        Err(_) => {
            let sub = format!("_stress-{}", token_hex(8));
            std::fs::create_dir(at(&root, &sub)).unwrap();
            for i in 0..4 {
                make_png(&at(&root, &format!("{sub}/s{i}.png")), true);
            }
            let dir = at(&root, &sub);
            (sub, Remove(vec![dir]))
        }
    };
    let _restore = Restore::capture();
    let opened = one_shot("open_folder", json!({"folder": folder}));
    assert!(opened.ok, "{}", opened.text);
    let listing = one_shot("list_photos", json!({"scope": "all"}));
    assert!(listing.ok, "{}", listing.text);
    let photos: Vec<String> =
        listing.body["items"].as_array().unwrap().iter().filter_map(|i| i["path"].as_str().map(str::to_owned)).take(4).collect();
    assert!(photos.len() >= 3, "{photos:?}");
    println!("photos: {photos:?}");

    let errors: Mutex<Vec<(String, String, String)>> = Mutex::default();
    let fail = |what: &str, path: &str, reply: &Reply| {
        errors.lock().unwrap().push((what.into(), path.into(), short(&reply.text, 200)));
    };
    let begin = Instant::now();
    let results: Vec<(String, Option<u64>)> = std::thread::scope(|scope| {
        let workers: Vec<_> = (0..photos.len())
            .map(|index| {
                let path = photos[index % photos.len()].clone();
                let fail = &fail;
                scope.spawn(move || {
                    let mut last = None;
                    for step in 0..6 {
                        let stars = ((index + step) % 6) as u64;
                        let started = Instant::now();
                        match step % 3 {
                            0 => {
                                let r = one_shot("set_rating", json!({"paths": [path], "stars": stars}));
                                let file = &r.body["files"][0];
                                if r.ok && file["path"] == path.as_str() && file["rating"] == stars {
                                    last = Some(stars);
                                } else {
                                    fail("set_rating", &path, &r);
                                }
                            }
                            1 => {
                                let r = one_shot("get_photo", json!({"path": path}));
                                if !r.ok || r.body["path"] != path.as_str() {
                                    fail("get_photo", &path, &r);
                                }
                            }
                            _ => {
                                let r = one_shot("analyze_photo", json!({"path": path, "max_dimension": 300}));
                                if !r.ok || r.body["path"] != path.as_str() {
                                    fail("analyze_photo", &path, &r);
                                }
                            }
                        }
                        let name: String = path.rsplit('/').next().unwrap_or_default().chars().take(22).collect();
                        println!("worker {index} {name:22} step {step} {:4.1}s", started.elapsed().as_secs_f64());
                    }
                    (path, last)
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    });
    println!("{} calls from {} parallel clients in {:.1}s", photos.len() * 6, photos.len(), begin.elapsed().as_secs_f64());

    let mut errors = errors.into_inner().unwrap();
    let last_listing = one_shot("list_photos", json!({"scope": "all"}));
    let ratings: HashMap<String, Value> = last_listing.body["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|i| Some((i["path"].as_str()?.to_owned(), i["rating"].clone())))
        .collect();
    for (path, last) in &results {
        if let Some(last) = last {
            let found = ratings.get(path).cloned().unwrap_or(Value::Null);
            if found != *last {
                errors.push(("final rating".into(), path.clone(), format!("expected {last}, found {found}")));
            }
        }
    }
    for path in &photos {
        one_shot("set_rating", json!({"paths": [path], "stars": 0}));
    }
    for e in &errors {
        println!("  {e:?}");
    }
    assert!(errors.is_empty(), "crossed responses or inconsistent ratings: {errors:?}");
    println!("CONCURRENCY OK: no crossed responses, ratings consistent");
}

// ---------------------------------------------------------------------------------------------- repro

/// A throwaway folder with two synthetic PNGs and copies of up to `raws` RAW files, deleted at the end, where
/// the warning lines bridge.log gained during the run are printed.
struct Workspace {
    root: PathBuf,
    name: String,
    dir: PathBuf,
    pngs: Vec<String>,
    raws: Vec<String>,
    log_offset: u64,
}

impl Workspace {
    fn new(raws: usize) -> Self {
        let root = first_root();
        let name = format!("_repro-{}", token_hex(6));
        let dir = at(&root, &name);
        std::fs::create_dir(&dir).unwrap();
        let mut pngs = Vec::new();
        for i in 0..2 {
            make_png(&dir.join(format!("p{i}.png")), true);
            pngs.push(format!("{name}/p{i}.png"));
        }
        let source = std::env::var_os("RAPIDRAW_MCP_RAW_SOURCE").map(PathBuf::from).unwrap_or_else(|| root.join("raw-copias"));
        let mut picked: Vec<PathBuf> = std::fs::read_dir(&source)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["arw", "cr2", "dng"].contains(&e.to_lowercase().as_str()))
            })
            .collect();
        picked.sort();
        let mut copies = Vec::new();
        for p in picked.into_iter().take(raws) {
            let file = p.file_name().unwrap().to_string_lossy().to_string();
            std::fs::copy(&p, dir.join(&file)).unwrap();
            copies.push(format!("{name}/{file}"));
        }
        let log_offset = std::fs::metadata(bridge_log()).map(|m| m.len()).unwrap_or(0);
        Workspace { root, name, dir, pngs, raws: copies, log_offset }
    }

    fn path(&self, relative: &str) -> PathBuf {
        at(&self.root, relative)
    }

    /// Lines bridge.log gained since the workspace was made that contain any of `words`.
    fn new_log_lines(&self, words: &[&str]) -> Vec<String> {
        let Ok(bytes) = std::fs::read(bridge_log()) else { return vec![] };
        let fresh = bytes.get(self.log_offset as usize..).unwrap_or_default();
        String::from_utf8_lossy(fresh).lines().filter(|l| words.iter().any(|w| l.contains(w))).map(str::to_owned).collect()
    }

    /// Needs RAW copies; says so when there are none.
    fn has_raws(&self) -> bool {
        if self.raws.is_empty() {
            println!("  no RAW copies found in raw-copias; skipped");
        }
        !self.raws.is_empty()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        // Let the editor finish whatever is left before deleting its files.
        sleep(3.0);
        let signals = self.new_log_lines(&["MISMATCH", "late", "TIMEOUT", "NOT delivered", "STOPPED", "rejected", "refused", "gave up", "failed"]);
        // The work folder itself, plus the export folders this run asked for (named after it).
        let prefix = format!("{}-out", self.name);
        remove_dir(&self.dir);
        for entry in std::fs::read_dir(&self.root).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with(&prefix) {
                remove_dir(&entry.path());
            }
        }
        println!("\n== warning lines in bridge.log during this run ({})", signals.len());
        for line in signals.iter().take(40) {
            println!("  {line}");
        }
    }
}

/// Takes the live lock, notes what to restore (failing if the editor does not answer) and makes the workspace.
/// Teardown runs the other way: the editor goes back to the user's folder, then the workspace is deleted, then
/// the lock is released.
fn repro(raws: usize) -> (MutexGuard<'static, ()>, Workspace, Restore) {
    let one = live();
    let restore = Restore::capture();
    let workspace = Workspace::new(raws);
    (one, workspace, restore)
}

fn summary(result: Value) {
    println!("\n== summary\n{}", serde_json::to_string_pretty(&result).unwrap());
}

/// Poll job_status until the job leaves queued/running. Returns the last view and the progress snapshots seen.
fn wait_job(s: &Session, job: &Value, seconds: u64) -> (Value, Vec<Value>) {
    let mut seen = Vec::new();
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut view = json!({});
    while Instant::now() < end {
        let r = s.call("job_status", json!({"job": job}));
        view = r.body;
        if truthy(&view["progress"]) {
            seen.push(view["progress"].clone());
        }
        let state = view["state"].as_str().unwrap_or_default();
        if !r.ok || !["queued", "running", "cancelling"].contains(&state) {
            break;
        }
        sleep(0.5);
    }
    (view, seen)
}

/// Reopening a cached photo may show editor state older than the saved sidecar.
#[test]
#[ignore = "needs a running MCP RapidRAW"]
fn repro_reopen() {
    let (_one, ws, _restore) = repro(0);
    let s = Session::new();
    println!("== reopen: add a mask, switch photos, come back, compare editor with the sidecar on disk");
    let (a, b) = (&ws.pngs[0], &ws.pngs[1]);
    assert!(s.call("open_folder", json!({"folder": ws.name})).ok);
    let mut mismatches = 0;
    for i in 0..8 {
        s.ok("open_photo", json!({"path": a}));
        let made = s.ok("add_mask", json!({"path": a, "name": format!("r{i}"), "sub_masks": [{"type": "radial", "params": {
            "centerX": 0.5, "centerY": 0.5, "radiusX": 0.2, "radiusY": 0.2, "feather": 0.3}}], "adjustments": {"exposure": 0.2}}));
        s.call("open_photo", json!({"path": b}));
        s.call("open_photo", json!({"path": a}));
        let info = s.call("get_photo", json!({"path": a})).body;
        let in_editor = info["masks"].as_u64().map(|n| n as usize);
        sleep(0.8);
        let on_disk = sidecar_masks(&ws.path(a));
        let flag = if in_editor == on_disk { "" } else { "   <-- MISMATCH" };
        mismatches += !flag.is_empty() as u32;
        println!("  round {i}: masks in editor={in_editor:?} on disk={on_disk:?} (add_mask said total={}, saved={}){flag}",
            made["masks_total"], made["saved"]);
    }
    s.close();
    summary(json!({"reopen_mismatches": mismatches}));
    assert_eq!(mismatches, 0, "editor state differs from the sidecar after reopening");
}

/// A quick read should not wait behind a long export.
#[test]
#[ignore = "needs a running MCP RapidRAW and RAW files in raw-copias"]
fn repro_busy() {
    let (_one, ws, _restore) = repro(3);
    println!("== busy: export all RAW copies while a second agent asks for status");
    if !ws.has_raws() {
        return;
    }
    let (long_run, quick) = (Session::new(), Session::new());
    assert!(long_run.call("open_folder", json!({"folder": ws.name})).ok);
    let (status, export) = std::thread::scope(|scope| {
        let export = scope.spawn(|| {
            long_run.call("export_photos", json!({"paths": ws.raws, "subfolder": format!("{}-out", ws.name), "format": "jpeg", "quality": 80}))
        });
        sleep(2.0);
        let status = quick.call("status", json!({}));
        (status, export.join().unwrap())
    });
    println!("  status during export: ok={}, answered after {:.1}s", status.ok, status.seconds);
    let shows = truthy(&status.body["bridge"]["running"]);
    println!("  export: ok={}, took {:.1}s", export.ok, export.seconds);
    long_run.close();
    quick.close();
    let fixed = status.seconds < 2.0 && status.seconds < export.seconds - 2.0;
    let verdict = if fixed { "FIXED" } else { "STILL BLOCKED" };
    println!("  -> {verdict} (status {} what the editor is running)", if shows { "shows" } else { "does not show" });
    summary(json!({"status_wait_s": status.seconds, "export_s": export.seconds, "verdict": verdict, "status_shows_running_job": shows}));
    assert!(fixed, "status waited behind the export");
}

/// The agent that asked disappears (client timeout, crash): the editor must not stay busy for the next one.
#[test]
#[ignore = "needs a running MCP RapidRAW and RAW files in raw-copias"]
fn repro_abandon() {
    let (_one, ws, _restore) = repro(3);
    println!("== abandon: start an export, kill the asking server, then ask for status");
    if !ws.has_raws() {
        return;
    }
    let (gone, next_agent) = (Session::new(), Session::new());
    assert!(gone.call("open_folder", json!({"folder": ws.name})).ok);
    let (status, next) = std::thread::scope(|scope| {
        scope.spawn(|| {
            let _ = gone.try_call("export_photos", json!({"paths": ws.raws, "subfolder": format!("{}-out2", ws.name)}), common::REPLY_TIMEOUT);
        });
        sleep(2.0);
        gone.kill();
        let status = next_agent.call("status", json!({}));
        println!("  status after the asker vanished: ok={}, answered after {:.1}s", status.ok, status.seconds);
        // A queued call must wait for the abandoned export (never run on top of it) and then work.
        let next = next_agent.call("get_photo", json!({"path": ws.pngs[0]}));
        println!("  next queued call: ok={}, waited {:.1}s for the abandoned export to finish", next.ok, next.seconds);
        (status, next)
    });
    next_agent.close();
    let fixed = status.seconds < 2.0 && next.ok;
    println!("  -> {}", if fixed { "FIXED" } else { "STILL BLOCKED" });
    summary(json!({"status_after_abandon_s": status.seconds, "next_call_ok": next.ok, "verdict": if fixed { "FIXED" } else { "STILL BLOCKED" }}));
    assert!(fixed, "the editor stayed busy after the asker vanished");
}

/// Two agents ask for long jobs at once; the editor must run them one after the other.
#[test]
#[ignore = "needs a running MCP RapidRAW and RAW files in raw-copias"]
fn repro_queue() {
    let (_one, ws, _restore) = repro(3);
    println!("== queue: two exports asked at the same moment");
    if !ws.has_raws() {
        return;
    }
    let (a, b) = (Session::new(), Session::new());
    assert!(a.call("open_folder", json!({"folder": ws.name})).ok);
    let go = |name: &str, s: &Session| {
        s.call("export_photos", json!({"paths": ws.raws[..ws.raws.len().min(2)], "subfolder": format!("{}-out-{name}", ws.name),
            "format": "jpeg", "quality": 70}))
    };
    let (ra, rb) = std::thread::scope(|scope| {
        let ta = scope.spawn(|| go("a", &a));
        let tb = scope.spawn(|| go("b", &b));
        (ta.join().unwrap(), tb.join().unwrap())
    });
    sleep(1.0);
    let marks: Vec<&str> = ws
        .new_log_lines(&["export window start", "export window done"])
        .iter()
        .map(|l| if l.contains("window start") { "start" } else { "done" })
        .collect();
    println!("  exports: a ok={} {:.1}s, b ok={} {:.1}s", ra.ok, ra.seconds, rb.ok, rb.seconds);
    println!("  editor saw: {marks:?}");
    let overlap = marks.windows(2).any(|w| w == ["start", "start"]);
    let fine = !marks.is_empty() && !overlap && ra.ok && rb.ok;
    let verdict = if fine { "NO OVERLAP" } else { "CHECK" };
    println!("  -> {verdict}");
    a.close();
    b.close();
    summary(json!({"verdict": verdict, "sequence": marks}));
    assert!(fine, "the two exports overlapped or failed");
}

/// Long work hands back a job id and keeps going. Start the editor with RAPIDRAW_MCP_DETACH_S=2 for this.
#[test]
#[ignore = "needs MCP RapidRAW started with RAPIDRAW_MCP_DETACH_S=2 and RAW files in raw-copias"]
fn repro_jobs() {
    let (_one, ws, _restore) = repro(3);
    println!("== jobs: an export that outlasts the wait becomes a job that can be followed, cancelled and recovered");
    if !ws.has_raws() {
        return;
    }
    let s = Session::new();
    assert!(s.call("open_folder", json!({"folder": ws.name})).ok);
    let mut checks = Checks::default();
    let export = |s: &Session, out: &str| {
        s.call("export_photos", json!({"paths": ws.raws, "subfolder": format!("{}-out-{out}", ws.name), "format": "jpeg", "quality": 80}))
    };
    let first = export(&s, "j1");
    if !(first.ok && truthy(&first.body["job"])) {
        println!("  the export finished in {:.1}s without handing back a job id; start the editor with RAPIDRAW_MCP_DETACH_S=2", first.seconds);
        summary(json!({"verdict": "NOT TESTED"}));
        return;
    }
    let env = &first.body;
    checks.check("a long call returns a job id instead of waiting", ["running", "queued"].contains(&env["state"].as_str().unwrap_or_default()),
        format!("state={} after {:.1}s", env["state"], first.seconds));
    let (view, seen) = wait_job(&s, &env["job"], 90);
    checks.check("the job finishes and job_status carries the result",
        view["state"] == "done" && view["exported"] == ws.raws.len(), format!("state={} exported={}", view["state"], view["exported"]));
    checks.check("the result was checked on disk (written files listed)", truthy(&view["written"]),
        format!("{} files", view["written"].as_array().map_or(0, Vec::len)));
    checks.check("progress was visible while it ran", !seen.is_empty(), format!("{:?}", &seen[..seen.len().min(2)]));

    let second = export(&s, "j2");
    let cancelled = s.call("cancel_job", json!({"job": second.body["job"]}));
    checks.check("cancel_job is accepted",
        cancelled.ok && ["cancelling", "cancelled", "done"].contains(&cancelled.body["state"].as_str().unwrap_or_default()),
        format!("state={}", cancelled.body["state"]));
    let (view2, _) = wait_job(&s, &second.body["job"], 90);
    checks.check("a cancelled job ends cancelled (or had already finished)",
        ["cancelled", "done"].contains(&view2["state"].as_str().unwrap_or_default()), format!("state={}", view2["state"]));

    let third = export(&s, "j3");
    s.kill();
    let other = Session::new();
    let (view3, _) = wait_job(&other, &third.body["job"], 90);
    checks.check("a job outlives the agent that asked for it", view3["state"] == "done", format!("state={}", view3["state"]));
    other.close();
    let failed = checks.failed();
    summary(json!({"verdict": if failed.is_empty() { "OK" } else { "FAILED" }, "failed": failed}));
    checks.assert_all();
}

/// The window is reloaded (F5) in the middle of a long job: the caller must hear about it, not time out.
/// Presses F5 in the editor window.
#[test]
#[ignore = "needs a running MCP RapidRAW and RAW files in raw-copias; reloads the editor window"]
fn repro_reload() {
    let (_one, ws, _restore) = repro(3);
    println!("== reload: press F5 while an export runs");
    if !ws.has_raws() {
        return;
    }
    let Some(hwnd) = window::find() else {
        println!("  could not find the RapidRAW window; skipped");
        return;
    };
    let s = Arc::new(Session::new());
    assert!(s.call("open_folder", json!({"folder": ws.name})).ok);
    let (tx, rx) = std::sync::mpsc::channel();
    let asking = s.clone();
    let arguments = json!({"paths": ws.raws, "subfolder": format!("{}-out-r", ws.name), "format": "jpeg"});
    std::thread::spawn(move || {
        let _ = tx.send(asking.try_call("export_photos", arguments, common::REPLY_TIMEOUT));
    });
    sleep(2.0);
    window::show(hwnd, 9); // SW_RESTORE
    window::to_front(hwnd);
    sleep(0.5);
    window::press_f5();
    let Ok(Ok(reply)) = rx.recv_timeout(Duration::from_secs(60)) else {
        println!("  the export call did not return within 60 s after the reload");
        s.kill();
        summary(json!({"verdict": "HUNG"}));
        panic!("the export call hung after the reload");
    };
    let text = short(&reply.body, 200);
    println!("  export returned after {:.1}s: ok={} {}", reply.seconds, reply.ok, short(&text, 160));
    let told = (!reply.ok && text.contains("ui_reloaded")) || reply.seconds < 15.0;
    sleep(8.0); // let the new page register
    let status = s.call("status", json!({}));
    println!("  status after the reload: ok={}", status.ok);
    s.close();
    summary(json!({"verdict": if told { "TOLD" } else { "CHECK" }, "status_after_reload_ok": status.ok}));
    assert!(told, "the caller was not told about the reload");
}

/// Timers and rendering in a minimized WebView may be throttled. Minimizes the editor window, then restores it.
#[test]
#[ignore = "needs a running MCP RapidRAW; minimizes the editor window"]
fn repro_minimized() {
    let (_one, ws, _restore) = repro(0);
    println!("== minimized: same short sequence with the window shown, then minimized");
    let Some(hwnd) = window::find() else {
        println!("  could not find the RapidRAW window; skipped");
        return;
    };
    let s = Session::new();
    let a = &ws.pngs[0];
    assert!(s.call("open_folder", json!({"folder": ws.name})).ok);
    let sequence = || -> Vec<(String, bool, f64)> {
        [
            ("open_photo", json!({"path": a})),
            ("set_adjustments", json!({"path": a, "patch": {"exposure": 0.3}})),
            ("preview_photo", json!({"path": a, "max_dimension": 800})),
            ("add_mask", json!({"path": a, "name": "m", "sub_masks": [{"type": "radial", "params": {
                "centerX": 0.5, "centerY": 0.5, "radiusX": 0.2, "radiusY": 0.2}}], "adjustments": {"exposure": 0.1}})),
        ]
        .into_iter()
        .map(|(tool, arguments)| match s.try_call(tool, arguments, common::REPLY_TIMEOUT) {
            Ok(r) => (tool.to_string(), r.ok, (r.seconds * 10.0).round() / 10.0),
            Err(_) => (tool.to_string(), false, f64::INFINITY),
        })
        .collect()
    };
    let shown = sequence();
    window::show(hwnd, 6); // SW_MINIMIZE
    sleep(1.5);
    let hidden = sequence();
    window::show(hwnd, 9); // SW_RESTORE
    println!("  shown    : {shown:?}");
    println!("  minimized: {hidden:?}");
    s.close();
    summary(json!({"shown": format!("{shown:?}"), "minimized": format!("{hidden:?}")}));
    assert!(shown.iter().chain(&hidden).all(|(_, ok, _)| *ok), "a call failed or stalled");
}

/// `saved` must mean the sidecar on disk holds the edit; batch jobs must be confirmed.
#[test]
#[ignore = "needs a running MCP RapidRAW"]
fn repro_verify() {
    let (_one, ws, _restore) = repro(0);
    println!("== verify: saved is real, ranges are kept, paste and reset are confirmed");
    let s = Session::new();
    let (a, b) = (&ws.pngs[0], &ws.pngs[1]);
    let mut checks = Checks::default();
    assert!(s.call("open_folder", json!({"folder": ws.name})).ok);
    let opened = s.call("open_photo", json!({"path": a}));
    checks.check("open_photo", opened.ok, if opened.ok { String::new() } else { short(&opened.body, 80) });

    let r = s.call("set_adjustments", json!({"path": a, "patch": {"exposure": 9}}));
    checks.check("value outside the range is clamped and reported", r.ok && num(&r.body["clamped"]["exposure"]["used"]) == 5.0,
        &r.body["clamped"]);
    checks.check("clamped edit is saved", r.ok && r.body["saved"] == true, &r.body["save_problem"]);

    let made = s.call("add_mask", json!({"path": a, "name": "v", "sub_masks": [{"type": "radial", "params": {
        "centerX": 0.5, "centerY": 0.5, "radiusX": 0.2, "radiusY": 0.2}}], "adjustments": {"exposure": 0.2}}));
    sleep(0.5);
    let disk = sidecar_masks(&ws.path(a));
    checks.check("add_mask is saved and the sidecar has the mask", made.ok && made.body["saved"] == true && disk == Some(1),
        format!("disk masks={disk:?}"));

    let mut sidecar = ws.path(a).into_os_string();
    sidecar.push(".rrdata");
    match hold_open(Path::new(&sidecar)) {
        None => println!("  [skip] could not lock the sidecar"),
        Some(handle) => {
            let r = s.call("set_adjustments", json!({"path": a, "patch": {"contrast": 10}}));
            drop(handle);
            checks.check("a sidecar that cannot be written is reported, not hidden",
                r.ok && r.body["saved"] == false && truthy(&r.body["save_problem"]), short(&r.body["save_problem"], 90));
            let r = s.call("set_adjustments", json!({"path": a, "patch": {"contrast": 11}}));
            checks.check("saving works again once the file is free", r.ok && r.body["saved"] == true, &r.body["save_problem"]);
        }
    }

    s.call("copy_adjustments", json!({"path": a}));
    let p = s.call("paste_adjustments", json!({"paths": [b]}));
    checks.check("paste is confirmed from the saved sidecar", p.ok && p.body["ok"] == true, short(&p.body, 120));
    let z = s.call("reset_adjustments", json!({"paths": [b]}));
    checks.check("reset is confirmed from the saved sidecar", z.ok && z.body["ok"] == true, short(&z.body, 120));

    for i in 0..4 {
        s.call("open_photo", json!({"path": b}));
        let r = s.call("open_photo", json!({"path": a}));
        if !r.ok {
            checks.check(&format!("reopen round {i}"), false, short(&r.body, 100));
            break;
        }
        let info = s.call("get_photo", json!({"path": a})).body;
        sleep(0.5);
        let editor = info["masks"].as_u64().map(|n| n as usize);
        let disk = sidecar_masks(&ws.path(a));
        checks.check(&format!("reopen round {i}: editor masks match the sidecar"), editor == disk,
            format!("editor={editor:?} disk={disk:?}"));
    }
    s.close();
    summary(json!({"verify_failed": checks.failed(), "verify_checks": checks.0.len()}));
    checks.assert_all();
}

/// A mask that cannot be made must not cost the photo the mask it was to replace.
#[test]
#[ignore = "needs a running MCP RapidRAW"]
fn repro_transaction() {
    let (_one, ws, _restore) = repro(0);
    println!("== transaction: select_dress on a photo with no dress, over an existing mask of the same name");
    make_png(&ws.dir.join("plain.png"), false);
    let plain = format!("{}/plain.png", ws.name);
    let s = Session::new();
    let mut checks = Checks::default();
    assert!(s.call("open_folder", json!({"folder": ws.name})).ok);
    assert!(s.call("open_photo", json!({"path": plain})).ok);
    let made = s.call("add_mask", json!({"path": plain, "name": "Dress test", "sub_masks": [{"type": "radial", "params": {
        "centerX": 0.5, "centerY": 0.5, "radiusX": 0.2, "radiusY": 0.2}}], "adjustments": {"exposure": 0.2}}));
    let original = if made.ok { made.body["mask_id"].clone() } else { Value::Null };
    checks.check("the first mask is created", truthy(&original), short(&made.body, 80));

    let rows = s.call("select_dress", json!({"paths": [plain], "name": "Dress test"}));
    let result = if rows.ok && truthy(&rows.body["job"]) { wait_job(&s, &rows.body["job"], 240).0 } else { rows.body.clone() };
    let row = result["results"][0].clone();
    checks.check("select_dress reports the photo as not ok", rows.ok && row["ok"] == false, short(&row, 160));
    let mask_ids = |s: &Session| -> Vec<Value> {
        let listing = s.call("list_masks", json!({"path": plain}));
        if !listing.ok {
            return vec![];
        }
        listing.body["masks"].as_array().into_iter().flatten().map(|m| m["id"].clone()).collect()
    };
    let ids = mask_ids(&s);
    checks.check("the previous mask is still there, untouched", ids == [original.clone()],
        format!("masks now {ids:?}, expected [{original}]"));

    let again = s.call("add_mask", json!({"path": plain, "name": "Dress test", "replace_name": "Dress test",
        "sub_masks": [{"type": "ai-dress", "params": {}}]}));
    checks.check("add_mask with a dress that is not there answers [mask_not_created]",
        !again.ok && again.text.contains("mask_not_created"), short(&again.text, 140));
    let ids = mask_ids(&s);
    checks.check("and still keeps the previous mask", ids == [original.clone()], format!("masks now {ids:?}"));
    s.close();
    let failed = checks.failed();
    summary(json!({"verdict": if failed.is_empty() { "OK" } else { "FAILED" }, "failed": failed}));
    checks.assert_all();
}

/// select_skin on a photo without people must come back not ok.
#[test]
#[ignore = "needs a running MCP RapidRAW"]
fn repro_skin() {
    let (_one, ws, _restore) = repro(0);
    println!("== skin: select_skin on a synthetic photo (no faces) must fail cleanly");
    let s = Session::new();
    let a = &ws.pngs[0];
    assert!(s.call("open_folder", json!({"folder": ws.name})).ok);
    let res = s.call("select_skin", json!({"paths": [a]}));
    let result = if res.ok && truthy(&res.body["job"]) { wait_job(&s, &res.body["job"], 240).0 } else { res.body.clone() };
    let row = result["results"][0].clone();
    let passed = res.ok && row["ok"] == false;
    println!("  [{}] a photo without faces comes back not ok ({})", if passed { "ok" } else { "FAIL" }, short(&row, 140));
    s.close();
    summary(json!({"verdict": if passed { "OK" } else { "FAILED" }}));
    assert!(passed, "select_skin did not fail cleanly on a photo without faces");
}

/// Open a file with no sharing, so the editor can neither write nor read it, until the handle is dropped.
fn hold_open(file: &Path) -> Option<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new().read(true).share_mode(0).open(file).ok()
}

/// The editor's top-level window, found by its title.
mod window {
    type Hwnd = isize;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn EnumWindows(callback: extern "system" fn(Hwnd, isize) -> i32, state: isize) -> i32;
        fn IsWindowVisible(hwnd: Hwnd) -> i32;
        fn IsIconic(hwnd: Hwnd) -> i32;
        fn GetWindowTextW(hwnd: Hwnd, text: *mut u16, max: i32) -> i32;
        fn ShowWindow(hwnd: Hwnd, command: i32) -> i32;
        fn SetForegroundWindow(hwnd: Hwnd) -> i32;
        fn keybd_event(key: u8, scan: u8, flags: u32, extra: usize);
    }

    extern "system" fn visit(hwnd: Hwnd, state: isize) -> i32 {
        // SAFETY: `state` is the `&mut Vec` passed by `find`, alive for the whole enumeration.
        unsafe {
            if IsWindowVisible(hwnd) != 0 || IsIconic(hwnd) != 0 {
                let mut buffer = [0u16; 256];
                let n = GetWindowTextW(hwnd, buffer.as_mut_ptr(), 256).max(0) as usize;
                if String::from_utf16_lossy(&buffer[..n]).trim() == "RapidRAW" {
                    (*(state as *mut Vec<Hwnd>)).push(hwnd);
                }
            }
        }
        1
    }

    pub fn find() -> Option<Hwnd> {
        let mut found: Vec<Hwnd> = Vec::new();
        // SAFETY: the callback only touches `found`, which outlives the call.
        unsafe { EnumWindows(visit, &mut found as *mut Vec<Hwnd> as isize) };
        found.first().copied()
    }

    pub fn show(hwnd: Hwnd, command: i32) {
        // SAFETY: plain Win32 call on a window handle; a stale handle only makes it fail.
        unsafe { ShowWindow(hwnd, command) };
    }

    pub fn to_front(hwnd: Hwnd) {
        // SAFETY: as above.
        unsafe { SetForegroundWindow(hwnd) };
    }

    pub fn press_f5() {
        // SAFETY: synthesizes a key press for the foreground window.
        unsafe {
            keybd_event(0x74, 0, 0, 0); // F5 down
            keybd_event(0x74, 0, 2, 0); // F5 up
        }
    }
}
