use serde_json::{Map, Value, json};
use std::sync::Mutex;
use tokio::sync::oneshot;

type Reply = (String, oneshot::Sender<Value>);
static PENDING: Mutex<Option<Reply>> = Mutex::new(None);
/// Set once the window has registered its listener; requests before that would be lost.
static UI_READY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[tauri::command]
pub fn mcp_ready(window: tauri::Window) {
    if window.label() == "main" {
        UI_READY.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

#[tauri::command]
pub fn mcp_reply(window: tauri::Window, id: String, result: Value) {
    if window.label() != "main" {
        return;
    }
    let mut pending = PENDING.lock().unwrap();
    if pending
        .as_ref()
        .is_some_and(|(expected, _)| expected == &id)
        && let Some((_, tx)) = pending.take()
    {
        let _ = tx.send(result);
    }
}

#[cfg(windows)]
#[path = "../../mcp/src/wire.rs"]
mod wire;

#[cfg(windows)]
#[path = "../../mcp/src/bridge_log.rs"]
mod bridge_log;

/// The editor window writes into the same bridge.log (timings, window visibility, state mismatches).
#[tauri::command]
pub fn mcp_log(window: tauri::Window, text: String) {
    if window.label() == "main" {
        #[cfg(windows)]
        bridge_log::editor(&text);
        #[cfg(not(windows))]
        let _ = text;
    }
}

/// Path rules for what an external agent may touch: only inside the configured roots.
#[cfg(windows)]
mod guard {
    use std::{
        io::{Error, Result},
        path::{Component, Path, PathBuf},
    };

    /// Strip the verbatim prefix so the editor sees the same path form it lists.
    pub fn display(path: &Path) -> Result<String> {
        let raw = path
            .to_str()
            .ok_or_else(|| Error::other("Invalid path encoding"))?;
        Ok(if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{unc}")
        } else {
            raw.trim_start_matches(r"\\?\").to_string()
        })
    }

    fn inside(roots: &[PathBuf], path: &Path) -> bool {
        roots.iter().any(|r| path.starts_with(r))
    }

    /// Resolve a user-supplied path: absolute inside a root, or relative to the first root
    /// that contains it. Plain components only, so `..` can never escape.
    fn resolve(roots: &[PathBuf], value: &str) -> Result<PathBuf> {
        let given = Path::new(value);
        if given.is_absolute() {
            let canonical = given
                .canonicalize()
                .map_err(|e| Error::other(format!("Not found ({value}): {e}")))?;
            return if inside(roots, &canonical) {
                Ok(canonical)
            } else {
                Err(Error::other(format!("Path outside the allowed folders: {value}")))
            };
        }
        if !given
            .components()
            .all(|p| matches!(p, Component::Normal(_) | Component::CurDir))
        {
            return Err(Error::other("Expected a plain relative path or an absolute path inside an allowed folder"));
        }
        for root in roots {
            if let Ok(found) = root.join(given).canonicalize()
                && inside(roots, &found)
            {
                return Ok(found);
            }
        }
        Err(Error::other(format!("Not found in the allowed folders: {value}")))
    }

    pub fn file(roots: &[PathBuf], value: &str) -> Result<PathBuf> {
        if value.is_empty() {
            return Err(Error::other("Expected an image path"));
        }
        let file = resolve(roots, value)?;
        if !file.is_file() || !crate::formats::is_supported_image_file(&file) {
            return Err(Error::other(format!("Not a supported image: {value}")));
        }
        Ok(file)
    }

    pub fn folder(roots: &[PathBuf], value: &str) -> Result<PathBuf> {
        let dir = resolve(roots, if value.is_empty() { "." } else { value })?;
        if !dir.is_dir() {
            return Err(Error::other(format!("Not a folder: {value}")));
        }
        Ok(dir)
    }

    /// Export destination inside an allowed root; created on demand, never holding originals.
    pub fn output(roots: &[PathBuf], value: &str, sources: &[PathBuf]) -> Result<PathBuf> {
        let given = Path::new(value);
        if value.is_empty() || value == "." {
            return Err(Error::other("Export needs a subfolder, not the work folder itself"));
        }
        let target = if given.is_absolute() {
            given.to_path_buf()
        } else {
            if !given.components().all(|p| matches!(p, Component::Normal(_))) {
                return Err(Error::other("Export subfolder must be a plain relative name"));
            }
            let base = sources
                .first()
                .and_then(|s| roots.iter().find(|r| s.starts_with(r)))
                .or_else(|| roots.first())
                .ok_or_else(|| Error::other("No folders configured"))?;
            base.join(given)
        };
        // Check the nearest existing ancestor before creating anything.
        let mut probe = target.as_path();
        while !probe.exists() {
            probe = probe.parent().ok_or_else(|| Error::other("Invalid export folder"))?;
        }
        if !inside(roots, &probe.canonicalize()?) {
            return Err(Error::other("Export folder outside the allowed folders"));
        }
        std::fs::create_dir_all(&target)?;
        let target = target.canonicalize()?;
        if !inside(roots, &target) {
            return Err(Error::other("Export folder outside the allowed folders"));
        }
        if sources.iter().any(|s| s.parent() == Some(target.as_path())) {
            return Err(Error::other(
                "Export folder contains the originals; choose a different subfolder",
            ));
        }
        Ok(target)
    }

    /// Relative to the first root that contains it, otherwise absolute; always forward slashes.
    pub fn shown(roots: &[PathBuf], path: &Path) -> String {
        let text = roots
            .first()
            .filter(|r| path.starts_with(r))
            .and_then(|r| path.strip_prefix(r).ok())
            .unwrap_or(path);
        let text = text.to_string_lossy().replace('\\', "/");
        text.trim_start_matches("//?/").to_string()
    }
}

#[cfg(windows)]
fn snapshot(dir: &std::path::Path) -> std::collections::HashMap<std::ffi::OsString, (u64, std::time::SystemTime)> {
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            if !m.is_file() {
                return None;
            }
            Some((e.file_name(), (m.len(), m.modified().ok()?)))
        })
        .collect()
}

/// Folder overview without touching the UI: subfolders and how many supported images each holds.
#[cfg(windows)]
fn list_folders(roots: &[std::path::PathBuf], args: &Map<String, Value>) -> std::io::Result<Value> {
    let dir = match args.get("folder").and_then(Value::as_str) {
        Some(v) => guard::folder(roots, v)?,
        None => {
            let shown: Vec<Value> = roots
                .iter()
                .map(|r| json!({"folder": guard::display(r).unwrap_or_default().replace('\\', "/"), "root": true}))
                .collect();
            return Ok(json!({"roots": shown}));
        }
    };
    let count = |d: &std::path::Path| {
        std::fs::read_dir(d)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_file() && crate::formats::is_supported_image_file(&e.path()))
            .count()
    };
    let mut folders: Vec<Value> = std::fs::read_dir(&dir)?
        .flatten()
        .filter(|e| e.path().is_dir())
        .map(|e| json!({"folder": guard::shown(roots, &e.path()), "images": count(&e.path())}))
        .collect();
    folders.sort_by_key(|v| v["folder"].as_str().unwrap_or("").to_lowercase());
    Ok(json!({"folder": guard::shown(roots, &dir), "images": count(&dir), "folders": folders}))
}

#[cfg(windows)]
pub fn start(app: tauri::AppHandle) {
    use std::{
        io::{Error, Result},
        path::{Path, PathBuf},
        time::Duration,
    };
    use tauri::Emitter;
    use tokio::{net::windows::named_pipe::ServerOptions, time::timeout};
    let Ok(config) = wire::config() else {
        return;
    };
    let roots: Vec<PathBuf> = config
        .roots
        .iter()
        .filter_map(|r| Path::new(r).canonicalize().ok())
        .filter(|r| r.is_dir())
        .collect();
    if roots.is_empty() {
        // Not configured for the bridge: behave exactly like stock RapidRAW.
        return;
    }
    let Ok(key) = wire::key() else {
        log::error!("Invalid MCP secret");
        return;
    };
    let name = wire::pipe_name(&key);
    bridge_log::editor(&format!("bridge starting, {} allowed folder(s)", roots.len()));
    tauri::async_runtime::spawn(async move {
        let first = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(&name);
        let mut next = match first {
            Ok(p) => p,
            Err(e) => {
                log::error!("MCP pipe: {e}");
                bridge_log::editor(&format!("bridge NOT listening, cannot create the pipe: {e}"));
                return;
            }
        };
        bridge_log::editor("bridge listening");
        loop {
            // A fresh instance is always listening while the previous client is served.
            let mut pipe = next;
            if let Err(e) = pipe.connect().await {
                bridge_log::editor(&format!("bridge STOPPED: pipe connect failed: {e}"));
                break;
            }
            next = match ServerOptions::new().reject_remote_clients(true).create(&name) {
                Ok(p) => p,
                Err(e) => {
                    log::error!("MCP pipe: {e}");
                    bridge_log::editor(&format!("bridge STOPPED: cannot open the next pipe instance: {e}"));
                    break;
                }
            };
            let received = timeout(Duration::from_secs(4), async {
                wire::authenticate(&mut pipe, &key, true).await?;
                let data = wire::read_frame(&mut pipe, wire::MAX_COMMAND).await?;
                Ok::<_, Error>(serde_json::from_slice::<Value>(&data)?)
            })
            .await;
            match &received {
                Err(_) => bridge_log::editor("client rejected: no valid request within 4 s (authentication or read)"),
                Ok(Err(e)) => bridge_log::editor(&format!("client rejected: {e}")),
                Ok(Ok(_)) => {}
            }
            if let Ok(Ok(cmd)) = received {
                let call = cmd["call"].as_str().unwrap_or("-").to_string();
                let op_name = cmd["op"].as_str().unwrap_or("?").to_string();
                let began = std::time::Instant::now();
                bridge_log::editor(&format!("{call} {op_name} received"));
                let dispatch = async {
                    let op = cmd["op"].as_str().unwrap_or("").to_string();
                    if !wire::OPS.contains(&op.as_str()) {
                        return Err(Error::other("Unknown operation"));
                    }
                    let mut args: Map<String, Value> = cmd.as_object().cloned().unwrap_or_default();
                    args.remove("op");
                    args.remove("call");

                    if op == "list_folders" {
                        return list_folders(&roots, &args);
                    }

                    let mut sources: Vec<PathBuf> = Vec::new();
                    if let Some(v) = args.get("path").and_then(Value::as_str) {
                        let file = guard::file(&roots, v)?;
                        args.insert("path".into(), json!(guard::display(&file)?));
                        sources.push(file);
                    }
                    if let Some(list) = args.get("paths") {
                        let list = list
                            .as_array()
                            .ok_or_else(|| Error::other("paths must be a list"))?;
                        if list.len() > 500 {
                            return Err(Error::other("Too many photos in one request (max 500)"));
                        }
                        let mut resolved = Vec::new();
                        for item in list {
                            let item = item
                                .as_str()
                                .ok_or_else(|| Error::other("paths must be strings"))?;
                            let file = guard::file(&roots, item)?;
                            resolved.push(json!(guard::display(&file)?));
                            sources.push(file);
                        }
                        args.insert("paths".into(), Value::Array(resolved));
                    }
                    if let Some(v) = args.get("folder").and_then(Value::as_str) {
                        let dir = guard::folder(&roots, v)?;
                        args.insert("folder".into(), json!(guard::display(&dir)?));
                    }
                    let mut export_dir: Option<PathBuf> = None;
                    if op == "export" {
                        let sub = args.get("subfolder").and_then(Value::as_str).unwrap_or("exports");
                        let dir = guard::output(&roots, sub, &sources)?;
                        args.insert("output".into(), json!(guard::display(&dir)?));
                        export_dir = Some(dir);
                    }
                    let before = export_dir.as_deref().map(snapshot);
                    let shown_roots: Vec<String> = roots
                        .iter()
                        .map(|r| guard::display(r).unwrap_or_default())
                        .collect();
                    args.insert("root".into(), json!(shown_roots[0]));
                    args.insert("roots".into(), json!(shown_roots));

                    // The editor may still be starting (an agent can be the one that opened it).
                    let waited = std::time::Instant::now();
                    if !UI_READY.load(std::sync::atomic::Ordering::SeqCst) {
                        bridge_log::editor(&format!("{call} {op} waiting for the editor window to register"));
                    }
                    while !UI_READY.load(std::sync::atomic::Ordering::SeqCst) {
                        if waited.elapsed() > Duration::from_secs(90) {
                            return Err(Error::other("RapidRAW is still starting; retry in a moment"));
                        }
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }

                    let id = uuid::Uuid::new_v4().to_string();
                    let (tx, rx) = oneshot::channel();
                    *PENDING.lock().unwrap() = Some((id.clone(), tx));
                    app.emit_to(
                        "main",
                        "rapidraw-mcp-request",
                        json!({"id": id, "op": op, "call": call, "args": args}),
                    )
                    .map_err(Error::other)?;
                    let mut reply = timeout(Duration::from_secs(wire::op_timeout(&op)), rx)
                        .await
                        .map_err(|_| {
                            bridge_log::editor(&format!(
                                "{call} {op} TIMEOUT after {} s: the editor window never answered; its work may still be running",
                                wire::op_timeout(&op)
                            ));
                            Error::other("Editor timeout; inspect state before retry")
                        })?
                        .map_err(Error::other)?;

                    // The editor reports intent; the disk decides what actually happened.
                    if reply.get("error").is_none() {
                        if op == "trash" {
                            let files: Vec<Value> = sources
                                .iter()
                                .map(|f| {
                                    json!({"path": guard::shown(&roots, f), "trashed": !f.exists()})
                                })
                                .collect();
                            reply["files"] = Value::Array(files);
                        }
                        if let (Some(dir), Some(before)) = (export_dir.as_deref(), before) {
                            let after = snapshot(dir);
                            let written: Vec<Value> = after
                                .iter()
                                .filter(|(n, v)| before.get(*n) != Some(v))
                                .map(|(n, (len, _))| {
                                    json!({"file": format!("{}/{}", guard::shown(&roots, dir), n.to_string_lossy()), "bytes": len})
                                })
                                .collect();
                            reply["written"] = Value::Array(written);
                        }
                    }
                    Ok::<Value, Error>(reply)
                };
                let result: Result<Value> = dispatch.await;
                PENDING.lock().unwrap().take();
                let summary = match &result {
                    Ok(v) if v["error"].is_string() => format!("error: {}", v["error"].as_str().unwrap_or("")),
                    Ok(_) => "ok".to_string(),
                    Err(e) => format!("bridge error: {e}"),
                };
                bridge_log::editor(&format!(
                    "{call} {op_name} replied in {} ms: {summary}",
                    began.elapsed().as_millis()
                ));
                let value = result.unwrap_or_else(|e| json!({"error": e.to_string()}));
                let bytes = serde_json::to_vec(&value).unwrap_or_default();
                let payload: &[u8] = if bytes.len() > wire::MAX_REPLY {
                    bridge_log::editor(&format!("{call} {op_name} reply of {} bytes exceeds the bridge limit", bytes.len()));
                    br#"{"error":"Reply too large for the bridge; request a smaller result"}"#
                } else {
                    &bytes
                };
                match timeout(
                    Duration::from_secs(5),
                    wire::write_frame(&mut pipe, payload, wire::MAX_REPLY),
                )
                .await
                {
                    Ok(Ok(())) => {}
                    Ok(Err(e)) => bridge_log::editor(&format!("{call} {op_name} reply NOT delivered: {e}")),
                    Err(_) => bridge_log::editor(&format!("{call} {op_name} reply NOT delivered: client did not read it in 5 s")),
                }
            }
            // Drain the response before disconnecting (DisconnectNamedPipe discards unread bytes).
            let mut ack = [0; 1];
            let _ = timeout(
                Duration::from_secs(1),
                tokio::io::AsyncReadExt::read_exact(&mut pipe, &mut ack),
            )
            .await;
            let _ = pipe.disconnect();
        }
    });
}
