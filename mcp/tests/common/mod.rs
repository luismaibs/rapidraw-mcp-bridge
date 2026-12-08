//! Test client for the stdio MCP server, shared by the integration tests and `examples/call.rs`.
//!
//! A [`Session`] is one `rapidraw-mcp.exe` process, like one agent session: it does the MCP handshake and then
//! sends `tools/call` requests, from one thread or several. The rest are small helpers the live suites need:
//! a synthetic PNG, base64, the first allowed folder and the sidecar on disk.
#![allow(dead_code)] // each test binary uses a different part of this module

use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Every tool the server must offer, no more and no less.
pub const EXPECTED_TOOLS: &[&str] = &[
    "status", "open_folder", "list_folders", "list_photos", "select_photos", "open_photo", "get_photo",
    "set_rating", "set_flag", "set_color", "set_filter", "trash_photos", "copy_adjustments", "paste_adjustments",
    "set_view", "get_adjustments", "describe_adjustments", "set_adjustments", "reset_adjustments", "undo", "redo",
    "preview_photo", "analyze_photo", "transform_photo", "auto_adjust", "set_tags", "list_presets", "apply_preset",
    "list_masks", "add_mask", "update_mask", "delete_mask", "mask_overlay", "export_photos", "cancel_export",
    "select_dress", "job_status", "cancel_job", "assess_photos", "plan_task", "restart_editor", "select_skin",
    "analyze_reference", "match_style", "compare_to_reference", "style_photo", "review_set", "list_styles",
    "get_style", "save_style", "set_default_style", "delete_style", "measure_regions", "auto_grade",
];

/// Longest wait for one reply. Long tools hand back a job id well before this.
pub const REPLY_TIMEOUT: Duration = Duration::from_secs(1200);

/// The server binary: `RAPIDRAW_MCP_EXE` if set, else the one cargo built for this test run, else the debug build
/// next to the running example (`target/debug/examples/call.exe` -> `target/debug/rapidraw-mcp.exe`).
pub fn server_exe() -> PathBuf {
    if let Some(exe) = std::env::var_os("RAPIDRAW_MCP_EXE") {
        return PathBuf::from(exe);
    }
    if let Some(exe) = option_env!("CARGO_BIN_EXE_rapidraw-mcp") {
        return PathBuf::from(exe);
    }
    let me = std::env::current_exe().expect("current exe");
    let debug = me.parent().and_then(Path::parent).expect("target folder");
    debug.join("rapidraw-mcp.exe")
}

/// The answer to one `tools/call`.
#[derive(Debug, Clone)]
pub struct Reply {
    /// The call succeeded (`isError` not set).
    pub ok: bool,
    /// The last text block parsed as JSON, or the text itself as a JSON string when it is not JSON.
    pub body: Value,
    /// The last text block as it came.
    pub text: String,
    /// The whole `result` object (content blocks, images included).
    pub result: Value,
    pub seconds: f64,
}

impl Reply {
    /// Base64 data of the image blocks.
    pub fn images(&self) -> Vec<&str> {
        self.result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|c| c["type"] == "image")
            .filter_map(|c| c["data"].as_str())
            .collect()
    }

    /// The text of the first content block (where a refusal explains itself).
    pub fn first_text(&self) -> String {
        self.result["content"][0]["text"].as_str().unwrap_or_default().to_string()
    }
}

type Waiting = Arc<Mutex<HashMap<u64, Sender<Value>>>>;

/// One MCP server process. Calls may come from several threads at once; replies are matched by id.
pub struct Session {
    child: Mutex<Child>,
    stdin: Mutex<Option<ChildStdin>>,
    counter: AtomicU64,
    waiting: Waiting,
}

impl Session {
    /// A server with the environment of this process, initialized.
    pub fn new() -> Self {
        Self::with_env(&[])
    }

    /// A server with extra environment variables, initialized.
    pub fn with_env(env: &[(&str, &str)]) -> Self {
        let exe = server_exe();
        let mut command = Command::new(&exe);
        command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
        for (k, v) in env {
            command.env(k, v);
        }
        let mut child = command
            .spawn()
            .unwrap_or_else(|e| panic!("cannot start {} ({e}); run `cargo build` in mcp/", exe.display()));
        let stdin = child.stdin.take();
        let stdout = child.stdout.take().expect("stdout");
        let waiting: Waiting = Arc::default();
        let slots = waiting.clone();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                let Ok(message) = serde_json::from_str::<Value>(&line) else { continue };
                let Some(id) = message["id"].as_u64() else { continue };
                if let Some(slot) = slots.lock().unwrap().remove(&id) {
                    let _ = slot.send(message);
                }
            }
            // The server is gone: wake everyone still waiting.
            slots.lock().unwrap().clear();
        });
        let session = Session { child: Mutex::new(child), stdin: Mutex::new(stdin), counter: AtomicU64::new(0), waiting };
        session
            .request(
                "initialize",
                json!({"protocolVersion": "2025-11-25", "capabilities": {},
                       "clientInfo": {"name": "rapidraw-tests", "version": "1"}}),
                REPLY_TIMEOUT,
            )
            .expect("initialize");
        session.notify("notifications/initialized", json!({}));
        session
    }

    fn write(&self, message: &Value) -> Result<(), String> {
        let mut stdin = self.stdin.lock().unwrap();
        let pipe = stdin.as_mut().ok_or("session closed")?;
        writeln!(pipe, "{message}").and_then(|_| pipe.flush()).map_err(|e| format!("MCP exited: {e}"))
    }

    pub fn notify(&self, method: &str, params: Value) {
        let _ = self.write(&json!({"jsonrpc": "2.0", "method": method, "params": params}));
    }

    /// A JSON-RPC request; returns its `result`, or why there is none (error reply, server gone, timeout).
    pub fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        let id = self.counter.fetch_add(1, Ordering::SeqCst) + 1;
        let (tx, rx) = channel();
        self.waiting.lock().unwrap().insert(id, tx);
        if let Err(e) = self.write(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})) {
            self.waiting.lock().unwrap().remove(&id);
            return Err(e);
        }
        let reply = rx.recv_timeout(timeout).map_err(|e| {
            self.waiting.lock().unwrap().remove(&id);
            format!("no reply to {method}: {e}")
        })?;
        match reply.get("result") {
            Some(result) => Ok(result.clone()),
            None => Err(format!("{method} failed: {reply}")),
        }
    }

    /// Names of the tools the server offers.
    pub fn tool_names(&self) -> Vec<String> {
        let list = self.request("tools/list", json!({}), REPLY_TIMEOUT).expect("tools/list");
        list["tools"].as_array().expect("tools").iter().map(|t| t["name"].as_str().unwrap().to_string()).collect()
    }

    /// `tools/call`, or why it got no answer.
    pub fn try_call(&self, tool: &str, arguments: Value, timeout: Duration) -> Result<Reply, String> {
        let started = Instant::now();
        let result = self.request("tools/call", json!({"name": tool, "arguments": arguments}), timeout)?;
        let text = result["content"]
            .as_array()
            .into_iter()
            .flatten()
            .rev()
            .find(|c| c["type"] == "text")
            .and_then(|c| c["text"].as_str())
            .unwrap_or_default()
            .to_string();
        let body = serde_json::from_str(&text).unwrap_or_else(|_| Value::String(text.clone()));
        Ok(Reply {
            ok: result["isError"] != Value::Bool(true),
            body,
            text,
            result,
            seconds: started.elapsed().as_secs_f64(),
        })
    }

    /// `tools/call`; panics when the server does not answer.
    pub fn call(&self, tool: &str, arguments: Value) -> Reply {
        self.try_call(tool, arguments, REPLY_TIMEOUT).unwrap_or_else(|e| panic!("{tool}: {e}"))
    }

    /// A call that must succeed; returns its JSON body.
    pub fn ok(&self, tool: &str, arguments: Value) -> Value {
        self.ok_reply(tool, arguments).body
    }

    /// A call that must succeed; returns the whole reply.
    pub fn ok_reply(&self, tool: &str, arguments: Value) -> Reply {
        let reply = self.call(tool, arguments);
        assert!(reply.ok, "{tool} failed: {}", reply.text);
        reply
    }

    /// A call that must be refused; returns the explanation.
    pub fn refused(&self, tool: &str, arguments: Value) -> String {
        let reply = self.call(tool, arguments);
        assert!(!reply.ok, "{tool} should have been refused: {}", reply.text);
        reply.first_text()
    }

    /// Close stdin and let the server exit (killed after 5 s).
    pub fn close(&self) {
        self.stdin.lock().unwrap().take();
        let mut child = self.child.lock().unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while Instant::now() < end {
            if let Ok(Some(_)) = child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        let _ = child.kill();
        let _ = child.wait();
    }

    /// End the server abruptly, like an agent that crashed.
    pub fn kill(&self) {
        let mut child = self.child.lock().unwrap();
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.close();
    }
}

/// A fresh server process for a single call, as a one-shot CLI client would do.
pub fn one_shot(tool: &str, arguments: Value) -> Reply {
    let session = Session::new();
    let reply = session.call(tool, arguments);
    session.close();
    reply
}

/// Random lowercase hex, `len` characters (at most 32).
pub fn token_hex(len: usize) -> String {
    uuid::Uuid::new_v4().simple().to_string()[..len].to_string()
}

pub const JPEG_SIG: &[u8] = &[0xFF, 0xD8];
const PNG_SIG: &[u8] = &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];

pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = !0u32;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend((data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend(tag);
    out.extend(data);
    let crc = crc32(&out[start..]);
    out.extend(crc.to_be_bytes());
}

/// zlib stream of stored (uncompressed) deflate blocks: valid, and needs no compressor.
fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = data.chunks(65535).collect();
    for (i, block) in blocks.iter().enumerate() {
        out.push((i + 1 == blocks.len()) as u8);
        let len = block.len() as u16;
        out.extend(len.to_le_bytes());
        out.extend((!len).to_le_bytes());
        out.extend(*block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = (a + byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    out.extend(((b << 16) | a).to_be_bytes());
    out
}

/// A 640x480 RGB PNG: a green gradient backdrop, with (when `ellipse`) a white ellipse wearing a blue cast,
/// a stand-in for a dress. Fails if the file already exists.
pub fn make_png(path: &Path, ellipse: bool) {
    let (w, h) = (640u32, 480u32);
    let mut raw = Vec::with_capacity(((w * 3 + 1) * h) as usize);
    for y in 0..h {
        raw.push(0);
        for x in 0..w {
            let dx = (x as f64 - w as f64 / 2.0) / (w as f64 * 0.22);
            let dy = (y as f64 - h as f64 * 0.55) / (h as f64 * 0.38);
            let rgb = if ellipse && dx * dx + dy * dy < 1.0 {
                [205, 215, 255]
            } else {
                [(40 + x / 8) as u8, (90 + y / 8) as u8, 60]
            };
            raw.extend(rgb);
        }
    }
    let mut header = Vec::new();
    header.extend(w.to_be_bytes());
    header.extend(h.to_be_bytes());
    header.extend([8, 2, 0, 0, 0]);
    let mut png = PNG_SIG.to_vec();
    png_chunk(&mut png, b"IHDR", &header);
    png_chunk(&mut png, b"IDAT", &zlib_stored(&raw));
    png_chunk(&mut png, b"IEND", &[]);
    let mut file = std::fs::OpenOptions::new().write(true).create_new(true).open(path).expect("new png");
    file.write_all(&png).expect("write png");
}

/// Standard base64 (padding and whitespace ignored).
pub fn base64_decode(text: &str) -> Vec<u8> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        } as u32)
    };
    let (mut out, mut acc, mut bits) = (Vec::new(), 0u32, 0);
    for v in text.bytes().filter_map(value) {
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    out
}

/// `%APPDATA%\RapidRAW-MCP`, where the config, bridge.log and reports live.
pub fn profile_dir() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").expect("APPDATA")).join("RapidRAW-MCP")
}

pub fn bridge_log() -> PathBuf {
    profile_dir().join("bridge.log")
}

/// The first allowed folder, as the server sees it: `RAPIDRAW_MCP_ROOT` or `config.json`.
pub fn first_root() -> PathBuf {
    let root = match std::env::var("RAPIDRAW_MCP_ROOT").ok().filter(|v| !v.is_empty()) {
        Some(list) => PathBuf::from(list.split(';').next().unwrap()),
        None => {
            let file = profile_dir().join("config.json");
            let config: Value = serde_json::from_slice(&std::fs::read(&file).expect("config.json; run setup.ps1"))
                .expect("config.json is JSON");
            PathBuf::from(config["roots"][0].as_str().expect("roots[0] in config.json"))
        }
    };
    assert!(root.is_dir(), "first allowed folder {} does not exist", root.display());
    root
}

/// `base` joined with a relative path written with `/` (as the server reports paths).
pub fn at(base: &Path, relative: &str) -> PathBuf {
    let mut path = base.to_path_buf();
    path.extend(relative.split(['/', '\\']).filter(|p| !p.is_empty()));
    path
}

/// Mask count stored on disk for a photo, or None when there is no sidecar yet.
pub fn sidecar_masks(photo: &Path) -> Option<usize> {
    let mut file = photo.as_os_str().to_owned();
    file.push(".rrdata");
    let data: Value = serde_json::from_slice(&std::fs::read(PathBuf::from(file)).ok()?).ok()?;
    Some(data["adjustments"]["masks"].as_array().map_or(0, Vec::len))
}

/// Delete a folder, retrying while the editor still holds a file in it.
pub fn remove_dir(target: &Path) {
    for _ in 0..5 {
        if !target.exists() || std::fs::remove_dir_all(target).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    println!("! could not delete {}; remove it by hand", target.display());
}
