//! Integration tests against a mock PhotoCraft control channel (BUILD_PLAN §12, Phase 8).
//!
//! The mock answers the methods recorded in `docs/photocraft-api-findings.md` the way PhotoCraft 0.24.5
//! did in the Phase 0 probe: JSON lines, `auth {token}` first, `engine.execute` for document commands,
//! `app.save` writing a file, and `ui.drop` starting a job that places a layer (or, in the failure mode,
//! opens the file as a new tab). No real PhotoCraft is needed, so these run in CI.

use azo_link::client::{self, LinkError, PcClient};
use azo_link::SILVERAZO;
use serde_json::{json, Value};
const LAYER_NAME: &str = SILVERAZO.layer_name;
use azo_link::launch::open_files;
use azo_link::LinkConfig;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

#[derive(Clone)]
struct Doc {
    name: String,
    path: Option<String>,
    width: u64,
    height: u64,
    depth: u64,
    layers: Vec<String>,
    /// History steps (names), newest last.
    history: Vec<String>,
}

impl Doc {
    fn photo(name: &str) -> Self {
        Self {
            name: name.into(),
            path: Some(format!("C:\\photos\\{name}")),
            width: 6000,
            height: 4000,
            depth: 16,
            layers: vec!["Background".into()],
            history: vec!["Open".into()],
        }
    }
}

#[derive(Default)]
struct State {
    docs: Vec<Doc>,
    active: usize,
    jobs: Vec<Value>,
    /// Failure mode seen when the pointer is not over the canvas: the drop opens a new tab.
    drop_opens_tab: bool,
    /// A freshly started PhotoCraft restores an unsaved document (no file) from an earlier session
    /// right after the first `app.open`, and that tab ends up in front.
    recover_on_open: bool,
    /// Methods called, in order (to check what the client did and did not do).
    calls: Vec<String>,
}

struct Mock {
    state: Arc<Mutex<State>>,
    cfg: LinkConfig,
}

impl Mock {
    fn start(docs: Vec<Doc>) -> Self {
        let state = Arc::new(Mutex::new(State {
            docs,
            ..Default::default()
        }));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let st = state.clone();
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let st = st.clone();
                std::thread::spawn(move || serve(conn, st));
            }
        });
        let dir = temp_dir(&format!("mock-{port}"));
        let token_file = dir.join("token");
        std::fs::write(&token_file, format!("{TOKEN}\n")).unwrap();
        let cfg = LinkConfig {
            photocraft_exe: PathBuf::new(),
            port,
            token_file,
            exchange_dir: dir.join("exchange"),
        };
        Self { state, cfg }
    }

    fn doc(&self) -> Doc {
        let s = self.state.lock().unwrap();
        s.docs[s.active].clone()
    }

    fn doc_count(&self) -> usize {
        self.state.lock().unwrap().docs.len()
    }

    fn calls(&self) -> Vec<String> {
        self.state.lock().unwrap().calls.clone()
    }

    /// Writes a result file where the app writes it before `send_back`.
    fn result_file(&self) -> PathBuf {
        std::fs::create_dir_all(&self.cfg.exchange_dir).unwrap();
        let p = client::result_path(&self.cfg, &SILVERAZO);
        std::fs::write(&p, b"result").unwrap();
        p
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join("silverazo-pc-tests").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn serve(conn: TcpStream, st: Arc<Mutex<State>>) {
    let mut out = conn.try_clone().unwrap();
    let mut authed = false;
    for line in BufReader::new(conn).lines().map_while(Result::ok) {
        let req: Value = serde_json::from_str(&line).unwrap();
        let id = req["id"].clone();
        let method = req["method"].as_str().unwrap_or("").to_string();
        let params = req["params"].clone();
        let reply = if !authed && method != "auth" {
            Err("authentication required".to_string())
        } else if method == "auth" {
            if authed {
                Err("already authenticated".into())
            } else if params["token"].as_str() == Some(TOKEN) {
                authed = true;
                Ok(json!({ "authenticated": true }))
            } else {
                Err("authentication required".into())
            }
        } else {
            let mut s = st.lock().unwrap();
            s.calls.push(method.clone());
            handle(&mut s, &method, &params)
        };
        let v = match reply {
            Ok(r) => json!({ "id": id, "ok": true, "result": r }),
            Err(e) => json!({ "id": id, "ok": false, "error": e }),
        };
        if writeln!(out, "{v}").is_err() {
            return;
        }
    }
}

fn handle(s: &mut State, method: &str, p: &Value) -> Result<Value, String> {
    match method {
        "engine.execute" => {
            let cmd = p["command"].as_str().unwrap_or("");
            s.calls.push(cmd.to_string());
            engine(s, cmd, &p["params"])
        }
        "app.save" => {
            if s.docs.is_empty() {
                return Err("no document open".into());
            }
            let path = p["path"].as_str().ok_or("path required")?;
            std::fs::write(path, b"flattened composite").map_err(|e| e.to_string())?;
            Ok(json!({ "path": path, "warnings": [] }))
        }
        "app.open" => {
            let path = p["path"].as_str().ok_or("path required")?.to_string();
            if !Path::new(&path).is_absolute() {
                return Err("automation path rejected: absolute paths must be inside an automation read root".into());
            }
            let name = Path::new(&path)
                .file_name()
                .unwrap()
                .to_string_lossy()
                .into_owned();
            let mut d = Doc::photo(&name);
            d.path = Some(path.clone());
            s.docs.push(d);
            s.active = s.docs.len() - 1;
            if std::mem::take(&mut s.recover_on_open) {
                let mut r = Doc::photo("Recovered-Edit.psd");
                r.path = None;
                s.docs.push(r);
                s.active = s.docs.len() - 1;
                let id = s.jobs.len() as u64 + 1;
                s.jobs
                    .push(json!({ "id": id, "command": "file.recover", "state": "done" }));
            }
            Ok(json!({ "name": name, "path": path, "warnings": [] }))
        }
        "ui.focus" | "ui.move" => Ok(json!({})),
        "ui.inspect" => Ok(json!({
            "window": { "width": 1600, "height": 1000, "pixelsPerPoint": 1.0 },
            "rects": { "canvas.0": [300.0, 80.0, 1300.0, 900.0] }
        })),
        "ui.drop" => {
            if p["hover_only"].as_bool() == Some(true) {
                return Ok(json!({}));
            }
            let file = p["paths"][0].as_str().ok_or("paths required")?.to_string();
            let id = s.jobs.len() as u64 + 1;
            let command = if s.drop_opens_tab {
                let name = Path::new(&file).file_name().unwrap().to_string_lossy();
                let mut d = Doc::photo(&name);
                d.path = Some(file.clone());
                s.docs.push(d);
                s.active = s.docs.len() - 1;
                "file.open"
            } else {
                let stem = Path::new(&file).file_stem().unwrap().to_string_lossy();
                let a = s.active;
                s.docs[a].layers.push(stem.into_owned());
                s.docs[a].history.push("Place Embedded".into());
                "file.placeEmbedded"
            };
            s.jobs
                .push(json!({ "id": id, "command": command, "state": "done" }));
            Ok(json!({ "job": id }))
        }
        "jobs.list" => Ok(json!({ "jobs": s.jobs })),
        _ => Err(format!("unknown method {method}")),
    }
}

fn engine(s: &mut State, cmd: &str, p: &Value) -> Result<Value, String> {
    match cmd {
        "document.inspect" => {
            let d = s.docs.get(s.active).ok_or("no document open")?;
            Ok(json!({
                "name": d.name, "path": d.path, "width": d.width, "height": d.height,
                "depth": d.depth, "resolution": 300.0, "layers": d.layers.len(),
                "history": d.history.len()
            }))
        }
        "session.inspect" => Ok(json!({
            "active": s.active,
            "documents": s.docs.iter().enumerate()
                .map(|(i, d)| json!({ "index": i, "name": d.name, "path": d.path }))
                .collect::<Vec<_>>()
        })),
        "layer.list" => {
            let d = s.docs.get(s.active).ok_or("no document open")?;
            Ok(
                json!({ "layers": d.layers.iter().map(|n| json!({ "name": n })).collect::<Vec<_>>() }),
            )
        }
        "file.close" => {
            let i = p["document"].as_u64().ok_or("document required")? as usize;
            if i >= s.docs.len() {
                return Err("no such document".into());
            }
            s.docs.remove(i);
            s.active = s.active.min(s.docs.len().saturating_sub(1));
            Ok(json!({}))
        }
        "document.activate" => {
            let i = p["document"].as_u64().ok_or("document required")? as usize;
            if i >= s.docs.len() {
                return Err("no such document".into());
            }
            s.active = i;
            Ok(json!({ "document": i }))
        }
        "history.undo" => {
            let a = s.active;
            let d = &mut s.docs[a];
            if d.history.pop().as_deref() == Some("Place Embedded") {
                d.layers.pop();
            }
            Ok(json!({}))
        }
        _ => Err(format!("unknown command {cmd}")),
    }
}

fn link_error(e: &anyhow::Error) -> Option<&LinkError> {
    e.downcast_ref::<LinkError>()
}

#[test]
fn not_running_is_reported_plainly() {
    let mock = Mock::start(vec![]);
    let mut cfg = mock.cfg.clone();
    // A port nobody listens on.
    cfg.port = {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    };
    let e = client::fetch_active(&cfg, &SILVERAZO).unwrap_err();
    assert!(
        matches!(link_error(&e), Some(LinkError::NotRunning)),
        "{e:#}"
    );
}

#[test]
fn wrong_token_is_refused() {
    let mock = Mock::start(vec![Doc::photo("a.jpg")]);
    std::fs::write(&mock.cfg.token_file, "not-the-token").unwrap();
    let e = PcClient::connect(&mock.cfg).err().unwrap();
    assert!(
        matches!(link_error(&e), Some(LinkError::AuthFailed)),
        "{e:#}"
    );
}

#[test]
fn fetch_exports_the_active_document() {
    let mock = Mock::start(vec![Doc::photo("other.tif"), Doc::photo("dog.jpg")]);
    mock.state.lock().unwrap().active = 1;
    let f = client::fetch_active(&mock.cfg, &SILVERAZO).unwrap();
    assert_eq!(f.doc_name, "dog.jpg");
    assert_eq!((f.width, f.height, f.depth), (6000, 4000, 16));
    assert_eq!(f.dpi, 300.0);
    assert!(f.path.starts_with(&mock.cfg.exchange_dir));
    assert_eq!(std::fs::read(&f.path).unwrap(), b"flattened composite");
    // Fetching only reads: the document is unchanged.
    let d = mock.doc();
    assert_eq!((d.layers.len(), d.history.len()), (1, 1));
}

#[test]
fn fetch_without_a_document_says_so() {
    let mock = Mock::start(vec![]);
    let e = client::fetch_active(&mock.cfg, &SILVERAZO).unwrap_err();
    assert!(
        matches!(link_error(&e), Some(LinkError::NoDocument)),
        "{e:#}"
    );
}

#[test]
fn apply_adds_one_layer_in_one_undo_step() {
    let mock = Mock::start(vec![Doc::photo("dog.jpg")]);
    let from = client::fetch_active(&mock.cfg, &SILVERAZO).unwrap();
    let file = mock.result_file();
    client::send_back(&mock.cfg, &file, &from).unwrap();

    let d = mock.doc();
    assert_eq!(d.layers, vec!["Background".to_string(), LAYER_NAME.into()]);
    assert_eq!(d.history.len(), 2, "exactly one new history step");
    // The drop was preceded by a hover over the canvas (without it PhotoCraft opens a tab).
    let calls = mock.calls();
    let drops: Vec<_> = calls.iter().filter(|c| *c == "ui.drop").collect();
    assert_eq!(drops.len(), 2);

    // One undo removes the layer again.
    let mut c = PcClient::connect(&mock.cfg).unwrap();
    c.exec("history.undo", json!({})).unwrap();
    assert_eq!(mock.doc().layers, vec!["Background".to_string()]);
}

#[test]
fn apply_refuses_when_another_document_is_active() {
    let mock = Mock::start(vec![Doc::photo("dog.jpg"), Doc::photo("cat.jpg")]);
    let from = client::fetch_active(&mock.cfg, &SILVERAZO).unwrap();
    mock.state.lock().unwrap().active = 1;
    let file = mock.result_file();
    let e = client::send_back(&mock.cfg, &file, &from).unwrap_err();
    assert!(
        matches!(link_error(&e), Some(LinkError::DocumentChanged)),
        "{e:#}"
    );
    let s = mock.state.lock().unwrap();
    assert!(s.docs.iter().all(|d| d.layers.len() == 1), "nothing placed");
    assert!(!s.calls.iter().any(|c| c == "ui.drop"), "no drop attempted");
}

#[test]
fn a_drop_that_opens_a_tab_is_undone_and_reported() {
    let mock = Mock::start(vec![Doc::photo("dog.jpg")]);
    let from = client::fetch_active(&mock.cfg, &SILVERAZO).unwrap();
    mock.state.lock().unwrap().drop_opens_tab = true;
    let file = mock.result_file();
    let e = client::send_back(&mock.cfg, &file, &from).unwrap_err();
    assert!(
        matches!(link_error(&e), Some(LinkError::PlacedAsDocument)),
        "{e:#}"
    );
    // The stray tab was closed without saving; the photo is untouched.
    assert_eq!(mock.doc_count(), 1);
    assert_eq!(mock.doc().layers.len(), 1);
}

#[test]
fn a_tab_left_from_an_earlier_failure_is_closed_first() {
    let mock = Mock::start(vec![Doc::photo("dog.jpg")]);
    let from = client::fetch_active(&mock.cfg, &SILVERAZO).unwrap();
    let file = mock.result_file();
    {
        let mut s = mock.state.lock().unwrap();
        let mut stray = Doc::photo("Silverazo B&W.tif");
        stray.path = Some(file.to_string_lossy().into_owned());
        s.docs.push(stray);
        s.active = 0;
    }
    client::send_back(&mock.cfg, &file, &from).unwrap();
    assert_eq!(mock.doc_count(), 1);
    assert_eq!(mock.doc().layers.len(), 2);
}

#[test]
fn cancel_needs_no_photocraft_call() {
    // Cancel in Silverazo never contacts PhotoCraft: after a fetch, the document is exactly as before and
    // only read-only methods were used.
    let mock = Mock::start(vec![Doc::photo("dog.jpg")]);
    client::fetch_active(&mock.cfg, &SILVERAZO).unwrap();
    let calls = mock.calls();
    assert!(
        calls.iter().all(|c| matches!(
            c.as_str(),
            "engine.execute" | "document.inspect" | "app.save"
        )),
        "{calls:?}"
    );
    let d = mock.doc();
    assert_eq!((d.layers.len(), d.history.len()), (1, 1));
}

#[test]
fn photos_from_other_apps_open_as_tabs() {
    // The launcher hands photos (e.g. from LightCraft's "Edit in PhotoCraft") to the linked window.
    let m = Mock::start(vec![Doc::photo("a.jpg")]);
    let rel = PathBuf::from("from-lightcraft.psd");
    open_files(&m.cfg, &[rel]).unwrap();
    assert_eq!(m.doc_count(), 2);
    let d = m.doc();
    assert_eq!(d.name, "from-lightcraft.psd");
    // Relative paths are made absolute first (PhotoCraft rejects relative ones).
    assert!(Path::new(d.path.as_deref().unwrap()).is_absolute());
    assert!(m.calls().contains(&"ui.focus".to_string()));
    // A recovered document (no file) that pops up in front is not left active: the photo is.
    let m = Mock::start(vec![]);
    m.state.lock().unwrap().recover_on_open = true;
    let photo = std::env::temp_dir().join("lightcraft-copy.psd");
    open_files(&m.cfg, std::slice::from_ref(&photo)).unwrap();
    assert_eq!(m.doc_count(), 2);
    assert_eq!(m.doc().name, "lightcraft-copy.psd");
    assert_eq!(m.doc().path.as_deref(), Some(&*photo.to_string_lossy()));
    // Nothing to open: no connection needed at all.
    open_files(&m.cfg, &[]).unwrap();
    assert_eq!(m.doc_count(), 2);
}
