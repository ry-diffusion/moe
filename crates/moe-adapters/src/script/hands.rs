//! What a script does to the world. Each thing is a step of the conversation, with the look the agent's own tool has, and obeys the mode
//! and the rules of permission.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::{BufRead as _, BufReader, Read, Seek as _};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_acp::ProcessGroup;
use moe_core::contract::Contract;
use moe_core::permrules::{decide, glob, main_argument, refused};
use serde_json::{Value, json};

use super::{World, held_shell};
use crate::claude::tool_call;

/// Reads of one script that are a step each; the others are counted in one.
const READS: usize = 40;
/// The letters of a file the person sees in the step that read it.
const SHOWN: usize = 8000;
/// What a command may print: more is a mistake, and all of it is in memory.
const OUTPUT: u64 = 32 << 20;
/// What the person sees of a command's output: its end.
const SEEN: usize = 20_000;
/// How long the sleeps of one script may be together: who sleeps longer waits for something that says by itself when it ends.
const SLEEP: u64 = 120_000;
/// The files a search looks in, at most.
const MOST: usize = 50_000;
/// The biggest picture the model takes.
const PICTURE: u64 = 3_700_000;
const TICK: Duration = Duration::from_millis(100);

/// What a step touches, for [`free`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum What {
    /// A file, and whether it is in the project.
    Read(bool),
    Edit(bool),
    Command,
    Tool,
}

/// What the mode says of a step: true goes on, false asks the person. `asked`: Claude itself asked about this script (in `auto`, it judged
/// it a risk).
pub(super) fn free(mode: Option<&str>, asked: bool, what: What) -> Result<bool, &'static str> {
    match (mode, what) {
        (_, What::Read(true)) | (Some("bypassPermissions"), _) | (Some("acceptEdits"), What::Edit(true)) => Ok(true),
        (Some("plan"), What::Edit(_)) => Err("the conversation is in plan mode: change no file. Tell the person the plan; they change the mode"),
        (Some("auto"), _) => Ok(!asked),
        _ => Ok(false),
    }
}

/// A command in a shell, with all that it started.
pub(super) struct Shell {
    child: Mutex<Child>,
    group: ProcessGroup,
    pid: u32,
    /// The script itself stopped it.
    meant: AtomicBool,
}

impl Shell {
    pub fn kill(&self) {
        self.group.kill_tree(&mut self.child.lock().unwrap_or_else(PoisonError::into_inner));
        self.group.kill_descendants_after_exit(self.pid);
    }
}

/// Something started by a script that may still run.
enum Live {
    Command(Arc<Shell>),
    /// A run of `run_task`, from when it has an id until it ends, and whether this script started it. It goes on without the script.
    Task(Arc<Mutex<Option<String>>>, bool),
    /// An agent this script waits for, by its name, until it answers.
    Agent(Arc<Mutex<Option<String>>>),
}

/// The way back to the script: `(id, json)`. As long as somebody holds one, something may still come.
pub(super) type Came = Arc<SyncSender<(u32, String)>>;

pub(super) struct Hands {
    world: Arc<World>,
    /// The `script` call; the steps are `<call>/1`, `<call>/2`…
    call: String,
    asked: bool,
    pub stop: Arc<AtomicBool>,
    pub came: Came,
    /// When the script last got the word: only its own time counts as a loop.
    pub turn: std::rc::Rc<Cell<Instant>>,
    /// The end of its time. Waiting for the person does not count.
    pub until: Cell<Instant>,
    /// When it goes on without its call, where the person talks to the agent. The person's time does not count here either.
    pub leaves: Cell<Option<Instant>>,
    /// Questions open now.
    pub questions: Arc<AtomicUsize>,
    pub printed: RefCell<String>,
    pub images: Arc<Mutex<Vec<Value>>>,
    steps: Cell<usize>,
    reads: Cell<usize>,
    /// The reads since the last step of another kind, by what each asked: the same one again is the same step.
    again: RefCell<HashMap<String, String>>,
    live: RefCell<HashMap<u32, Live>>,
    slept: Cell<u64>,
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}

/// The first [`SHOWN`] letters of `text`, in whole lines, and how many lines more it has.
fn start(text: &str) -> String {
    let Some((cut, _)) = text.char_indices().nth(SHOWN) else { return text.to_string() };
    let end = text[..cut].rfind('\n').unwrap_or(cut);
    format!("{}\n… +{}", &text[..end], text[end..].trim_start_matches('\n').lines().count())
}

fn content(text: &str) -> Value {
    json!([{"type": "content", "content": {"type": "text", "text": text}}])
}

impl Hands {
    pub fn new(world: Arc<World>, call: String, asked: bool, stop: Arc<AtomicBool>, came: Came, limit: Duration) -> Self {
        let leaves = world.talks.get().map(|holds| Instant::now() + *holds);
        Self {
            leaves: Cell::new(leaves),
            world,
            call,
            asked,
            stop,
            came,
            turn: std::rc::Rc::new(Cell::new(Instant::now())),
            until: Cell::new(Instant::now() + limit),
            questions: Arc::default(),
            printed: RefCell::default(),
            images: Arc::default(),
            steps: Cell::new(0),
            reads: Cell::new(0),
            again: RefCell::default(),
            live: RefCell::default(),
            slept: Cell::new(0),
        }
    }

    /// The servers' tools, by name: `{"moe": ["board_list", …]}`.
    pub fn names(&self) -> String {
        self.world.names()
    }

    /// What it waits for and goes on without it, as a script waits for it again.
    pub fn going(&self) -> Vec<String> {
        let live = self.live.borrow();
        let name = |of: &Mutex<Option<String>>| of.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map(|n| json!(n));
        let again = |l: &Live| match l {
            Live::Task(run, _) => name(run).map(|id| format!("moe.task({id})")),
            Live::Agent(who) => name(who).map(|n| format!("agent({{name: {n}}})")),
            Live::Command(_) => None,
        };
        live.values().filter_map(again).collect()
    }

    /// The person takes this long to answer.
    pub fn thinks(&self, long: Duration) {
        self.until.set(self.until.get() + long);
        self.leaves.set(self.leaves.get().map(|at| at + long));
    }

    /// It has waited for long: who called it does not wait any more.
    pub fn leave(&self) {
        if self.leaves.get().is_some_and(|at| Instant::now() > at) {
            self.leaves.set(None);
            self.world.leave_call(&self.call);
        }
    }

    /// `__now`: the answer, as the script reads it.
    pub fn now(&self, name: &str, args: &str) -> String {
        let args: Value = serde_json::from_str(args).unwrap_or_default();
        let said = self.act(name, &args);
        self.turn.set(Instant::now());
        match said {
            Ok(v) => json!({"ok": v}),
            Err(e) => json!({"error": e}),
        }
        .to_string()
    }

    fn act(&self, name: &str, a: &Value) -> Result<Value, String> {
        match name {
            "print" => {
                let mut out = self.printed.borrow_mut();
                // Past the limit nobody reads it.
                if out.len() < 4 * super::engine::ANSWER {
                    out.push_str(text(&a[0]));
                    out.push('\n');
                }
                Ok(Value::Null)
            }
            "files" => Ok(json!(self.files()?)),
            "named" => self.named(text(&a[0]), text(&a[1])),
            "peek" => Ok(self.peek(text(&a[0])).map_or(Value::Null, Value::String)),
            "exists" => Ok(json!(self.place(text(&a[0])).0.exists())),
            "read" => self.read(text(&a[0]), a[1].as_u64(), a[2].as_u64()).map(Value::String),
            "show" => self.show(text(&a[0])),
            "globbed" => {
                self.told("Glob", text(&a[0]), &format!("{} files", a[1]), a[2].as_array().into_iter().flatten().map(|f| text(f).to_string()));
                Ok(Value::Null)
            }
            "grep" => Ok(self.grep(text(&a[0]), &a[1])),
            "grepped" => {
                self.found(text(&a[0]), a[1].as_u64().unwrap_or_default(), a[2].as_u64().unwrap_or_default(), a[3].as_array().map_or(&[], Vec::as_slice));
                Ok(Value::Null)
            }
            "before" => Ok(json!(self.whole(text(&a[0]))?)),
            "edit" => self.edit(text(&a[0]), text(&a[1]), text(&a[2])),
            "write" => self.write(text(&a[0]), text(&a[1]), a[2] == true),
            "spawn" => self.spawn(a[0].as_u64().unwrap_or_default() as u32, text(&a[1]), &a[2]),
            "stop" => {
                self.end(a[0].as_u64().unwrap_or_default() as u32);
                Ok(Value::Null)
            }
            "help" => self.world.help(text(&a[0])).map(Value::String),
            _ => Err(format!("no function {name}")),
        }
    }

    // ---- steps ----------------------------------------------------------------------------------------------------------------

    fn step(&self, name: &str, input: &Value) -> String {
        if name != "Read" {
            self.again.borrow_mut().clear();
        }
        self.steps.set(self.steps.get() + 1);
        let id = format!("{}/{}", self.call, self.steps.get());
        (self.world.up)(tool_call(&Value::Null, &json!({"id": id, "name": name, "input": input})));
        id
    }

    /// A step ends: what it gave or why it did not go. An edit keeps its diff.
    fn ended(&self, id: &str, said: &Result<String, String>) {
        ended(&self.world, id, said);
    }

    /// A search that already happened.
    fn told(&self, name: &str, what: &str, sum: &str, some: impl Iterator<Item = String>) {
        let id = self.step(name, &json!({"pattern": what}));
        self.ended(&id, &Ok(std::iter::once(sum.to_string()).chain(some).collect::<Vec<_>>().join("\n")));
    }

    fn found(&self, what: &str, lines: u64, files: u64, some: &[Value]) {
        self.told("Grep", what, &format!("{lines} lines in {files} files"), some.iter().map(|f| format!("{}:{}: {}", text(&f["path"]), f["line"], text(&f["text"]).chars().take(200).collect::<String>())));
    }

    /// Whether the step `id` may go on, by the rules and the mode; it waits for the person when one of them says so.
    fn may(&self, id: &str, name: &str, input: &Value, what: What) -> Result<(), String> {
        self.held(name, input, what)?;
        if let Some(r) = refused(&self.world.denied, &self.world.cwd.display().to_string(), name, main_argument(name, input).as_deref()) {
            return Err(format!("a rule of the person's settings denies this: {}", r.label()));
        }
        let mode = self.world.mode.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if free(mode.as_deref(), self.asked, what)? {
            return Ok(());
        }
        let session = self.world.always.lock().unwrap_or_else(PoisonError::into_inner).contains(name);
        let mut call = tool_call(&Value::Null, &json!({"id": id, "name": name, "input": input}));
        call["_meta"]["moe"]["tool"] = json!(name);
        if session {
            call["_meta"]["moe"]["sessionAlways"] = json!(true);
        }
        let (tx, rx) = std::sync::mpsc::channel();
        let from = Instant::now();
        (self.world.ask)(call, crate::permission_options(), Box::new(move |choice, _| drop(tx.send(choice))));
        let choice = loop {
            match rx.recv_timeout(TICK) {
                Ok(c) => break c,
                Err(RecvTimeoutError::Timeout) if !self.stop.load(Ordering::Relaxed) => {}
                Err(_) => break None,
            }
        };
        self.thinks(from.elapsed());
        tracing::info!(tool = name, ?choice, "a step of a script was decided");
        match choice.as_deref() {
            Some("allow") => Ok(()),
            Some("always") => {
                self.world.always.lock().unwrap_or_else(PoisonError::into_inner).insert(name.to_string());
                Ok(())
            }
            _ => Err("the person refused this step in Moe".into()),
        }
    }

    /// The contract of an agent that another one made (MOE-1522): before the person's rules and the mode, so in `bypassPermissions` too.
    /// What a command of `$` changes is held by [`held_shell`].
    fn held(&self, name: &str, input: &Value, what: What) -> Result<(), String> {
        let Some(contract) = self.world.contract.lock().unwrap_or_else(PoisonError::into_inner).clone() else { return Ok(()) };
        let cwd = &self.world.cwd;
        let target = main_argument(name, input);
        let real = target.as_deref().filter(|_| matches!(what, What::Read(_) | What::Edit(_))).and_then(|t| lands(Path::new(t)));
        if matches!(what, What::Edit(_)) {
            let named = Path::new(target.as_deref().unwrap_or_default());
            contract.may_change(real.as_deref().and_then(|r| r.strip_prefix(cwd).ok()), &named.strip_prefix(cwd).unwrap_or(named).display().to_string())?;
        }
        let at = cwd.display().to_string();
        contract.may_call(&at, name, target.as_deref())?;
        real.map_or(Ok(()), |r| contract.may_call(&at, name, r.to_str()))
    }

    // ---- files ----------------------------------------------------------------------------------------------------------------

    /// The file a script names, and whether it is in the project (links followed).
    fn place(&self, path: &str) -> (PathBuf, bool) {
        let path = path.strip_prefix('~').filter(|p| p.is_empty() || p.starts_with('/')).map_or_else(|| PathBuf::from(path), |p| moe_acp::home_dir().join(p.trim_start_matches('/')));
        // `..` goes first: a folder that does not exist yet has no real path.
        let mut full = PathBuf::new();
        for part in self.world.cwd.join(path).components() {
            match part {
                std::path::Component::ParentDir => drop(full.pop()),
                std::path::Component::CurDir => {}
                part => full.push(part),
            }
        }
        let real = full.ancestors().find_map(real);
        let inside = real.is_some_and(|r| r.starts_with(&self.world.cwd));
        (full, inside)
    }

    /// The project's files, from its folder: what git knows and does not ignore, or everything where there is no git.
    fn files(&self) -> Result<Vec<String>, String> {
        let cwd = &self.world.cwd;
        let mut git = Command::new("git");
        git.args(["ls-files", "-z", "--cached", "--others", "--exclude-standard"]).current_dir(cwd).env("PATH", moe_acp::search_path()).stdin(Stdio::null());
        moe_acp::configure_child(&mut git, false);
        let mut all: Vec<String> = match git.output() {
            Ok(o) if o.status.success() => o.stdout.split(|b| *b == 0).filter(|p| !p.is_empty()).map(|p| String::from_utf8_lossy(p).into_owned()).filter(|p| cwd.join(p).exists()).collect(),
            _ => walk(cwd)?,
        };
        self.keep_readable(cwd, &mut all);
        Ok(all)
    }

    /// Without the files of `dir` that the person's settings close, in order.
    fn keep_readable(&self, dir: &Path, all: &mut Vec<String>) {
        let never = self.world.contract.lock().unwrap_or_else(PoisonError::into_inner).as_ref().map_or_default(Contract::rules);
        let closed: Vec<_> = self.world.denied.iter().cloned().chain(never).filter(|r| r.tool == "Read").collect();
        if !closed.is_empty() {
            let at = self.world.cwd.display().to_string();
            all.retain(|p| decide(&closed, "", &at, "Read", Some(&dir.join(p).display().to_string())).is_none());
        }
        all.sort_unstable();
        all.dedup();
    }

    /// The files under the folder `dir` that `rest` of a pattern may name, git or not: `[the folder, its files from there]`. A folder out of
    /// the project asks as the reading of a file of it does.
    fn named(&self, dir: &str, rest: &str) -> Result<Value, String> {
        let (full, inside) = self.place(dir);
        let mode = self.world.mode.lock().unwrap_or_else(PoisonError::into_inner).clone();
        if !free(mode.as_deref(), self.asked, What::Read(inside))? {
            let input = json!({"file_path": full});
            let id = self.step("Read", &input);
            let said = self.may(&id, "Read", &input, What::Read(inside));
            self.ended(&id, &said.clone().map(|()| String::new()));
            said?;
        }
        let mut found = vec![];
        below(&full, &rest.split('/').filter(|s| !s.is_empty()).collect::<Vec<_>>(), &mut found)?;
        let mut all: Vec<String> = found.iter().filter_map(|f| f.strip_prefix(&full).ok()).map(|p| p.to_string_lossy().replace('\\', "/")).collect();
        self.keep_readable(&full, &mut all);
        Ok(json!([with_slashes(&full), all]))
    }

    /// The text of a file of the list; none of one that is not text.
    fn peek(&self, path: &str) -> Option<String> {
        String::from_utf8(std::fs::read(self.world.cwd.join(path)).ok()?).ok().filter(|t| !t.contains('\0'))
    }

    fn grep(&self, what: &str, list: &Value) -> Value {
        let mut found = vec![];
        let mut files = 0;
        for path in list.as_array().into_iter().flatten().map(text) {
            let Some(all) = self.peek(path).filter(|t| t.contains(what)) else { continue };
            files += 1;
            found.extend(all.split('\n').enumerate().filter(|(_, l)| l.contains(what)).map(|(i, l)| json!({"path": path, "line": i + 1, "text": l})));
        }
        self.found(what, found.len() as u64, files, &found[..found.len().min(20)]);
        Value::Array(found)
    }

    fn read(&self, path: &str, from: Option<u64>, to: Option<u64>) -> Result<String, String> {
        let (full, inside) = self.place(path);
        let mut input = json!({"file_path": full});
        if let Some(from) = from {
            input["offset"] = json!(from);
            if let Some(to) = to {
                input["limit"] = json!((to + 1).saturating_sub(from));
            }
        }
        let asks = input.to_string();
        let again = self.again.borrow().get(&asks).cloned();
        let id = again.or_else(|| {
            self.reads.set(self.reads.get() + 1);
            let id = (self.reads.get() <= READS || !inside).then(|| self.step("Read", &input))?;
            self.again.borrow_mut().insert(asks, id.clone());
            Some(id)
        });
        let said = self.may(id.as_deref().unwrap_or_default(), "Read", &input, What::Read(inside)).and_then(|()| std::fs::read(&full).map_err(|e| format!("{path}: {e}"))).map(|b| String::from_utf8_lossy(&b).into_owned()).map(|all| match from {
            None => all,
            Some(from) => {
                let from = from.max(1) as usize - 1;
                all.split('\n').skip(from).take(to.map_or(usize::MAX, |to| (to as usize).saturating_sub(from))).collect::<Vec<_>>().join("\n")
            }
        });
        if let Some(id) = id {
            match &said {
                // As content, which takes the place of what the same step had.
                Ok(t) => (self.world.up)(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed", "content": content(&start(t))})),
                Err(e) => self.ended(&id, &Err(e.clone())),
            }
        }
        said
    }

    fn show(&self, path: &str) -> Result<Value, String> {
        let (full, inside) = self.place(path);
        let input = json!({"file_path": full});
        let id = self.step("Read", &input);
        let said = self.may(&id, "Read", &input, What::Read(inside)).and_then(|()| {
            let kind = match full.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
                Some("png") => "image/png",
                Some("jpg" | "jpeg") => "image/jpeg",
                Some("gif") => "image/gif",
                Some("webp") => "image/webp",
                _ => return Err(format!("{path}: show takes a PNG, JPEG, GIF or WebP")),
            };
            let size = std::fs::metadata(&full).map_err(|e| format!("{path}: {e}"))?.len();
            if size > PICTURE {
                return Err(format!("{path} has {size} bytes: the most is {PICTURE}"));
            }
            let data = std::fs::read(&full).map_err(|e| format!("{path}: {e}"))?;
            Ok(json!({"type": "image", "mimeType": kind, "data": base64::engine::general_purpose::STANDARD.encode(data)}))
        });
        match said {
            Ok(image) => {
                (self.world.up)(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed", "content": [{"type": "content", "content": image}]}));
                self.images.lock().unwrap_or_else(PoisonError::into_inner).push(image);
                Ok(Value::Null)
            }
            Err(e) => {
                self.ended(&id, &Err(e.clone()));
                Err(e)
            }
        }
    }

    /// The whole text of a file that is going to change.
    fn whole(&self, path: &str) -> Result<String, String> {
        let full = self.place(path).0;
        let bytes = std::fs::read(&full).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { format!("{path} does not exist: write(path, text) makes a new file") } else { format!("{path}: {e}") })?;
        String::from_utf8(bytes).map_err(|_| format!("{path} is not UTF-8 text. Nothing was changed"))
    }

    fn edit(&self, path: &str, before: &str, after: &str) -> Result<Value, String> {
        let (full, inside) = self.place(path);
        let input = json!({"file_path": full});
        let id = self.step("Edit", &input);
        let places = moe_core::diff::places(before, after, 3).into_iter();
        let diffs: Vec<Value> = places.map(|p| json!({"type": "diff", "path": full, "oldText": p.old, "newText": p.new, "_meta": {"moe": {"at": p.at}}})).collect();
        (self.world.up)(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "content": diffs}));
        let said = self.may(&id, "Edit", &input, What::Edit(inside)).and_then(|()| {
            // The person may have taken a while to answer, and others write here too.
            if self.whole(path)? != before {
                return Err(format!("{path} changed meanwhile. Nothing was changed; read it again"));
            }
            std::fs::write(&full, after).map_err(|e| format!("{path}: {e}"))
        });
        self.ended(&id, &said.clone().map(|()| String::new()));
        said.map(|()| Value::Null)
    }

    fn write(&self, path: &str, body: &str, over: bool) -> Result<Value, String> {
        let (full, inside) = self.place(path);
        if full.exists() && !over {
            return Err(format!("{path} exists: change it with edit(path, old, new). To replace all of it, write(path, text, {{overwrite: true}})"));
        }
        let input = json!({"file_path": full, "content": body});
        let id = self.step("Write", &input);
        let said = self.may(&id, "Write", &input, What::Edit(inside)).and_then(|()| {
            full.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&full, body)).map_err(|e| format!("{path}: {e}"))
        });
        self.ended(&id, &said.clone().map(|()| String::new()));
        said.map(|()| json!(body.len()))
    }

    // ---- commands and tasks -----------------------------------------------------------------------------------------------------

    fn spawn(&self, id: u32, line: &str, set: &Value) -> Result<Value, String> {
        use moe_core::tasks::load::{by_hand_in, only_reads_in, refusal_in};
        let dir = self.place(set["cwd"].as_str().unwrap_or(".")).0;
        // The web is a small Claude that has nothing else: what a page says to it reaches no file.
        let web = set["web"] == true;
        let (name, input, what) = if web { ("WebSearch", json!({"query": line}), What::Tool) } else { ("Bash", json!({"command": line}), What::Command) };
        let step = self.step(name, &input);
        let guard = self.world.guard && !web;
        let refused = refusal_in(&dir, line, guard).map(|m| format!("{m}. Here that is moe.run(\"name\", \"args\")")).or_else(|| {
            let edit = by_hand_in(&dir, line, guard)?;
            let use_ = if edit.new { "write(path, text)" } else { "edit(path, old, new), or edit(path, [[old, new], …])" };
            Some(format!("DO NOT EDIT FILES THROUGH $ ({}). Use {use_}: the person follows each change as a diff.", edit.files.join(", ")))
        });
        let refused = refused.or_else(|| only_reads_in(&dir, line, guard).then(|| READ.to_string()));
        let begun = refused.map_or(Ok(()), Err).and_then(|()| self.may(&step, name, &input, what)).and_then(|()| {
            let mut cmd = if web {
                let mut cmd = Command::new(moe_acp::which("claude").ok_or("there is no claude on this computer")?);
                cmd.args(["-p", "--model", "sonnet", "--tools", "WebSearch,WebFetch", "--allowedTools", "WebSearch,WebFetch", "--strict-mcp-config", "--setting-sources", "", "--disable-slash-commands", "--no-session-persistence", "--"]);
                cmd.arg(format!("{line}\n\nLook on the web now. Answer with what was asked and the address of each source, and nothing else."));
                cmd
            } else {
                let bash = moe_acp::which("bash").or_else(|| moe_acp::which("sh")).ok_or("there is no bash on this computer")?;
                let contract = self.world.contract.lock().unwrap_or_else(PoisonError::into_inner).clone();
                let mut cmd = match contract {
                    Some(c) => held_shell::held(&c, &self.world.cwd, self.world.commits.load(Ordering::Relaxed), &bash)?,
                    None => Command::new(bash),
                };
                cmd.args(["-c", line]);
                cmd
            };
            cmd.current_dir(&dir).env("PATH", moe_acp::search_path()).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
            cmd.envs(set["env"].as_object().into_iter().flatten().map(|(k, v)| (k, v.as_str().map_or_else(|| v.to_string(), str::to_string))));
            moe_acp::configure_child(&mut cmd, true);
            // One lock with the Stop: a command is either seen by it or never starts.
            let mut commands = self.world.commands.lock().unwrap_or_else(PoisonError::into_inner);
            if self.stop.load(Ordering::Relaxed) {
                return Err("the person stopped it".into());
            }
            let mut child = cmd.spawn().map_err(|e| format!("{}: {e}", dir.display()))?;
            let pipes: [Option<Box<dyn Read + Send>>; 2] = [child.stdout.take().map(|p| Box::new(p) as _), child.stderr.take().map(|p| Box::new(p) as _)];
            let shell = Arc::new(Shell { group: ProcessGroup::attach(&child), pid: child.id(), child: Mutex::new(child), meant: AtomicBool::new(false) });
            commands.push(shell.clone());
            Ok((shell, pipes))
        });
        let (shell, pipes) = match begun {
            Ok(c) => c,
            Err(e) => {
                self.ended(&step, &Err(e.clone()));
                return Err(e);
            }
        };
        self.live.borrow_mut().insert(id, Live::Command(shell.clone()));
        let until = set["timeout"].as_u64().map(|ms| Instant::now() + Duration::from_millis(ms));
        let (world, came) = (self.world.clone(), self.came.clone());
        thread(move || follow(&world, &step, id, &came, &shell, pipes, until)).map(|_| Value::Null)
    }

    fn end(&self, id: u32) {
        match self.live.borrow().get(&id) {
            Some(Live::Command(shell)) => {
                shell.meant.store(true, Ordering::Relaxed);
                shell.kill();
            }
            Some(Live::Task(run, true)) => {
                if let Some(run) = run.lock().unwrap_or_else(PoisonError::into_inner).clone() {
                    let world = self.world.clone();
                    let _ = thread(move || drop(world.tool("moe", "run_task", &json!({"action": "cancel", "id": run}))));
                }
            }
            Some(Live::Task(_, false) | Live::Agent(_)) | None => {}
        }
    }

    /// The script ended: nothing it started in a shell outlives it, and the reads that had no step of their own get one.
    pub fn close(&self) {
        for l in self.live.borrow().values() {
            match l {
                Live::Command(shell) => {
                    shell.kill();
                    self.world.commands.lock().unwrap_or_else(PoisonError::into_inner).retain(|s| !Arc::ptr_eq(s, shell));
                }
                // A run that goes on without it: the agent is told when it ends.
                Live::Task(run, _) => {
                    if let Some(id) = run.lock().unwrap_or_else(PoisonError::into_inner).take() {
                        drop(self.world.tool("moe", "run_task", &json!({"action": "tell", "id": id})));
                    }
                }
                Live::Agent(_) => {}
            }
        }
        if let Some(more) = self.reads.get().checked_sub(READS).filter(|n| *n > 0) {
            let id = self.step("Read", &json!({"file_path": format!("{more} more files")}));
            self.ended(&id, &Ok(String::new()));
        }
    }

    // ---- what comes later -------------------------------------------------------------------------------------------------------

    /// `__later`: the answer comes back through `came`.
    pub fn later(&self, id: u32, name: &str, args: &str) {
        let args: Value = serde_json::from_str(args).unwrap_or_default();
        if let Err(e) = self.set_off(id, name, &args) {
            let _ = self.came.try_send((id, json!({"error": e}).to_string()));
        }
        self.turn.set(Instant::now());
    }

    fn set_off(&self, id: u32, name: &str, a: &Value) -> Result<(), String> {
        let came = self.came.clone();
        let answer = move |said: Result<Value, String>| drop(came.send((id, said.map_or_else(|e| json!({"error": e}), |v| json!({"ok": v})).to_string())));
        match name {
            "sleep" => {
                let ms = a[0].as_f64().unwrap_or_default() as u64;
                self.slept.set(self.slept.get().saturating_add(ms));
                if self.slept.get() > SLEEP {
                    return Err("a script sleeps 2 minutes at most. await moe.task(\"its name or id\") waits for a task that runs and comes back as it ends; for anything else end your turn".into());
                }
                thread(move || {
                    std::thread::sleep(Duration::from_millis(ms));
                    answer(Ok(Value::Null));
                })?;
            }
            "ask" => {
                let questions: Vec<Value> = a[0].as_array().into_iter().flatten().map(question).collect::<Option<_>>().ok_or("ask({question, options: [{label, description}, …], multiSelect?}, …)")?;
                let input = json!({"questions": questions});
                let call = json!({"toolCallId": format!("{}/ask-{id}", self.call), "title": "AskUserQuestion", "kind": "other", "rawInput": input, "_meta": {"moe": {"questions": questions}}});
                let open = self.questions.clone();
                open.fetch_add(1, Ordering::Relaxed);
                (self.world.ask)(call, crate::claude::ask_options(), Box::new(move |choice, result| {
                    open.fetch_sub(1, Ordering::Relaxed);
                    let answers = &result["_meta"]["moe"]["answers"];
                    answer(if choice.as_deref() == Some("allow") && answers.is_object() { Ok(answers.clone()) } else { Err("the person did not answer".into()) });
                }));
            }
            // What a script that went on without its call gave, once it ends.
            "result" => {
                let n = a[0].as_u64().unwrap_or_default() as u32;
                let (world, stop) = (self.world.clone(), self.stop.clone());
                thread(move || {
                    let said = loop {
                        match world.left.lock().unwrap_or_else(PoisonError::into_inner).get(&n) {
                            None => break Err(format!("no script went on as number {n}")),
                            Some(Some(said)) => break said.clone(),
                            Some(None) if stop.load(Ordering::Relaxed) => return,
                            Some(None) if world.talks.get().is_some() => break Err(format!("script {n} still runs. What it gives comes to you as a message: do not wait for it, end your turn")),
                            Some(None) => {}
                        }
                        std::thread::sleep(TICK);
                    };
                    answer(said.map(Value::String));
                })?;
            }
            "tool" => {
                let (server, tool, args) = (text(&a[0]).to_string(), text(&a[1]).to_string(), a[2].clone());
                let step = self.allowed(&server, &tool, &args)?;
                let (world, images) = (self.world.clone(), self.images.clone());
                thread(move || {
                    let said = world.tool(&server, &tool, &args);
                    let shown = |t: &String| if is_symbols(&server, &tool) { symbols_in_words(t) } else { t.clone() };
                    ended(&world, &step, &said.as_ref().map(|(t, _)| shown(t)).map_err(Clone::clone));
                    answer(said.map(|(t, more)| {
                        images.lock().unwrap_or_else(PoisonError::into_inner).extend(more);
                        serde_json::from_str::<Value>(&t).ok().filter(|v| v.is_object() || v.is_array()).unwrap_or(Value::String(t))
                    }));
                })?;
            }
            "task" => {
                let (args, starts) = (a[1].clone(), a[2] == true);
                // To look at a run of its own asks nobody.
                let step = if starts { self.allowed("moe", "run_task", &args)? } else { self.step("mcp__moe__run_task", &args) };
                let (run, world, came, stop) = (Arc::new(Mutex::new(None)), self.world.clone(), self.came.clone(), self.stop.clone());
                let task = a[0].as_u64().unwrap_or_default() as u32;
                self.live.borrow_mut().insert(task, Live::Task(run.clone(), starts));
                // This script hears of its end, so nobody has to tell the agent.
                let mut asks = args;
                asks["waited"] = json!(true);
                thread(move || {
                    let said = world.tool("moe", "run_task", &asks).map(|(t, _)| t);
                    ended(&world, &step, &said);
                    let log = said.and_then(|t| {
                        let of = |key: &str| t.lines().find_map(|l| l.strip_prefix(key)).map(str::to_string);
                        *run.lock().unwrap_or_else(PoisonError::into_inner) = of("run_task ").and_then(|l| l.split(' ').next().map(str::to_string));
                        of("log: ").ok_or(t)
                    });
                    answer(log.as_ref().map(|_| Value::Null).map_err(Clone::clone));
                    if let Ok(log) = log {
                        tail(Path::new(&log), task, &came, &stop, &run);
                    }
                })?;
            }
            // Another agent of Moe does a part and answers: it is asked for until it has.
            "agent" => {
                let mut args = a[0].clone();
                let who = args["name"].as_str().map(str::to_string);
                let step = self.step("Agent", &json!({"description": who, "prompt": args["prompt"]}));
                self.may(&step, "mcp__moe__agent", &args, What::Tool).inspect_err(|e| self.ended(&step, &Err(e.clone())))?;
                let (waits, world, stop) = (Arc::new(Mutex::new(who)), self.world.clone(), self.stop.clone());
                self.live.borrow_mut().insert(id, Live::Agent(waits.clone()));
                thread(move || {
                    let said = loop {
                        let is = world.tool("moe", "agent", &args).and_then(|(t, _)| serde_json::from_str::<Value>(&t).map_err(|_| t));
                        let is = match is {
                            Ok(is) => is,
                            Err(e) => break Err(e),
                        };
                        match text(&is["state"]) {
                            "done" => break Ok(text(&is["said"]).to_string()),
                            "running" | "asks the person" if !stop.load(Ordering::Relaxed) => {
                                args = json!({"name": args["name"]});
                                std::thread::sleep(Duration::from_secs(1));
                            }
                            how => break Err(format!("{}: {how}. {}", text(&args["name"]), text(&is["said"]))),
                        }
                    };
                    *waits.lock().unwrap_or_else(PoisonError::into_inner) = None;
                    ended(&world, &step, &said);
                    answer(said.map(Value::String));
                })?;
            }
            _ => return Err(format!("no function {name}")),
        }
        Ok(())
    }

    /// A tool of a server: its step, once it may go on.
    fn allowed(&self, server: &str, tool: &str, args: &Value) -> Result<String, String> {
        let name = format!("mcp__{server}__{tool}");
        // It is a search, and looks like one.
        let step = if is_symbols(server, tool) { self.step("Grep", &json!({"pattern": args["query"]})) } else { self.step(&name, args) };
        self.may(&step, &name, args, What::Tool).inspect_err(|e| self.ended(&step, &Err(e.clone())))?;
        Ok(step)
    }
}

fn is_symbols(server: &str, tool: &str) -> bool {
    (server, tool) == ("moe", "symbols")
}

/// What `symbols` found, for the person: a line for each, and under it who uses it.
fn symbols_in_words(said: &str) -> String {
    let said: Value = serde_json::from_str(said).unwrap_or_default();
    let mut lines = vec![];
    for s in said["symbols"].as_array().into_iter().flatten() {
        lines.push(format!("{}: {} {} ({})", text(&s["at"]), text(&s["kind"]), text(&s["name"]), s["users"]));
        lines.extend(s["used_by"].as_array().into_iter().flatten().map(|u| format!("    {}: {}", text(&u["at"]), text(&u["name"]))));
    }
    lines.join("\n")
}

/// A path with its links followed, as people write it: Windows gives it back as `\\?\C:\…`, which no pattern and no person expects.
pub(super) fn real(path: &Path) -> Option<PathBuf> {
    let real = std::fs::canonicalize(path).ok()?;
    let short = real.to_str().and_then(|p| p.strip_prefix(r"\\?\")).filter(|p| p.as_bytes().get(1) == Some(&b':'));
    Some(short.map_or_else(|| real.clone(), PathBuf::from))
}

/// Where a write to `path` ends up: a new file is where its folder is. `None`: it goes through a link to what does not exist, which the
/// write would make there.
pub(super) fn lands(path: &Path) -> Option<PathBuf> {
    let there = path.ancestors().find(|p| p.symlink_metadata().is_ok())?;
    let real = real(there)?;
    // Nothing is joined to a path that is all there: it would end in a slash.
    path.strip_prefix(there).ok().map(|rest| if rest.as_os_str().is_empty() { real.clone() } else { real.join(rest) })
}

/// As a pattern of a script has it, on every system.
fn with_slashes(path: &Path) -> String {
    let path = path.to_string_lossy();
    if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() }
}

/// What a command that only reads is answered with.
const READ: &str = "DO NOT READ FILES THROUGH $. Use file(path).text() or .lines(from, to), and grep(text or RegExp, {glob, before, after}) to search: both take any folder, and the person sees what was read. The end of a file is (await file(path).text()).split('\\n').slice(-20). What a task printed is (await moe.task(\"its name or id\")).output, which waits for its end.";

fn thread(work: impl FnOnce() + Send + 'static) -> Result<std::thread::JoinHandle<()>, String> {
    std::thread::Builder::new().name("moe-script-step".into()).spawn(work).map_err(|e| format!("no thread for this: {e}"))
}

fn ended(world: &World, id: &str, said: &Result<String, String>) {
    let mut u = json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": if said.is_ok() { "completed" } else { "failed" }});
    match said {
        Ok(t) if t.is_empty() => {}
        Ok(t) => u["rawOutput"] = json!({"output": t}),
        Err(e) => u["content"] = content(e),
    }
    (world.up)(u);
}

/// A question as `AskUserQuestion` has it; an option may be only its text.
fn question(q: &Value) -> Option<Value> {
    let options: Vec<Value> = q["options"].as_array()?.iter().map(|o| if o.is_string() { json!({"label": o, "description": ""}) } else { o.clone() }).collect();
    Some(json!({"question": q["question"].as_str()?, "header": q["header"].as_str().unwrap_or_default(), "multiSelect": q["multiSelect"] == true, "options": options}))
}

/// The files under `at` that `rest` names, a part of the path at a time: only `**` and a folder with nothing after it are walked.
fn below(at: &Path, rest: &[&str], all: &mut Vec<PathBuf>) -> Result<(), String> {
    match rest {
        [] if at.is_file() => all.push(at.into()),
        [name, rest @ ..] if !name.contains('*') => below(&at.join(name), rest, all)?,
        [name, rest @ ..] if !name.contains("**") => {
            for e in std::fs::read_dir(at).into_iter().flatten().flatten().filter(|e| glob(name, &e.file_name().to_string_lossy())) {
                match rest {
                    [] if e.path().is_file() => all.push(e.path()),
                    [] => {}
                    _ => below(&e.path(), rest, all)?,
                }
            }
        }
        _ => all.extend(walk(at)?.into_iter().map(|f| at.join(f))),
    }
    if all.len() > MOST { Err(too_many(at)) } else { Ok(()) }
}

fn too_many(dir: &Path) -> String {
    format!("there are more than {MOST} files in {}: name a smaller folder", dir.display())
}

/// Every file under `dir`, where git does not say which count.
fn walk(dir: &Path) -> Result<Vec<String>, String> {
    let (mut all, mut open) = (vec![], vec![dir.to_path_buf()]);
    while let Some(d) = open.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let name = e.file_name();
            match e.file_type() {
                Ok(t) if t.is_dir() && ![".git", "node_modules", "target"].iter().any(|n| name == *n) => open.push(e.path()),
                Ok(t) if t.is_file() => all.extend(e.path().strip_prefix(dir).ok().map(|p| p.to_string_lossy().replace('\\', "/"))),
                _ => {}
            }
        }
        if all.len() > MOST {
            return Err(too_many(dir));
        }
    }
    Ok(all)
}

/// How often the person is told of what a command that runs says, and how much of it: the end, which is what is in sight. All of it goes once
/// the command ends.
const TELLS: Duration = Duration::from_millis(250);
const TELLS_OF: usize = 8 * 1024;

/// The last `most` bytes of it, from the start of a line when there is one.
pub(super) fn last_of(said: &str, most: usize) -> &str {
    let from = said.len().saturating_sub(most);
    let Some(from) = (from..=said.len()).find(|i| said.is_char_boundary(*i)).filter(|i| *i > 0) else { return said };
    said[from..].split_once('\n').map_or(&said[from..], |(_, rest)| rest)
}

/// A command until it ends: its lines to the script as they come, and the end of them to the person.
fn follow(world: &World, step: &str, id: u32, came: &Came, shell: &Shell, pipes: [Option<Box<dyn Read + Send>>; 2], until: Option<Instant>) {
    let seen = Arc::new(Mutex::new((String::new(), false)));
    let too_much = Arc::new(AtomicBool::new(false));
    let readers: Vec<_> = pipes
        .into_iter()
        .flatten()
        .flat_map(|pipe| {
            let (came, seen, too_much) = (came.clone(), seen.clone(), too_much.clone());
            thread(move || {
                let mut pipe = BufReader::new(pipe.take(OUTPUT));
                let mut line = vec![];
                while pipe.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
                    let l = moe_core::ansi::strip_ansi(String::from_utf8_lossy(&line).trim_end_matches(['\n', '\r']));
                    {
                        let mut s = seen.lock().unwrap_or_else(PoisonError::into_inner);
                        s.0.push_str(&l);
                        s.0.push('\n');
                        s.1 = true;
                        if s.0.len() > 2 * SEEN {
                            let cut = (s.0.len() - SEEN..s.0.len()).find(|i| s.0.is_char_boundary(*i)).unwrap_or(0);
                            s.0.drain(..cut);
                        }
                    }
                    if came.send((id, json!({"line": l}).to_string())).is_err() {
                        return;
                    }
                    line.clear();
                }
                too_much.fetch_or(pipe.get_ref().limit() == 0, Ordering::Relaxed);
            })
        })
        .collect();
    let (mut told, mut why) = (None::<Instant>, None);
    let code = loop {
        let status = shell.child.lock().unwrap_or_else(PoisonError::into_inner).try_wait();
        match status {
            Ok(Some(s)) => break s.code().unwrap_or(143),
            Ok(None) => {}
            Err(_) => break 143,
        }
        if why.is_none() && (too_much.load(Ordering::Relaxed) || until.is_some_and(|u| Instant::now() > u)) {
            why = Some(if too_much.load(Ordering::Relaxed) { "[stopped: more than 32 MB of output; send it to a file]" } else { "[stopped: its timeout passed]" });
            shell.kill();
        }
        if told.is_none_or(|at| at.elapsed() > TELLS) {
            let mut s = seen.lock().unwrap_or_else(PoisonError::into_inner);
            if std::mem::take(&mut s.1) {
                told = Some(Instant::now());
                (world.up)(json!({"sessionUpdate": "tool_call_update", "toolCallId": step, "content": content(last_of(&s.0, TELLS_OF))}));
            }
        }
        std::thread::sleep(Duration::from_millis(15));
    };
    // Something it left behind may hold the pipes: its last lines have half a second.
    let last = Instant::now() + Duration::from_millis(500);
    while readers.iter().any(|r| !r.is_finished()) && Instant::now() < last {
        std::thread::sleep(Duration::from_millis(5));
    }
    if let Some(why) = why {
        let _ = came.send((id, json!({"line": why}).to_string()));
        seen.lock().unwrap_or_else(PoisonError::into_inner).0.push_str(why);
    }
    let out = seen.lock().unwrap_or_else(PoisonError::into_inner).0.trim_end().to_string();
    // A search that found nothing says so with a 1 and no words: that is not a failure.
    let fine = code == 0 || (code == 1 && out.is_empty()) || shell.meant.load(Ordering::Relaxed);
    (world.up)(json!({"sessionUpdate": "tool_call_update", "toolCallId": step, "status": if fine { "completed" } else { "failed" }, "content": content(&out)}));
    let _ = came.send((id, json!({"end": code}).to_string()));
}

/// The log of a run of `run_task`, line by line, until it says how it ended. One that stopped in the queue or whose runner died says it
/// only in its record. Then `going` is empty.
fn tail(log: &Path, id: u32, came: &Came, stop: &AtomicBool, going: &Mutex<Option<String>>) {
    let end = |code: i64| {
        *going.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let _ = came.send((id, json!({"end": code}).to_string()));
    };
    let run = log.file_name().and_then(|n| n.to_str()).and_then(|n| n.split('-').next()).unwrap_or_default();
    let record = log.with_file_name(format!("{run}.json"));
    let over = || -> Option<i64> {
        let r: Value = serde_json::from_slice(&std::fs::read(&record).ok()?).ok()?;
        matches!(r["state"].as_str()?, "done" | "failed" | "cancelled").then(|| r["exit"].as_i64().unwrap_or(1))
    };
    let (mut at, mut rest, mut heading, mut ended) = (0, Vec::new(), true, None);
    while !stop.load(Ordering::Relaxed) {
        if let Some(code) = ended {
            return end(code);
        }
        // Read before the log: what it wrote until it ended is still to come.
        ended = over();
        if let Ok(mut f) = std::fs::File::open(log)
            && f.seek(std::io::SeekFrom::Start(at)).is_ok()
        {
            at += f.read_to_end(&mut rest).unwrap_or_default() as u64;
        }
        while let Some(n) = rest.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = rest.drain(..=n).collect();
            let line = moe_core::ansi::strip_ansi(String::from_utf8_lossy(&line).trim_end());
            if let Some(code) = line.strip_prefix("# exit ") {
                return end(code.trim().parse().unwrap_or(1));
            }
            // Its first lines are Moe's: the command, the folder and the run.
            if heading {
                heading = !line.starts_with("# run_task");
            } else if came.send((id, json!({"line": line}).to_string())).is_err() {
                return;
            }
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
