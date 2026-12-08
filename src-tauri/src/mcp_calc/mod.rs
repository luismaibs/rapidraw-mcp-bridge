// The MCP bridge's maths, behind one Tauri command. See README.md for what lives here and what stays in the webview.

mod assess;
mod control;
mod dress;
mod js;
mod look;
mod masks;
mod ordered;
mod palette;
mod scopes;
mod stats;
mod wire;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// `mcp_calc`: the body is `wire` bytes whose JSON names an `op`; the reply is `wire` bytes too, `{ value, _blobs }`.
#[tauri::command]
pub async fn mcp_calc(request: tauri::ipc::Request<'_>) -> Result<tauri::ipc::Response, String> {
    let tauri::ipc::InvokeBody::Raw(body) = request.body() else {
        return Err("mcp_calc expects raw bytes".to_string());
    };
    let body = body.clone();
    let reply = tauri::async_runtime::spawn_blocking(move || run(&body)).await.map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(reply))
}

#[derive(Deserialize)]
struct Op {
    op: String,
}

#[derive(Deserialize)]
struct Size {
    width: usize,
    height: usize,
}

fn rgba<'a>(packet: &wire::Packet<'a>, n: usize, size: &Size, what: &str) -> Result<&'a [u8], String> {
    let blob = packet.blobs.get(n).copied().ok_or_else(|| format!("mcp_calc: {what} is missing"))?;
    if blob.len() != size.width * size.height * 4 {
        return Err(format!("mcp_calc: {what} has {} bytes, not {}x{}x4", blob.len(), size.width, size.height));
    }
    Ok(blob)
}

fn weights(packet: &wire::Packet<'_>, n: usize, size: &Size) -> Result<Option<Vec<f32>>, String> {
    match packet.optional_blob(n) {
        None => Ok(None),
        Some(b) if b.len() == size.width * size.height * 4 => Ok(Some(wire::f32s(b))),
        Some(b) => Err(format!("mcp_calc: the weights have {} bytes for {}x{} pixels", b.len(), size.width, size.height)),
    }
}

fn reply<T: Serialize>(value: &T) -> Result<Vec<u8>, String> {
    wire::encode(value, &[])
}

pub(crate) fn run(body: &[u8]) -> Result<Vec<u8>, String> {
    let packet = wire::decode(body)?;
    let Op { op } = packet.args()?;
    match op.as_str() {
        // ---- figures of pixels the webview read from a canvas ----
        "read" => {
            #[derive(Deserialize)]
            struct A {
                #[serde(flatten)]
                size: Size,
            }
            #[derive(Serialize)]
            struct R {
                look: look::Look,
                brief: look::Brief,
                look_numbers: look::LookNumbers,
                look_words: Vec<String>,
                palette: palette::Palette,
                palette_numbers: palette::PaletteNumbers,
                palette_words: Vec<String>,
            }
            let a: A = packet.args()?;
            let data = rgba(&packet, 0, &a.size, "the render")?;
            let pixels = a.size.width * a.size.height;
            let l = look::look_of(data, pixels);
            let p = palette::palette_of(data, pixels);
            reply(&R {
                brief: look::brief_look(&l),
                look_numbers: look::look_numbers(&l),
                look_words: look::describe_look(&l),
                look: l,
                palette_numbers: palette::palette_numbers(&p),
                palette_words: palette::describe_palette(&p),
                palette: p,
            })
        }
        "measure" => {
            #[derive(Deserialize)]
            struct A {
                #[serde(flatten)]
                size: Size,
                #[serde(default)]
                invert: bool,
                #[serde(default)]
                detail: bool,
                #[serde(default)]
                grid: bool,
            }
            #[derive(Serialize)]
            struct R {
                stats: Option<stats::Stats>,
                #[serde(skip_serializing_if = "Option::is_none")]
                detail: Option<Option<stats::Detail>>,
                #[serde(skip_serializing_if = "Option::is_none")]
                grid: Option<Vec<Vec<f64>>>,
            }
            let a: A = packet.args()?;
            let data = rgba(&packet, 0, &a.size, "the render")?;
            let w = weights(&packet, 1, &a.size)?;
            reply(&R {
                stats: stats::stats_of(data, w.as_deref(), a.invert),
                detail: a.detail.then(|| stats::region_detail(data, w.as_deref(), a.invert)),
                grid: a.grid.then(|| stats::luma_grid(data, a.size.width, a.size.height)),
            })
        }
        "coverage" => {
            let size: Size = packet.args()?;
            let overlay = packet.optional_blob(0);
            if overlay.is_some() {
                rgba(&packet, 0, &size, "the overlay")?;
            }
            let (w, summary) = stats::coverage_of(overlay, size.width, size.height);
            wire::encode(&summary, &[wire::f32_bytes(&w)])
        }
        "mask_report" => {
            let size: Size = packet.args()?;
            let base = rgba(&packet, 0, &size, "the render")?;
            let overlay = packet.optional_blob(1);
            if overlay.is_some() {
                rgba(&packet, 1, &size, "the overlay")?;
            }
            let (w, coverage) = stats::coverage_of(overlay, size.width, size.height);
            reply(&stats::MaskReport { coverage, inside_mask: stats::stats_of(base, Some(&w), false), outside_mask: stats::stats_of(base, Some(&w), true) })
        }
        "incomplete" => {
            let size: Size = packet.args()?;
            let data = rgba(&packet, 0, &size, "the render")?;
            reply(&stats::looks_incomplete(data, size.width, size.height))
        }
        "scopes" => {
            #[derive(Deserialize)]
            struct A {
                #[serde(flatten)]
                size: Size,
                #[serde(default)]
                invert: bool,
                which: Vec<String>,
            }
            let a: A = packet.args()?;
            let data = rgba(&packet, 0, &a.size, "the render")?;
            let w = weights(&packet, 1, &a.size)?;
            match scopes::scopes(data, a.size.width, a.size.height, w.as_deref(), a.invert, &a.which) {
                Some((s, blobs)) => wire::encode(&s, &blobs),
                None => reply(&Value::Null),
            }
        }
        "clean_dress" => {
            #[derive(Deserialize)]
            struct A {
                #[serde(flatten)]
                size: Size,
                #[serde(default)]
                options: dress::CleanOptions,
            }
            let a: A = packet.args()?;
            let gray = packet.blob(0, "the silhouette")?;
            if gray.len() != a.size.width * a.size.height {
                return Err("mcp_calc: the silhouette must have one byte a pixel".to_string());
            }
            let data = rgba(&packet, 1, &a.size, "the photo")?;
            let (keep, report) = dress::clean_dress(gray, data, a.size.width, a.size.height, &a.options);
            wire::encode(&report, &[keep])
        }
        "assess" => {
            let size: Size = packet.args()?;
            let data = rgba(&packet, 0, &size, "the frame")?;
            let gray = packet.optional_blob(1);
            if gray.is_some_and(|g| g.len() != size.width * size.height) {
                return Err("mcp_calc: the face mask must have one byte a pixel".to_string());
            }
            reply(&assess::measure(data, size.width, size.height, gray))
        }

        // ---- figures of figures ----
        "advice" => {
            #[derive(Deserialize)]
            struct A {
                photo: palette::Palette,
                reference: palette::Palette,
            }
            let a: A = packet.args()?;
            reply(&palette::advice_for(&a.photo, &a.reference))
        }
        "targets" => {
            #[derive(Deserialize)]
            struct A {
                owns: Vec<look::Look>,
                reference: look::Look,
                mix: look::Mix,
                coherence: f64,
            }
            #[derive(Serialize)]
            struct R {
                targets: Vec<look::Targets>,
                briefs: Vec<look::Brief>,
            }
            let a: A = packet.args()?;
            let targets = look::coherent(a.owns.iter().map(|o| look::target_for(o, &a.reference, &a.mix)).collect(), a.coherence);
            reply(&R { briefs: targets.iter().map(look::brief_targets).collect(), targets })
        }
        "spread" => {
            #[derive(Deserialize)]
            struct A {
                looks: Vec<look::Look>,
            }
            let a: A = packet.args()?;
            reply(&look::spread_of(&a.looks))
        }
        "style_begin" => {
            #[derive(Deserialize)]
            struct A {
                target: look::Targets,
                groups: Vec<String>,
            }
            let a: A = packet.args()?;
            reply(&control::StyleSolver::new(a.target, control::Groups::from_names(&a.groups)))
        }
        "style_step" => {
            #[derive(Deserialize)]
            struct A {
                solver: control::StyleSolver,
                look: look::Look,
            }
            #[derive(Serialize)]
            struct R {
                #[serde(flatten)]
                step: control::StyleStep,
                #[serde(skip_serializing_if = "Option::is_none")]
                brief: Option<look::Brief>,
            }
            let a: A = packet.args()?;
            let step = a.solver.step(a.look);
            let brief = match &step {
                control::StyleStep::Done { look, .. } => Some(look::brief_look(look)),
                control::StyleStep::Next { .. } => None,
            };
            reply(&R { step, brief })
        }
        "grade_round" => reply(&control::grade_round(packet.args()?)),
        "rank" => {
            #[derive(Deserialize)]
            struct A {
                rows: Vec<assess::Row>,
                side: f64,
            }
            let a: A = packet.args()?;
            reply(&assess::rank(&a.rows, a.side))
        }
        "mask_params" => {
            #[derive(Deserialize)]
            struct A {
                #[serde(rename = "type")]
                kind: String,
                params: serde_json::Map<String, Value>,
                dim: masks::Dim,
            }
            let a: A = packet.args()?;
            reply(&ordered::Ordered(masks::to_pixel_params(&a.kind, &a.params, a.dim)))
        }
        "mask_lines" => {
            #[derive(Deserialize)]
            struct A {
                lines: Vec<Value>,
                dim: masks::Dim,
            }
            let a: A = packet.args()?;
            reply(&masks::to_lines(&a.lines, a.dim)?)
        }
        other => Err(format!("mcp_calc: unknown op {other}")),
    }
}
