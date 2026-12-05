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

/// The built-in style: five phases, from a clean start to a pass that makes the session feel like one.
pub fn xmode() -> Style {
    Style {
        name: BUILTIN.into(),
        description: "Five phases per photo: reset + AgX, parametric curves for the main subject, radial/linear masks (custom vignette and background separation), colour with colour grading and the colour mixer, and a creative pass so the whole session feels like one.".into(),
        phases: vec![
            phase(
                "Phase 1: clean start with AgX",
                "Start every photo from zero and always use the AgX tone mapper. reset_adjustments clears everything, including masks and crop; if the photo already has a crop or masks the user wants to keep, use style_photo with reset true instead (it clears tone, colour, HSL, grading and curves and keeps masks, crop and detail). Then set_adjustments {toneMapper: \"agx\"}. Nothing else yet: look at the photo with preview_photo and note what the subject is (face, people, product, object) and what its light is doing.",
                &["reset_adjustments", "style_photo", "set_adjustments", "preview_photo"],
            ),
            phase(
                "Phase 2: parametric curves on the main subject",
                "Work out what the photo is about and make THAT look right with the parametric curve, not with the global sliders: set_adjustments {curveMode: \"parametric\", parametricCurve: {luma: {darks, shadows, lights, highlights, whiteLevel, blackLevel}}} (split1/split2/split3 move the region boundaries; red/green/blue exist for casts). For a face or people: keep skin luminance clean and open, protect the highlights on the forehead and cheeks, give the shadows depth without muddying the eyes. For a product or object: shape the light so its form and material read, with a clear highlight and a held black. Measure instead of guessing: measure_regions with the face (face: true) and the rest (outside: true) gives the histogram, the level in stops and the skin colour of each; add scopes [\"all\"] to see waveform, RGB parade, vectorscope (the skin line) and false colour. If the user has a reference photo they like, measure its face and background the same way and use those figures as the targets; otherwise keep the face where this photo's light puts it and fix only what is wrong (clipped, muddy, off the skin line). To land a level exactly, auto_grade moves the sliders until the measurement reaches the target. One or two corrections at most, then preview_photo to look.",
                &["set_adjustments", "measure_regions", "auto_grade", "analyze_photo", "preview_photo"],
            ),
            phase(
                "Phase 3: masks to separate the subject from the rest",
                "Use only radial and linear masks (add_mask) to build a custom vignette and to darken or de-emphasise the background and anything that competes with the subject; the subject stays brightest and cleanest. Place them by the photo's own composition (centre the radial on the subject, feather it wide, invert as needed) instead of a standard vignette. If something must be selected to improve the edit (the subject, the sky, a dress, skin), you may use an AI mask (ai-subject, ai-sky, select_dress, select_skin) as well, but radial and linear are the default. Name each mask, check it with mask_overlay when it is not obvious, and keep local changes subtle: the eye should go to the subject, the viewer should not see a mask. Set the separation by measurement: auto_grade with a step for the face and a step for the background mask (apply_to that mask, target vs the face step, for example -0.6 to -1.2 stops unless the user's reference says otherwise) puts the background exactly that far below the subject; dry_run first if unsure.",
                &["add_mask", "mask_overlay", "update_mask", "auto_grade", "measure_regions", "preview_photo"],
            ),
            phase(
                "Phase 4: colour with colour grading and the colour mixer",
                "Colour is decided photo by photo with colorGrading (shadows, midtones, highlights) and hsl (the colour mixer: hue, saturation, luminance per colour family), through set_adjustments. Keep skin natural, tame the colour that dominates the frame without being the subject (green foliage, a coloured wall, blue cast from the light), and give shadows and highlights a deliberate, restrained tint. Check the result with measure_regions (the vectorscope shows how far the skin sits from the skin line, the RGB parade shows a cast, warm_minus_cool and green_minus_magenta say which way) and preview_photo side_by_side; auto_grade can pull a region's warmth, tint or saturation to a target.",
                &["set_adjustments", "measure_regions", "auto_grade", "analyze_photo", "preview_photo"],
            ),
            phase(
                "Phase 5: creative pass, photo by photo, as one session",
                "Look at each photo again and fix the small things: highlights that burn, shadows that are dead or too open, warmth that drifts from the others, the brightest spot that pulls the eye away from the subject. Then judge the whole set together (preview several, or review_set against the best photo as the reference) and bring the outliers to the same look: same blacks, same whites, same warmth. Finish with a short report to the user of what each phase did and which photos needed special care.",
                &["set_adjustments", "preview_photo", "review_set"],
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
        assert_eq!(l["styles"][0]["phases"].as_array().unwrap().len(), 5);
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
        assert_eq!(get(&p, "xmode").unwrap()["phases"].as_array().unwrap().len(), 5);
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
