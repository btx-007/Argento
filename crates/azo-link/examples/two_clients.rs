//! Colorazo phase 8 probe (Colorazo BUILD_PLAN §11): two azo apps share one linked PhotoCraft.
//!
//! `cargo run --release -p azo-link --example two_clients`
//!
//! Questions, answered against the real PhotoCraft and printed for `docs/photocraft-api-findings.md`:
//! 1. Can a second client connect and authenticate while another connection is still open?
//! 2. Do both open connections answer (interleaved requests)?
//! 3. Does a closed connection leave anything behind (a new client works; the documents are unchanged)?
//! 4. Does the lock file keep a second `PcClient` waiting while the first one holds it?
//!
//! Starts a linked PhotoCraft (`--new-instance`) when none answers. Opens no documents.

use anyhow::Result;
use azo_link::launch;
use azo_link::lock::LinkLock;
use azo_link::transport::Transport;
use azo_link::{LinkConfig, PcClient};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

fn main() -> Result<()> {
    let mut cfg = LinkConfig::load();
    let started = launch::start_linked(&mut cfg)?;
    println!("linked PhotoCraft: {started:?}, port {}", cfg.port);
    let token = cfg.read_token()?;
    let open = || -> Result<Transport> {
        let mut t = Transport::connect(cfg.port, Duration::from_secs(10))?;
        let r = t.request("auth", json!({ "token": token }))?;
        anyhow::ensure!(r["ok"] == Value::Bool(true), "auth refused: {r}");
        Ok(t)
    };
    let docs = |t: &mut Transport| -> Result<String> {
        let r = t.request(
            "engine.execute",
            json!({ "command": "session.inspect", "params": {} }),
        )?;
        Ok(r["result"]["documents"]
            .as_array()
            .map_or("?".into(), |d| d.len().to_string()))
    };

    let mut a = open()?;
    println!("1a. client A connected and authenticated");
    println!(
        "    A app.version: {}",
        a.request("app.version", json!({}))?
    );
    let before = docs(&mut a)?;
    match open() {
        Ok(mut b) => {
            println!("1b. client B connected and authenticated while A is open: YES");
            println!(
                "2.  B app.version: {}",
                b.request("app.version", json!({}))?
            );
            println!(
                "    A app.version after B: {}",
                a.request("app.version", json!({}))?
            );
            println!("    B documents: {}", docs(&mut b)?);
            drop(b);
        }
        Err(e) => println!("1b. client B while A is open: REFUSED ({e:#})"),
    }
    drop(a);
    std::thread::sleep(Duration::from_millis(300));
    let mut c = open()?;
    let after = docs(&mut c)?;
    println!(
        "3.  after closing A and B: new client C works; documents before {before}, after {after}"
    );
    drop(c);

    // 4. The lock: a second PcClient waits while one holds the lock file.
    let held = LinkLock::acquire(&cfg.lock_path(), Duration::from_secs(5))?;
    let cfg2 = cfg.clone();
    let waiter = std::thread::spawn(move || {
        let t = Instant::now();
        let r = PcClient::connect(&cfg2).map(|_| ());
        (t.elapsed(), r.is_ok())
    });
    std::thread::sleep(Duration::from_millis(1500));
    drop(held);
    let (waited, ok) = waiter.join().expect("waiter thread");
    println!(
        "4.  PcClient waited {:.1} s for the lock held by another client, then connected: {ok}",
        waited.as_secs_f32()
    );
    Ok(())
}
