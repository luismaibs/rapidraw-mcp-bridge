//! The stdio server on its own, with no editor: handshake, tool list, and a disconnected editor reported as a
//! tool error instead of a hang. Each server gets a unique secret (so it can never reach a running editor) and a
//! scratch profile folder (so bridge.log and reports of the user stay untouched).
mod common;

use common::Session;
use serde_json::json;
use std::collections::BTreeSet;
use std::time::Duration;

/// A server that cannot reach any editor. The scratch folder lives as long as the returned guard.
fn isolated() -> (Session, Scratch) {
    let scratch = Scratch::new();
    let secret = common::token_hex(32) + &common::token_hex(32);
    let appdata = scratch.0.to_str().unwrap().to_string();
    let session = Session::with_env(&[
        ("RAPIDRAW_MCP_SECRET", &secret),
        ("APPDATA", &appdata),
        ("RAPIDRAW_MCP_ROOT", &appdata),
    ]);
    (session, scratch)
}

struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("rapidraw-mcp-test-{}", common::token_hex(12)));
        std::fs::create_dir_all(&dir).unwrap();
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn handshake_lists_every_tool() {
    let (session, _scratch) = isolated();
    let names: BTreeSet<String> = session.tool_names().into_iter().collect();
    let expected: BTreeSet<String> = common::EXPECTED_TOOLS.iter().map(|s| s.to_string()).collect();
    let missing: Vec<_> = expected.difference(&names).collect();
    let unexpected: Vec<_> = names.difference(&expected).collect();
    assert!(missing.is_empty() && unexpected.is_empty(), "missing {missing:?}, unexpected {unexpected:?}");
}

#[test]
fn disconnected_editor_is_a_tool_error() {
    let (session, _scratch) = isolated();
    let reply = session
        .try_call("get_photo", json!({"path": "test.png"}), Duration::from_secs(120))
        .expect("the server must answer, not hang");
    assert!(!reply.ok, "a call with no editor should fail: {}", reply.text);
    // [editor_not_installed] here; [editor_not_open] or [editor_without_bridge] on other setups.
    assert!(reply.text.contains("[editor_"), "the failure should carry an editor code: {}", reply.text);
    session.close();
}

#[test]
fn test_helpers_encode_correctly() {
    assert_eq!(common::crc32(b"123456789"), 0xCBF4_3926);
    assert_eq!(common::base64_decode("aGVsbG8gd29ybGQ="), b"hello world");
    let scratch = Scratch::new();
    let png = scratch.0.join("p.png");
    common::make_png(&png, true);
    let bytes = std::fs::read(&png).unwrap();
    assert!(bytes.starts_with(&[0x89, b'P', b'N', b'G']) && bytes.ends_with(&[0xAE, 0x42, 0x60, 0x82]));
}
