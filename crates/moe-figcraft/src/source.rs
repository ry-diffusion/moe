//! What the Design tab reads: the running app (control socket) or, without one, a `.figcraft`
//! file through `figcraft-cli`. Every call blocks: run them off the UI thread.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use base64::Engine as _;
use serde_json::{Value, json};

use crate::client::Client;
use crate::discover::{control_dir, discover};
use crate::layers::{Layer, facts, parse_layers};
use crate::proto::Error;

const QUICK: Duration = Duration::from_secs(10);
const RENDER: Duration = Duration::from_secs(40);

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub id: i64,
    pub name: String,
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub id: i64,
    pub name: String,
    pub frames: Vec<Frame>,
}

/// A document the source can read: the app's open file (`id`) or the headless file.
#[derive(Clone, Debug, PartialEq)]
pub struct DocInfo {
    pub id: String,
    pub name: String,
    pub path: Option<PathBuf>,
    /// The tab in front in the app.
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Outline {
    pub pages: Vec<Page>,
    pub current_page: Option<i64>,
    /// Changes when the document does (best effort: FigCraft has no revision number).
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Comment {
    pub id: i64,
    pub text: String,
    pub author: String,
    /// Seconds since 1970 (FigCraft's `created`), 0 when absent.
    pub created: i64,
    pub resolved: bool,
    /// The top-level frame it sits in.
    pub frame: Option<i64>,
    /// Page coordinates of the pin, when FigCraft reports them.
    pub pos: Option<(f64, f64)>,
    pub replies: Vec<Reply>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub author: String,
    pub text: String,
    pub created: i64,
}

/// A frame marked ready for dev in FigCraft (`inspect.readyForDev`).
#[derive(Clone, Debug, PartialEq)]
pub struct ReadyFrame {
    pub id: i64,
    pub name: String,
    /// The page, as FigCraft names it (a name or an id).
    pub page: String,
    /// Changed since it was marked ready.
    pub changed: bool,
}

pub enum Source {
    App { main: Client, events: Arc<Client> },
    Headless { cli: PathBuf, file: PathBuf },
}

/// Thumbnail/frame image cache key: a frame is re-rendered only when its document, node,
/// revision or scale (in 1/100) changes.
pub fn cache_key(doc: &str, node: i64, revision: u64, scale: f32) -> (String, i64, u64, u32) {
    (doc.to_string(), node, revision, (scale * 100.).round() as u32)
}

impl Source {
    /// The running app if there is one, else `figcraft-cli` on a .figcraft file under `project`.
    pub fn detect(project: &Path) -> Result<Source, Error> {
        if let Some(found) = control_dir().map(|d| discover(&d)).and_then(|f| f.into_iter().next()) {
            return Ok(Source::App { events: Arc::new(Client::new(found.clone())), main: Client::new(found) });
        }
        let file = find_figcraft_file(project).ok_or(Error::NoFigcraft)?;
        Ok(Source::Headless { cli: find_cli().ok_or(Error::NoCli)?, file })
    }

    pub fn label(&self) -> String {
        match self {
            Source::App { main, .. } => format!("FigCraft :{}", main.port()),
            Source::Headless { .. } => "figcraft-cli".into(),
        }
    }

    pub fn is_app(&self) -> bool {
        matches!(self, Source::App { .. })
    }

    pub fn docs(&self) -> Result<Vec<DocInfo>, Error> {
        match self {
            Source::App { main, .. } => {
                let v = main.call("engine.execute", &json!({"command": "doc.list", "params": {}}), QUICK)?;
                Ok(v.as_array().into_iter().flatten().filter_map(parse_doc).collect())
            }
            Source::Headless { file, .. } => {
                let name = file.file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
                Ok(vec![DocInfo { id: file.to_string_lossy().into_owned(), name, path: Some(file.clone()), active: true }])
            }
        }
    }

    pub fn outline(&self, doc: &str) -> Result<Outline, Error> {
        match self {
            Source::App { main, .. } => {
                let p = json!({"document": doc_param(doc), "depth": 1, "allPages": true, "fields": ["name", "type", "width", "height"]});
                parse_outline(&main.call("document.inspect", &p, QUICK)?)
            }
            Source::Headless { cli, file } => {
                let out = run(Command::new(cli).args(["info", "--json"]).arg(file))?;
                let v: Value = serde_json::from_slice(&out).map_err(|e| Error::Cli(e.to_string()))?;
                let pages = v["pages"].as_array().into_iter().flatten().map(|p| parse_page(p, "frames")).collect();
                let mtime = std::fs::metadata(file).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
                Ok(Outline { pages, current_page: None, revision: mtime.map_or(0, |d| d.as_nanos() as u64) })
            }
        }
    }

    /// The page name, frame name and revision of `frame` in `doc`, or None when it is not there.
    pub fn locate_frame(&self, doc: &str, frame: i64) -> Result<Option<(String, String, u64)>, Error> {
        Ok(locate(&self.outline(doc)?, frame))
    }

    /// `inspect.designContext` (everything needed to build the frame) and `codeConnect.list` (the
    /// code components its instances map to), as compact JSON text. App only.
    pub fn design_brief(&self, doc: &str, frame: i64) -> Result<(String, String), Error> {
        let Source::App { main, .. } = self else { return Err(Error::Cli("design context needs the FigCraft app".into())) };
        let run = |command: &str, params: Value| main.call("engine.execute", &json!({"document": doc_param(doc), "command": command, "params": params}), RENDER);
        let ctx = run("inspect.designContext", json!({"id": frame, "scope": "selection"}))?;
        // A file with nothing connected is normal: a failed mapping read must not lose the context.
        let map = run("codeConnect.list", json!({"ids": [frame]})).inspect_err(|e| tracing::warn!(error = %e, "code connect read failed")).unwrap_or(Value::Null);
        Ok((ctx.to_string(), map.to_string()))
    }

    /// PNG bytes of one top-level layer.
    pub fn render(&self, doc: &str, node: i64, scale: f32) -> Result<Vec<u8>, Error> {
        match self {
            Source::App { main, .. } => {
                let v = main.call("ui.render", &json!({"document": doc_param(doc), "ids": [node], "scale": scale}), RENDER)?;
                let data = v["data"].as_str().ok_or_else(|| Error::Protocol("ui.render without data".into()))?;
                base64::engine::general_purpose::STANDARD.decode(data).map_err(|e| Error::Protocol(e.to_string()))
            }
            Source::Headless { cli, file } => {
                // Unique per call: a frame's thumbnail and large render run at the same time.
                static N: AtomicU64 = AtomicU64::new(0);
                let tmp = std::env::temp_dir().join(format!("moe-figcraft-{}-{}.png", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
                let r = run(Command::new(cli).args(["export", "--node", &node.to_string(), "--scale", &scale.to_string(), "-o"]).arg(&tmp).arg(file));
                let png = r.and_then(|_| std::fs::read(&tmp).map_err(Error::Io));
                let _ = std::fs::remove_file(&tmp);
                png
            }
        }
    }

    pub fn comments(&self, doc: &str) -> Result<Vec<Comment>, Error> {
        let Source::App { main, .. } = self else { return Ok(vec![]) };
        let v = main.call("engine.execute", &json!({"document": doc_param(doc), "command": "comment.list", "params": {}}), QUICK)?;
        Ok(parse_comments(&v))
    }

    /// Frames and sections of `doc` marked ready for dev. Empty without the app.
    pub fn ready_for_dev(&self, doc: &str) -> Result<Vec<ReadyFrame>, Error> {
        let Source::App { main, .. } = self else { return Ok(vec![]) };
        let v = main.call("engine.execute", &json!({"document": doc_param(doc), "command": "inspect.readyForDev", "params": {"status": "readyForDev"}}), QUICK)?;
        Ok(parse_ready(&v))
    }

    /// A fingerprint of one frame's own design (its layers' names, boxes relative to their parent, fills, text and corners),
    /// stable across saves, restarts and edits elsewhere in the document. App only; Never 0; an error
    /// when the frame is not in the document.
    pub fn frame_fingerprint(&self, doc: &str, frame: i64) -> Result<u64, Error> {
        let Source::App { main, .. } = self else { return Err(Error::Cli("frame fingerprints need the FigCraft app".into())) };
        let fields = ["name", "type", "visible", "x", "y", "width", "height", "fills", "characters", "fontFamily", "fontSize", "fontWeight", "cornerRadius"];
        let v = main.call("node.get", &json!({"document": doc_param(doc), "id": frame, "depth": 12, "fields": fields}), RENDER)?;
        Ok(fingerprint_of(&v))
    }

    /// The frame's layer boxes (app only), for the lightbox's hit-test.
    pub fn layers(&self, doc: &str, frame: i64) -> Result<Vec<Layer>, Error> {
        let Source::App { main, .. } = self else { return Err(Error::Cli("layer picking needs the FigCraft app".into())) };
        let p = json!({"document": doc_param(doc), "id": frame, "depth": 12, "fields": ["name", "type", "visible", "absoluteBounds"]});
        Ok(parse_layers(&main.call("node.get", &p, RENDER)?))
    }

    /// Key style facts of one layer, as one line.
    pub fn layer_facts(&self, doc: &str, id: i64) -> Result<String, Error> {
        let Source::App { main, .. } = self else { return Ok(String::new()) };
        let fields = ["width", "height", "fills", "characters", "fontFamily", "fontSize", "fontWeight", "cornerRadius"];
        Ok(facts(&main.call("node.get", &json!({"document": doc_param(doc), "id": id, "depth": 0, "fields": fields}), QUICK)?))
    }

    /// Selects a layer in the app (select.set).
    pub fn select(&self, doc: &str, id: i64) -> Result<(), Error> {
        let Source::App { main, .. } = self else { return Ok(()) };
        main.call("engine.execute", &json!({"document": doc_param(doc), "command": "select.set", "params": {"ids": [id]}}), QUICK).map(drop)
    }

    /// A comment pinned at a page point of `frame`. `agent` None: written as the user (FigCraft's
    /// Preferences name); Some(name): signed "<name> (agent)".
    pub fn add_comment(&self, doc: &str, page: i64, frame: i64, x: f64, y: f64, text: &str, agent: Option<&str>) -> Result<(), Error> {
        self.comment_cmd(doc, agent, "comment.add", json!({"x": x, "y": y, "text": text, "page": page, "anchor": frame}))
    }

    /// A reply to thread `id` (see `add_comment` for `agent`).
    pub fn reply_comment(&self, doc: &str, id: i64, text: &str, agent: Option<&str>) -> Result<(), Error> {
        self.comment_cmd(doc, agent, "comment.reply", json!({"id": id, "text": text}))
    }

    /// Resolves (or reopens) thread `id` (see `add_comment` for `agent`).
    pub fn resolve_comment(&self, doc: &str, id: i64, resolved: bool, agent: Option<&str>) -> Result<(), Error> {
        self.comment_cmd(doc, agent, "comment.resolve", json!({"id": id, "resolved": resolved}))
    }

    fn comment_cmd(&self, doc: &str, agent: Option<&str>, command: &str, params: Value) -> Result<(), Error> {
        let Source::App { main, .. } = self else { return Err(Error::Cli("comments need the FigCraft app".into())) };
        main.call("engine.execute", &comment_request(doc, agent, command, params), QUICK).map(drop)
    }

    /// Opens the prototype preview in the app (app only).
    pub fn preview(&self, doc: &str) -> Result<(), Error> {
        let Source::App { main, .. } = self else { return Err(Error::Cli("the prototype preview needs the FigCraft app".into())) };
        main.call("engine.execute", &json!({"document": doc_param(doc), "command": "proto.preview", "params": {}}), QUICK).map(drop)
    }

    /// Blocks up to ~20 s for comment events; the new cursor and whether anything happened.
    /// Own connection: the app answers the poll only when it finishes.
    pub fn wait_events(&self, after: Option<u64>) -> Result<(u64, bool), Error> {
        let Source::App { events, .. } = self else { return Err(Error::Cli("no events without the app".into())) };
        let v = events.call("events.poll", &json!({"after": after, "timeoutMs": 20000}), Duration::from_secs(30))?;
        let cursor = v["cursor"].as_u64().unwrap_or(0);
        let changed = v["reset"].as_bool() == Some(true) || v["events"].as_array().is_some_and(|e| !e.is_empty());
        Ok((cursor, changed))
    }
}

/// The fingerprint of a `node.get` tree: the root's own x/y (its place on the page) are left out,
/// so dragging the frame does not change it; children keep their parent-relative x/y. Never 0.
fn fingerprint_of(root: &Value) -> u64 {
    let mut v = root.clone();
    if let Some(o) = v.as_object_mut() {
        o.remove("x");
        o.remove("y");
    }
    fnv1a(v.to_string().as_bytes()).max(1)
}

/// FNV-1a: fixed by definition, so a fingerprint kept in the database survives Rust upgrades.
fn fnv1a(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, &x| (h ^ u64::from(x)).wrapping_mul(0x0100_0000_01b3))
}

fn parse_ready(v: &Value) -> Vec<ReadyFrame> {
    let page = |p: &Value| p.as_str().map(str::to_string).or_else(|| p.as_i64().map(|n| n.to_string())).unwrap_or_default();
    let items = v["items"].as_array().into_iter().flatten();
    items.filter_map(|i| Some(ReadyFrame { id: i["id"].as_i64()?, name: i["name"].as_str().unwrap_or("").to_string(), page: page(&i["page"]), changed: i["changed"].as_bool().unwrap_or(false) })).collect()
}

fn locate(o: &Outline, frame: i64) -> Option<(String, String, u64)> {
    o.pages.iter().find_map(|p| p.frames.iter().find(|f| f.id == frame).map(|f| (p.name.clone(), f.name.clone(), o.revision)))
}

fn run(cmd: &mut Command) -> Result<Vec<u8>, Error> {
    let o = cmd.output().map_err(Error::Io)?;
    if o.status.success() { Ok(o.stdout) } else { Err(Error::Cli(String::from_utf8_lossy(&o.stderr).lines().last().unwrap_or("failed").to_string())) }
}

fn parse_doc(v: &Value) -> Option<DocInfo> {
    Some(DocInfo { id: v["id"].as_i64()?.to_string(), name: v["name"].as_str()?.to_string(), path: v["path"].as_str().map(PathBuf::from), active: v["active"].as_bool().unwrap_or(false) })
}

fn parse_page(p: &Value, children: &str) -> Page {
    let frames = p[children]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| Some(Frame { id: c["id"].as_i64()?, name: c["name"].as_str().unwrap_or("").to_string(), width: c["width"].as_f64().unwrap_or(0.), height: c["height"].as_f64().unwrap_or(0.) }))
        .collect();
    Page { id: p["id"].as_i64().unwrap_or(0), name: p["name"].as_str().unwrap_or("").to_string(), frames }
}

fn parse_outline(v: &Value) -> Result<Outline, Error> {
    let pages = v["pages"].as_array().ok_or_else(|| Error::Protocol("document.inspect without pages".into()))?;
    let pages: Vec<Page> = pages.iter().map(|p| parse_page(p, "children")).collect();
    let mut h = DefaultHasher::new();
    // History labels cap at 20, so a long session can repeat; frame sizes and names add what they miss.
    v["history"].to_string().hash(&mut h);
    v["dirty"].to_string().hash(&mut h);
    pages.iter().flat_map(|p| &p.frames).for_each(|f| (f.id, &f.name, f.width.to_bits(), f.height.to_bits()).hash(&mut h));
    Ok(Outline { current_page: v["currentPage"].as_i64(), pages, revision: h.finish() })
}

/// The `engine.execute` request of a comment command. `agent` (control-protocol.md) runs it for an
/// AI agent of that name; without it the command acts as the user.
fn comment_request(doc: &str, agent: Option<&str>, command: &str, params: Value) -> Value {
    let mut p = json!({"document": doc_param(doc), "command": command, "params": params});
    if let Some(a) = agent {
        p["agent"] = json!(a);
    }
    p
}

fn parse_comments(v: &Value) -> Vec<Comment> {
    let created = |m: &Value| m["created"].as_f64().unwrap_or(0.) as i64;
    let author = |m: &Value| m["author"].as_str().unwrap_or("").to_string();
    v["comments"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|c| Comment {
            id: c["id"].as_i64().unwrap_or(-1),
            text: c["text"].as_str().unwrap_or("").to_string(),
            author: author(c),
            created: created(c),
            resolved: c["resolved"].as_bool().unwrap_or(false),
            frame: c["frame"].as_i64(),
            pos: c["x"].as_f64().zip(c["y"].as_f64()),
            replies: c["replies"].as_array().into_iter().flatten().map(|r| Reply { author: author(r), text: r["text"].as_str().unwrap_or("").to_string(), created: created(r) }).collect(),
        })
        .collect()
}

fn find_cli() -> Option<PathBuf> {
    let name = if cfg!(windows) { "figcraft-cli.exe" } else { "figcraft-cli" };
    let on_path = std::env::var_os("PATH").into_iter().flat_map(|p| std::env::split_paths(&p).collect::<Vec<_>>());
    on_path.chain(dirs::home_dir().map(|h| h.join(".local").join("bin"))).map(|d| d.join(name)).find(|p| p.is_file())
}

/// The first .figcraft file in the project root or up to two folders down (design/, docs/design/…).
pub fn find_figcraft_file(root: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: u8) -> Option<PathBuf> {
        let mut subs = vec![];
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "figcraft") && p.is_file() {
                return Some(p);
            }
            let skip = e.file_name().to_str().is_none_or(|n| n.starts_with('.') || n == "node_modules" || n == "target");
            if depth > 0 && !skip && p.is_dir() {
                subs.push(p);
            }
        }
        subs.sort();
        subs.into_iter().find_map(|d| walk(&d, depth - 1))
    }
    walk(root, 2)
}

/// The app wants an open file's id as a number (or its path as a string).
fn doc_param(doc: &str) -> Value {
    doc.parse::<i64>().map_or_else(|_| json!(doc), |n| json!(n))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ready_items_parse_leniently() {
        let v = json!({"items": [{"id": 4, "name": "Home", "page": "Screens", "status": "readyForDev", "changed": true}, {"id": 5, "page": 2}, {"name": "no id"}]});
        let got = parse_ready(&v);
        assert_eq!(got, [ReadyFrame { id: 4, name: "Home".into(), page: "Screens".into(), changed: true }, ReadyFrame { id: 5, name: String::new(), page: "2".into(), changed: false }]);
        assert_eq!(parse_ready(&json!(null)), []);
    }

    #[test]
    fn moving_the_root_keeps_the_fingerprint_and_moving_a_child_changes_it() {
        let tree = |rx: i64, cx: i64| json!({"id": 1, "name": "Home", "x": rx, "y": rx, "width": 10, "children": [{"id": 2, "name": "Btn", "x": cx, "y": 4, "width": 3}]});
        assert_eq!(fingerprint_of(&tree(100, 5)), fingerprint_of(&tree(900, 5)));
        assert_ne!(fingerprint_of(&tree(100, 5)), fingerprint_of(&tree(100, 6)));
        assert_ne!(fingerprint_of(&tree(0, 0)), 0);
    }

    #[test]
    fn fnv_is_the_standard_one() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn document_param_is_a_number_for_ids_and_a_string_for_paths() {
        assert_eq!(doc_param("12"), json!(12));
        assert_eq!(doc_param("/a/b.figcraft"), json!("/a/b.figcraft"));
    }

    #[test]
    fn cache_key_changes_with_revision_node_and_scale_only() {
        let k = cache_key("1", 5, 9, 0.25);
        assert_eq!(k, cache_key("1", 5, 9, 0.25));
        assert_ne!(k, cache_key("2", 5, 9, 0.25));
        assert_ne!(k, cache_key("1", 6, 9, 0.25));
        assert_ne!(k, cache_key("1", 5, 10, 0.25));
        assert_ne!(k, cache_key("1", 5, 9, 1.0));
    }

    #[test]
    fn user_comments_carry_no_agent_key() {
        let user = comment_request("d", None, "comment.reply", json!({"id": 1, "text": "x"}));
        assert!(user.get("agent").is_none());
        assert_eq!(comment_request("d", Some("Moe"), "comment.reply", json!({}))["agent"], "Moe");
    }

    #[test]
    fn outline_and_comments_parse_and_revision_follows_the_document() {
        let v = json!({"currentPage": 2, "dirty": false, "history": {"undo": ["a"], "redo": 0},
            "pages": [{"id": 1, "name": "P", "children": [{"id": 4, "name": "F", "width": 10.0, "height": 20.0}]}, {"id": 2, "name": "Q", "childCount": 3}]});
        let o = parse_outline(&v).unwrap();
        assert_eq!(o.pages[0].frames, [Frame { id: 4, name: "F".into(), width: 10., height: 20. }]);
        assert!(o.pages[1].frames.is_empty() && o.current_page == Some(2));
        let mut v2 = v.clone();
        v2["history"]["undo"] = json!(["a", "b"]);
        assert_ne!(o.revision, parse_outline(&v2).unwrap().revision);
        assert_eq!(parse_outline(&v).unwrap().revision, o.revision);
        assert!(parse_outline(&json!({})).is_err());
        let cs = parse_comments(&json!({"comments": [{"id": 3, "text": "hi", "author": "Ana", "created": 5, "resolved": true, "frame": 7, "x": 1.0, "y": 2.0, "replies": [{"text": "ok", "author": "Bo", "created": 6}]}, {"text": "a"}]}));
        assert_eq!((cs[0].id, cs[0].frame, cs[0].pos, cs[0].replies.len(), cs[0].replies[0].author.as_str()), (3, Some(7), Some((1., 2.)), 1, "Bo"));
        assert_eq!((cs[1].id, cs[1].frame, cs[1].pos, cs[1].resolved), (-1, None, None, false));
    }

    #[test]
    fn locate_finds_the_frame_with_its_page_and_revision() {
        let f = |id| Frame { id, name: format!("F{id}"), width: 1., height: 1. };
        let o = Outline { pages: vec![Page { id: 1, name: "A".into(), frames: vec![f(1)] }, Page { id: 2, name: "B".into(), frames: vec![f(7)] }], current_page: None, revision: 42 };
        assert_eq!(locate(&o, 7), Some(("B".into(), "F7".into(), 42)));
        assert_eq!(locate(&o, 9), None);
    }

    #[test]
    fn finds_a_figcraft_file_two_levels_down_skipping_junk() {
        let d = std::env::temp_dir().join(format!("moe-fc-find-{}", std::process::id()));
        std::fs::create_dir_all(d.join("node_modules/x")).unwrap();
        std::fs::create_dir_all(d.join("design")).unwrap();
        std::fs::write(d.join("node_modules/x/bad.figcraft"), "").unwrap();
        assert_eq!(find_figcraft_file(&d), None);
        std::fs::write(d.join("design/a.figcraft"), "").unwrap();
        assert_eq!(find_figcraft_file(&d), Some(d.join("design/a.figcraft")));
        std::fs::remove_dir_all(&d).unwrap();
    }
}
