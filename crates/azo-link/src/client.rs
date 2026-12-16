//! Authenticated control-channel client and the two operations an azo app needs:
//! [`fetch_active`] (PhotoCraft → app) and [`send_back`] (app → PhotoCraft as a new layer).
//!
//! Each [`PcClient`] holds the shared [`LinkLock`] while it is alive, so two azo apps never interleave
//! commands. Connect per request and drop the client when done.
//!
//! Every command used here is confirmed in `docs/photocraft-api-findings.md` (PhotoCraft 0.24.5).

use crate::app::LinkApp;
use crate::config::LinkConfig;
use crate::lock::LinkLock;
use crate::transport::Transport;
use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Errors shown to the user in plain words.
#[derive(Debug)]
pub enum LinkError {
    /// Nothing listens on the port: PhotoCraft not started through an azo app.
    NotRunning,
    /// The token does not match.
    AuthFailed,
    /// No document open in PhotoCraft.
    NoDocument,
    /// The active PhotoCraft document is not the one the image came from.
    DocumentChanged,
    /// The drop opened a new tab instead of placing a layer.
    PlacedAsDocument,
}

impl std::fmt::Display for LinkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotRunning => "PhotoCraft is not running linked. Use PhotoCraft › Start linked PhotoCraft.",
            Self::AuthFailed => "PhotoCraft refused the link (token mismatch). Close PhotoCraft and start it again via \"Start linked PhotoCraft\".",
            Self::NoDocument => "No image is open in PhotoCraft.",
            Self::DocumentChanged => "The active PhotoCraft image is not the one that was fetched. Switch back to it and press Apply again.",
            Self::PlacedAsDocument => "PhotoCraft opened the result as a new tab instead of a layer.",
        })
    }
}
impl std::error::Error for LinkError {}

pub struct PcClient {
    t: Transport,
    _lock: LinkLock,
}

impl PcClient {
    /// Connects and authenticates (plain `auth {token}`).
    pub fn connect(cfg: &LinkConfig) -> Result<Self> {
        let lock = LinkLock::acquire(&cfg.lock_path(), Duration::from_secs(75))?;
        let mut t = match Transport::connect(cfg.port, Duration::from_secs(70)) {
            Ok(t) => t,
            Err(_) => return Err(LinkError::NotRunning.into()),
        };
        let token = cfg.read_token().map_err(|_| LinkError::NotRunning)?;
        let r = t.request("auth", json!({ "token": token }))?;
        if r.get("ok") != Some(&Value::Bool(true)) {
            return Err(LinkError::AuthFailed.into());
        }
        Ok(Self { t, _lock: lock })
    }

    /// Calls a control method; returns `result` or an error with PhotoCraft's text.
    pub fn call(&mut self, method: &str, params: Value) -> Result<Value> {
        let r = self.t.request(method, params)?;
        if r.get("ok") == Some(&Value::Bool(true)) {
            Ok(r.get("result").cloned().unwrap_or(Value::Null))
        } else {
            let msg = r
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("unknown error");
            bail!("PhotoCraft: {msg} ({method})")
        }
    }

    /// Runs an engine command (`engine.execute`).
    pub fn exec(&mut self, command: &str, params: Value) -> Result<Value> {
        self.call(
            "engine.execute",
            json!({ "command": command, "params": params }),
        )
    }

    /// Open documents and the active index (`session.inspect`).
    pub fn session(&mut self) -> Result<Value> {
        self.exec("session.inspect", json!({}))
    }

    /// Highest job id so far (`jobs.list`), to recognise jobs started after this point.
    fn last_job_id(&mut self) -> Result<u64> {
        let jobs = self.call("jobs.list", json!({}))?;
        Ok(jobs["jobs"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|j| j["id"].as_u64())
            .max()
            .unwrap_or(0))
    }

    /// Waits for the first job with id > `after` to finish. Returns it.
    fn wait_job(&mut self, after: u64, timeout: Duration) -> Result<Value> {
        let start = Instant::now();
        loop {
            let jobs = self.call("jobs.list", json!({}))?;
            let newest = jobs["jobs"]
                .as_array()
                .into_iter()
                .flatten()
                .filter(|j| j["id"].as_u64().unwrap_or(0) > after)
                .min_by_key(|j| j["id"].as_u64().unwrap_or(0))
                .cloned();
            if let Some(j) = newest {
                match j["state"].as_str() {
                    Some("running") | Some("queued") => {}
                    _ => return Ok(j),
                }
            }
            let started = newest_started(&jobs, after);
            if !started && start.elapsed() > Duration::from_secs(10) {
                bail!("PhotoCraft did not react to the drop");
            }
            if start.elapsed() > timeout {
                bail!("PhotoCraft did not finish in {} s", timeout.as_secs());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

/// True when `jobs.list` holds a job newer than `after`.
fn newest_started(jobs: &Value, after: u64) -> bool {
    jobs["jobs"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|j| j["id"].as_u64().unwrap_or(0) > after)
}

/// Where the fetched image came from.
#[derive(Clone, Debug)]
pub struct FetchedImage {
    /// The exported file (flattened composite).
    pub path: PathBuf,
    /// Name of the PhotoCraft document (tab title), e.g. `photo.jpg`.
    pub doc_name: String,
    /// The document's own file, if any.
    pub doc_path: Option<String>,
    pub width: u32,
    pub height: u32,
    /// 8, 16 or 32.
    pub depth: u32,
    /// Document resolution (dots per inch). The result is written with the same value so PhotoCraft
    /// places it at 100 %.
    pub dpi: f32,
}

/// Exports the active PhotoCraft document (all layers flattened) to the exchange folder.
pub fn fetch_active(cfg: &LinkConfig, app: &LinkApp) -> Result<FetchedImage> {
    std::fs::create_dir_all(&cfg.exchange_dir)?;
    let mut c = PcClient::connect(cfg)?;
    let doc = match c.exec("document.inspect", json!({})) {
        Ok(d) => d,
        Err(e) if e.to_string().contains("no document") => return Err(LinkError::NoDocument.into()),
        Err(e) => return Err(e),
    };
    let path = cfg.exchange_dir.join(app.in_file);
    let _ = std::fs::remove_file(&path);
    c.call("app.save", json!({ "path": path.to_string_lossy() }))
        .context("PhotoCraft could not export the image")?;
    Ok(FetchedImage {
        path,
        doc_name: doc["name"].as_str().unwrap_or("").to_string(),
        doc_path: doc["path"].as_str().map(str::to_string),
        width: doc["width"].as_u64().unwrap_or(0) as u32,
        height: doc["height"].as_u64().unwrap_or(0) as u32,
        depth: doc["depth"].as_u64().unwrap_or(8) as u32,
        dpi: doc["resolution"].as_f64().unwrap_or(72.0) as f32,
    })
}

/// Path the result must be written to before [`send_back`] (inside the exchange folder, named after the layer).
pub fn result_path(cfg: &LinkConfig, app: &LinkApp) -> PathBuf {
    cfg.exchange_dir.join(format!("{}.tif", app.layer_name))
}

/// Places `file` into the PhotoCraft document it came from as a new layer above the active layer
/// (one undo step in PhotoCraft). Uses the confirmed "hover, then drop on the canvas" route.
pub fn send_back(cfg: &LinkConfig, file: &Path, from: &FetchedImage) -> Result<()> {
    let mut c = PcClient::connect(cfg)?;

    // A tab left over from an earlier failed try (the result opened as a document) would be in the way.
    let file_s = file.to_string_lossy().into_owned();
    close_document_with_path(&mut c, &file_s)?;

    // 1. The source document must be the active one.
    let doc = match c.exec("document.inspect", json!({})) {
        Ok(d) => d,
        Err(_) => return Err(LinkError::NoDocument.into()),
    };
    let same = doc["name"].as_str() == Some(from.doc_name.as_str())
        && doc["width"].as_u64() == Some(from.width as u64)
        && doc["height"].as_u64() == Some(from.height as u64);
    if !same {
        return Err(LinkError::DocumentChanged.into());
    }
    let layers_before = count_layers(&mut c)?;

    // 2. Bring PhotoCraft to the front (a minimised window has no canvas to drop on), then find the
    //    canvas centre in window coordinates.
    c.call("ui.focus", json!({}))?;
    let (x, y, ppp) = wait_for_canvas(&mut c, Duration::from_secs(5))?;
    crate::cursor::raise_photocraft(&from.doc_name);

    // 3. With the real pointer on the canvas (see `cursor`), hover, then drop. The pointer goes back
    //    when `_pointer` is dropped at the end of this function.
    let _pointer = crate::cursor::place_on_photocraft(x, y, ppp);
    std::thread::sleep(Duration::from_millis(100));
    let after = c.last_job_id()?;
    c.call("ui.move", json!({ "x": x, "y": y }))?;
    c.call(
        "ui.drop",
        json!({ "paths": [file_s], "x": x, "y": y, "hover_only": true }),
    )?;
    std::thread::sleep(Duration::from_millis(300));
    c.call("ui.drop", json!({ "paths": [file_s], "x": x, "y": y }))?;
    let job = c.wait_job(after, Duration::from_secs(60))?;

    // 4. Check what happened.
    if job["command"].as_str() == Some("file.open") {
        close_document_with_path(&mut c, &file_s)?;
        return Err(LinkError::PlacedAsDocument.into());
    }
    if job["state"].as_str() != Some("done") {
        bail!(
            "PhotoCraft could not place the result: {}",
            job["message"].as_str().unwrap_or("unknown")
        );
    }
    if count_layers(&mut c)? != layers_before + 1 {
        bail!("PhotoCraft did not add the layer");
    }
    Ok(())
}

/// Polls `ui.inspect` until a document canvas of usable size is on screen; returns its centre and the
/// window's pixels-per-point.
fn wait_for_canvas(c: &mut PcClient, timeout: Duration) -> Result<(f64, f64, f64)> {
    let start = Instant::now();
    loop {
        let ui = c.call("ui.inspect", json!({}))?;
        let ppp = ui["window"]["pixelsPerPoint"].as_f64().unwrap_or(1.0);
        let rect = ui["rects"].as_object().and_then(|m| {
            m.iter()
                .filter(|(k, _)| k.starts_with("canvas."))
                .find_map(|(_, v)| serde_json::from_value::<[f64; 4]>(v.clone()).ok())
        });
        if let Some(r) = rect {
            if r[2] - r[0] > 50.0 && r[3] - r[1] > 50.0 {
                return Ok(((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0, ppp));
            }
        }
        if start.elapsed() > timeout {
            return Err(anyhow!(
                "PhotoCraft's window is minimised or shows no image; restore it and press Apply again"
            ));
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

fn count_layers(c: &mut PcClient) -> Result<usize> {
    let l = c.exec("layer.list", json!({ "flat": true }))?;
    Ok(l["layers"].as_array().map_or(0, Vec::len))
}

fn close_document_with_path(c: &mut PcClient, path: &str) -> Result<()> {
    let s = c.session()?;
    if let Some(docs) = s["documents"].as_array() {
        if let Some(d) = docs.iter().find(|d| d["path"].as_str() == Some(path)) {
            c.exec(
                "file.close",
                json!({ "document": d["index"], "save": "discard" }),
            )?;
        }
    }
    Ok(())
}
