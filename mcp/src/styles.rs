//! Named editing styles and the default one. A style is a recipe in phases that the agent follows photo by photo
//! (it is judgement, not a fixed set of slider values), so "edit my photos" can mean "edit them in xmode" without
//! the user repeating the recipe every session.
//!
//! Styles live in `%APPDATA%\RapidRAW-MCP\styles.json`: `{"default": "xmode", "styles": [{name, description, phases}]}`.
//! `xmode` is built in and always available; a saved style with the same name overrides it, and deleting that
//! override brings the built-in one back.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

pub const BUILTIN: &str = "xmode";

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Phase {
    pub title: String,
    pub how: String,
    #[serde(default)]
    pub tools: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Style {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub phases: Vec<Phase>,
}

#[derive(Default, Deserialize, Serialize)]
struct File {
    #[serde(default)]
    default: Option<String>,
    #[serde(default)]
    styles: Vec<Style>,
}

fn phase(title: &str, how: &str, tools: &[&str]) -> Phase {
    Phase { title: title.into(), how: how.into(), tools: tools.iter().map(|t| t.to_string()).collect() }
}

/// The built-in style: six phases, from a clean start and a diagnosis of the whole frame (and of the whole set) to a
/// detail pass that makes the session feel like one. Tone comes before masks, masks before colour, colour before detail.
pub fn xmode() -> Style {
    Style {
        name: BUILTIN.into(),
        description: "Six phases: reset + AgX; a diagnosis of the whole frame (and of the whole set when there are several photos) with every scope before touching anything, ending in an intention agreed with the user (their wishes weighed against what is possible, or a question with options when they gave none); tone with the parametric curve and basic exposure only; a few creative masks; colour with every colour tool; and a detail and creative pass (presence, sharpening, noise, effects, vignette, grain) that makes the set one.".into(),
        phases: vec![
            phase(
                "Phase 1: clean start with AgX",
                "Start every photo from zero and always use the AgX tone mapper. reset_adjustments clears everything, including masks and crop; if the photo already has a crop or masks the user wants to keep, use style_photo with reset true instead (it clears tone, colour, HSL, grading and curves and keeps masks, crop and detail settings). Then set_adjustments {toneMapper: \"agx\"}. Nothing else: no slider is touched in this phase.",
                &["reset_adjustments", "style_photo", "set_adjustments"],
            ),
            phase(
                "Phase 2: diagnosis of the whole frame and of the whole set, then agree the goal with the user",
                "Change nothing in this phase: look, measure, think. (a) The whole set first, once, when more than one photo is being edited: see how all of them look with only AgX before deciding anything about one. assess_photos on all of them (batches of at most 150) gives exposure, clipping and sharpness per photo; review_set in sheets of up to 24 shows them side by side (use as reference the photo that best represents the session; for 200 photos that is about nine sheets). From that, group the photos by scene and light (daylight, shade, indoor, flash, night, backlight), note the outliers (much darker, brighter, warmer or cooler than their group), pick the hero photo of each group, and write in a few lines what the whole set should feel like. (b) Then each photo, judged as a whole picture, not by sections or people: preview_photo to see it with only AgX; measure_regions with NO regions (the whole frame) and scopes [\"all\"] for the histogram, RGB histogram, waveform, RGB parade, vectorscope, false colour and luma; get_adjustments to see the parametric curve and every value as they stand (after the reset the curve is flat: that is the clean starting point). (c) Think, then write the intention for this photo in two to four lines before going on: what it is about, where the eye must go, what is wrong with its light (clipped, flat, muddy, a cast), what competes with the subject, and how it should feel next to the rest of its group. (d) Agree the goal with the user before editing, once for the set (not photo by photo). Tell them in a few lines what the diagnosis found (the groups, the light, the problems, the outliers) and what is possible with these photos and what is not (a flat overcast photo can gain contrast but not golden-hour light; a clipped sky cannot get its detail back; heavy noise limits how far the shadows can open). If the user already said what they want (a look, a feeling, a reference, \"cinematic\", \"bright and airy\"), weigh it against the diagnosis now: say how you will reach it, where it will fall short and why, and adjust the intention to it. If they did not, ask what they want to achieve and offer two or three concrete directions drawn from what you found, then wait for the answer. Only a photo that cannot follow the agreed goal goes back to the user, with the reason. Phases 3 to 6 serve this agreed intention.",
                &["assess_photos", "review_set", "preview_photo", "measure_regions", "get_adjustments", "analyze_photo"],
            ),
            phase(
                "Phase 3: first edit, tone only: parametric curve and basic exposure",
                "Carry out the tonal part of the intention with nothing but the parametric luma curve and basic exposure. Allowed: set_adjustments {curveMode: \"parametric\", parametricCurve: {luma: {darks, shadows, lights, highlights, whiteLevel, blackLevel}}} (split1/split2/split3 move the region boundaries) and the global exposure, contrast, whites and blacks. Not in this phase: highlights and shadows (they fight the curve), any colour (the red/green/blue curves, temperature, tint, saturation, HSL, grading), masks and detail. Measure the whole frame again with measure_regions (no regions, scopes [\"all\"]) and compare it with the diagnosis: the histogram should sit where the intention wants it, with no clipping the intention did not ask for. To land a level exactly, auto_grade can move exposure to a target. One or two corrections at most, then preview_photo to look.",
                &["set_adjustments", "measure_regions", "auto_grade", "preview_photo"],
            ),
            phase(
                "Phase 4: a few masks, used creatively",
                "Only the masks the intention asks for; often two or three are enough and a photo may need none. Any kind is allowed: radial and linear (add_mask) for a vignette shaped to the composition, to darken or calm the background or to lead the eye with light; AI masks (ai-subject, ai-sky, select_dress, select_skin) when something must be selected exactly. Be creative with where the light goes, but keep it invisible: the eye should go to the subject and the viewer should not see a mask. Name each mask and check it with mask_overlay when it is not obvious. To set the separation by measurement, auto_grade with a step for the subject and a step for the background mask (apply_to that mask, a target in stops vs the subject step, for example -0.6 to -1.2) puts the background exactly that far below it; dry_run first if unsure. Colour inside the masks waits for phase 5.",
                &["add_mask", "update_mask", "mask_overlay", "auto_grade", "measure_regions", "preview_photo"],
            ),
            phase(
                "Phase 5: colour, with every colour tool",
                "Now every colour tool is allowed: temperature and tint, the red/green/blue channels of the curve, hsl (the colour mixer: hue, saturation, luminance per colour family), colorGrading (shadows, midtones, highlights), vibrance and saturation, and colour inside the masks from phase 4. Follow the intention: tame the colour that dominates the frame without being the subject (green foliage, a coloured wall, a blue cast from the light), give shadows and highlights a deliberate, restrained tint, and keep the photo in line with its group. Check the whole frame with measure_regions (no regions, scopes [\"all\"]): the RGB parade shows a cast, the vectorscope where the colours sit. When there are people, also measure the face (face: true) for skin only: the vectorscope angle against the skin line says whether the skin drifts to green or magenta. auto_grade can pull warm_minus_cool, green_minus_magenta or saturation_pct of a region to a target. preview_photo side_by_side to look.",
                &["set_adjustments", "update_mask", "measure_regions", "auto_grade", "analyze_photo", "preview_photo"],
            ),
            phase(
                "Phase 6: detail, creative pass and unity of the set",
                "Finish each photo with detail and effects: presence (clarity, texture, structure, dehaze), sharpening, luma and colour noise reduction, the creative effects, vignette and grain (describe_adjustments gives the exact names and ranges). Check sharpening and noise at about 100% with preview_photo region on the subject. Then look at the whole set again, as at the start of phase 2: review_set in sheets of up to 24 with the hero photo of each group as the reference, and bring the outliers to the same look (same blacks, same whites, same warmth, same grain and vignette across a group). Finish with a short report to the user: the intention of the set, what each phase did, and which photos needed special care.",
                &["set_adjustments", "describe_adjustments", "preview_photo", "review_set", "measure_regions"],
            ),
        ],
    }
}

pub fn path() -> Option<PathBuf> {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|h| h.join("AppData").join("Roaming")))?;
    Some(base.join("RapidRAW-MCP").join("styles.json"))
}

fn read(path: &Path) -> File {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn write(path: &Path, file: &File) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Could not create {}: {e}", dir.display()))?;
    }
    let text = serde_json::to_vec_pretty(file).map_err(|e| e.to_string())?;
    // Write beside the file and rename, so a crash never leaves half a styles file.
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text).map_err(|e| format!("Could not write {}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Could not replace {}: {e}", path.display()))
}

/// Names are compared without case or surrounding spaces ("XMode " is xmode).
pub fn normalize(name: &str) -> String {
    name.trim().to_lowercase()
}

fn valid_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

/// Every style: the built-in one (unless overridden) plus the saved ones.
fn all(file: &File) -> Vec<Style> {
    let mut out: Vec<Style> = Vec::new();
    if !file.styles.iter().any(|s| normalize(&s.name) == BUILTIN) {
        out.push(xmode());
    }
    out.extend(file.styles.iter().cloned());
    out
}

fn default_name(file: &File, styles: &[Style]) -> String {
    file.default
        .as_deref()
        .map(normalize)
        .filter(|d| styles.iter().any(|s| normalize(&s.name) == *d))
        .unwrap_or_else(|| BUILTIN.to_string())
}

pub fn list(path: &Path) -> Value {
    let file = read(path);
    let styles = all(&file);
    let default = default_name(&file, &styles);
    json!({
        "default": default,
        "styles": styles.iter().map(|s| json!({
            "name": s.name,
            "description": s.description,
            "phases": s.phases.iter().map(|p| p.title.clone()).collect::<Vec<_>>(),
            "builtin": normalize(&s.name) == BUILTIN && !file.styles.iter().any(|f| normalize(&f.name) == BUILTIN),
        })).collect::<Vec<_>>(),
        "file": path.display().to_string(),
    })
}

pub fn get(path: &Path, name: &str) -> Result<Value, String> {
    let file = read(path);
    let styles = all(&file);
    let want = normalize(name);
    styles
        .iter()
        .find(|s| normalize(&s.name) == want)
        .map(|s| serde_json::to_value(s).unwrap_or_default())
        .ok_or_else(|| format!("Unknown style: {name}. Use list_styles."))
}

pub fn save(path: &Path, mut style: Style, make_default: bool) -> Result<Value, String> {
    style.name = normalize(&style.name);
    if !valid_name(&style.name) {
        return Err("Style names use letters, digits, '.', '_' and '-' (up to 40 characters), for example xmode or boda-2".into());
    }
    if style.phases.is_empty() || style.phases.iter().any(|p| p.title.trim().is_empty() || p.how.trim().is_empty()) {
        return Err("A style needs at least one phase, and every phase needs a title and a how".into());
    }
    let mut file = read(path);
    let replaced = file.styles.iter().any(|s| normalize(&s.name) == style.name);
    file.styles.retain(|s| normalize(&s.name) != style.name);
    let name = style.name.clone();
    file.styles.push(style);
    if make_default {
        file.default = Some(name.clone());
    }
    write(path, &file)?;
    Ok(json!({"saved": name, "replaced": replaced, "default": default_name(&file, &all(&file))}))
}

pub fn set_default(path: &Path, name: &str) -> Result<Value, String> {
    let mut file = read(path);
    let want = normalize(name);
    if !all(&file).iter().any(|s| normalize(&s.name) == want) {
        return Err(format!("Unknown style: {name}. Use list_styles."));
    }
    file.default = Some(want.clone());
    write(path, &file)?;
    Ok(json!({"default": want}))
}

pub fn delete(path: &Path, name: &str) -> Result<Value, String> {
    let mut file = read(path);
    let want = normalize(name);
    if !file.styles.iter().any(|s| normalize(&s.name) == want) {
        return Err(if want == BUILTIN {
            "xmode is built in and cannot be deleted (a saved xmode of your own can be: that brings the built-in one back)".to_string()
        } else {
            format!("Unknown style: {name}. Use list_styles.")
        });
    }
    file.styles.retain(|s| normalize(&s.name) != want);
    if file.default.as_deref().map(normalize).as_deref() == Some(want.as_str()) && want != BUILTIN {
        file.default = None;
    }
    write(path, &file)?;
    let default = default_name(&file, &all(&file));
    Ok(json!({"deleted": want, "default": default}))
}

/// The style a goal asks for. A style named in the goal wins (`explicit` true); otherwise the default one.
pub fn resolve(path: &Path, goal: &str) -> (Style, bool) {
    let file = read(path);
    let styles = all(&file);
    let goal = goal.to_lowercase();
    let mentioned = styles
        .iter()
        .filter(|s| mentions(&goal, &normalize(&s.name)))
        .max_by_key(|s| s.name.len());
    if let Some(s) = mentioned {
        return (s.clone(), true);
    }
    let default = default_name(&file, &styles);
    let style = styles.into_iter().find(|s| normalize(&s.name) == default).unwrap_or_else(xmode);
    (style, false)
}

/// `name` appears in `goal` as a word of its own ("estilo xmode", "xmode.", not "ximodex").
fn mentions(goal: &str, name: &str) -> bool {
    let mut from = 0;
    while let Some(i) = goal[from..].find(name) {
        let start = from + i;
        let end = start + name.len();
        let word = |c: char| c.is_alphanumeric() || matches!(c, '_' | '-');
        let before = goal[..start].chars().next_back().is_none_or(|c| !word(c));
        let after = goal[end..].chars().next().is_none_or(|c| !word(c));
        if before && after {
            return true;
        }
        from = end;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("rrmcp-styles-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir.join("styles.json")
    }

    fn mine(name: &str) -> Style {
        Style { name: name.into(), description: "x".into(), phases: vec![phase("One", "do it", &[])] }
    }

    #[test]
    fn xmode_exists_and_is_the_default_without_any_file() {
        let p = temp("fresh");
        let l = list(&p);
        assert_eq!(l["default"], "xmode");
        assert_eq!(l["styles"][0]["name"], "xmode");
        assert_eq!(l["styles"][0]["builtin"], true);
        assert_eq!(l["styles"][0]["phases"].as_array().unwrap().len(), 6);
        let (s, explicit) = resolve(&p, "edita mis fotos");
        assert!(s.name == "xmode" && !explicit);
    }

    #[test]
    fn xmode_phases_say_what_the_user_asked_for() {
        let text = xmode().phases.iter().map(|p| p.how.clone()).collect::<Vec<_>>().join(" ");
        for must in ["toneMapper", "agx", "parametric", "radial", "linear", "colorGrading", "hsl", "reset_adjustments"] {
            assert!(text.contains(must), "xmode lacks {must}");
        }
    }

    #[test]
    fn xmode_diagnoses_the_whole_frame_and_the_whole_set_before_editing() {
        let x = xmode();
        let diagnosis = &x.phases[1].how;
        for must in ["NO regions", "scopes [\"all\"]", "get_adjustments", "assess_photos", "review_set", "intention", "Change nothing", "already said what they want", "ask what they want", "what is possible", "wait for the answer"] {
            assert!(diagnosis.contains(must), "diagnosis lacks {must}");
        }
        // Tone first, without colour; colour waits for its own phase; detail and the set come last.
        assert!(x.phases[2].how.contains("Not in this phase") && x.phases[2].how.contains("exposure"));
        assert!(x.phases[4].how.contains("every colour tool") && x.phases[4].how.contains("face: true"));
        for must in ["sharpening", "noise", "vignette", "grain", "review_set"] {
            assert!(x.phases[5].how.contains(must), "detail phase lacks {must}");
        }
    }

    #[test]
    fn a_saved_style_can_become_the_default_and_back() {
        let p = temp("default");
        save(&p, mine("boda"), true).unwrap();
        assert_eq!(list(&p)["default"], "boda");
        assert_eq!(resolve(&p, "edita mis fotos").0.name, "boda");
        assert_eq!(resolve(&p, "edita mis fotos en xmode").0.name, "xmode");
        set_default(&p, "XMode").unwrap();
        assert_eq!(resolve(&p, "edita").0.name, "xmode");
        delete(&p, "boda").unwrap();
        assert_eq!(list(&p)["styles"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn deleting_the_default_falls_back_to_xmode_and_xmode_itself_stays() {
        let p = temp("delete");
        save(&p, mine("boda"), true).unwrap();
        let r = delete(&p, "boda").unwrap();
        assert_eq!(r["default"], "xmode");
        assert!(delete(&p, "xmode").is_err());
        assert!(set_default(&p, "nope").is_err());
    }

    #[test]
    fn overriding_xmode_and_deleting_the_override_restores_it() {
        let p = temp("override");
        save(&p, mine("xmode"), false).unwrap();
        assert_eq!(get(&p, "xmode").unwrap()["phases"].as_array().unwrap().len(), 1);
        assert_eq!(list(&p)["styles"][0]["builtin"], false);
        delete(&p, "xmode").unwrap();
        assert_eq!(get(&p, "xmode").unwrap()["phases"].as_array().unwrap().len(), 6);
    }

    #[test]
    fn bad_styles_are_refused() {
        let p = temp("bad");
        assert!(save(&p, mine("con espacios"), false).is_err());
        assert!(save(&p, Style { name: "ok".into(), description: String::new(), phases: vec![] }, false).is_err());
        assert!(save(&p, Style { name: "ok".into(), description: String::new(), phases: vec![phase("", "x", &[])] }, false).is_err());
    }

    #[test]
    fn a_style_is_found_only_as_a_word() {
        assert!(mentions("edita mis fotos estilo xmode", "xmode"));
        assert!(mentions("usa xmode.", "xmode"));
        assert!(!mentions("ximodex", "xmode"));
        assert!(!mentions("xmode2", "xmode"));
    }

    #[test]
    fn a_broken_file_does_not_break_the_server() {
        let p = temp("broken");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "{ not json").unwrap();
        assert_eq!(list(&p)["default"], "xmode");
    }
}
