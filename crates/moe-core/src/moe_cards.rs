//! Moe's own MCP tools (board, workers, sessions) and its "[moe] card MOE-N moved A → B" notes as
//! compact cards in the conversation. Pure: the view only draws what `card`/`moved` return.

use serde_json::Value;

/// Where a click on the card goes.
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    Card(i64),
    Session(u64),
}

#[derive(Clone, Debug, PartialEq)]
pub struct MoeCard {
    /// Phosphor icon (listed in assets.rs).
    pub icon: &'static str,
    /// i18n key of the headline (`mc-<tool>`, `-live` while running, `mc-failed` on error).
    pub key: String,
    /// i18n args of the headline: `n` ("MOE-33" for a card, "@7" for a session) and `what`.
    pub args: Vec<(&'static str, String)>,
    /// Card title (from the input or the board), shown after the headline.
    pub title: Option<String>,
    /// Lane chip: (from, to); `from` is empty when unknown.
    pub lane: Option<(String, String)>,
    /// Second line: a note, the brief, the error.
    pub detail: Option<String>,
    pub failed: bool,
    pub live: bool,
    pub target: Option<Target>,
}

/// What the view knows about the board and the sessions.
pub struct Lookup<'a> {
    pub card_title: &'a dyn Fn(i64) -> Option<String>,
    /// How a card is written (`MOE-33`).
    pub card_code: &'a dyn Fn(i64) -> String,
    /// A session by the `session_id` a tool got (its key, or its numeric id): (id, its card, title).
    pub session: &'a dyn Fn(&Value) -> Option<(u64, Option<i64>, String)>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Live,
    Done,
    Failed,
}

/// The first card named in `s`.
fn first_card(s: &str) -> Option<i64> {
    crate::code::refs(s).first().map(|(_, r)| r.id)
}

/// The `card` argument of a call, in any written form.
fn card_arg(input: &Value) -> Option<i64> {
    input["card"].as_i64().or_else(|| crate::code::parse(input["card"].as_str()?).map(|r| r.id))
}

fn clip(s: &str, n: usize) -> String {
    crate::text::ellipsize(s, n)
}

/// The tool whose runs are live cards (card #856).
pub const RUN_TASK: &str = "run_task";

/// Whether a call to `server`/`name` is drawn as a Moe card (the one definition grouping and drawing share).
pub fn is_card(server: Option<&str>, name: Option<&str>) -> bool {
    let (Some("moe"), Some(name)) = (server, name) else { return false };
    // A run of `run_task` is a card of its own too (card #856), drawn from the tasks view by `moe_ui::task_card`, not by [`card`].
    if name == RUN_TASK {
        return true;
    }
    let look = Lookup { card_title: &|_| None, card_code: &|n| crate::code::write(None, n), session: &|_| None };
    card(name, &Value::Null, "", State::Done, &look).is_some()
}

/// The card for a call to Moe's MCP tool `name`; None for any tool Moe does not draw.
pub fn card(name: &str, input: &Value, output: &str, state: State, look: &Lookup) -> Option<MoeCard> {
    let text = |k: &str| input[k].as_str().map(str::trim).filter(|s| !s.is_empty());
    let icon = match name {
        "board_add" => ph("plus"),
        "board_link_design" => ph("bookmark-simple"),
        "board_move" | "board_list" => ph("columns"),
        "board_decide" => ph("bookmark-simple"),
        "board_comment" | "board_review_answer" => ph("chat-circle"),
        "board_review" | "board_ask_review" => ph("git-diff"),
        "spawn_worker" | "set_base_branch" => ph("git-branch"),
        "integrate" => ph("git-merge"),
        "send_message" => ph("paper-plane-tilt"),
        "adr" => ph("file-text"),
        "start_session" => ph("tree-structure"),
        "stop_session" => ph("stop"),
        "get_session" => ph("chat-circle"),
        "wrap_up" => ph("check-circle"),
        "update_plan" => ph("list-checks"),
        _ => return None,
    };
    let failed = state == State::Failed;
    let mut c = MoeCard {
        icon: if failed { ph("warning-circle") } else { icon },
        key: match state {
            State::Done => format!("mc-{name}"),
            State::Live => format!("mc-{name}-live"),
            State::Failed => "mc-failed".into(),
        },
        args: vec![],
        title: None,
        lane: None,
        detail: None,
        failed,
        live: state == State::Live,
        target: None,
    };
    if failed {
        c.args.push(("what", format!("mc-name-{name}")));
        c.detail = Some(clip(output, 300)).filter(|s| !s.is_empty());
    }
    let session = match name {
        "send_message" | "stop_session" | "get_session" => (look.session)(&input["session_id"]),
        _ => None,
    };
    // The card the call is about: input first, then the result ("card MOE-40 added").
    let card_id = match name {
        "board_add" => first_card(output),
        "board_move" | "board_decide" | "board_comment" | "board_review" | "board_review_answer" | "board_ask_review" | "board_link_design" | "spawn_worker" | "integrate" | "adr" | "board_list" => card_arg(input),
        "send_message" | "stop_session" | "get_session" => session.as_ref().and_then(|s| s.1),
        _ => None,
    };
    if let Some(n) = card_id {
        c.args.push(("n", (look.card_code)(n)));
        c.title = text("title").map(|t| clip(t, 90)).or_else(|| (look.card_title)(n));
        c.target = Some(Target::Card(n));
    } else if let Some((sid, _, title)) = session {
        c.args.push(("n", clip(&title, 40)));
        c.target = Some(Target::Session(sid));
    } else if let Some(raw) = input.get("session_id").filter(|v| !v.is_null()) {
        // Unknown session (gone, or "self"): show what the call named rather than nothing.
        c.args.push(("n", raw.as_str().map_or_else(|| raw.to_string(), str::to_string)));
    } else {
        c.args.push(("n", String::new()));
    }
    if !failed { match name {
        "board_add" if c.title.is_none() => c.title = text("title").map(|t| clip(t, 90)),
        "board_move" => {
            c.lane = text("lane").map(|l| (String::new(), l.to_string()));
            c.detail = c.detail.or_else(|| text("note").map(|n| clip(n, 300)));
        }
        "board_decide" | "board_comment" => c.detail = c.detail.or_else(|| text("text").map(|n| clip(n, 300))),
        "board_review" => c.detail = c.detail.or_else(|| text("say").map(|n| clip(n, 300))),
        "board_ask_review" => c.detail = c.detail.or_else(|| text("why").map(|n| clip(n, 300))),
        "spawn_worker" => {
            let branch = serde_json::from_str::<Value>(output).ok().and_then(|v| v["branch"].as_str().map(str::to_string)).or_else(|| card_id.map(|n| format!("moe/{}", (look.card_code)(n))));
            c.args.push(("what", branch.unwrap_or_default()));
        }
        "send_message" => {
            let how = output.split(':').next().unwrap_or_default().trim();
            // "sent" / "steered" / "queued" / "interrupted" come from the app's answer.
            // An i18n key, translated by the view.
            let how = if matches!(how, "sent" | "steered" | "queued" | "interrupted") { format!("mc-how-{how}") } else { String::new() };
            c.args.push(("what", how));
            c.detail = c.detail.or_else(|| text("message").map(|m| clip(m, 300)));
        }
        "set_base_branch" => c.args.push(("what", text("branch").unwrap_or_default().to_string())),
        "adr" => {
            c.title = text("title").map(|t| clip(t, 90));
            // "ADR 0014 written…": the number Moe picked, shown in the headline.
            if let Some(num) = output.strip_prefix("ADR ").and_then(|r| r.split_whitespace().next()).filter(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit())) {
                c.key = if c.live { "mc-adr-live".into() } else { "mc-adr-n".into() };
                c.args = vec![("n", num.to_string())];
            }
        }
        "board_list" => board_list_row(&mut c, input),
        "start_session" => c.title = text("title").map(|t| clip(t, 90)).or_else(|| text("prompt").map(|t| clip(t, 90))),
        "stop_session" => c.detail = c.detail.or_else(|| text("reason").map(|n| clip(n, 300))),
        "wrap_up" => c.detail = c.detail.or_else(|| text("recap").map(|n| clip(n, 300))),
        "update_plan" => {
            let items = input["items"].as_array();
            let done = items.map_or(0, |a| a.iter().filter(|s| s["status"] == "completed").count());
            c.args = vec![("done", done.to_string()), ("total", items.map_or(0, Vec::len).to_string())];
            c.detail = items.and_then(|a| a.iter().find(|s| s["status"] == "in_progress")).and_then(|s| s["content"].as_str()).map(|s| clip(s, 120));
        }
        _ => {}
    }}
    Some(c)
}

/// What a `board_list` call read, from its input: the card (headline), and the project, the lanes
/// or "all" (muted text after it). No arguments keeps the plain "Board read".
fn board_list_row(c: &mut MoeCard, input: &Value) {
    let live = if c.live { "-live" } else { "" };
    let mut parts: Vec<String> = vec![];
    // The project, by its short name ("/a/b/moe" → "moe"): only when the call named one.
    if let Some(p) = input["project"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
        parts.push(clip(p.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(p), 40));
    }
    let lanes: Vec<&str> = input["lanes"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    if card_arg(input).is_some() {
        c.key = format!("mc-board_list-card{live}");
    } else if input["all"].as_bool() == Some(true) {
        c.key = format!("mc-board_list-all{live}");
    } else if !lanes.is_empty() {
        parts.push(clip(&lanes.join(", "), 60));
    }
    if !parts.is_empty() {
        c.title = Some(parts.join(" · "));
    }
}

fn ph(name: &'static str) -> &'static str {
    // The same paths `ph!` builds, as a function so the model stays data.
    match name {
        "plus" => crate::ph!("plus"),
        "columns" => crate::ph!("columns"),
        "bookmark-simple" => crate::ph!("bookmark-simple"),
        "git-branch" => crate::ph!("git-branch"),
        "git-merge" => crate::ph!("git-merge"),
        "paper-plane-tilt" => crate::ph!("paper-plane-tilt"),
        "file-text" => crate::ph!("file-text"),
        "tree-structure" => crate::ph!("tree-structure"),
        "stop" => crate::ph!("stop"),
        "chat-circle" => crate::ph!("chat-circle"),
        "check-circle" => crate::ph!("check-circle"),
        "list-checks" => crate::ph!("list-checks"),
        _ => crate::ph!("warning-circle"),
    }
}

/// `[moe] card MOE-19 "Title" moved inbox → building: note` (the line Moe writes to the coordinator).
#[derive(Clone, Debug, PartialEq)]
pub struct Moved {
    pub id: i64,
    pub title: String,
    pub from: String,
    pub to: String,
    pub note: Option<String>,
}

pub fn moved(text: &str) -> Option<Moved> {
    // Queued notes are joined with "\n[moe] ": one card per line, never two moves in one.
    if text.contains("\n[moe] ") {
        return None;
    }
    let rest = text.strip_prefix("[moe] card ")?;
    let (id, rest) = rest.split_once(' ')?;
    let rest = rest.strip_prefix('"')?;
    let (title, rest) = rest.split_once("\" moved ")?;
    let (from, rest) = rest.split_once(" → ")?;
    let (to, note) = match rest.split_once(": ") {
        Some((to, note)) => (to, Some(note.trim().to_string()).filter(|n| !n.is_empty())),
        None => (rest.trim_end(), None),
    };
    // Lane names are single words; anything else is not our line.
    let lane = |l: &str| !l.is_empty() && l.chars().all(|c| c.is_ascii_lowercase() || c == '_');
    let id = crate::code::parse(id)?.id;
    (lane(from) && lane(to)).then(|| Moved { id, title: title.to_string(), from: from.to_string(), to: to.to_string(), note })
}

/// The card of a call to one of Moe's own tools (None: it is drawn as any other tool).
pub fn card_of(t: &crate::Tool, look: &Lookup) -> Option<MoeCard> {
    use crate::ToolStatus as S;
    // A cut call has no card: a card says that it was done or that it failed.
    if t.server.as_deref() != Some("moe") || t.cut {
        return None;
    }
    let state = match t.status {
        S::Pending | S::Running => State::Live,
        S::Done => State::Done,
        S::Failed => State::Failed,
    };
    card(
        t.name.as_deref()?,
        t.input
            .as_ref()
            .map_or(&Value::Null, crate::ToolInput::value),
        &t.output,
        state,
        look,
    )
}

/// The cards of a note that only tells moves (the notes that waited together are one text); None for any other note.
pub fn moved_cards(text: &str, card_code: &dyn Fn(i64) -> String) -> Option<Vec<MoeCard>> {
    let piece = |(n, seg): (usize, &str)| {
        if n == 0 {
            moved(seg)
        } else {
            moved(&format!("[moe] {seg}"))
        }
    };
    let card = |m: Moved| MoeCard {
        icon: ph("columns"),
        key: "mc-moved".into(),
        args: vec![("n", card_code(m.id))],
        title: Some(m.title),
        lane: Some((m.from, m.to)),
        detail: m.note,
        failed: false,
        live: false,
        target: Some(Target::Card(m.id)),
    };
    text.split("\n[moe] ")
        .enumerate()
        .map(piece)
        .map(|m| m.map(card))
        .collect()
}

impl MoeCard {
    /// What was done, in words.
    pub fn headline(&self, i: &moe_i18n::I18n) -> String {
        let args: Vec<(&str, moe_i18n::Value)> = self
            .args
            .iter()
            .map(|(n, v)| {
                (
                    *n,
                    if *n == "what" && v.starts_with("mc-") {
                        i.t(v).into()
                    } else {
                        v.clone().into()
                    },
                )
            })
            .collect();
        i.ta(&self.key, &args).trim_end().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn titles(n: i64) -> Option<String> {
        (n == 33).then(|| "Fila de mensagens".to_string())
    }
    /// Session 7 (key "18ecd115bb1d7e80") works on card #39; session 9 ("side question") has no card.
    fn sess(v: &Value) -> Option<(u64, Option<i64>, String)> {
        let id = v.as_u64().or_else(|| match v.as_str()? { "18ecd115bb1d7e80" => Some(7), k => k.parse().ok() })?;
        match id {
            7 => Some((7, Some(39), "#39 Notificações".into())),
            9 => Some((9, None, "side question".into())),
            _ => None,
        }
    }
    fn run(name: &str, input: Value, out: &str, st: State) -> Option<MoeCard> {
        card(name, &input, out, st, &Lookup { card_title: &titles, card_code: &|n| format!("ZED-{n}"), session: &sess })
    }

    #[test]
    fn every_tool_maps() {
        let c = run("integrate", json!({"card": 33}), "integrating card #33: merging moe/card-33", State::Done).unwrap();
        assert_eq!((c.key.as_str(), c.title.as_deref(), c.target), ("mc-integrate", Some("Fila de mensagens"), Some(Target::Card(33))));
        assert_eq!(c.args, vec![("n", "ZED-33".to_string())]);
        let c = run("board_add", json!({"title": "Board: scroll"}), "card ZED-40 added to the inbox", State::Done).unwrap();
        assert_eq!((c.args[0].1.as_str(), c.title.as_deref()), ("ZED-40", Some("Board: scroll")));
        let c = run("board_move", json!({"card": "zed-33", "lane": "ready", "note": "ok"}), "card #33 is now in ready", State::Live).unwrap();
        assert_eq!((c.key.as_str(), c.lane, c.detail.as_deref()), ("mc-board_move-live", Some((String::new(), "ready".into())), Some("ok")));
        let c = run("board_decide", json!({"card": 33, "text": "use X"}), "", State::Done).unwrap();
        assert_eq!(c.detail.as_deref(), Some("use X"));
        assert!(run("board_list", json!({}), "{}", State::Done).unwrap().target.is_none());
        let c = run("spawn_worker", json!({"card": 33, "brief": "b"}), r#"{"session_id":"k","branch":"moe/card-34"}"#, State::Done).unwrap();
        assert_eq!(c.args[1], ("what", "moe/card-34".to_string()));
        let c = run("send_message", json!({"session_id": 7, "message": "hi"}), "interrupted: session 7's turn was stopped", State::Done).unwrap();
        assert_eq!((c.args[0].1.as_str(), c.args[1].1.as_str(), c.target), ("ZED-39", "mc-how-interrupted", Some(Target::Card(39))));
        let c = run("send_message", json!({"session_id": "9", "message": "hi"}), "sent: x", State::Done).unwrap();
        assert_eq!((c.args[0].1.as_str(), c.target), ("side question", Some(Target::Session(9))));
        // The MCP passes the session's key (hex), not its numeric id: it must still resolve.
        let c = run("send_message", json!({"session_id": "18ecd115bb1d7e80", "message": "hi"}), "interrupted: x", State::Done).unwrap();
        assert_eq!((c.args[0].1.as_str(), c.target), ("ZED-39", Some(Target::Card(39))));
        let c = run("send_message", json!({"session_id": "deadbeef", "message": "hi"}), "sent: x", State::Done).unwrap();
        assert_eq!(c.args[0].1, "deadbeef", "an unknown session shows what was named, never nothing");
        assert_eq!(run("adr", json!({"title": "T", "decision": "d"}), "ADR written: x", State::Done).unwrap().title.as_deref(), Some("T"));
        assert_eq!(run("set_base_branch", json!({"branch": "develop"}), "", State::Done).unwrap().args[1].1, "develop");
        assert_eq!(run("start_session", json!({"prompt": "do it"}), "", State::Done).unwrap().title.as_deref(), Some("do it"));
        assert_eq!(run("stop_session", json!({"session_id": 7, "reason": "r"}), "", State::Done).unwrap().detail.as_deref(), Some("r"));
        assert!(run("get_session", json!({"session_id": 7}), "{}", State::Done).is_some());
        assert_eq!(run("wrap_up", json!({"recap": "done"}), "", State::Done).unwrap().detail.as_deref(), Some("done"));
        let c = run("update_plan", json!({"items": [{"content": "a", "status": "completed"}, {"content": "b", "status": "in_progress"}]}), "", State::Done).unwrap();
        assert_eq!((c.args, c.detail.as_deref()), (vec![("done", "1".into()), ("total", "2".into())], Some("b")));
    }

    #[test]
    fn board_list_says_what_was_read() {
        let r = |i: Value, st| run("board_list", i, "{}", st).unwrap();
        let c = r(json!({}), State::Done);
        assert_eq!((c.key.as_str(), c.title.as_deref(), c.target.clone()), ("mc-board_list", None, None), "no arguments: plain row");
        assert_eq!(r(json!({}), State::Live).key, "mc-board_list-live");
        let c = r(json!({"card": 749, "project": "/Users/x/git/moe"}), State::Done);
        assert_eq!((c.key.as_str(), c.args[0].1.as_str(), c.title.as_deref(), c.target), ("mc-board_list-card", "ZED-749", Some("moe"), Some(Target::Card(749))));
        assert_eq!(r(json!({"card": 749}), State::Live).key, "mc-board_list-card-live");
        let c = r(json!({"lanes": ["building", "validating"]}), State::Done);
        assert_eq!((c.key.as_str(), c.title.as_deref()), ("mc-board_list", Some("building, validating")));
        let c = r(json!({"all": true, "project": "Moe"}), State::Live);
        assert_eq!((c.key.as_str(), c.title.as_deref()), ("mc-board_list-all-live", Some("Moe")));
        assert_eq!(r(json!({"all": false}), State::Done).key, "mc-board_list");
    }

    #[test]
    fn adr_says_number_and_title_clipped() {
        let c = run("adr", json!({"title": "Dados locais em SQLCipher", "decision": "d"}), "ADR 0014 written: docs/adr/x.md", State::Done).unwrap();
        assert_eq!((c.key.as_str(), c.args[0].1.as_str(), c.title.as_deref()), ("mc-adr-n", "0014", Some("Dados locais em SQLCipher")));
        let long = "Título muito longo de um ADR ".repeat(8);
        let c = run("adr", json!({"title": long}), "ADR 0015 written in your worktree: x", State::Done).unwrap();
        let t = c.title.unwrap();
        assert!(t.ends_with('…') && t.chars().count() == 90, "{t}");
        let c = run("adr", json!({"title": "T"}), "oops", State::Done).unwrap();
        assert_eq!(c.key, "mc-adr", "no number in the reply: the old row");
        assert_eq!(run("adr", json!({"title": "T"}), "", State::Live).unwrap().key, "mc-adr-live");
    }

    #[test]
    fn unknown_tool_is_none() {
        assert!(run("artifact", json!({}), "", State::Done).is_none());
        assert!(run("read_terminal", json!({}), "", State::Done).is_none());
    }

    #[test]
    fn errors_are_red_with_the_message() {
        let c = run("integrate", json!({"card": 33}), "card #33 is in building, not ready", State::Failed).unwrap();
        assert!(c.failed);
        assert_eq!((c.key.as_str(), c.detail.as_deref()), ("mc-failed", Some("card #33 is in building, not ready")));
        assert_eq!(c.args[0], ("what", "mc-name-integrate".to_string()));
        let c = run("update_plan", json!({"items": [{"content": "x", "status": "in_progress"}]}), "approval failed", State::Failed).unwrap();
        assert_eq!(c.args[0], ("what", "mc-name-update_plan".to_string()));
        assert_eq!(c.detail.as_deref(), Some("approval failed"));
    }

    #[test]
    fn parses_the_moved_line() {
        let m = moved("[moe] card #19 \"Fila: x\" moved inbox → needs_you: preciso de uma decisão\nmais").unwrap();
        assert_eq!((m.id, m.title.as_str(), m.from.as_str(), m.to.as_str()), (19, "Fila: x", "inbox", "needs_you"));
        assert!(m.note.unwrap().starts_with("preciso"));
        assert_eq!(moved("[moe] card ZED-19 \"Fila\" moved inbox → ready").unwrap().id, 19);
        assert_eq!(moved("[moe] card #3 \"t\" moved ready → done").unwrap().note, None);
        assert!(moved("[moe] card #19 \"a\" moved inbox → building: x\n[moe] card #20 \"b\" moved inbox → ready").is_none());
        assert!(moved("[moe] Message from session 2:\nhi").is_none());
    }
}
