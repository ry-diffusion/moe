//! Where each agent is in the code of its project (card MOE-1506): the last file a step of its turn read or wrote, kept as the steps come.

use std::path::{Component, Path, PathBuf};
use std::time::Instant;

use moe_core::diff::Kind;
use moe_core::{Diff, Item};
use moe_proto::CodeAt;
use serde_json::Value;

use crate::host::Host;
use crate::session::Session;

/// What the steps of one turn said.
#[derive(Default)]
pub struct Steps {
    /// Which turn: another one starts from nothing, however this one ended.
    turn: (Option<Instant>, Option<u64>),
    /// The file of each step, and the lines it asks to read: its end says neither.
    files: Vec<(String, PathBuf, (u32, u32))>,
    at: Option<CodeAt>,
    /// The last file it wrote, of any turn, and when.
    edited: Option<(CodeAt, i64)>,
}

/// The file a step ended in, its lines, and whether it wrote them.
pub(crate) type Ended = (PathBuf, (u32, u32), bool);

impl Session {
    const fn turn(&self) -> (Option<Instant>, Option<u64>) {
        (self.turn_started, self.t.awake)
    }

    /// Where its agent is, while it works.
    pub(crate) fn code_at(&self) -> Option<&CodeAt> {
        self.steps.at.as_ref().filter(|_| self.working() && self.steps.turn == self.turn())
    }

    pub(crate) const fn edited(&self) -> Option<&(CodeAt, i64)> {
        self.steps.edited.as_ref()
    }

    /// Takes the update `u`, which the transcript has already, and says the file it is the end of.
    pub(crate) fn step_ended(&mut self, u: &Value) -> Option<Ended> {
        if !matches!(u["sessionUpdate"].as_str(), Some("tool_call" | "tool_call_update")) {
            return None;
        }
        let turn = self.turn();
        if self.steps.turn != turn {
            self.steps = Steps { turn, edited: self.steps.edited.take(), ..Steps::default() };
        }
        let id = u["toolCallId"].as_str()?;
        let input = &u["rawInput"];
        // Claude's tools and a script's say it in their input, Codex's as ACP has it.
        if let Some(path) = input["file_path"].as_str().or_else(|| u["locations"].as_array()?.last()?["path"].as_str()) {
            self.steps.files.push((id.into(), path.into(), asked(input)));
        }
        if u["status"] != "completed" {
            return None;
        }
        let tool = self.t.items.iter().rev().find_map(|i| if let Item::Tool(t) = i { Some(t).filter(|t| t.id == id) } else { None })?;
        if let Some(d) = tool.diffs.last() {
            return Some((PathBuf::from(&d.path), written(d), true));
        }
        let wrote = tool.edits();
        let (_, path, lines) = self.steps.files.iter().rev().find(|f| f.0 == id).filter(|_| wrote || tool.kind == "read")?;
        Some((path.clone(), *lines, wrote))
    }
}

/// The lines a read asks for. Without an end it is where it starts.
fn asked(input: &Value) -> (u32, u32) {
    let n = |key: &str| input[key].as_u64().map(|n| u32::try_from(n).unwrap_or(u32::MAX).max(1));
    match (n("offset"), n("limit")) {
        (None, None) => (0, 0),
        (from, many) => (from.unwrap_or(1), from.unwrap_or(1).saturating_add(many.unwrap_or(1) - 1)),
    }
}

/// The lines of the new text that an edit added or changed.
fn written(d: &Diff) -> (u32, u32) {
    let all = d.lines();
    let mut came = all.iter().filter(|l| l.0 == Kind::Add).filter_map(|l| l.1);
    came.next().map_or((0, 0), |from| (from, came.next_back().unwrap_or(from)))
}

/// The copy of the project `path` is in, and its path there. `copies` has a folder for each worktree.
fn inside(path: &Path, project: &Path, copies: &Path) -> Option<(Option<String>, String)> {
    let copied = path.strip_prefix(copies).ok();
    let rest = copied.or_else(|| path.strip_prefix(project).ok())?;
    // A `..` may lead out of it.
    let part = |c: Component| if let Component::Normal(n) = c { Some(n.to_string_lossy().into_owned()) } else { None };
    let mut parts = rest.components().map(part).collect::<Option<Vec<_>>>()?;
    let copy = (copied.is_some() && !parts.is_empty()).then(|| parts.remove(0));
    (!parts.is_empty()).then(|| (copy, parts.join("/")))
}

/// The copy of the project `path` is in, wherever on the disk it was made (`git worktree add` by hand too): its folder, which has a `.git` that
/// names the one of the project.
fn copy_of(path: &Path, project: &Path) -> Option<PathBuf> {
    let root = path.ancestors().skip(1).find(|p| p.join(".git").exists())?;
    // In the project itself `.git` is a folder.
    let said = std::fs::read_to_string(root.join(".git")).ok()?;
    let kept = Path::new(said.strip_prefix("gitdir:")?.trim());
    kept.starts_with(project.join(".git/worktrees")).then(|| root.to_path_buf())
}

impl Host {
    /// The person wrote `path` of the folder `at` in Moe's editor (MOE-1509). Who works in that file there now is told; the others find out as
    /// with any change of somebody else: an edit finds the old text exactly, or changes nothing.
    pub(crate) fn person_saved(&mut self, at: &std::path::Path, path: &str) {
        let real = |p: &std::path::Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
        let at = real(at);
        let there = self.sessions.iter().filter(|s| s.working() && s.code_at().is_some_and(|c| c.path == path) && real(&s.cwd) == at);
        let all: Vec<u64> = there.map(|s| s.id).collect();
        for id in all {
            self.task_note(id, format!("[moe] The person changed {path} in the editor. Read it again before you change it: what is there now is theirs."), false);
        }
    }

    /// Goes with the agent of `sid` to the file a step of it ended in. One outside of its project is told to nobody.
    pub(crate) fn follow_step(&mut self, sid: u64, (path, (from, to), wrote): Ended) {
        let Some(project) = self.listed_project_of(sid).map(PathBuf::from) else { return };
        let copies = crate::orchestra::worktree_dir(&project, 0);
        let copies = copies.parent().unwrap_or(&copies);
        // A script has its folder with the links followed.
        let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
        let apart = copy_of(&path, &project).or_else(|| copy_of(&path, &real(&project)));
        let copies = apart.as_deref().and_then(Path::parent).unwrap_or(copies);
        let Some((copy, path)) = inside(&path, &project, copies).or_else(|| inside(&path, &real(&project), &real(copies))) else { return };
        let Some(s) = self.session_mut(sid) else { return };
        let writes = s.steps.at.as_ref().map_or(0, |at| at.writes) + u32::from(wrote);
        let at = CodeAt { copy, path, from, to, wrote, writes };
        if wrote {
            s.steps.edited = Some((at.clone(), moe_db::now()));
        }
        s.steps.at = Some(at);
    }
}

#[cfg(test)]
mod tests {
    use moe_acp::{AgentKind, Event};
    use serde_json::json;

    use super::*;

    /// A project with its own session (1) and a worker of card 7 in its worktree (2), both at work.
    fn host() -> Host {
        let mut h = Host::new();
        h.projects = vec!["/work/demo".into()];
        h.put_card_in_cache(&moe_db::Card { id: 7, project: "/work/demo".into(), lane: "building".into(), ..Default::default() });
        for (id, cwd, card) in [(1, "/work/demo".into(), None), (2, copy(""), Some(7))] {
            let mut s = Session::new(id, AgentKind::Claude, cwd, moe_core::Level::Off);
            (s.card_id, s.running, s.turn_started) = (card, true, Some(Instant::now()));
            h.sessions.push(s);
        }
        h
    }

    fn copy(path: &str) -> PathBuf {
        crate::orchestra::worktree_dir(Path::new("/work/demo"), 7).join(path)
    }

    fn up(h: &mut Host, sid: u64, update: &Value) {
        h.take_agent_event(sid, Event::Update(json!({ "update": update })), moe_i18n::Lang::En);
    }

    /// A step as Claude's adapter and a script say it: what it is, its diffs, and its end.
    fn step(h: &mut Host, sid: u64, id: &str, kind: &str, input: &Value, diffs: &Value, end: &str) {
        up(h, sid, &json!({"sessionUpdate": "tool_call", "toolCallId": id, "kind": kind, "status": "in_progress", "rawInput": input, "content": []}));
        up(h, sid, &json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "content": diffs}));
        up(h, sid, &json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": end}));
    }

    fn read(h: &mut Host, sid: u64, input: &Value) -> Option<CodeAt> {
        step(h, sid, "c/1", "read", input, &json!([]), "completed");
        h.sessions[sid as usize - 1].code_at().cloned()
    }

    fn at(path: &str, from: u32, to: u32) -> CodeAt {
        CodeAt { path: path.into(), from, to, ..CodeAt::default() }
    }

    #[test]
    fn a_read_has_the_lines_it_asked_for() {
        let mut h = host();
        assert_eq!(h.sessions[0].code_at(), None, "before the first file");
        for (more, from, to) in [(json!({"offset": 40, "limit": 21}), 40, 60), (json!({}), 0, 0), (json!({"offset": 9}), 9, 9), (json!({"limit": 5}), 1, 5)] {
            let mut input = more;
            input["file_path"] = json!("/work/demo/src/a.rs");
            assert_eq!(read(&mut h, 1, &input), Some(at("src/a.rs", from, to)));
        }
    }

    #[test]
    fn who_works_in_a_file_is_told_that_the_person_wrote_in_it() {
        let mut h = host();
        read(&mut h, 1, &json!({"file_path": "/work/demo/src/a.rs"}));
        let told = |h: &Host| h.sessions[0].queued.iter().filter(|q| q.text.contains("The person changed src/a.rs in the editor")).count();
        h.sessions[0].running = false;
        h.person_saved(std::path::Path::new("/work/demo"), "src/a.rs");
        assert_eq!(told(&h), 0, "it rests");
        h.sessions[0].running = true;
        h.person_saved(std::path::Path::new("/work/demo"), "src/b.rs");
        h.person_saved(std::path::Path::new("/work/other"), "src/a.rs");
        assert_eq!(told(&h), 0, "another file, and the same one of another copy");
        h.person_saved(std::path::Path::new("/work/demo"), "src/a.rs");
        assert_eq!(told(&h), 1);
    }

    #[test]
    fn an_edit_has_the_lines_it_wrote_and_is_counted_when_it_ends() {
        let mut h = host();
        let diff = |old: &str, new: &str, first: Value| json!([{"type": "diff", "path": "/work/demo/b.rs", "oldText": old, "newText": new, "_meta": {"moe": {"at": first}}}]);
        let input = json!({"file_path": "/work/demo/b.rs"});
        let wrote = |from, to, writes| Some(CodeAt { wrote: true, writes, ..at("b.rs", from, to) });
        step(&mut h, 1, "c/1", "edit", &input, &diff("a\nb\nc", "a\nB\nB2\nc", json!([10, 12])), "completed");
        assert_eq!(h.sessions[0].code_at().cloned(), wrote(13, 14, 1));
        step(&mut h, 1, "c/2", "edit", &input, &diff("a", "b", json!([1, 1])), "failed");
        assert_eq!(h.sessions[0].code_at().cloned(), wrote(13, 14, 1), "nothing was written");
        step(&mut h, 1, "t3", "edit", &input, &diff("a", "b", Value::Null), "completed");
        assert_eq!(h.sessions[0].code_at().cloned(), wrote(0, 0, 2), "nobody said where");
        step(&mut h, 1, "t4", "edit", &input, &json!([{"type": "diff", "path": "/work/demo/b.rs", "oldText": null, "newText": "x\ny\n"}]), "completed");
        assert_eq!(h.sessions[0].code_at().cloned(), wrote(1, 2, 3), "a new file");
        assert_eq!(read(&mut h, 1, &input), Some(CodeAt { writes: 3, ..at("b.rs", 0, 0) }));
        let edited = h.sessions[0].edited().map(|e| (e.0.clone(), e.1 > 0));
        assert_eq!(edited, wrote(1, 2, 3).map(|at| (at, true)), "reading after it does not hide what it wrote");
        up(&mut h, 1, &json!({"sessionUpdate": "tool_call_update", "toolCallId": "x", "status": "completed", "kind": "edit", "locations": [{"path": "/work/demo/c.rs"}]}));
        assert_eq!(h.sessions[0].code_at().unwrap().path, "b.rs", "a step nobody announced");
        up(&mut h, 1, &json!({"sessionUpdate": "tool_call", "toolCallId": "x", "status": "completed", "kind": "edit", "locations": [{"path": "/work/demo/c.rs"}]}));
        assert_eq!(h.sessions[0].code_at().cloned(), Some(CodeAt { wrote: true, writes: 4, ..at("c.rs", 0, 0) }), "as Codex says it");
    }

    #[test]
    fn the_copy_is_the_worktree_and_what_is_outside_is_not_told() {
        let mut h = host();
        let own = CodeAt { copy: Some("card-7".into()), ..at("src/a.rs", 0, 0) };
        let mut go = |sid, path: PathBuf| read(&mut h, sid, &json!({"file_path": path}));
        assert_eq!(go(2, copy("src/a.rs")), Some(own.clone()));
        assert_eq!(go(1, copy("src/a.rs")), Some(own), "the project's own agent looks at a worker's");
        assert_eq!(go(2, "/work/demo/src/b.rs".into()), Some(at("src/b.rs", 0, 0)), "and a worker at the project's");
        for out in ["/etc/hosts".into(), "/work/demo-2/a.rs".into(), "/work/demo/../secret".into(), copy("../../other/card-1/a.rs"), copy("../.."), copy(""), "/work/demo".into(), "12 more files".into()] {
            assert_eq!(go(2, out), Some(at("src/b.rs", 0, 0)));
        }
        h.projects.clear();
        h.sessions[0].turn_started = Some(Instant::now());
        assert_eq!(read(&mut h, 1, &json!({"file_path": "/work/demo/a.rs"})), None, "of no project of the list");
    }

    /// The person watched an orchestrator that worked in a copy of its own, beside the project: it stood still in the last file of the project.
    #[test]
    fn a_copy_made_by_hand_is_followed_too() {
        let d = moe_tmp::TempPath::dir("moe-code-at-copy");
        let at = |p: &str| d.join(p);
        for p in ["demo/.git/worktrees/demo-ao-lado", "demo-ao-lado/src", "outro/src"] {
            std::fs::create_dir_all(at(p)).unwrap();
        }
        std::fs::write(at("demo-ao-lado/.git"), format!("gitdir: {}\n", at("demo/.git/worktrees/demo-ao-lado").display())).unwrap();
        std::fs::write(at("outro/.git"), "gitdir: /nowhere/.git/worktrees/outro\n").unwrap();
        let mut h = host();
        h.projects = vec![at("demo")];
        h.sessions[0].cwd = at("demo");
        let go = |h: &mut Host, p: &str| read(h, 1, &json!({"file_path": at(p)})).map(|c| (c.copy, c.path));
        assert_eq!(go(&mut h, "demo-ao-lado/src/a.rs"), Some((Some("demo-ao-lado".into()), "src/a.rs".into())));
        assert_eq!(go(&mut h, "demo/src/b.rs"), Some((None, "src/b.rs".into())));
        assert_eq!(go(&mut h, "outro/src/c.rs"), Some((None, "src/b.rs".into())), "a copy of another project is told to nobody");
    }

    #[test]
    fn the_end_of_the_turn_leaves_the_file_and_the_list_is_told() {
        let mut h = host();
        h.sessions[0].key = "k1".into();
        let place = |h: &Host| h.session_data(1).unwrap().place.unwrap();
        let before = place(&h);
        assert_eq!(before.code, None);
        let input = json!({"file_path": "/work/demo/a.rs"});
        read(&mut h, 1, &input);
        assert!(h.place_moved(&h.sessions[0], Some(&before)));
        let there = place(&h);
        assert_eq!(there.code, Some(at("a.rs", 0, 0)));
        assert!(!h.place_moved(&h.sessions[0], Some(&there)));
        // What it does is said in its words, and not by the name of a tool.
        assert_eq!(there.doing, None);
        up(&mut h, 1, &json!({"sessionUpdate": "tool_call", "toolCallId": "c/2", "title": "Roda os testes", "kind": "execute", "status": "in_progress", "rawInput": {"command": "cargo nextest run"}}));
        assert!(h.place_moved(&h.sessions[0], Some(&there)));
        assert_eq!(place(&h).doing.as_deref(), Some("Roda os testes"));
        // And in a sentence of its own, when it says one (MOE-1583): in one line, no longer than a row of a list, and gone with the turn.
        let told = place(&h);
        assert!(h.transcript_tool("doing", Some(1), &json!({"text": " \n"})).is_err());
        h.transcript_tool("doing", Some(1), &json!({"text": "Estou testando\n a tela em colunas"})).unwrap();
        assert!(h.place_moved(&h.sessions[0], Some(&told)));
        assert_eq!(place(&h).now.map(|n| n.said).as_deref(), Some("Estou testando a tela em colunas"));
        h.transcript_tool("doing", Some(1), &json!({"text": "a".repeat(400)})).unwrap();
        assert!(place(&h).now.is_some_and(|n| n.said.chars().count() <= 91 && n.since > 0));
        h.end_turn_state(1, true, false, false);
        assert!(h.place_moved(&h.sessions[0], Some(&there)));
        assert_eq!((place(&h).code, place(&h).doing, place(&h).now), (None, None, None));
        // What it wrote stays, for who comes to see it later.
        assert_eq!(place(&h).edited, None, "it only read");
        // A script that outlived its turn, and the next turn.
        assert_eq!(read(&mut h, 1, &input), None, "nobody is at work");
        (h.sessions[0].running, h.sessions[0].turn_started) = (true, Some(Instant::now()));
        assert_eq!(place(&h).code, None, "before its first file");
    }
}
