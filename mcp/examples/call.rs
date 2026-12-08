//! One-shot MCP client for manual checks against a running editor:
//!
//!     cargo run --example call -- <tool> '<json arguments>'
//!
//! Prints every text block, `[image N bytes base64]` for each image, then `ok` or `ERROR`. With
//! `SAVE_IMAGE=<file>` the returned image is written to that file. Uses `target/debug/rapidraw-mcp.exe`
//! (run `cargo build` first) unless `RAPIDRAW_MCP_EXE` names another server.
#[path = "../tests/common/mod.rs"]
mod common;

fn main() {
    let mut args = std::env::args().skip(1);
    let Some(tool) = args.next() else {
        eprintln!("usage: cargo run --example call -- <tool> '<json arguments>'");
        std::process::exit(2);
    };
    let arguments = match args.next() {
        Some(text) => serde_json::from_str(&text).unwrap_or_else(|e| {
            eprintln!("arguments are not JSON: {e}");
            std::process::exit(2);
        }),
        None => serde_json::json!({}),
    };
    let reply = common::one_shot(&tool, arguments);
    for part in reply.result["content"].as_array().into_iter().flatten() {
        if part["type"] == "image" {
            let data = part["data"].as_str().unwrap_or_default();
            if let Some(target) = std::env::var_os("SAVE_IMAGE") {
                std::fs::write(&target, common::base64_decode(data)).expect("write SAVE_IMAGE");
            }
            println!("[image {} bytes base64]", data.len());
        } else {
            println!("{}", part["text"].as_str().unwrap_or_default());
        }
    }
    println!("{}", if reply.ok { "ok" } else { "ERROR" });
    std::process::exit(if reply.ok { 0 } else { 1 });
}
