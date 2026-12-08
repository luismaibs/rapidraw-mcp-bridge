// Mask coordinates. The agent gives fractions of the oriented, uncropped image; masks are stored in image pixels.

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct Dim {
    pub width: f64,
    pub height: f64,
    pub long: f64,
}

/// The numeric parameters a mask type keeps in pixels, scaled from fractions. Only the keys given as numbers come
/// back; the webview merges them over the parameters it sent, so every other key keeps its value and its place.
pub fn to_pixel_params(kind: &str, params: &serde_json::Map<String, Value>, dim: Dim) -> Vec<(String, f64)> {
    let mut out = Vec::new();
    let mut px = |key: &str, scale: f64| {
        if let Some(v) = params.get(key).and_then(Value::as_f64) {
            out.push((key.to_string(), v * scale));
        }
    };
    match kind {
        "linear" => {
            px("startX", dim.width);
            px("startY", dim.height);
            px("endX", dim.width);
            px("endY", dim.height);
            // range is half the width of the fade: a fraction of the short edge (as the editor's own default, 0.1);
            // a value above 1 is taken as pixels, as older callers sent it.
            if let Some(range) = params.get("range").and_then(Value::as_f64) {
                if range <= 1.0 {
                    out.push(("range".to_string(), range * dim.width.min(dim.height)));
                }
            }
        }
        "radial" => {
            px("centerX", dim.width);
            px("centerY", dim.height);
            px("radiusX", dim.width);
            px("radiusY", dim.width);
        }
        _ => {}
    }
    out
}

#[derive(Serialize, Debug, PartialEq)]
pub struct PixelPoint {
    x: Option<f64>,
    y: Option<f64>,
}

#[derive(Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PixelLine {
    tool: &'static str,
    brush_size: Option<f64>,
    feather: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    flow: Option<f64>,
    points: Vec<PixelPoint>,
}

/// A number times a scale; anything else is NaN in the webview, which JSON writes as null.
fn times(v: Option<&Value>, scale: f64) -> Option<f64> {
    v.and_then(Value::as_f64).map(|n| n * scale).filter(|n| n.is_finite())
}

/// Brush strokes in pixels. Sizes are fractions of the long edge; points are fractions of each axis.
pub fn to_lines(lines: &[Value], dim: Dim) -> Result<Vec<PixelLine>, String> {
    lines
        .iter()
        .map(|line| {
            let points = match line.get("points") {
                Some(Value::Array(p)) if !p.is_empty() => p,
                _ => return Err("Brush strokes need at least one point".to_string()),
            };
            let size = match line.get("size") {
                None | Some(Value::Null) => Some(0.03),
                Some(v) => v.as_f64(),
            };
            Ok(PixelLine {
                tool: if line.get("tool").and_then(Value::as_str) == Some("eraser") { "eraser" } else { "brush" },
                brush_size: size.map(|s| (s * dim.long).max(1.0)).filter(|n| n.is_finite()),
                feather: match line.get("feather") {
                    None | Some(Value::Null) => Value::from(0.5),
                    Some(v) => v.clone(),
                },
                flow: line.get("flow").and_then(Value::as_f64),
                points: points.iter().map(|pt| PixelPoint { x: times(pt.get("x"), dim.width), y: times(pt.get("y"), dim.height) }).collect(),
            })
        })
        .collect()
}
