// The small controllers that move sliders until a render reaches a measured target. The webview renders and measures;
// these decide the next slider values. Their state travels as JSON between rounds, so nothing is kept here.

use super::js::{clamp, num, round, round1, sign};
use super::look::{Look, Targets};
use super::palette::Chroma;
use serde::{Deserialize, Serialize};
use std::f64::consts::PI;
use std::sync::LazyLock;

/// One slider driven toward a measured figure. The response of a slider differs per photo, so the gain (figure
/// units per slider unit) starts from a prior and is re-estimated from the last step, sign included.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Knob {
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub gain: f64,
    pub max_step: f64,
    /// |gain| at the start; filled in when the webview creates a knob without it.
    #[serde(default)]
    pub prior: Option<f64>,
    /// The gain the knob was made with, to make it again from a value.
    #[serde(default)]
    pub start_gain: Option<f64>,
    #[serde(default)]
    pub last_x: Option<f64>,
    #[serde(default)]
    pub last_m: f64,
}

impl Knob {
    pub fn new(value: f64, min: f64, max: f64, gain: f64, max_step: f64) -> Knob {
        Knob { value, min, max, gain, max_step, prior: Some(gain.abs()), start_gain: Some(gain), last_x: None, last_m: 0.0 }
    }

    fn filled(mut self) -> Knob {
        self.prior.get_or_insert(self.gain.abs());
        self.start_gain.get_or_insert(self.gain);
        self
    }

    /// The same knob made afresh at another value.
    fn remade(&self, value: f64) -> Knob {
        Knob::new(value, self.min, self.max, self.start_gain.unwrap_or(self.gain), self.max_step)
    }

    /// `learn` false skips re-estimating the gain from this step: another slider moved a lot at the same time, so the
    /// change in the figure is not this slider's alone.
    pub fn step(&mut self, measured: f64, target: f64, damping: f64, learn: bool) -> f64 {
        let prior = *self.prior.get_or_insert(self.gain.abs());
        if let Some(last_x) = self.last_x.filter(|x| learn && (self.value - x).abs() > 0.2) {
            let seen = (measured - self.last_m) / (self.value - last_x);
            if seen.abs() > 0.15 * prior {
                self.gain = sign(seen) * clamp(seen.abs(), 0.25 * prior, 4.0 * prior);
            }
        }
        self.last_x = Some(self.value);
        self.last_m = measured;
        self.value = clamp(self.value + clamp((damping * (target - measured)) / self.gain, -self.max_step, self.max_step), self.min, self.max);
        self.value
    }
}

// How the grading hue wheel (HSV hue, full saturation) shows up in the two colour axes. Fitted once from the wheel
// itself so a wanted colour shift can be turned into a hue and a strength.
struct Wheel {
    j: [[f64; 2]; 2],
    inv: [[f64; 2]; 2],
}

static WHEEL: LazyLock<Wheel> = LazyLock::new(|| {
    let to_rgb = |h: f64| -> [f64; 3] {
        let x = 1.0 - (((h / 60.0) % 2.0) - 1.0).abs();
        let t = [[1.0, x, 0.0], [x, 1.0, 0.0], [0.0, 1.0, x], [0.0, x, 1.0], [x, 0.0, 1.0], [1.0, 0.0, x]];
        t[((h / 60.0).floor() as usize).min(5)]
    };
    // Least squares of [warm, green] = J [cos h, sin h] over the wheel.
    let (mut cc, mut ss, mut cu, mut su, mut cv, mut sv) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
    let mut h = 0.0;
    while h < 360.0 {
        let [r, g, b] = to_rgb(h);
        let c = (h * PI / 180.0).cos();
        let s = (h * PI / 180.0).sin();
        let u = r - b;
        let v = g - (r + b) / 2.0;
        cc += c * c;
        ss += s * s;
        cu += c * u;
        su += s * u;
        cv += c * v;
        sv += s * v;
        h += 5.0;
    }
    let j = [[cu / cc, su / ss], [cv / cc, sv / ss]];
    let det = j[0][0] * j[1][1] - j[0][1] * j[1][0];
    let inv = [[j[1][1] / det, -j[0][1] / det], [-j[1][0] / det, j[0][0] / det]];
    Wheel { j, inv }
});

/// Colour grading of one tonal zone driven toward a wanted cast relative to the midtones. The state is a point on the
/// wheel (x, y); hue is its angle and saturation its length. `gain` converts saturation to measured colour units.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Grade {
    pub x: f64,
    pub y: f64,
    gain: f64,
    max_sat: f64,
    last_predicted: Option<Chroma>,
    last_measured: Option<Chroma>,
}

impl Grade {
    pub fn new(gain: f64, max_sat: f64) -> Grade {
        Grade { x: 0.0, y: 0.0, gain, max_sat, last_predicted: None, last_measured: None }
    }

    pub fn hue(&self) -> f64 {
        round(((self.y.atan2(self.x) * 180.0) / PI + 360.0) % 360.0)
    }

    pub fn saturation(&self) -> f64 {
        round(self.x.hypot(self.y) * 10.0) / 10.0
    }

    pub fn step(&mut self, measured: Chroma, target: Chroma, damping: f64) {
        let w = &*WHEEL;
        if let (Some(p), Some(last)) = (self.last_predicted, self.last_measured) {
            let moved = [measured[0] - last[0], measured[1] - last[1]];
            let along = (moved[0] * p[0] + moved[1] * p[1]) / (p[0] * p[0] + p[1] * p[1]).max(1e-6);
            if p[0].hypot(p[1]) > 0.5 {
                self.gain *= clamp(along, 0.5, 2.0);
            }
        }
        let want = [target[0] - measured[0], target[1] - measured[1]];
        let dx = (w.inv[0][0] * want[0] + w.inv[0][1] * want[1]) / self.gain;
        let dy = (w.inv[1][0] * want[0] + w.inv[1][1] * want[1]) / self.gain;
        self.last_measured = Some(measured);
        self.last_predicted = Some([
            self.gain * (w.j[0][0] * damping * dx + w.j[0][1] * damping * dy),
            self.gain * (w.j[1][0] * damping * dx + w.j[1][1] * damping * dy),
        ]);
        self.x += damping * dx;
        self.y += damping * dy;
        let length = self.x.hypot(self.y);
        if length > self.max_sat {
            self.x *= self.max_sat / length;
            self.y *= self.max_sat / length;
        }
    }
}

// match_style tries at most this many renders per photo to reach its targets.
const MATCH_ROUNDS: u32 = 7;
// match_style never lets the lightest 5% of a photo go above this while brightening it.
const HEADROOM: f64 = 238.0;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct HueSat {
    hue: f64,
    saturation: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradingPatch {
    shadows: HueSat,
    highlights: HueSat,
}

/// The sliders match_style sets, in the order the reply lists them.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StylePatch {
    #[serde(skip_serializing_if = "Option::is_none")]
    exposure: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    contrast: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    highlights: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blacks: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    temperature: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tint: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    saturation: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    vibrance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    color_grading: Option<GradingPatch>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StyleKnobs {
    exposure: Knob,
    contrast: Knob,
    highlights: Knob,
    blacks: Knob,
    temperature: Knob,
    tint: Knob,
    saturation: Knob,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StyleBest {
    patch: StylePatch,
    look: Look,
    score: f64,
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Groups {
    tone: bool,
    color: bool,
    grading: bool,
    saturation: bool,
}

impl Groups {
    pub fn from_names(names: &[String]) -> Groups {
        let has = |n: &str| names.iter().any(|x| x == n);
        Groups { tone: has("tone"), color: has("color"), grading: has("grading"), saturation: has("saturation") }
    }
}

/// match_style's loop for one photo: the state between two renders.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct StyleSolver {
    knobs: StyleKnobs,
    shadows: Grade,
    highlights: Grade,
    groups: Groups,
    target: Targets,
    rounds: u32,
    best: Option<StyleBest>,
    /// The patch whose render the next step measures.
    pub patch: StylePatch,
}

struct Miss {
    name: &'static str,
    got: f64,
    want: f64,
    tol: f64,
    below: bool,
}

impl Miss {
    fn amount(&self) -> f64 {
        let d = self.got - self.want;
        if self.below { d.max(0.0) } else { d.abs() }
    }
}

/// What a step of match_style decided.
#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum StyleStep {
    /// Render this patch and step again.
    Next { solver: StyleSolver },
    /// The best candidate of all rounds.
    Done { patch: StylePatch, look: Look, rounds: u32, missed: Vec<String> },
}

impl StyleSolver {
    pub fn new(target: Targets, groups: Groups) -> StyleSolver {
        let mut s = StyleSolver {
            knobs: StyleKnobs {
                exposure: Knob::new(0.0, -1.5, 1.5, 35.0, 0.5),
                contrast: Knob::new(0.0, -50.0, 50.0, 0.35, 12.0),
                highlights: Knob::new(0.0, -100.0, 30.0, 0.35, 20.0),
                blacks: Knob::new(0.0, -50.0, 50.0, 0.25, 12.0),
                temperature: Knob::new(0.0, -60.0, 60.0, 1.2, 10.0),
                tint: Knob::new(0.0, -60.0, 60.0, -0.8, 10.0),
                saturation: Knob::new(0.0, -60.0, 60.0, 0.25, 12.0),
            },
            shadows: Grade::new(0.08, 20.0),
            highlights: Grade::new(0.15, 20.0),
            groups,
            target,
            rounds: 0,
            best: None,
            patch: StylePatch::default(),
        };
        s.patch = s.patch_of();
        s
    }

    fn patch_of(&self) -> StylePatch {
        let k = &self.knobs;
        let mut p = StylePatch::default();
        if self.groups.tone {
            p.exposure = Some(round(k.exposure.value * 100.0) / 100.0);
            p.contrast = Some(round(k.contrast.value));
            p.highlights = Some(round(k.highlights.value));
            p.blacks = Some(round(k.blacks.value));
        }
        if self.groups.color {
            p.temperature = Some(round(k.temperature.value));
            p.tint = Some(round(k.tint.value));
        }
        if self.groups.saturation {
            p.saturation = Some(round(k.saturation.value));
            p.vibrance = Some(round(k.saturation.value * 0.5));
        }
        if self.groups.grading {
            p.color_grading = Some(GradingPatch {
                shadows: HueSat { hue: self.shadows.hue(), saturation: self.shadows.saturation() },
                highlights: HueSat { hue: self.highlights.hue(), saturation: self.highlights.saturation() },
            });
        }
        p
    }

    // Each measured figure with the tolerance inside which it counts as reached. `below` means lower is fine too.
    fn errors(&self, look: &Look) -> Vec<Miss> {
        let t = &self.target;
        let mut e = Vec::new();
        let mut add = |name, got, want, tol, below| e.push(Miss { name, got, want, tol, below });
        if self.groups.tone {
            add("brightness", look.luma.p50, t.p50, 4.0, false);
            add("contrast", look.luma.p75 - look.luma.p25, t.p75 - t.p25, 8.0, false);
            // The ends only count when they are worse than the target: a highlight below it, or blacks deeper than it, is fine.
            add("highlights", look.luma.p95, t.p95, 6.0, true);
            add("blacks", look.luma.p5, t.p5, 6.0, true);
        }
        if self.groups.color {
            add("warmth", look.mids[0], t.mids[0], 3.0, false);
            add("green-magenta", look.mids[1], t.mids[1], 2.5, false);
        }
        if self.groups.saturation {
            add("saturation", look.saturation, t.saturation, 3.0, false);
        }
        if self.groups.grading {
            add("shadow tint warm", look.shadows[0] - look.mids[0], t.d_shadows[0], 4.0, false);
            add("shadow tint green", look.shadows[1] - look.mids[1], t.d_shadows[1], 4.0, false);
            add("highlight tint warm", look.highlights[0] - look.mids[0], t.d_highlights[0], 4.0, false);
            add("highlight tint green", look.highlights[1] - look.mids[1], t.d_highlights[1], 4.0, false);
        }
        e
    }

    /// The render of `self.patch` measured `look`: keep the best candidate, stop, or move the sliders.
    /// The sliders respond to each other (brightness moves the highlights, contrast moves the blacks), so the work is
    /// staged: first exposure, contrast, colour and saturation, then the ends of the tonal range and the shadow and
    /// highlight colours. The best candidate of all rounds is kept, never just the last one.
    pub fn step(mut self, look: Look) -> StyleStep {
        self.rounds += 1;
        let e = self.errors(&look);
        let score = e.iter().fold(0.0, |sum, x| sum + (x.amount() / x.tol).min(3.0));
        if self.best.as_ref().is_none_or(|b| score < b.score) {
            self.best = Some(StyleBest { patch: self.patch.clone(), look, score });
        }
        if e.iter().all(|x| x.amount() <= x.tol) || self.rounds >= MATCH_ROUNDS {
            let best = self.best.take().expect("a round was measured");
            let missed = self
                .errors(&best.look)
                .into_iter()
                .filter(|x| x.amount() > 2.0 * x.tol)
                .map(|x| format!("{} {} against a target of {}", x.name, num(round1(x.got)), num(round1(x.want))))
                .collect();
            return StyleStep::Done { patch: best.patch, look: best.look, rounds: self.rounds, missed };
        }
        // Exposure first. When the highlights are about to clip, the middle gives way: a flash photo of a dark room is
        // brightened only as far as its highlights allow. The other sliders only learn how they respond while
        // exposure is barely moving, because a big exposure step changes every figure at once.
        let t = self.target;
        let late = self.rounds >= 3;
        let g = self.groups;
        let k = &mut self.knobs;
        let before = k.exposure.value;
        if g.tone {
            let over = look.luma.p95 - HEADROOM;
            let want = if over > 0.0 { t.p50.min(look.luma.p50 - over * 0.8) } else { t.p50 };
            k.exposure.step(look.luma.p50, want, 0.65, true);
        }
        let calm = (k.exposure.value - before).abs() < 0.15;
        if g.tone {
            k.contrast.step(look.luma.p75 - look.luma.p25, t.p75 - t.p25, 0.5, calm);
            if late {
                if look.luma.p95 > t.p95 + 6.0 {
                    k.highlights.step(look.luma.p95, t.p95, 0.6, calm);
                }
                if look.luma.p5 > t.p5 + 6.0 {
                    k.blacks.step(look.luma.p5, t.p5, 0.5, calm);
                }
            }
        }
        if g.color {
            k.temperature.step(look.mids[0], t.mids[0], 0.65, calm);
            k.tint.step(look.mids[1], t.mids[1], 0.65, calm);
        }
        if g.saturation {
            k.saturation.step(look.saturation, t.saturation, 0.65, calm);
        }
        if g.grading && late {
            self.shadows.step([look.shadows[0] - look.mids[0], look.shadows[1] - look.mids[1]], t.d_shadows, 0.65);
            self.highlights.step([look.highlights[0] - look.mids[0], look.highlights[1] - look.mids[1]], t.d_highlights, 0.65);
        }
        self.patch = self.patch_of();
        StyleStep::Next { solver: self }
    }
}

/// One slider of auto_grade and the step that owns it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradeSlot {
    pub key: String,
    pub knob: Knob,
}

/// A goal of one auto_grade step as measured this round.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradeGoal {
    /// Index into the step's slots.
    pub slot: usize,
    pub got: f64,
    pub want: f64,
    pub tol: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradeBest {
    score: f64,
    values: Vec<f64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradeRound {
    pub slots: Vec<GradeSlot>,
    pub goals: Vec<GradeGoal>,
    pub best: Option<GradeBest>,
    pub round: u32,
    pub max_rounds: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct GradeOutcome {
    pub slots: Vec<GradeSlot>,
    pub best: Option<GradeBest>,
    /// The loop is over: the slots hold the best values of all rounds.
    pub done: bool,
    pub reached: bool,
}

/// One round of auto_grade for one step: score the measurement, keep the best values, stop or nudge the sliders.
/// Exposure moves first; the colour sliders only learn their own response when exposure did not move much.
pub fn grade_round(input: GradeRound) -> GradeOutcome {
    let GradeRound { mut slots, goals, mut best, round, max_rounds } = input;
    slots = slots.into_iter().map(|s| GradeSlot { key: s.key, knob: s.knob.filled() }).collect();
    let score = goals.iter().fold(0.0, |a, g| a + (g.got - g.want).abs() / g.tol);
    if best.as_ref().is_none_or(|b| score < b.score) {
        best = Some(GradeBest { score, values: slots.iter().map(|s| s.knob.value).collect() });
    }
    let reached = goals.iter().all(|g| (g.got - g.want).abs() <= g.tol);
    if reached || round + 1 >= max_rounds {
        let keep = best.clone().expect("a round was scored");
        for (slot, value) in slots.iter_mut().zip(keep.values) {
            if slot.knob.value != value {
                slot.knob = slot.knob.remade(value);
            }
        }
        return GradeOutcome { slots, best, done: true, reached };
    }
    let exposure = slots.iter().position(|s| s.key == "exposure");
    let before = exposure.map(|i| slots[i].knob.value).unwrap_or(0.0);
    for g in &goals {
        if slots[g.slot].key == "exposure" {
            slots[g.slot].knob.step(g.got, g.want, 0.65, true);
        }
    }
    let calm = (exposure.map(|i| slots[i].knob.value).unwrap_or(0.0) - before).abs() < 0.3;
    for g in &goals {
        if slots[g.slot].key != "exposure" {
            slots[g.slot].knob.step(g.got, g.want, 0.65, calm);
        }
    }
    GradeOutcome { slots, best, done: false, reached: false }
}
