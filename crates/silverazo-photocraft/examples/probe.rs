//! Phase-0 probe of PhotoCraft's control channel (BUILD_PLAN §11.1).
//!
//! Usage:
//!   probe launch <port> <workdir>              start PhotoCraft linked (token file + exchange dir in <workdir>)
//!   probe send <port> <token-file> <lines.jsonl>   connect, send each line, print each reply
//!
//! In `lines.jsonl` the text `$TOKEN` is replaced by the token, and a line `!challenge-hmac <method>`
//! runs `auth.challenge`, then sends `<method>` with several HMAC proof shapes until one is accepted.

use anyhow::{Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use silverazo_photocraft::{detect, transport::Transport};
use std::time::Duration;

fn hmac_sha256(key: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut k = [0u8; 64];
    if key.len() > 64 {
        k[..32].copy_from_slice(&Sha256::digest(key));
    } else {
        k[..key.len()].copy_from_slice(key);
    }
    let mut ipad = [0x36u8; 64];
    let mut opad = [0x5cu8; 64];
    for i in 0..64 {
        ipad[i] ^= k[i];
        opad[i] ^= k[i];
    }
    let inner = Sha256::new()
        .chain_update(ipad)
        .chain_update(msg)
        .finalize();
    Sha256::new()
        .chain_update(opad)
        .chain_update(inner)
        .finalize()
        .into()
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("launch") => {
            let port = &args[2];
            let work = std::path::PathBuf::from(&args[3]);
            let ex = work.join("exchange");
            std::fs::create_dir_all(&ex)?;
            let exe = detect::find_photocraft().context("PhotoCraft not found")?;
            println!("launching {}", exe.display());
            let child = std::process::Command::new(exe)
                .arg("--new-instance")
                .arg("--control")
                .arg(port)
                .arg("--control-token-file")
                .arg(work.join("pc.token"))
                .arg("--automation-read-root")
                .arg(&ex)
                .arg("--automation-write-root")
                .arg(&ex)
                .spawn()?;
            println!("pid {}", child.id());
        }
        Some("send") => {
            let port: u16 = args[2].parse()?;
            let token = std::fs::read_to_string(&args[3])?.trim().to_string();
            let script = std::fs::read_to_string(&args[4])?;
            let mut t = Transport::connect(port, Duration::from_secs(70))?;
            for line in script.lines().map(str::trim).filter(|l| !l.is_empty()) {
                if let Some(method) = line.strip_prefix("!challenge-hmac ") {
                    challenge(&mut t, &token, method.trim())?;
                    continue;
                }
                let req: Value = serde_json::from_str(&line.replace("$TOKEN", &token))
                    .with_context(|| format!("bad line {line}"))?;
                println!(">>> {req}");
                match t.send_raw(&req) {
                    Ok(r) => println!("<<< {}", truncate(&r.to_string())),
                    Err(e) => {
                        println!("!!! {e:#}");
                        break;
                    }
                }
            }
        }
        _ => println!(
            "usage: probe launch <port> <workdir> | probe send <port> <token-file> <lines>"
        ),
    }
    Ok(())
}

fn truncate(s: &str) -> String {
    if s.len() > 4000 {
        format!("{}… ({} bytes)", &s[..4000], s.len())
    } else {
        s.to_string()
    }
}

fn challenge(t: &mut Transport, token: &str, method: &str) -> Result<()> {
    let r = t.request("auth.challenge", json!({}))?;
    println!("<<< auth.challenge: {r}");
    // Find the nonce: first string field that is not "ok"/"error".
    let res = r.get("result").cloned().unwrap_or(r.clone());
    let nonce = ["nonce", "challenge", "salt"]
        .iter()
        .find_map(|k| res.get(*k).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string();
    println!("nonce = {nonce}");
    let keys: Vec<(&str, Vec<u8>)> = vec![
        ("token-hex-bytes", hex::decode(token).unwrap_or_default()),
        ("token-ascii", token.as_bytes().to_vec()),
    ];
    let msgs: Vec<(&str, Vec<u8>)> = vec![
        ("nonce-ascii", nonce.as_bytes().to_vec()),
        ("nonce-hex-bytes", hex::decode(&nonce).unwrap_or_default()),
    ];
    for (kn, k) in &keys {
        for (mn, m) in &msgs {
            let proof = hex::encode(hmac_sha256(k, m));
            for field in ["proof", "hmac", "response"] {
                let r = t.request(method, json!({ field: proof, "nonce": nonce }))?;
                println!("<<< {method} key={kn} msg={mn} field={field}: {r}");
                if r.get("ok") == Some(&Value::Bool(true)) {
                    println!("AUTH OK with key={kn} msg={mn} field={field}");
                    return Ok(());
                }
            }
        }
    }
    Ok(())
}
