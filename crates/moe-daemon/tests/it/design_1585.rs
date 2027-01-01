//! Card MOE-1585 (ADR 0230): an agent draws in a design of its project, in a page of its own, beside the person. `Editor` stands for the engine
//! with FigCraft's page in it: the pages that went into the same copy of a file have one document, and each has its own undo, as the real ones
//! do. The last test is the real one, by hand.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use base64::Engine as _;
use moe_core::contract::Contract;
use moe_daemon::design::agent::{Caller, tool};
use moe_daemon::views::{Engine, Slot, Source, Views};
use moe_engine::wire::{Cast, Input, Size, Viewer};
use moe_proto::Reason;
use moe_tmp::TempPath;
use serde_json::{Value, json};
use tungstenite::client::IntoClientRequest as _;

use crate::design_1312::{Rig, as_view, parts_of, until};

const FILE: &str = "design/app.figcraft";

#[derive(Default)]
struct Pages {
    /// Of each: where it is, and what it left to be read.
    all: Vec<(String, String)>,
    /// What each copy of a file has: who drew it, and its name.
    drawn: HashMap<String, Vec<(u64, String)>>,
    answers: HashMap<u64, String>,
    closed: Vec<u64>,
    asked: Vec<Value>,
    /// The next question finds that the page lost the file.
    lost: bool,
    /// The server takes nothing more, and the page says it when it is asked whether all is kept.
    refuses: bool,
    undid: bool,
    seq: u64,
}

#[derive(Default)]
struct Editor(Mutex<Pages>);

fn copy_of(url: &str) -> String {
    url.split_once("file%3D").unwrap().1.split('%').next().unwrap().into()
}

impl Pages {
    fn answer(&mut self, page: u64, asked: &Value) -> Value {
        let copy = copy_of(&self.all[page as usize - 1].0);
        let layers = self.drawn.entry(copy).or_default();
        let (method, params) = (asked["method"].as_str().unwrap(), &asked["params"]);
        match (method, params["command"].as_str().unwrap_or_default()) {
            ("settled", _) if std::mem::take(&mut self.lost) => json!([false, "the live session of the design is failed"]),
            ("settled", _) if std::mem::take(&mut self.undid) => json!([false, "Your change couldn't be applied: this file has reached the server's limit of 512 MiB: that change wasn't kept"]),
            ("settled", _) => json!([true, true]),
            ("commands", _) => json!([true, [{"id": "fill.set", "label": "Set fill", "params": "{ids}"}, {"id": "file.save", "label": "Save", "params": "{}"}]]),
            ("document.inspect", _) => json!([true, {"layers": layers.iter().map(|l| &l.1).collect::<Vec<_>>()}]),
            ("ui.render", _) => json!([true, {"data": base64::engine::general_purpose::STANDARD.encode(b"\x89PNG...")}]),
            (_, "node.create") if self.refuses => {
                self.undid = true;
                json!([true, {"id": 99}])
            }
            (_, "node.create") => {
                layers.push((page, params["params"]["name"].as_str().unwrap().into()));
                json!([true, {"id": layers.len()}])
            }
            (_, "edit.undo") => {
                let mine = layers.iter().rposition(|l| l.0 == page);
                mine.map(|at| layers.remove(at));
                json!([true, {"undone": mine.is_some()}])
            }
            (_, "file.saveAs") => json!([true, {"data": base64::engine::general_purpose::STANDARD.encode(file(layers))}]),
            (_, "select.none") | (_, "collab.cursor") => json!([true, null]),
            (_, "node.get") => {
                let id = &params["params"]["id"];
                let at = id.as_u64().unwrap_or(0) * 100;
                json!([true, {"id": id, "absoluteBounds": {"x": at, "y": 0, "width": 40, "height": 20}}])
            }
            (_, other) => json!([false, format!("no command {other}")]),
        }
    }
}

fn file(layers: &[(u64, String)]) -> String {
    layers.iter().map(|l| l.1.as_str()).collect::<Vec<_>>().join("+") + "."
}

impl Editor {
    fn pages(&self) -> std::sync::MutexGuard<'_, Pages> {
        self.0.lock().unwrap()
    }

    /// Somebody at the page itself: what the person's hand does in their View.
    fn hand(&self, page: u64, command: &str, params: Value) {
        self.pages().answer(page, &json!({"method": "engine.execute", "params": {"command": command, "params": params}}));
    }

    fn opened(&self) -> usize {
        self.pages().all.len()
    }
}

impl Engine for Editor {
    fn gone(&self) -> bool {
        false
    }
    fn open(&self, url: &str, _: Size, _: Slot) -> u64 {
        let mut pages = self.pages();
        pages.all.push((url.into(), String::new()));
        pages.all.len() as u64
    }
    fn close(&self, page: u64) {
        self.pages().closed.push(page);
    }
    fn run(&self, page: u64, body: &str) -> u64 {
        let mut pages = self.pages();
        pages.seq += 1;
        let seq = pages.seq;
        let at = page as usize - 1;
        let said = if let Some(asked) = body.lines().find_map(|l| l.strip_prefix("said.moeAsked = ")) {
            // What an agent wrote is one JSON string in the script, whatever is in it.
            let asked: String = serde_json::from_str(asked.strip_suffix(';').unwrap()).unwrap();
            let asked: Value = serde_json::from_str(&asked).unwrap();
            pages.asked.push(asked.clone());
            pages.all[at].1 = pages.answer(page, &asked).to_string();
            "+".into()
        } else if body.contains("moe-save") {
            let copy = copy_of(&pages.all[at].0);
            pages.all[at].1 = base64::engine::general_purpose::STANDARD.encode(file(pages.drawn.entry(copy).or_default()));
            format!("[{},\"\"]", pages.all[at].1.len())
        } else if let Some((before, part)) = body.split_once(".slice(") {
            let (from, to) = part.trim_end_matches(");").split_once(", ").unwrap();
            let all = &pages.all[at].1;
            let piece = &all[from.parse().unwrap()..to.parse::<usize>().unwrap().min(all.len())];
            if before.contains("moeSaved") { piece.into() } else { format!("+{piece}") }
        } else {
            format!("+{}", pages.all[at].1.len())
        };
        pages.answers.insert(seq, said);
        seq
    }
    fn ran(&self, _: u64, seq: u64) -> Option<String> {
        self.pages().answers.remove(&seq)
    }
    fn size(&self, _: u64, _: Size) {}
    fn input(&self, _: u64, _: Input) {}
    fn watch(&self, _: u64, _: Option<Cast>) {}
    fn shot(&self, _: u64, _: u64) -> Option<(u64, Arc<str>)> {
        None
    }
}

struct Here(Option<Arc<Editor>>);

impl Source for Here {
    fn ready(&self) -> bool {
        self.0.is_some()
    }
    fn start(&self) -> Result<Arc<dyn Engine>, String> {
        self.0.clone().map(|e| e as _).ok_or_else(|| "no engine".into())
    }
}

struct Desk {
    rig: Rig,
    editor: Arc<Editor>,
    views: Arc<Views>,
}

impl Desk {
    fn new(tag: &str) -> Self {
        Self::with(tag, true)
    }

    fn with(tag: &str, engine: bool) -> Self {
        let (rig, editor) = (Rig::new(tag), Arc::new(Editor::default()));
        let views = Views::new(Box::new(Here(engine.then(|| editor.clone()))));
        rig.remote.set_views(views.clone());
        Self { rig, editor, views }
    }

    fn agent(&self, key: &str) -> Caller {
        let project = PathBuf::from(self.rig.project());
        Caller { key: key.into(), name: format!("Agente {key}"), cwd: project.clone(), project, contract: None }
    }

    fn call(&self, by: &Caller, name: &str, args: Value) -> Result<String, String> {
        tool(&self.rig.remote, by, name, &args)
    }

    fn draws(&self, by: &Caller, name: &str) -> Result<String, String> {
        self.call(by, "design_run", json!({"path": FILE, "commands": [{"command": "node.create", "params": {"type": "frame", "name": name}}]}))
    }

    fn layers(&self, by: &Caller) -> String {
        self.call(by, "design_run", json!({"path": FILE, "commands": [{"command": "document.inspect"}]})).unwrap()
    }

    /// The person opens the design and looks at it: the number of its page.
    fn person_looks(&self) -> (moe_daemon::views::Looking, u64) {
        let before = self.editor.opened();
        let mut look = self.views.look(as_view(&self.rig, &self.rig.control.1).view.unwrap()).unwrap();
        look.say(Viewer::Room(Size { width: 900, height: 700, scale: 1.0 }), true);
        until("the View opens", || self.editor.opened() > before);
        (look, before as u64 + 1)
    }

    fn on_disk(&self) -> String {
        std::fs::read_to_string(self.rig.file()).unwrap()
    }
}

#[test]
fn an_agent_draws_reads_and_gets_a_picture_with_nobody_looking() {
    let desk = Desk::new("draws");
    let by = desk.agent("a");
    let before = desk.on_disk();
    let said = desk.draws(&by, "Início \"1\"; </script> ç😀").unwrap();
    assert!(said.contains(r#"{"command":"node.create","result":{"id":1}}"#) && said.contains("design_save"), "{said}");
    assert!(desk.layers(&by).contains("ç😀"));
    let told: Value = serde_json::from_str(&desk.call(&by, "design_picture", json!({"path": FILE, "scale": 2})).unwrap()).unwrap();
    let png = PathBuf::from(told["path"].as_str().unwrap());
    assert!(std::fs::read(&png).unwrap().starts_with(b"\x89PNG") && png.starts_with(std::env::temp_dir()));
    std::fs::remove_file(png).unwrap();
    assert_eq!((desk.editor.opened(), desk.views.list().len()), (1, 1), "one page for all its calls, and a View that waits for who looks");
    assert_eq!(desk.on_disk(), before, "drawing writes nothing in the project");
    let help = desk.call(&by, "design_run", json!({"path": FILE, "commands": [{"command": "help", "params": {"query": "s"}}]})).unwrap();
    assert!(help.contains("fill.set") && !help.contains("file.save"), "{help}");
    // What fails stops the rest, and says what is done.
    let failed = desk.call(&by, "design_run", json!({"path": FILE, "commands": [{"command": "node.create", "params": {"name": "b"}}, {"command": "fill.set"}, {"command": "node.create", "params": {"name": "c"}}]})).unwrap_err();
    assert!(failed.contains("command 2 of 3: fill.set: no command") && failed.contains(r#""id":2"#), "{failed}");
    assert!(!desk.layers(&by).contains("\"c\""));
    for bad in [json!({"scale": 9}), json!({"ids": ["1"]}), json!({"ids": []})] {
        let mut args = bad;
        args["path"] = FILE.into();
        assert!(desk.call(&by, "design_picture", args).is_err());
    }
}

#[test]
fn an_agent_reaches_no_file_outside_its_own_project() {
    let desk = Desk::new("reach");
    let by = desk.agent("a");
    let other = desk.rig.tmp.path().join("other");
    std::fs::create_dir_all(&other).unwrap();
    std::fs::write(other.join("theirs.figcraft"), "theirs").unwrap();
    let theirs = other.join("theirs.figcraft").display().to_string();
    for path in ["../outside.figcraft", "../other/theirs.figcraft", "design/../../outside.figcraft", "design/../design/app.figcraft", "out.figcraft", "up/outside.figcraft", "up/new.figcraft", "notes.txt", "/etc/hosts", "~/x.figcraft", "", ".", &theirs] {
        for (name, more) in [("design_run", json!({"create": true})), ("design_run", json!({})), ("design_picture", json!({})), ("design_save", json!({}))] {
            let mut args = more;
            args["path"] = path.into();
            assert!(desk.call(&by, name, args).is_err(), "{name} {path:?}");
        }
    }
    assert!(!desk.rig.tmp.path().join("new.figcraft").exists());
    // One whose folder is no project of this Moe has nothing at all.
    let stranger = Caller { project: other.clone(), cwd: other.clone(), ..desk.agent("s") };
    assert!(desk.call(&stranger, "design_run", json!({"path": "theirs.figcraft"})).unwrap_err().contains("not in a project"));
    assert!(desk.editor.opened() == 0 && !desk.rig.calls().contains("files add"), "no page opened and nothing reached the server");

    // One that works for a card has its copy of the project, and the project's own file is not in it.
    let worker = Caller { cwd: other.clone(), ..desk.agent("w") };
    assert!(desk.call(&worker, "design_run", json!({"path": desk.rig.file().display().to_string()})).is_err());
    assert!(desk.call(&worker, "design_run", json!({"path": "theirs.figcraft"})).is_ok());
    assert!(desk.call(&by, "design_run", json!({"path": desk.rig.file().display().to_string()})).is_ok(), "its own, by its whole name");
}

#[test]
fn no_command_that_leaves_the_design_gets_to_the_page() {
    let desk = Desk::new("leaves");
    let by = desk.agent("a");
    let batch = json!({"commands": [{"command": "collab.publish", "params": {"server": "wss://example.com"}}]});
    for (command, params) in [
        ("collab.join", json!({"link": "figcraft://join?server=ws://127.0.0.1:1/&file=f&token=t"})),
        ("file.open", json!({"path": "/etc/hosts"})),
        ("file.saveAs", json!({"data": true})),
        ("plugin.run", json!({})),
        ("library.add", json!({"path": "https://example.com"})),
        ("text.preview", json!({"command": "collab.leave"})),
        ("edit.repeat", json!({})),
        ("image.place", json!({"path": "/etc/hosts"})),
        ("command.batch", batch),
        ("settled", json!({})),
        ("commands", json!({})),
        ("ui.key", json!({})),
    ] {
        // The good one before it is not done either.
        let args = json!({"path": FILE, "commands": [{"command": "node.create", "params": {"name": "x"}}, {"command": command, "params": params}]});
        assert!(desk.call(&by, "design_run", args).is_err(), "{command}");
    }
    assert_eq!(desk.editor.opened(), 0);
    assert!(desk.call(&by, "design_run", json!({"path": FILE, "commands": [{"command": "node.create", "params": {"name": "x".repeat(2 << 20)}}]})).unwrap_err().contains("too much"));
}

#[test]
fn the_ticket_of_an_agents_page_is_good_once_and_its_door_opens_nothing_else() {
    let desk = Desk::new("ticket");
    desk.draws(&desk.agent("a"), "x").unwrap();
    let url = desk.editor.pages().all[0].0.clone();
    assert!(url.contains("&as=%41%67%65%6E%74%65"), "the others see its name: {url}");
    let (door, page, socket) = parts_of(url.split("&as=").next().unwrap());
    let join = |path: &str| {
        let mut req = format!("ws://{door}{path}").into_client_request().unwrap();
        req.headers_mut().insert("Origin", "null".parse().unwrap());
        tungstenite::client(req, TcpStream::connect(door).unwrap()).map(|(ws, _)| ws).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => r.status().as_u16(),
            other => panic!("{other}"),
        })
    };
    let ws = join(&socket).unwrap();
    assert_eq!(join(&socket).err(), Some(401), "once");
    assert_eq!(join("/v1").err(), Some(404));
    drop(ws);
    let get = |path: &str| {
        let mut s = TcpStream::connect(door).unwrap();
        write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
        let mut all = Vec::new();
        s.read_to_end(&mut all).unwrap();
        String::from_utf8_lossy(&all).into_owned()
    };
    let html = get(&page);
    let csp = html.lines().find(|l| l.starts_with("Content-Security-Policy")).unwrap();
    assert!(csp.contains("sandbox allow-scripts") && !csp.contains("allow-same-origin") && csp.contains("default-src 'none'") && csp.contains("connect-src 'self' data: blob:;"), "{csp}");
    for path in ["/v1", "/v1/link", "/", "/view/design/../files.json"] {
        assert!(get(path).starts_with("HTTP/1.1 404"), "{path}");
    }
    // Moe's typeface is there, and goes in before the file does.
    assert!(get("/view/design/moe/SemiBold.ttf").contains("font/ttf"));
    assert!(html.find("text.loadFont").unwrap() < html.find("collab.join").unwrap(), "{html}");
}

#[test]
fn the_person_and_an_agent_draw_at_the_same_time_and_each_undoes_its_own() {
    let desk = Desk::new("both");
    let (a, b) = (desk.agent("a"), desk.agent("b"));
    let (_look, person) = desk.person_looks();
    desk.draws(&a, "do agente").unwrap();
    desk.editor.hand(person, "node.create", json!({"name": "da pessoa"}));
    desk.draws(&b, "do outro").unwrap();
    assert_eq!(desk.editor.opened(), 3, "each has a page of its own");
    assert_eq!(desk.rig.calls().matches("files add").count(), 1, "all in one copy of the file");
    let all = desk.layers(&a);
    assert!(all.contains("do agente") && all.contains("da pessoa") && all.contains("do outro"), "{all}");

    let undo = json!({"path": FILE, "commands": [{"command": "edit.undo"}]});
    desk.call(&a, "design_run", undo.clone()).unwrap();
    let left = desk.layers(&b);
    assert!(!left.contains("do agente") && left.contains("da pessoa") && left.contains("do outro"), "{left}");
    assert!(desk.call(&a, "design_run", undo).unwrap().contains("\"undone\":false"), "what is left is not its own to undo");
    desk.editor.hand(person, "edit.undo", json!({}));
    assert!(desk.layers(&a).contains("do outro") && !desk.layers(&a).contains("da pessoa"));

    // At once, from as many threads, nothing is lost.
    std::thread::scope(|s| {
        for by in [&a, &b] {
            let desk = &desk;
            s.spawn(move || (0..20).for_each(|n| drop(desk.draws(by, &format!("{}{n}.", by.key)).unwrap())));
        }
        (0..20).for_each(|n| desk.editor.hand(person, "node.create", json!({"name": format!("p{n}.")})));
    });
    let all = desk.layers(&b);
    for name in ["a", "b", "p"].iter().flat_map(|who| (0..20).map(move |n| format!("{who}{n}."))) {
        assert!(all.contains(&name), "{name}");
    }
    // And the one save has what all drew.
    assert_eq!(desk.call(&a, "design_save", json!({"path": FILE})).unwrap(), format!("saved: {FILE}"));
    assert!(desk.on_disk().contains("do outro") && desk.on_disk().contains("p19.") && desk.on_disk().contains("b19."));
    // The person's own button goes on working after it.
    desk.rig.save(&desk.rig.control.1, false).unwrap();
}

#[test]
fn a_file_that_changed_outside_refuses_the_save_from_any_page() {
    let desk = Desk::new("outside");
    let (a, b) = (desk.agent("a"), desk.agent("b"));
    let token = &desk.rig.control.1;
    desk.draws(&a, "novo").unwrap();
    std::fs::write(desk.rig.file(), "pulled").unwrap();
    let said = desk.call(&a, "design_save", json!({"path": FILE})).unwrap_err();
    assert!(said.contains("changed on the disk") && said.contains("reload"), "{said}");
    assert_eq!(desk.on_disk(), "pulled");
    // Another is not let into a newer copy than the one somebody is in.
    assert!(desk.draws(&b, "x").unwrap_err().contains("another agent, Agente a,"));
    assert_eq!(desk.rig.calls().matches("files add").count(), 1);
    desk.call(&a, "design_run", json!({"path": FILE, "reload": true})).unwrap();
    assert_eq!(desk.rig.calls().matches("files add").count(), 2);
    assert!(!desk.layers(&a).contains("novo"));
    desk.call(&a, "design_save", json!({"path": FILE})).unwrap();

    // The person's View is in an older copy, and a reader's page took the newer one in: what the disk has is not the View's to write over.
    let (_look, person) = desk.person_looks();
    desk.editor.hand(person, "node.create", json!({"name": "velho"}));
    std::fs::write(desk.rig.file(), "pulled again").unwrap();
    desk.rig.open(token, FILE, false).unwrap();
    assert_eq!(desk.rig.save(token, false).unwrap_err().reason, Some(Reason::DesignChanged));
    assert!(desk.call(&a, "design_save", json!({"path": FILE})).unwrap_err().contains("changed on the disk"));
    assert_eq!(desk.on_disk(), "pulled again");
}

/// A call that comes while Moe closes starts no server: nobody would end it.
#[test]
fn nothing_starts_while_moe_closes() {
    let desk = Desk::new("closing");
    desk.draws(&desk.agent("a"), "um").unwrap();
    let started = || desk.rig.calls().matches("serve --listen").count();
    assert_eq!(started(), 1);
    desk.rig.remote.stop();
    assert!(desk.draws(&desk.agent("b"), "dois").unwrap_err().contains("closing"));
    assert_eq!(started(), 1);
}

/// A design past the size of its server takes nothing more: the agent is told, and not that it drew.
#[test]
fn what_the_server_undoes_is_not_said_to_be_drawn() {
    let desk = Desk::new("refused");
    let by = desk.agent("a");
    desk.draws(&by, "fica").unwrap();
    desk.editor.pages().refuses = true;
    let said = desk.draws(&by, "some").unwrap_err();
    assert!(said.contains("did not keep") && said.contains("another file") && !said.contains("Drawn"), "{said}");
    desk.editor.pages().refuses = false;
    assert!(desk.layers(&by).contains("fica") && !desk.layers(&by).contains("some"));
}

/// Each agent is somebody of its own in the file: its arrow is where it draws, and to read moves nothing.
#[test]
fn the_arrow_of_each_agent_goes_where_it_draws() {
    let desk = Desk::new("arrows");
    let (a, b) = (desk.agent("a"), desk.agent("b"));
    let arrows = || {
        let pages = desk.editor.pages();
        let all = pages.asked.iter().filter(|q| q["params"]["command"] == "collab.cursor");
        all.map(|q| q["params"]["params"]["x"].as_f64().unwrap()).collect::<Vec<_>>()
    };
    desk.draws(&a, "um").unwrap();
    desk.draws(&b, "dois").unwrap();
    assert_eq!(arrows(), [120.0, 220.0], "the middle of the layer of each");
    desk.layers(&a);
    assert_eq!(arrows().len(), 2);
    // Many at once: the first and the last, not one by one.
    let many: Vec<Value> = (0..20).map(|n| json!({"command": "node.create", "params": {"type": "frame", "name": n.to_string()}})).collect();
    desk.call(&a, "design_run", json!({"path": FILE, "commands": many})).unwrap();
    let all = arrows();
    assert!(all.len() < 12 && all.last() == Some(&2220.0), "{all:?}");
}

/// Nobody asks the person to open it: the View is there as soon as an agent draws, says who does, and does not come back once closed.
#[test]
fn what_an_agent_draws_is_a_view_by_itself_once() {
    let desk = Desk::new("shown");
    let (a, b) = (desk.agent("a"), desk.agent("b"));
    desk.layers(&a);
    assert!(desk.views.list().is_empty(), "to read is not to draw");
    desk.draws(&a, "um").unwrap();
    let all = desk.views.list();
    assert_eq!((all.len(), all[0].design.as_deref(), all[0].drawn.as_deref()), (1, Some(FILE), Some("a")));
    desk.draws(&b, "dois").unwrap();
    let all = desk.views.list();
    assert_eq!((all.len(), all[0].drawn.as_deref()), (1, Some("b")), "one View of a file, whoever draws");
    desk.views.close(all[0].view);
    desk.draws(&a, "três").unwrap();
    desk.draws(&b, "quatro").unwrap();
    assert!(desk.views.list().is_empty(), "closed, it stays so");
    // The copy of a card is not the project's file.
    let copy = desk.rig.tmp.path().join("copy/design");
    std::fs::create_dir_all(&copy).unwrap();
    std::fs::copy(desk.rig.file(), copy.join("loja.figcraft")).unwrap();
    let c = Caller { cwd: copy.parent().unwrap().into(), ..desk.agent("c") };
    desk.call(&c, "design_run", json!({"path": "design/loja.figcraft", "commands": [{"command": "node.create", "params": {"type": "frame", "name": "x"}}]})).unwrap();
    assert!(desk.views.list().is_empty());
}

#[test]
fn an_agent_is_told_when_its_copy_is_not_the_one_of_the_others() {
    let desk = Desk::new("behind");
    let a = desk.agent("a");
    let reload = json!({"path": FILE, "reload": true});
    desk.draws(&a, "antes").unwrap();
    std::fs::write(desk.rig.file(), "pulled").unwrap();
    // The person's View takes the new file in, so the disk is again what was last read.
    let (_look, person) = desk.person_looks();
    let said = desk.draws(&a, "sozinho").unwrap_err();
    assert!(said.contains("none of your commands was done") && said.contains("the person does not see") && said.contains("reload: true"), "{said}");
    // It may still look at what it had, and is told.
    let said = desk.layers(&a);
    assert!(said.contains("antes") && !said.contains("sozinho") && said.contains("reload: true"), "{said}");
    let said = desk.call(&a, "design_picture", json!({"path": FILE})).unwrap();
    std::fs::remove_file(serde_json::from_str::<Value>(&said).unwrap()["path"].as_str().unwrap()).unwrap();
    assert!(said.contains("reload: true"), "{said}");
    assert!(desk.call(&a, "design_save", json!({"path": FILE})).unwrap_err().contains("nothing was saved"));
    desk.call(&a, "design_run", reload).unwrap();
    assert!(desk.draws(&a, "junto").unwrap().contains("whoever has the design open sees it"));
    desk.editor.hand(person, "node.create", json!({"name": "da pessoa"}));
    let both = desk.layers(&a);
    assert!(both.contains("junto") && both.contains("da pessoa") && !both.contains("reload"), "{both}");
}

#[test]
fn a_page_opened_again_in_a_newer_copy_says_what_is_not_in_it() {
    let desk = Desk::new("moved");
    let a = desk.agent("a");
    desk.draws(&a, "antes").unwrap();
    std::fs::write(desk.rig.file(), "pulled").unwrap();
    desk.editor.pages().lost = true;
    let said = desk.draws(&a, "depois").unwrap_err();
    assert!(said.contains("none of your commands was done") && said.contains("did not save is not in it"), "{said}");
    // It is said once.
    desk.draws(&a, "depois").unwrap();
    let said = desk.layers(&a);
    assert!(said.contains("depois") && !said.contains("antes"), "{said}");
}

#[test]
fn who_keeps_an_older_copy_is_named_and_lets_go_by_itself() {
    let desk = Desk::new("older");
    let (a, b) = (desk.agent("a"), desk.agent("b"));
    let reload = json!({"path": FILE, "reload": true});
    desk.draws(&a, "do a").unwrap();
    desk.draws(&b, "do b").unwrap();
    std::fs::write(desk.rig.file(), "pulled").unwrap();
    // There is no View to close: it is told who, and what to ask of them. What the other drew is still there.
    let said = desk.call(&a, "design_run", reload.clone()).unwrap_err();
    assert!(said.contains("another agent, Agente b,") && said.contains("reload: true") && !said.contains("View"), "{said}");
    assert!(desk.layers(&b).contains("do b"));
    // Its own page never stands in the way of an agent, and then both are in the new copy.
    desk.call(&b, "design_run", reload.clone()).unwrap();
    desk.call(&a, "design_run", reload.clone()).unwrap();
    desk.draws(&a, "depois").unwrap();
    assert!(desk.layers(&b).contains("depois") && !desk.layers(&b).contains("do b"));
    // With the person there too, they are who is asked.
    let (_look, _) = desk.person_looks();
    std::fs::write(desk.rig.file(), "pulled again").unwrap();
    let said = desk.call(&a, "design_run", reload).unwrap_err();
    assert!(said.contains("the person has it open") && said.contains("close its View"), "{said}");
}

#[test]
fn the_contract_of_files_holds() {
    let desk = Desk::new("contract");
    let of = |files: &[&str], never: &[&str]| {
        let own = |all: &[&str]| all.iter().map(ToString::to_string).collect::<Vec<_>>();
        Caller { contract: Some(Contract::new(&own(files), &own(never)).unwrap()), ..desk.agent("c") }
    };
    let create = json!({"path": "design/new.figcraft", "create": true});
    let save = json!({"path": FILE});
    for by in [of(&[], &[]), of(&["docs", "design/other.figcraft"], &[]), of(&["."], &["Edit(design/**)"])] {
        assert!(desk.draws(&by, "x").unwrap_err().contains("contract"), "{by:?}");
        assert!(desk.call(&by, "design_save", save.clone()).unwrap_err().contains("contract"));
        assert!(desk.call(&by, "design_run", create.clone()).unwrap_err().contains("contract"));
        // It may still read it and look at it.
        desk.layers(&by);
        let told: Value = serde_json::from_str(&desk.call(&by, "design_picture", save.clone()).unwrap()).unwrap();
        std::fs::remove_file(told["path"].as_str().unwrap()).unwrap();
    }
    assert!(!desk.editor.pages().asked.iter().any(|a| a["params"]["command"] == "node.create" || a["params"]["command"] == "file.saveAs"));
    assert!(!Path::new(&desk.rig.project()).join("design/new.figcraft").exists());
    let by = of(&["design"], &[]);
    desk.draws(&by, "x").unwrap();
    desk.call(&by, "design_save", save).unwrap();
    assert!(desk.call(&by, "design_run", json!({"path": "design/new.figcraft"})).unwrap_err().contains("create"), "a name with a slip makes no file");
    desk.call(&by, "design_run", create).unwrap();
    assert!(std::fs::read(Path::new(&desk.rig.project()).join("design/new.figcraft")).unwrap().len() > 100);
}

#[test]
fn what_is_missing_is_said_and_where_to_get_it() {
    let desk = Desk::with("missing", false);
    let by = desk.agent("a");
    let said = desk.draws(&by, "x").unwrap_err();
    assert!(said.contains("browser engine") && said.contains("Moe's Views"), "{said}");
    let new = Path::new(&desk.rig.project()).join("design/new.figcraft");
    let said = desk.call(&by, "design_run", json!({"path": "design/new.figcraft", "create": true})).unwrap_err();
    assert!(said.contains("browser engine") && said.contains("nothing was done") && !new.exists(), "{said}");
    std::fs::remove_dir_all(desk.rig.tmp.path().join("figcraft")).unwrap();
    for args in [json!({"path": FILE}), json!({"path": "design/new.figcraft", "create": true})] {
        let said = desk.call(&by, "design_run", args).unwrap_err();
        assert!(said.contains("not downloaded") && said.contains("list of design files"), "{said}");
    }
    assert!(!new.exists());
}

#[test]
fn a_page_that_lost_the_file_is_opened_again_and_too_many_take_the_oldest() {
    let desk = Desk::new("again");
    let by = desk.agent("a");
    desk.draws(&by, "x").unwrap();
    desk.editor.pages().lost = true;
    desk.draws(&by, "y").unwrap();
    assert_eq!((desk.editor.opened(), desk.editor.pages().closed.clone()), (2, vec![1]));
    assert!(desk.layers(&by).contains('x'), "what was drawn is in the server's copy");
    for key in ["b", "c", "d", "e"] {
        desk.draws(&desk.agent(key), key).unwrap();
    }
    assert_eq!(desk.editor.pages().closed, [1, 2], "four at most, and the one unused the longest goes");
}

fn var(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(name).expect(name))
}

/// A project with the design MOE_DESIGN names and FigCraft's own page and server.
fn real(tag: &str) -> Rig {
    let rig = Rig::new(tag);
    std::fs::copy(var("MOE_DESIGN"), rig.file()).unwrap();
    let port = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    rig.remote.designs().set_up(var("MOE_FIGCRAFT"), port, Duration::from_secs(60), var("MOE_VIEW_OUT").join("none"));
    rig
}

/// The wall under the list of commands: what would leave the design, given to the real page itself. By hand, with what the test below needs. It
/// also makes `blank.figcraft` in MOE_VIEW_OUT.
#[test]
#[ignore = "needs the engine and FigCraft installed"]
fn nothing_comes_out_of_the_real_page() {
    let rig = real("real-wall");
    let out = var("MOE_VIEW_OUT");
    let (url, blank) = {
        let fake = Arc::new(Editor::default());
        let views = Views::new(Box::new(Here(Some(fake.clone()))));
        rig.remote.set_views(views.clone());
        let mut look = views.look(as_view(&rig, &rig.control.1).view.unwrap()).unwrap();
        look.say(Viewer::Room(Size { width: 900, height: 700, scale: 1.0 }), true);
        until("the page opens", || fake.opened() > 0);
        let url = fake.pages().all[0].0.clone();
        (url, out.join("blank.figcraft"))
    };
    let elsewhere = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    elsewhere.set_nonblocking(true).unwrap();
    let there = elsewhere.local_addr().unwrap();
    {
        let engine = moe_engine::host::Engine::start(&var("MOE_ENGINE_PROGRAM")).unwrap();
        let page = engine.open(&url, Size { width: 900, height: 700, scale: 1.0 }, moe_engine::host::Sinks { frame: Box::new(|_| {}), news: Box::new(|| {}) });
        let ask = |command: &str, params: Value| {
            let asked = Value::from(json!({"method": "engine.execute", "params": {"command": command, "params": params}}).to_string());
            let body = format!("const d = document.documentElement.dataset; if (d.moeReady === undefined) return \"-\"; delete d.moeSaid; d.moeAsked = {asked}; document.dispatchEvent(new Event(\"moe-ask\")); for (let n = 0; n < 900 && d.moeSaid === undefined; n++) await new Promise((r) => setTimeout(r, 10)); return \"+\" + d.moeSaid;");
            loop {
                let seq = engine.run(page, &body);
                let mut said = None;
                until("the page answers", || {
                    said = engine.ran(page, seq);
                    said.is_some()
                });
                if let Some(said) = said.unwrap().strip_prefix('+') {
                    return serde_json::from_str::<Value>(said).unwrap();
                }
            }
        };
        let mut out_of_it = Vec::new();
        ask("file.new", json!({}));
        let empty = ask("file.saveAs", json!({"data": true}));
        std::fs::write(&blank, base64::engine::general_purpose::STANDARD.decode(empty[1]["data"].as_str().unwrap()).unwrap()).unwrap();
        for (command, params) in [
            ("collab.join", json!({"link": format!("figcraft://join?server=ws://{there}/&file=f&token=t")})),
            ("collab.publish", json!({"server": format!("ws://{there}/?key=k")})),
            ("library.add", json!({"path": format!("ws://{there}/?file=f&token=t")})),
            ("help.page", json!({"url": format!("http://{there}/")})),
            ("document.followLink", json!({"url": format!("http://{there}/")})),
            ("file.open", json!({"path": "/etc/hosts"})),
            ("file.open", json!({"path": rig.file()})),
        ] {
            println!("{command}: {:.160}", ask(command, params).to_string());
            std::thread::sleep(Duration::from_secs(1));
            if let Ok((mut came, _)) = elsewhere.accept() {
                let mut head = [0; 600];
                came.set_read_timeout(Some(Duration::from_secs(1))).unwrap();
                let n = came.read(&mut head).unwrap_or_default();
                let head = String::from_utf8_lossy(&head[..n]);
                // A Moe that is open on this computer looks at each new port by itself, as `localhost` and with no browser's name.
                if !(head.contains("Host: localhost:") && !head.contains("User-Agent")) {
                    out_of_it.push(format!("{command}: {head}"));
                }
            }
        }
        println!("went to: {:?}", engine.at(page));
        println!("console: {:?}", engine.console(page).iter().map(|c| c.1.chars().take(160).collect::<String>()).collect::<Vec<_>>());
        assert!(out_of_it.is_empty(), "nothing comes out of the page: {out_of_it:#?}");
    }
}

/// A device that only reads opens the page itself, with no View and none of the agents' script: Moe's typeface is there too. By hand, as above.
#[test]
#[ignore = "needs the engine and FigCraft installed"]
fn a_tab_of_the_real_page_has_the_typeface() {
    let rig = real("real-tab");
    let opened = rig.open(&rig.control.1, FILE, false).unwrap();
    let url = format!("http://{}{}", rig.remote.addr().unwrap(), opened.page);
    let engine = moe_engine::host::Engine::start(&var("MOE_ENGINE_PROGRAM")).unwrap();
    let page = engine.open(&url, Size { width: 390, height: 700, scale: 1.0 }, moe_engine::host::Sinks { frame: Box::new(|_| {}), news: Box::new(|| {}) });
    let body = "for (let n = 0; n < 60; n++) { const all = performance.getEntriesByType('resource').filter((e) => e.name.endsWith('.ttf') && e.responseStatus === 200); if (all.length === 4) break; await new Promise((r) => setTimeout(r, 100)); } await new Promise((r) => setTimeout(r, 1500)); return '+' + performance.getEntriesByType('resource').filter((e) => e.name.endsWith('.ttf')).map((e) => e.name.split('/').pop() + e.responseStatus).join(' ');";
    let mut got = String::new();
    for _ in 0..4 {
        let seq = engine.run(page, body);
        let mut said = None;
        until("the page answers", || {
            said = engine.ran(page, seq);
            said.is_some()
        });
        got = said.unwrap();
        if got.matches("200").count() == 4 {
            break;
        }
    }
    let console = engine.console(page).iter().map(|c| c.1.clone()).collect::<Vec<_>>();
    assert_eq!(got.matches("200").count(), 4, "{got} {console:?}");
    assert!(!console.iter().any(|c| c.contains("was not loaded")), "{console:?}");
}

/// The real editor in the real engine, with no window, by hand: MOE_ENGINE_PROGRAM, MOE_FIGCRAFT (a folder as `install` leaves it), MOE_DESIGN
/// (a `.figcraft` with Moe's typeface in it) and MOE_VIEW_OUT, where the pictures go.
#[test]
#[ignore = "needs the engine and FigCraft installed"]
fn real_agents_draw_beside_the_person() {
    use moe_daemon::views::Installed;
    use moe_engine::wire::PICTURE_HEADER;
    let rig = real("real-agents");
    let out = var("MOE_VIEW_OUT");
    let views = Views::new(Box::new(Installed::new(&out.join("data"), true)));
    rig.remote.set_views(views.clone());
    let project = PathBuf::from(rig.project());
    let agent = |key: &str| Caller { key: key.into(), name: key.into(), cwd: project.clone(), project: project.clone(), contract: None };
    let (juno, wren) = (agent("Juno"), agent("Wren"));
    let run = |by: &Caller, commands: Value| {
        let began = std::time::Instant::now();
        let said = tool(&rig.remote, by, "design_run", &json!({"path": FILE, "commands": commands})).unwrap();
        println!("{}: {} ms {:.300}", by.key, began.elapsed().as_millis(), said);
        said
    };
    // Two look at the View, as a Mac and a phone do.
    let view = as_view(&rig, &rig.control.1).view.unwrap();
    let mut looks = [(1280, 800), (390, 700)].map(|(width, height)| {
        let mut look = views.look(view).unwrap();
        look.say(Viewer::Room(Size { width, height, scale: 1.0 }), true);
        look
    });
    let mut newest = |name: &str| {
        let mut last = [Vec::new(), Vec::new()];
        for _ in 0..100 {
            for (look, last) in looks.iter_mut().zip(&mut last) {
                if let Ok(Some(picture)) = look.picture() {
                    *last = picture;
                }
            }
            std::thread::sleep(Duration::from_millis(60));
        }
        for (n, picture) in last.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
            std::fs::write(out.join(format!("{name}-{n}.jpg")), &picture[PICTURE_HEADER..]).unwrap();
        }
        last.map(|p| !p.is_empty())
    };
    newest("before");
    let missing = run(&juno, json!([{"command": "text.missingFonts"}, {"command": "text.usedFonts"}]));
    assert!(!missing.contains("\"source\"") || missing.contains("AtkinsonHyperlegibleNext-Regular"), "{missing}");
    newest("still");
    let made = run(&juno, json!([{"command": "node.create", "params": {"type": "frame", "name": "do Juno", "x": 0, "y": -700, "width": 900, "height": 600, "props": {"fill": "#FF6B2C"}}}]));
    let id: u64 = made.split("\"id\":").nth(1).unwrap().split('}').next().unwrap().parse().unwrap();
    assert_eq!(newest("drawn"), [true, true], "both see it with nothing opened again");
    run(&wren, json!([{"command": "node.create", "params": {"type": "rectangle", "name": "do Wren", "x": 950, "y": -700, "width": 300, "height": 300}}]));
    run(&juno, json!([{"command": "fill.set", "params": {"ids": [id], "color": "#7C4DFF"}}, {"command": "node.create", "params": {"type": "text", "text": "Olá 10:06", "parent": id, "props": {"fontFamily": "Atkinson Hyperlegible Next", "fontSize": 80}}}]));
    // The arrow of each, with its name, is where it drew last.
    newest("arrows");
    let layers = json!([{"command": "document.inspect", "params": {"depth": 2, "outline": true}}]);
    let seen = run(&wren, layers.clone());
    assert!(seen.contains("do Juno") && seen.contains("do Wren") && seen.contains("10:06"));
    let told: Value = serde_json::from_str(&tool(&rig.remote, &juno, "design_picture", &json!({"path": FILE, "ids": [id]})).unwrap()).unwrap();
    std::fs::rename(told["path"].as_str().unwrap(), out.join("picture.png")).unwrap();
    // Juno undoes the text, the colour and the frame, and one more: what Wren drew stays.
    run(&juno, json!([{"command": "edit.undo"}, {"command": "edit.undo"}, {"command": "edit.undo"}]));
    let left = run(&wren, layers.clone());
    assert!(!left.contains("do Juno") && left.contains("do Wren"));
    run(&juno, json!([{"command": "edit.redo"}]));
    // The person's own button writes what both drew, and an agent's save goes on after it.
    rig.save(&rig.control.1, false).unwrap();
    tool(&rig.remote, &wren, "design_save", &json!({"path": FILE})).unwrap();
    let saved = std::fs::read(rig.file()).unwrap();
    println!("saved: {} bytes", saved.len());
    std::fs::write(rig.file(), "changed outside").unwrap();
    assert!(tool(&rig.remote, &wren, "design_save", &json!({"path": FILE})).is_err());
    std::fs::write(out.join("saved.figcraft"), saved).unwrap();
    // A new one, from nothing.
    let new = tool(&rig.remote, &juno, "design_run", &json!({"path": "design/new.figcraft", "create": true, "commands": [{"command": "node.create", "params": {"type": "frame", "name": "Novo"}}, {"command": "document.inspect"}]})).unwrap();
    println!("{new:.600}");
    tool(&rig.remote, &juno, "design_save", &json!({"path": "design/new.figcraft"})).unwrap();
    views.shutdown();
}

/// An agent that draws for an hour: what it changed is far more than the design has, and it goes on being kept. By hand, as the test above.
#[test]
#[ignore = "needs the engine and FigCraft installed"]
fn a_real_design_takes_far_more_changes_than_it_has() {
    let rig = real("real-many");
    let views = Views::new(Box::new(moe_daemon::views::Installed::new(&var("MOE_VIEW_OUT").join("data"), true)));
    rig.remote.set_views(views.clone());
    let project = PathBuf::from(rig.project());
    let by = Caller { key: "a".into(), name: "a".into(), cwd: project.clone(), project, contract: None };
    let run = |commands: Value| tool(&rig.remote, &by, "design_run", &json!({"path": FILE, "commands": commands}));
    let made = run(json!([{"command": "node.create", "params": {"type": "rectangle", "name": "x", "width": 9, "height": 9}}])).unwrap();
    let id: u64 = made.split("\"id\":").nth(1).unwrap().split('}').next().unwrap().parse().unwrap();
    let mut sent = 0_usize;
    while sent < 80 << 20 {
        let name = |n: usize| format!("{}{}", sent + n, "abcdefgh".repeat(40_000));
        let all: Vec<Value> = (0..3).map(|n| json!({"command": "node.set", "params": {"ids": [id], "props": {"name": name(n)}}})).collect();
        sent += 3 * 320_000;
        run(all.into()).unwrap_or_else(|why| panic!("after {} MiB: {why:.400}", sent >> 20));
        println!("{} MiB", sent >> 20);
    }
    run(json!([{"command": "node.set", "params": {"ids": [id], "props": {"name": "o último"}}}])).unwrap();
    assert!(run(json!([{"command": "document.inspect"}])).unwrap().contains("o último"));
    views.shutdown();
}

/// The sessions' socket as the program has it, over `rig`'s designs: each of `keys` is a session of the Host that works in the project.
fn served(rig: &Rig, views: &Arc<Views>, keys: &[&str], sock: &Path) -> moe_host::actor::HostActor {
    let mut host = moe_host::host::Host::new();
    for key in keys {
        let id = host.insert_session(moe_acp::AgentKind::Claude, rig.project().into(), None, None, moe_core::Level::Off, "default");
        host.session_mut(id).unwrap().key = (*key).into();
    }
    let actor = moe_host::actor::HostActor::start(host);
    moe_daemon::mcp::listen(sock, actor.handle(), moe_host::hub::Hub::default(), None, views.clone(), Some(Arc::downgrade(&rig.remote))).unwrap();
    actor
}

#[test]
fn a_session_draws_by_the_socket_and_who_is_no_session_does_not() {
    let desk = Desk::new("socket");
    let sock = TempPath::new("moe-1585", ".sock");
    let _actor = served(&desk.rig, &desk.views, &["a-1585"], &sock);
    let says = |from: Value| {
        let mut to = std::os::unix::net::UnixStream::connect(&sock).unwrap();
        let args = json!({"path": FILE, "commands": [{"command": "node.create", "params": {"type": "frame", "name": "x"}}]});
        writeln!(to, "{}", json!({"tool": "design_run", "args": args, "from": from})).unwrap();
        let mut said = String::new();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(to), &mut said).unwrap();
        serde_json::from_str::<Value>(&said).unwrap()
    };
    assert!(says(json!("nobody"))["err"].is_string() && says(Value::Null)["err"].is_string());
    assert_eq!(desk.editor.opened(), 0, "no page for who is not known");
    let said = says(json!("a-1585"));
    assert!(said["ok"].is_string(), "{said}");
}

/// A Claude, a Codex and an Antigravity draw in one file, by hand: with what the test above needs and MOE_TRIAL, a folder. It leaves the socket in
/// `MOE_TRIAL/sock` and goes on when `MOE_TRIAL/done` is there; the agents are started from outside, as `claude`, `codex` and `agy`.
#[test]
#[ignore = "needs the engine, FigCraft and the three agents"]
fn three_engines_draw_in_one_file() {
    let (rig, trial) = (real("real-engines"), var("MOE_TRIAL"));
    let views = Views::new(Box::new(moe_daemon::views::Installed::new(&trial.join("data"), true)));
    rig.remote.set_views(views.clone());
    // A socket's path has a short limit.
    let sock = TempPath::new("moe-1585", ".sock");
    let _actor = served(&rig, &views, &["claude", "codex", "agy"], &sock);
    std::fs::write(trial.join("project"), rig.project()).unwrap();
    std::fs::write(trial.join("sock"), sock.display().to_string()).unwrap();
    for _ in 0..1200 {
        if trial.join("done").exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    let project = PathBuf::from(rig.project());
    let by = Caller { key: "look".into(), name: "look".into(), cwd: project.clone(), project, contract: None };
    let layers = tool(&rig.remote, &by, "design_run", &json!({"path": FILE, "commands": [{"command": "document.inspect", "params": {"depth": 1}}]}));
    views.shutdown();
    let layers = layers.unwrap();
    std::fs::write(trial.join("layers.json"), &layers).unwrap();
    for (name, colour) in [("claude", "#FF6B2C"), ("codex", "#2E7D32"), ("agy", "#1565C0")] {
        let layer = layers.split("\"name\":").position(|l| l.starts_with(&format!("\"do {name}\"")));
        assert!(layer.is_some() && layers.to_uppercase().contains(colour), "{name}");
    }
}
