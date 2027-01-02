//! The card rules of the orchestra, the host's half (card #451; ADR 0006, 0019, 0050): who may call which board tool,
//! what a failed gate leads to, when a worker is fenced, which spawns are refused, and the small git reads around a
//! card. Pure or store-only; the shell does the spawning and showing.

use std::path::{Path, PathBuf};

use moe_db::Card;
use serde_json::{Value, json};

use super::{BOT, BOT_BOARD, UNTRUSTED, git};

/// matter only for `board_move`. Coordinators and chats may do all; a caller that proved no session
/// (role `untrusted`, or anything unknown, never "all") is held to the worker's limits.
pub fn tool_allowed(role: &str, tool: &str, from_lane: Option<&str>, to_lane: Option<&str>) -> Result<(), String> {
    let role = if matches!(role, "coordinator" | "chat" | "side" | "worker" | "reviewer" | moe_core::HELPER | moe_core::MEMBER | BOT | BOT_BOARD) { role } else { UNTRUSTED };
    let r = match role {
        // A member of the council (MOE-1590) reads and comments: its comment is its last message, so no tool of it writes anything.
        moe_core::MEMBER if !matches!(tool, "board_list" | "symbols" | "board_review") => Err(format!("a member of the council only reads the issue and comments: it cannot call {tool}. Your last message is your comment")),
        // MOE-1591: a verdict is of who was called to the round, and an answer of who made the work.
        moe_core::HELPER | BOT | BOT_BOARD | UNTRUSTED if tool.starts_with("board_review") || tool == "board_ask_review" => Err(format!("a {role} takes no part in the review of an issue: it cannot call {tool}")),
        "worker" | "coordinator" | "chat" | "side" if tool == "board_review" => Err("a verdict is only of who was called to review the round".into()),
        "reviewer" if matches!(tool, "board_review_answer" | "board_ask_review") => Err(format!("a reviewer only gives its verdict, with board_review: it cannot call {tool}")),
        // Card #669: a group chat is answered by the project's orchestrator and by nobody else (a chat session may do the rest, not this).
        _ if tool == "chat_reply" && role != "coordinator" => Err("only the project's orchestrator answers a group chat with chat_reply".into()),
        _ if tool == "hub_post" && role != "coordinator" => Err("only a project's orchestrator posts in the Hub".into()),
        // A bot without the board tools (card #616, ADR 0083): conversation only; it cannot touch the board, other sessions or the app.
        // A bot never creates cards or touches sessions itself (ADR 0007: the orchestrator decides which cards exist). The one that may reach
        // the orchestrator (Moe) sends it the request with `send_message`; the others cannot even do that.
        BOT | BOT_BOARD if matches!(tool, "spawn_worker" | "integrate" | "set_base_branch" | "board_add" | "board_bundle" | "board_move" | "board_link_design" | "start_session" | "spawn_task" | "restart_app" | "stop_session" | "dismiss_task") => Err(format!("a bot cannot call {tool}; ask the orchestrator with send_message")),
        // ADR 0190: nor do they drive a page of this computer.
        BOT | BOT_BOARD | UNTRUSTED if tool.starts_with("browser_") => Err(format!("a {role} cannot use the browser")),
        BOT | BOT_BOARD | UNTRUSTED if tool.starts_with("design_") => Err(format!("a {role} cannot open or change a design")),
        // Card #824: a bot or an unproven caller runs no commands.
        BOT | BOT_BOARD | UNTRUSTED if tool == "view_save" => Err(format!("a {role} cannot record a View")),
        BOT | BOT_BOARD | UNTRUSTED if tool == "run_task" => Err(format!("a {role} cannot run tasks")),
        BOT | BOT_BOARD | UNTRUSTED if tool == "agent" => Err(format!("a {role} cannot start agents")),
        // It does one part for who started it, and answers to it alone.
        moe_core::HELPER if matches!(tool, "agent" | "start_session" | "spawn_task" | "spawn_worker" | "integrate" | "set_base_branch" | "board_add" | "board_bundle" | "board_move" | "board_decide" | "board_comment" | "board_link_design" | "board_design_reply" | "adr" | "restart_app") => {
            Err(format!("an agent that another one started cannot call {tool}: say it in your answer"))
        }
        BOT | BOT_BOARD | UNTRUSTED if tool == "board_comment" => Err(format!("a {role} cannot comment on an issue")),
        BOT if tool == "send_message" => Err("this bot has no board tools and cannot send messages".into()),
        "worker" | "reviewer" | UNTRUSTED if matches!(tool, "spawn_worker" | "integrate" | "set_base_branch" | "board_add" | "board_bundle" | "board_link_design" | "start_session" | "spawn_task" | "restart_app") => Err(format!("a {role} cannot call {tool}; ask the orchestrator with a note on your card")),
        "worker" | "reviewer" if tool == "board_move" && from_lane == Some("done") => Err("this card was already integrated and is done; nothing to do, end your turn".into()),
        "worker" | UNTRUSTED if tool == "board_move" && !matches!(to_lane, Some("building" | "validating" | "needs_you")) => Err("a worker moves its card only to building, validating or needs_you".into()),
        "reviewer" if tool == "board_move" && !(from_lane == Some("validating") && matches!(to_lane, Some("ready" | "building"))) => Err("a reviewer moves a card only out of validating, to ready or building".into()),
        _ => Ok(()),
    };
    if let Err(e) = &r {
        tracing::warn!(role, tool, ?from_lane, ?to_lane, "sessions MCP call refused: {e}");
    }
    r
}

/// What a board move asks for, whichever door it came through.
pub struct MoveArgs {
    pub id: i64,
    pub lane: String,
    /// The lease epoch the caller holds; never on the wire, only a host-side caller (the MCP bridge) has one.
    pub epoch: Option<i64>,
    pub note: Option<String>,
    pub deps: Option<Vec<i64>>,
}

/// Who may move which card, before anything is written: a worker, a reviewer or an unproven caller moves only its own card, with its lease epoch.
pub fn move_precheck(role: &str, caller_card: Option<i64>, id: i64, epoch: Option<i64>) -> Result<(), String> {
    if matches!(role, "worker" | "reviewer" | UNTRUSTED) {
        if caller_card != Some(id) {
            return Err(format!("you work on card {}; you can only move that card", crate::store::code_of(caller_card.unwrap_or_default())));
        }
        if epoch.is_none() {
            return Err("pass the card's lease epoch".into());
        }
    }
    Ok(())
}

/// Whether nobody said what was decided in this work: a decision is on the card or in `docs/`, and "none was made" is said too (ADR 0181).
fn undecided(events: &[moe_db::CardEvent], note: Option<&str>) -> bool {
    let said = note.unwrap_or_default().to_lowercase();
    let in_note = ["docs/", "adr ", "no decision", "sem decis", "nenhuma decis"]
        .iter()
        .any(|w| said.contains(w));
    !in_note
        && !events
            .iter()
            .any(|e| e.kind == "decision" && !super::autopilot::is_bookkeeping_decision(&e.text))
}

const UNDECIDED: &str = "say what was decided first: board_decide on this card when it is about this work, or the adr tool when it holds for the project (then name the file in the note). If nothing was decided, write \"no decision\" in the note";

/// The fenced write of a board move, one job on moe-io: the dependencies (when asked) after the lease check, then the move. Returns the card
/// before and after.
pub fn move_write(db: &mut moe_db::Db, role: &str, args: &MoveArgs) -> Result<Result<(Card, Card), String>, moe_db::DbError> {
    // First of all: a draft that is refused is left as it was, and the agent hears why in words of its own.
    if let Some(e) = db.card(args.id).ok().and_then(|c| moe_db::draft_refusal(&c, &args.lane)) {
        return Ok(Err(e));
    }
    // A fenced worker (stale or missing epoch) must not rewrite dependencies: the lease is checked first.
    if let Some(deps) = &args.deps
        && let Err(e) = set_deps_fenced(db, role, args.id, args.epoch, deps)
    {
        return Ok(Err(e));
    }
    let Ok(before) = db.card(args.id) else { return Ok(Err("no such card".to_string())) };
    // A member of an open bundle moves with the bundle (card #696): the way out is said, not the generic refusal below.
    if let Some(pack) = before.pack_id
        && let Some(e) = moe_db::member_move_refusal(&before, db.card(pack).ok().map(|p| p.lane).as_deref())
    {
        return Ok(Err(e));
    }
    if role == "worker"
        && args.lane == "validating"
        && before.lane != "validating"
        && undecided(&db.events(args.id)?, args.note.as_deref())
    {
        return Ok(Err(UNDECIDED.into()));
    }
    let Ok(card) = db.move_card(args.id, &args.lane, args.epoch, args.note.as_deref()) else {
        return Ok(Err(
            "move refused (stale lease epoch or bad lane)".to_string()
        ));
    };
    // Card #567: the orchestrator puts a card in building with no worker to do the work itself: it holds the card, so the lease tick leaves it alone.
    let card = if role == "coordinator" && args.lane == "building" && before.lane != "building" && db.hold_for_coordinator(args.id)?.is_some() { db.card(args.id)? } else { card };
    Ok(Ok((before, card)))
}

/// The answer to a move, the same text for the MCP tool and the command.
pub fn moved_message(c: &Card) -> String {
    format!("card {} is now in {}{}", c.code(), c.lane, if c.lane == "validating" { "; Moe is running the gates" } else { "" })
}

/// A worker or reviewer acts only on the card it works on; the orchestrator and outside callers on any.
pub fn own_card_only(role: &str, caller_card: Option<i64>, card: i64) -> Result<(), String> {
    if matches!(role, "worker" | "reviewer" | UNTRUSTED) && caller_card != Some(card) {
        return Err(format!("you work on card {}; you can only reply on that card's designs", crate::store::code_of(caller_card.unwrap_or_default())));
    }
    Ok(())
}

/// Whether the card's `session_key` still names a live (non-archived) session: a second worker
/// on the card would fight the first over its branch. The coordinator holding it (card #567) is not a worker: the sessions passed are the workers'.
pub fn holds_session<'a>(key: Option<&str>, mut sessions: impl Iterator<Item = (&'a str, bool)>) -> bool {
    key.is_some_and(|k| sessions.any(|(sk, archived)| sk == k && !archived))
}

/// What happens to a card whose gates failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GateFailureAction {
    /// Send it back to its worker to fix (attempt is within the limit and budget).
    AutoHeal,
    /// Too many consecutive failed attempts: a person decides.
    EscalateLimit,
    /// The card's token budget is spent: a person decides.
    EscalateBudget,
}

/// Pure rule for a failed gate run: `attempt` is the consecutive failure count (already bumped).
pub fn decide_gate_failure(attempt: i64, limit: u32, spent: i64, budget: Option<i64>) -> GateFailureAction {
    if moe_core::budget::over_budget(spent, budget) {
        return GateFailureAction::EscalateBudget;
    }
    if attempt > i64::from(limit) {
        return GateFailureAction::EscalateLimit;
    }
    GateFailureAction::AutoHeal
}



/// An archived worker was put away on purpose: it is never revived.
/// A card that left building/validating needs no target (ADR 0036).
/// The lane a card left, when `card` (read after a change) sits in another one.
pub fn moved_from<'a>(before: &'a str, card: &Card) -> Option<&'a str> {
    (before != card.lane).then_some(before)
}

/// A card that lands in ready, done, inbox, paused or wontdo needs no build target, whatever lane it came from (card #495:
/// the 47 GB one sat in a worktree whose card went to done from a lane the old rule did not list). Validating keeps
/// its target: the gates and the reviewer build there (ADR 0036). Idempotent: nothing is left to delete the second time.
pub fn frees_target(before: &str, after: &str) -> bool {
    before != after && matches!(after, "ready" | "done" | "inbox" | "paused" | "wontdo")
}

/// `ran_before`: the agent has answered at least once (a turn counted or a resume token). The items alone cannot
/// tell: a transcript can come back empty after a compaction or restore while the worker did its work (card #558).
pub fn needs_brief(archived: bool, items: &moe_core::Items, ran_before: bool) -> bool {
    !archived && !ran_before && first_turn_never_started(items)
}

/// Whether the transcript's usage and resume token show the agent already ran a turn.
pub fn ran_before(t: &moe_core::Transcript) -> bool {
    t.usage.turns > 0 || t.resume.is_some()
}

/// Whether the session's own state says its brief never went out. A transcript that is not in (still loading, or unreadable) says
/// nothing: its items and counters are the empty placeholder, which looks exactly like a worker that never ran (card #558, #494).
pub fn session_unbriefed(s: &crate::session::Session) -> bool {
    s.transcript_loaded && !s.transcript_unreadable && needs_brief(s.archived, &s.t.items, ran_before(&s.t))
}

/// Nothing but what Moe itself sent: the agent never answered, so the first turn never started.
pub fn first_turn_never_started(items: &moe_core::Items) -> bool {
    items.iter().all(|i| matches!(i, moe_core::Item::User { .. }))
}

/// The spawn refusal when every worker slot is busy. Only workers in building count (ADR 0092): a gate run holds a gate slot,
/// not a worker's, so it never blocks a spawn. The message still shows both counts, separately: `gates` running of `gate_cap`.
/// (A card bounced from validating back to building never goes through this check, as #239 decided.)
pub fn wip_refusal(wip: i64, limit: i64, gates: usize, gate_cap: usize) -> Option<String> {
    moe_core::machines::is_full(wip, Some(limit)).then(|| format!("WIP limit reached (workers {wip}/{limit} · gates {gates}/{gate_cap}). Wait for one to finish, or do it yourself."))
}

/// Cards whose gates are running now (in memory: a restart re-runs them anyway).
pub fn gates_in_flight() -> &'static std::sync::Mutex<std::collections::HashSet<i64>> {
    static S: std::sync::OnceLock<std::sync::Mutex<std::collections::HashSet<i64>>> = std::sync::OnceLock::new();
    S.get_or_init(Default::default)
}

/// Where a card's gates run: its worktree, or the project root when it has none.
pub fn card_dir(card: &Card) -> PathBuf {
    card.worktree.clone().map_or_else(|| PathBuf::from(&card.project), PathBuf::from)
}

pub fn head_of(dir: &std::path::Path) -> Option<String> {
    git(dir, &["rev-parse", "HEAD"]).ok()
}

/// One lock per worktree: Moe's own reads of a card's HEAD (gate start, gate end, restart recovery) take
/// turns instead of stacking git processes on a worktree a worker is busy writing. A worker's own commits
/// cannot be locked out; the HEAD comparison of [`result_is_current`] is what catches those.
pub fn worktree_guard(dir: &std::path::Path) -> std::sync::Arc<std::sync::Mutex<()>> {
    static GUARDS: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<PathBuf, std::sync::Arc<std::sync::Mutex<()>>>>> = std::sync::OnceLock::new();
    let mut m = GUARDS.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    m.entry(dir.to_path_buf()).or_default().clone()
}

/// [`head_of`] under the worktree's guard. Runs git: off the main thread only.
pub fn head_of_guarded(dir: &std::path::Path) -> Option<String> {
    let g = worktree_guard(dir);
    let _held = g.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    head_of(dir)
}

/// What `board_list` reads from git and disk.
#[derive(Debug, PartialEq)]
pub struct BoardReads {
    pub checked_out: Option<String>,
    pub adrs: Vec<(u32, String, String, PathBuf)>,
}

/// The reads of `board_list` as a job for the background executor: nothing runs until it is called.
/// `recent_head` is the checked-out branch Autopilot's last tick already read; it saves the git call.
pub fn board_reads_job(
    recent_head: Option<String>,
    head: impl FnOnce() -> Option<String> + Send + 'static,
    adrs: impl FnOnce() -> Vec<(u32, String, String, PathBuf)> + Send + 'static,
) -> impl FnOnce() -> BoardReads + Send + 'static {
    move || BoardReads { checked_out: recent_head.or_else(head), adrs: adrs() }
}

/// What `board_list` knows without reading anything.
pub struct BoardListInputs {
    pub project: PathBuf,
    pub base: Option<String>,
    pub wip: i64,
    pub wip_limit: i64,
    /// Why the start queue starts nothing now, when it has cards.
    pub queue_hold: Option<String>,
    pub projects: Vec<PathBuf>,
    pub cards: Value,
}

pub fn board_list_body(i: &BoardListInputs, reads: BoardReads) -> String {
    let adrs: Vec<Value> = reads.adrs.iter().map(|(n, t, s, f)| json!({"n": n, "title": t, "status": s, "file": f})).collect();
    serde_json::to_string_pretty(&json!({"project": i.project, "base_branch": i.base, "checked_out": reads.checked_out, "wip": i.wip, "wip_limit": i.wip_limit, "queue_hold": i.queue_hold, "projects": i.projects, "adrs": adrs, "cards": i.cards})).unwrap_or_default()
}

/// A gate result applies only if the worktree is still at the commit the run started on.
pub fn result_is_current(started_at: Option<&str>, now: Option<&str>) -> bool {
    started_at == now
}

/// `spawn_worker` starts a card that is waiting or between workers. A card in validating, ready or
/// done has a live reviewer or is finished: leasing it would fence the reviewer and start a second
/// worker.
pub fn spawn_lane_refusal(id: i64, lane: &str) -> Option<String> {
    (!matches!(lane, "inbox" | "building" | "needs_you")).then(|| format!("card {id_code} is in {lane}: spawn_worker only starts cards in inbox, building or needs_you", id_code = crate::store::code_of(id)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    /// `board_list`'s git and ADR reads are a job: building it reads nothing, calling it (the background closure) reads once.
    #[test]
    fn board_list_reads_happen_only_inside_the_job() {
        let (git_calls, adr_calls) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (g, a) = (git_calls.clone(), adr_calls.clone());
        let job = board_reads_job(
            None,
            move || {
                g.fetch_add(1, Ordering::SeqCst);
                Some("develop".into())
            },
            move || {
                a.fetch_add(1, Ordering::SeqCst);
                vec![(1, "t".into(), "accepted".into(), PathBuf::from("docs/adr/0001-t.md"))]
            },
        );
        assert_eq!((git_calls.load(Ordering::SeqCst), adr_calls.load(Ordering::SeqCst)), (0, 0), "nothing is read while the job is only built");
        let reads = std::thread::spawn(job).join().unwrap();
        assert_eq!((git_calls.load(Ordering::SeqCst), adr_calls.load(Ordering::SeqCst)), (1, 1));
        assert_eq!(reads.checked_out.as_deref(), Some("develop"));
        assert_eq!(reads.adrs.len(), 1);
    }

    /// A branch the last Autopilot tick already read is reused: no second git call.
    #[test]
    fn board_list_reuses_the_autopilot_head() {
        let calls = Arc::new(AtomicUsize::new(0));
        let c = calls.clone();
        let job = board_reads_job(Some("main".into()), move || { c.fetch_add(1, Ordering::SeqCst); None }, Vec::new);
        assert_eq!(job().checked_out.as_deref(), Some("main"));
        assert_eq!(calls.load(Ordering::SeqCst), 0);
    }

    /// The reply body is built from the gathered values alone (no git, no disk).
    #[test]
    fn board_list_body_is_pure() {
        let i = BoardListInputs { project: "/p".into(), base: Some("develop".into()), wip: 1, wip_limit: 3, queue_hold: Some("the disk is low".into()), projects: vec!["/p".into()], cards: json!([]) };
        let out: Value = serde_json::from_str(&board_list_body(&i, BoardReads { checked_out: Some("develop".into()), adrs: vec![(2, "T".into(), "accepted".into(), "f.md".into())] })).unwrap();
        assert_eq!(out["base_branch"], "develop");
        assert_eq!(out["checked_out"], "develop");
        assert_eq!(out["wip_limit"], 3);
        assert_eq!(out["queue_hold"], "the disk is low");
        assert_eq!(out["adrs"][0]["n"], 2);
    }

    /// Card #616: no bot creates or moves cards (ADR 0007); one that may reach the orchestrator can `send_message` it, the others cannot; both may read.
    #[test]
    fn a_bot_never_writes_the_board_and_only_moe_may_message_the_orchestrator() {
        for role in [BOT, BOT_BOARD] {
            for tool in ["board_add", "board_move", "spawn_worker", "integrate", "set_base_branch", "board_link_design", "start_session", "spawn_task", "restart_app", "stop_session", "dismiss_task"] {
                let e = tool_allowed(role, tool, None, Some("building")).unwrap_err();
                assert!(e.contains("a bot cannot call") && e.contains(tool), "{role} {tool}: {e}");
            }
            for tool in ["board_list", "get_session", "list_sessions", "artifact", "update_plan"] {
                assert!(tool_allowed(role, tool, None, None).is_ok(), "{role} {tool}");
            }
        }
        assert!(tool_allowed(BOT_BOARD, "send_message", None, None).is_ok());
        assert!(tool_allowed(BOT, "send_message", None, None).unwrap_err().contains("cannot send messages"));
        // Today's roles are as they were: the Moe bot's helper is a `side` session, a conversation's own agent is a `chat`.
        for role in ["side", "chat", "coordinator"] {
            assert!(tool_allowed(role, "board_add", None, None).is_ok(), "{role}");
        }
    }

    /// One guard per worktree, the same one every time; two worktrees do not share it.
    #[test]
    fn worktree_guard_is_per_worktree() {
        let a = worktree_guard(std::path::Path::new("/w/a"));
        assert!(Arc::ptr_eq(&a, &worktree_guard(std::path::Path::new("/w/a"))));
        assert!(!Arc::ptr_eq(&a, &worktree_guard(std::path::Path::new("/w/b"))));
    }

    /// Lane changes the store makes itself (lease, expiry) must be seen as moves, so plugins hear them.
    #[test]
    fn lease_and_expiry_lane_changes_are_reported_as_moves() {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let id = db.add_card(&NewCard { project: "p".into(), title: "c".into(), ..Default::default() }).unwrap();
        let mut events: Vec<(String, String)> = vec![];
        let mut record = |before: &str, db: &Db| {
            let card = db.card(id).unwrap();
            if let Some(from) = super::moved_from(before, &card) {
                events.push((from.into(), card.lane));
            }
        };
        db.lease(id, "w1", None, None, std::time::Duration::from_secs(60)).unwrap();
        record("inbox", &db);
        record("building", &db); // nothing moved: no event
        assert_eq!(db.expire_leases(moe_db::now() + 3600).unwrap(), vec![id]);
        record("building", &db);
        assert_eq!(events, vec![("inbox".into(), "building".into()), ("building".into(), "inbox".into())]);
        assert!(super::frees_target("building", "inbox"), "expiry frees the idle target like a move to the inbox");
    }

    #[test]
    fn spawn_only_starts_cards_in_inbox_building_or_needs_you() {
        for lane in ["inbox", "building", "needs_you"] {
            assert_eq!(super::spawn_lane_refusal(1, lane), None, "{lane}");
        }
        for lane in ["validating", "ready", "done"] {
            let e = super::spawn_lane_refusal(1, lane).unwrap();
            assert!(e.contains(lane), "{e}");
        }
    }

    #[test]
    fn a_card_without_a_worktree_uses_the_project_for_start_and_end_heads() {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let id = db.add_card(&NewCard { project: "/some/project".into(), title: "t".into(), ..Default::default() }).unwrap();
        let card = db.card(id).unwrap();
        assert!(card.worktree.is_none());
        assert_eq!(super::card_dir(&card), std::path::PathBuf::from("/some/project"));
        let here = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let (a, b) = (super::head_of(here), super::head_of(&super::card_dir(&card_with_dir(here))));
        assert!(super::result_is_current(a.as_deref(), b.as_deref()), "same dir, same HEAD: result applies");
    }

    fn card_with_dir(dir: &std::path::Path) -> moe_db::Card {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let id = db.add_card(&NewCard { project: dir.display().to_string(), title: "t".into(), ..Default::default() }).unwrap();
        db.card(id).unwrap()
    }

    #[test]
    fn a_gate_result_for_other_code_is_ignored() {
        use super::result_is_current;
        assert!(result_is_current(Some("abc"), Some("abc")));
        assert!(!result_is_current(Some("abc"), Some("def")), "HEAD moved: stale result");
        assert!(!result_is_current(Some("abc"), None));
    }

    #[test]
    fn spawn_is_refused_only_when_working_cards_fill_the_limit() {
        use moe_db::{Db, NewCard};
        let db = Db::memory().unwrap();
        let ttl = std::time::Duration::from_secs(60);
        let mut ids = vec![];
        for n in 0..3 {
            let id = db.add_card(&NewCard { project: "p".into(), title: format!("c{n}"), ..Default::default() }).unwrap();
            let e = db.lease(id, &format!("s{n}"), None, None, ttl).unwrap();
            ids.push((id, e));
        }
        assert!(super::wip_refusal(db.wip("p").unwrap(), 3, 0, 1).is_some());
        db.move_card(ids[0].0, "validating", Some(ids[0].1), None).unwrap();
        assert!(super::wip_refusal(db.wip("p").unwrap(), 3, 0, 1).is_none(), "a validating card frees its slot");
    }

    #[test]
    fn a_worker_says_what_was_decided_before_the_checks() {
        use super::{MoveArgs, UNDECIDED, move_write};
        let mut db = moe_db::Db::memory().unwrap();
        let mut said = |decision: Option<&str>, note: &str| {
            let id = db
                .add_card(&moe_db::NewCard {
                    project: "p".into(),
                    title: "c".into(),
                    ..Default::default()
                })
                .unwrap();
            let epoch = Some(
                db.lease(
                    id,
                    &format!("s{id}"),
                    None,
                    None,
                    std::time::Duration::from_secs(60),
                )
                .unwrap(),
            );
            decision
                .into_iter()
                .for_each(|d| db.log(id, "decision", d).unwrap());
            let args = MoveArgs {
                id,
                lane: "validating".into(),
                epoch,
                note: Some(note.into()),
                deps: None,
            };
            move_write(&mut db, "worker", &args)
                .unwrap()
                .map(|(_, c)| c.lane)
        };
        assert_eq!(said(None, "done").unwrap_err(), UNDECIDED);
        assert_eq!(
            said(Some("consequences acknowledged abc"), "done").unwrap_err(),
            UNDECIDED,
            "what Moe writes by itself is no decision"
        );
        assert_eq!(
            said(Some("the list keeps its order"), "done").unwrap(),
            "validating"
        );
        assert_eq!(said(None, "done. No decision.").unwrap(), "validating");
        assert_eq!(
            said(None, "done, see docs/adr/0002-x.md").unwrap(),
            "validating"
        );
    }

    #[test]
    fn running_gates_do_not_count_as_workers_and_the_refusal_names_both_counts() {
        assert!(super::wip_refusal(2, 3, 2, 2).is_none(), "2 workers of 3 with 2 gates running: room for a third");
        assert_eq!(super::wip_refusal(3, 3, 1, 2).unwrap(), "WIP limit reached (workers 3/3 · gates 1/2). Wait for one to finish, or do it yourself.");
        assert!(super::wip_refusal(3, 3, 0, 1).is_some(), "workers alone fill the limit");
    }

    #[test]
    fn target_is_freed_only_when_leaving_work_and_a_full_disk_is_not_a_gate_failure() {
        for (b, a, want) in [("validating", "ready", true), ("building", "inbox", true), ("validating", "done", true), ("validating", "building", false), ("building", "validating", false), ("ready", "done", true), ("needs_you", "done", true), ("needs_you", "ready", true), ("building", "wontdo", true), ("done", "done", false), ("validating", "needs_you", false), ("needs_you", "building", false)] {
            assert_eq!(super::frees_target(b, a), want, "{b} -> {a}");
        }
        // gates_done sends this output to needs_you before bump_heal_attempts, so no heal round is counted
        assert!(crate::orchestra::is_no_space(&format!("{}: 1.0 GB livres (gates: x)", crate::orchestra::NO_SPACE)));
        assert!(!crate::orchestra::is_no_space("error[E0308]: mismatched types"));
    }

    #[test]
    fn a_first_turn_that_never_started_is_resumed() {
        use moe_core::Item;
        let brief = Item::User { text: "brief".into(), images: vec![], files: vec![], at: 0, system: Some("worker".into()) };
        assert!(first_turn_never_started(&moe_core::Items::default()), "empty transcript");
        assert!(first_turn_never_started(&vec![brief.clone()].into()), "brief only");
        assert!(!first_turn_never_started(&vec![brief, Item::Agent { text: "on it".into(), images: vec![] }].into()), "agent output");
        assert!(needs_brief(false, &moe_core::Items::default(), false));
        assert!(!needs_brief(true, &moe_core::Items::default(), false), "archived");
    }

    #[test]
    fn a_worker_with_an_empty_transcript_that_already_ran_is_not_resumed() {
        // #558: needs_you card whose transcript came back empty but whose turns and resume token prove the brief went out.
        let mut t = moe_core::Transcript::default();
        assert!(!ran_before(&t));
        assert!(needs_brief(false, &t.items, ran_before(&t)), "truly undelivered brief is still resumed");
        t.usage.turns = 7;
        assert!(!needs_brief(false, &t.items, ran_before(&t)), "turns counted: delivered");
        let t = moe_core::Transcript { resume: Some("sid".into()), ..Default::default() };
        assert!(!needs_brief(false, &t.items, ran_before(&t)), "resume token: delivered");
    }

    /// ADR 0190: the browser is for the agents of a project, never for a bot or a caller nobody proved.
    #[test]
    fn only_project_agents_use_the_browser() {
        for tool in ["browser_open", "browser_snapshot", "browser_console", "browser_click", "browser_type", "browser_press", "browser_select", "browser_wait", "design_open", "design_run", "design_picture", "design_save"] {
            for role in [BOT, BOT_BOARD, UNTRUSTED, "something-new"] {
                assert!(tool_allowed(role, tool, None, None).is_err(), "{role} {tool}");
            }
            for role in ["coordinator", "chat", "side", "worker", "reviewer"] {
                assert!(tool_allowed(role, tool, None, None).is_ok(), "{role} {tool}");
            }
        }
    }

    #[test]
    fn roles_limit_the_tools() {
        for role in ["worker", "reviewer"] {
            for t in ["spawn_worker", "integrate", "set_base_branch", "board_add", "board_link_design", "start_session", "spawn_task", "restart_app"] {
                assert!(tool_allowed(role, t, None, None).is_err(), "{role} {t}");
                assert!(tool_allowed("coordinator", t, None, None).is_ok());
            }
            assert!(tool_allowed(role, "board_list", None, None).is_ok());
        }
        for role in ["", UNTRUSTED, "made-up"] {
            for t in ["spawn_worker", "integrate", "restart_app", "start_session", "board_add"] {
                assert!(tool_allowed(role, t, None, None).is_err(), "{role:?} {t}");
            }
            assert!(tool_allowed(role, "board_list", None, None).is_ok());
            assert!(tool_allowed(role, "board_move", Some("building"), Some("ready")).is_err(), "{role:?} cannot ready a card");
        }
        assert!(tool_allowed("chat", "start_session", None, None).is_ok());
        for to in ["building", "validating", "needs_you"] {
            assert!(tool_allowed("worker", "board_move", Some("building"), Some(to)).is_ok(), "{to}");
        }
        for to in ["ready", "done", "inbox", "wontdo"] {
            assert!(tool_allowed("worker", "board_move", Some("building"), Some(to)).is_err(), "{to}");
        }
        assert!(tool_allowed("reviewer", "board_move", Some("validating"), Some("ready")).is_ok());
        assert!(tool_allowed("reviewer", "board_move", Some("validating"), Some("building")).is_ok());
        assert!(tool_allowed("reviewer", "board_move", Some("building"), Some("ready")).is_err());
        assert!(tool_allowed("reviewer", "board_move", Some("validating"), Some("done")).is_err());
        assert!(tool_allowed("coordinator", "board_move", Some("ready"), Some("done")).is_ok());
        // A late reaction to an old failure must not reopen an integrated card (#206).
        for role in ["worker", "reviewer"] {
            for to in ["validating", "building", "needs_you", "ready"] {
                assert!(tool_allowed(role, "board_move", Some("done"), Some(to)).unwrap_err().contains("already integrated"), "{role} {to}");
            }
        }
        for who in ["coordinator", ""] {
            assert!(tool_allowed(who, "board_move", Some("done"), Some("building")).is_ok(), "reopen by {who:?}");
        }
    }

    #[test]
    fn design_replies_stay_on_the_callers_own_card() {
        for role in ["worker", "reviewer"] {
            assert!(own_card_only(role, Some(5), 5).is_ok());
            assert!(own_card_only(role, Some(5), 6).is_err());
            assert!(own_card_only(role, None, 6).is_err());
        }
        assert!(own_card_only("coordinator", None, 6).is_ok());
        assert!(own_card_only(UNTRUSTED, None, 6).is_err());
        assert!(own_card_only("chat", None, 6).is_ok());
    }

    #[test]
    fn a_card_with_any_unarchived_session_refuses_a_second_worker() {
        let s = [("a", false), ("b", true)];
        assert!(holds_session(Some("a"), s.into_iter()), "idle but not archived");
        assert!(!holds_session(Some("b"), s.into_iter()), "archived");
        assert!(!holds_session(Some("z"), s.into_iter()));
        assert!(!holds_session(None, s.into_iter()));
    }

    #[test]
    fn gate_failures_heal_until_the_limit_or_budget() {
        use GateFailureAction::*;
        assert_eq!(decide_gate_failure(1, 3, 0, None), AutoHeal);
        assert_eq!(decide_gate_failure(3, 3, 0, None), AutoHeal);
        assert_eq!(decide_gate_failure(4, 3, 0, None), EscalateLimit);
        assert_eq!(decide_gate_failure(1, 0, 0, None), EscalateLimit, "limit 0 disables auto-heal");
        assert_eq!(decide_gate_failure(1, 3, 500, Some(500)), EscalateBudget);
        assert_eq!(decide_gate_failure(1, 3, 499, Some(500)), AutoHeal);
        assert_eq!(decide_gate_failure(1, 3, 10, Some(0)), AutoHeal, "zero budget means unset");
    }
}

/// A worker or reviewer whose lease epoch is missing, unreadable or no longer the card's lost the card: it may not touch it, its dependencies included. Fails closed.
pub fn is_fenced(role: &str, epoch: Option<i64>, current: Option<i64>) -> bool {
    (role == "worker" || role == "reviewer") && (epoch.is_none() || current.is_none() || epoch != current)
}

/// Writes `deps` of card `id` only if the caller still holds the card (see `is_fenced`).
pub fn set_deps_fenced(db: &mut moe_db::Db, role: &str, id: i64, epoch: Option<i64>, deps: &[i64]) -> Result<(), String> {
    if (role == "worker" || role == "reviewer") && epoch.is_none() {
        return Err("lease epoch required to change depends_on".into());
    }
    let current = db.card(id).ok().map(|c| c.lease_epoch);
    if is_fenced(role, epoch, current) {
        return Err(format!("stale lease epoch for card {} (or card unreadable); you lost the card", db.card_code(id)));
    }
    db.set_card_deps(id, deps).map_err(|e| format!("could not update depends_on (check for missing card or cycle): {e}"))
}

#[cfg(test)]
mod fence_tests {
    use super::{is_fenced, set_deps_fenced};

    #[test]
    fn a_stale_epoch_fences_workers_and_reviewers_before_deps_are_written() {
        assert!(is_fenced("worker", Some(1), Some(2)));
        assert!(is_fenced("reviewer", Some(1), Some(2)));
        assert!(!is_fenced("worker", Some(2), Some(2)));
        assert!(!is_fenced("orchestrator", Some(1), Some(2)), "the orchestrator has no lease");
        assert!(!is_fenced("orchestrator", None, None));
        assert!(is_fenced("worker", Some(1), None), "a failed card read fails closed");
        assert!(is_fenced("worker", None, Some(1)), "a missing epoch fails closed");
        assert!(is_fenced("reviewer", None, None));
    }

    #[test]
    fn a_stale_epoch_leaves_card_deps_unchanged() {
        let mut db = moe_db::Db::memory().unwrap();
        let mk = |db: &moe_db::Db, t: &str| db.add_card(&moe_db::NewCard { project: "p".into(), title: t.into(), ..Default::default() }).unwrap();
        let (a, b, c) = (mk(&db, "a"), mk(&db, "b"), mk(&db, "c"));
        db.set_card_deps(c, &[a]).unwrap();
        let e1 = db.lease(c, "w1", None, None, std::time::Duration::from_secs(60)).unwrap();
        assert_eq!(db.expire_leases(i64::MAX / 2).unwrap().len(), 1);
        let e2 = db.lease(c, "w2", None, None, std::time::Duration::from_secs(60)).unwrap();
        assert!(e2 > e1);
        // The fenced worker (old epoch) tries to clear and to rewrite; a missing epoch and an unknown card too.
        assert!(set_deps_fenced(&mut db, "worker", c, Some(e1), &[]).is_err());
        assert!(set_deps_fenced(&mut db, "worker", c, Some(e1), &[b]).is_err());
        assert!(set_deps_fenced(&mut db, "worker", c, None, &[]).is_err());
        assert!(set_deps_fenced(&mut db, "reviewer", 999, Some(1), &[]).is_err());
        assert_eq!(db.card_deps(c).unwrap(), vec![a], "dependencies untouched");
        // The current holder and the orchestrator can still write.
        set_deps_fenced(&mut db, "worker", c, Some(e2), &[b]).unwrap();
        assert_eq!(db.card_deps(c).unwrap(), vec![b]);
        set_deps_fenced(&mut db, "orchestrator", c, None, &[a]).unwrap();
        assert_eq!(db.card_deps(c).unwrap(), vec![a]);
    }
}

/// A worker's "the change is in another repo" hand-off: not a question for the council or the user.
pub fn is_wrong_repo_note(note: &str) -> bool {
    note.trim_start().starts_with("WRONG REPO:")
}

/// `board_add` into an explicit `project` only works for a registered Moe project; the error lists them so the caller can retry.
pub fn check_registered_project(project: &Path, registered: &[PathBuf]) -> Result<(), String> {
    let norm = |p: &Path| p.components().collect::<PathBuf>();
    if registered.iter().any(|r| norm(r) == norm(project)) {
        return Ok(());
    }
    let list = if registered.is_empty() { "none".to_string() } else { registered.iter().map(|r| r.display().to_string()).collect::<Vec<_>>().join(", ") };
    Err(format!("{} is not a registered Moe project, so no card was added. Registered projects: {list}. If the repo is not a Moe project, ask the user to add it instead of guessing.", project.display()))
}

#[cfg(test)]
mod multi_repo_tests {
    use super::*;

    #[test]
    fn wrong_repo_note_is_recognised() {
        assert!(is_wrong_repo_note("  WRONG REPO: /git/knot\nfound it"));
        assert!(!is_wrong_repo_note("which repo?"));
    }

    #[test]
    fn unknown_project_lists_registered_ones() {
        let reg = vec![PathBuf::from("/git/knot"), PathBuf::from("/git/universo")];
        assert!(check_registered_project(Path::new("/git/knot/"), &reg).is_ok());
        let e = check_registered_project(Path::new("/git/other"), &reg).unwrap_err();
        assert!(e.contains("/git/other is not a registered Moe project"), "{e}");
        assert!(e.contains("/git/knot") && e.contains("/git/universo"), "{e}");
    }
}


// ---- the host's half of a card move (card #451, group cards) ----

use crate::host::Host;
use crate::orchestra::notices::{Wake, move_wake};
use crate::orchestra::{MachineLoad, Refusal, personas as pe, project_key, wip_limit, blockers_list, gate_slots, gates_running, short};

/// What the personas owe a move (ADR 0046); the shell runs it, the learning reads git off the UI thread.
#[derive(Debug, PartialEq)]
pub enum PersonaStep {
    Nothing,
    /// The card is done: learn from the touched files (read in the background), then free the persona.
    LearnDone(Card),
    /// A bounce teaches a lesson.
    Learn(moe_core::persona::Outcome),
    /// The card went back to the inbox: free the persona.
    Release,
}

/// The worker a card sent back to building owes its note.
#[derive(Debug, PartialEq)]
pub struct SendBack {
    pub worker: u64,
    pub message: String,
    /// The worktree and branch to warm again before the note goes out (ADR 0036).
    pub warm: Option<(PathBuf, String)>,
}

/// What the coordinator hears about a lane change, and how loudly.
#[derive(Debug, PartialEq)]
pub struct MoveNotice {
    pub text: String,
    pub urgent: bool,
    pub wake: Wake,
}

/// Everything a board move leads to, decided by the host in the order it always happened. The shell does what
/// needs GPUI or a spawn: the gates, the reviewer, the warm-up, the agent stops, the notices and the repaint.
#[derive(Debug, PartialEq)]
pub struct MovePlan {
    pub persona: PersonaStep,
    pub run_gates: bool,
    /// Back in building with a holder: its lease clock starts again (an awaited check-and-set, #314).
    pub renew_lease: Option<i64>,
    pub send_back: Option<SendBack>,
    pub free_target: Option<PathBuf>,
    pub consequences: bool,
    /// The card went back to the inbox: this worker lost the lease and its agent stops.
    pub stop_worker: Option<u64>,
    pub lane_changed: bool,
    pub notice: Option<MoveNotice>,
}

/// A card move the Host made and ran in one message (card #510, #559): the card after it and the board view the mirrors show. What follows
/// the move (gates, notices, stops) was already done by [`Host::apply_move_plan`]; the window only shows the move.
#[derive(Debug)]
pub struct CardMoved {
    pub card: Card,
    pub view: moe_proto::CardView,
}

impl Host {
    /// The workers that never got their first turn (no holder, no ACP session, no agent output), with their card. Read on the actor, from
    /// the live sessions: the shell's snapshot can still hold the empty placeholder transcripts of the launch (card #558).
    pub fn unbriefed_workers(&self) -> Vec<(u64, i64)> {
        self.sessions.iter().filter(|s| s.role == "worker" && s.acp_id.is_none() && s.queued.is_empty() && session_unbriefed(s) && !moe_acp::hold::alive(&s.key)).filter_map(|s| Some((s.id, s.card_id?))).collect()
    }

    /// A move from the UI, whole on the actor: the cards cache changes, the write is queued on moe-io, the plan of what follows is made and
    /// run, in one message (card #559). The refusal is the one [`Self::move_card_unfenced`] gives (no such card, bad lane), and changes nothing.
    pub fn move_card_planned(&mut self, id: i64, lane: &str, note: Option<&str>) -> Result<CardMoved, String> {
        self.move_card_as(id, lane, note, "")
    }

    /// [`Self::move_card_planned`], with who moved it on the log: [`crate::comment::PERSON`], or nobody when it is Moe.
    pub(crate) fn move_card_as(&mut self, id: i64, lane: &str, note: Option<&str>, who: &'static str) -> Result<CardMoved, String> {
        let (before, card) = self.move_card_unfenced(id, lane, note)?;
        if !who.is_empty() {
            crate::store::send("who moved", move |db| db.moved_by(id, who, ""));
        }
        let plan = self.plan_card_move(&before, &card, note);
        self.apply_move_plan(&before, &card, plan, note);
        let view = self.card_view(&card, &super::Shown::Lean);
        Ok(CardMoved { card, view })
    }

    /// The orchestrator ended the card's worker (card #615): the cache changes now and one write on moe-io drops the lease and moves the card
    /// to `lane` in a single transaction, with the `stopped` event Autopilot reads. Then the plan of what follows, run, as for any move.
    pub fn stop_card_planned(&mut self, id: i64, lane: &str, note: &str, reason: &str) -> Result<CardMoved, String> {
        let before = self.cached_card(id).ok_or("no such card")?;
        let card = before.stopped(lane, Some(note), moe_db::now()).map_err(|_| "move refused (bad lane)".to_string())?;
        self.put_card_in_cache(&card);
        let (lane_w, note_w, reason_w) = (lane.to_string(), note.to_string(), reason.to_string());
        crate::store::send("stop worker card", move |db| db.stop_worker_card(id, &lane_w, Some(&note_w), &reason_w).map(|_| ()));
        let plan = self.plan_card_move(&before, &card, Some(note));
        self.apply_move_plan(&before, &card, plan, Some(note));
        let view = self.card_view(&card, &super::Shown::Lean);
        Ok(CardMoved { card, view })
    }

    /// A card a fenced write (the check-and-set on moe-io) already moved: into the cache, and the plan of what follows, run. `role` is the
    /// caller's; a worker's "WRONG REPO:" hand-off is logged for the orchestrator, and any other question it escalates goes to the council.
    pub fn card_landed(&mut self, before: &Card, card: &Card, note: Option<&str>, role: &str) -> CardMoved {
        self.put_card_in_cache(card);
        // Sent back by the orchestrator with what to fix: a round too, kept before who made it is told.
        if matches!(role, "coordinator" | "chat" | "side") && matches!(before.lane.as_str(), "validating" | "ready") && card.lane == "building" && let Some(n) = note.filter(|n| !n.trim().is_empty()) {
            self.sent_back_by_hand(before, n, crate::comment::ORCHESTRATOR);
        }
        let plan = self.plan_card_move(before, card, note);
        self.apply_move_plan(before, card, plan, note);
        let wrong_repo = role == "worker" && note.is_some_and(is_wrong_repo_note);
        if card.lane == "needs_you" && wrong_repo {
            crate::store::log_card("re-route note", card.id, "note", "worker asked to re-file this card in another repo; the orchestrator re-creates it there");
        }
        if card.lane == "needs_you" && role == "worker" && !wrong_repo && let Some(q) = note {
            self.council_consider(card.clone(), super::Subject::Escalation, q.to_string());
        }
        let view = self.card_view(card, &super::Shown::Lean);
        CardMoved { card: card.clone(), view }
    }

    /// A card from the in-memory cache; the database only when the cache has not seen it yet.
    pub fn cached_card(&self, id: i64) -> Option<Card> {
        self.cards_by_id.get(&id).cloned().or_else(|| crate::store::read("card", |db| db.card(id)))
    }

    /// Puts a card just changed into the cards caches, in place (same position: a move changes no sort key).
    pub fn put_card_in_cache(&mut self, card: &Card) {
        self.card_edits += 1;
        std::sync::Arc::make_mut(&mut self.cards_by_id).insert(card.id, card.clone());
        let sorted = std::sync::Arc::make_mut(&mut self.cards_sorted);
        if let Some(slot) = sorted.iter_mut().find(|c| c.id == card.id) {
            *slot = card.clone();
        }
    }

    /// A move from the UI (no lease epoch): the cache changes now and the write is queued on moe-io, in order with
    /// every other write. Returns the card before and after. A move that carries an epoch is a fenced check-and-set
    /// (`move_step` in the shell), never this.
    pub fn move_card_unfenced(&mut self, id: i64, lane: &str, note: Option<&str>) -> Result<(Card, Card), String> {
        let before = self.cached_card(id).ok_or("no such card")?;
        if let Some(pack) = before.pack_id
            && let Some(e) = moe_db::member_move_refusal(&before, self.cached_card(pack).map(|p| p.lane).as_deref())
        {
            return Err(e);
        }
        if let Some(e) = moe_db::draft_refusal(&before, lane) {
            return Err(e);
        }
        let card = before.moved(lane, note, moe_db::now()).map_err(|_| "move refused (bad lane)".to_string())?;
        self.put_card_in_cache(&card);
        let (lane_w, note_w) = (lane.to_string(), note.map(str::to_string));
        crate::store::send("move card", move |db| db.move_card(id, &lane_w, None, note_w.as_deref()).map(|_| ()));
        Ok((before, card))
    }

    /// Decides what follows a move once the card is in its new lane. The archived sessions the card needs again come
    /// back here, before anything is sent (the worker a card sent back to building is among them).
    pub fn plan_card_move(&mut self, before: &Card, card: &Card, note: Option<&str>) -> MovePlan {
        let id = card.id;
        let lane_changed = before.lane != card.lane;
        let persona = persona_step(before, card, note);
        // Read before the unarchive below: it reopens the worker a card sent back needs.
        let worker_alive = before.session_key.as_ref().is_some_and(|k| self.sessions.iter().any(|s| &s.key == k && s.role == "worker" && !s.archived));
        if lane_changed {
            self.auto_unarchive_for_card(id, &card.lane);
        }
        // A person's work is not in a branch of Moe: the gates would only test the project as it is (ADR 0146).
        let run_gates = card.lane == "validating" && before.lane != "validating" && card.person.is_none();
        // The lease ran out while the card sat in validating/ready; back in building, its clock starts again.
        // The coordinator that holds a card (#567) has no lease clock to restart.
        let coordinator_holds = card.session_key.as_ref().is_some_and(|k| self.sessions.iter().any(|s| &s.key == k && s.role == "coordinator"));
        let renew_lease = (card.lane == "building" && lane_changed && card.session_key.is_some() && !coordinator_holds).then_some(card.lease_epoch);
        // Sent back from validating (review or gates) with a note: the worker that owns the branch fixes it.
        let send_back = if matches!(before.lane.as_str(), "validating" | "ready") && card.lane == "building"
            && let Some(n) = note
            && let Some(worker) = card.session_key.as_ref().and_then(|k| self.sessions.iter().find(|s| &s.key == k && s.role == "worker" && !s.running)).map(|s| s.id)
        {
            let message = self.asked_of_maker(card).unwrap_or_else(|| format!("[moe] Your card came back from validation. Fix this, then move it to validating again (epoch {}):\n{}", card.lease_epoch, short(n, 3000)));
            Some(SendBack { worker, message, warm: card.worktree.clone().map(PathBuf::from).zip(card.branch.clone()) })
        } else {
            None
        };
        // A card that left building/validating needs no target: free it (ADR 0036).
        let free_target = if frees_target(&before.lane, &card.lane) { card.worktree.clone().map(PathBuf::from) } else { None };
        let consequences = card.lane == "ready" && before.lane != "ready";
        // Sent back to the inbox: the old worker lost the lease; its agent stops (conversation kept).
        let stop_worker = if moe_db::ends_lease_on_move(&before.lane, &card.lane)
            && let Some(k) = &before.session_key
        {
            self.sessions.iter().find(|s| &s.key == k && s.role == "worker").map(|s| s.id)
        } else {
            None
        };
        let notice = lane_changed.then(|| self.move_notice(before, card, note, worker_alive));
        MovePlan { persona, run_gates, renew_lease, send_back, free_target, consequences, stop_worker, lane_changed, notice }
    }

    /// The line the coordinator hears for a lane change, with the dependents it warns (ADR 0019).
    fn move_notice(&self, before: &Card, card: &Card, note: Option<&str>, worker_alive: bool) -> MoveNotice {
        let id = card.id;
        let mut text = format!("card {} \"{}\" moved {} → {}", card.code(), card.title, before.lane, card.lane);
        if let Some(n) = note {
            text.push_str(&format!(": {}", short(n, 600)));
        }
        // If a card moves back to building, warn any active dependent cards.
        if card.lane == "building" {
            let deps = crate::store::read("card dependents", |db| db.card_dependents(id)).unwrap_or_default();
            let mut affected = vec![];
            for dep_id in deps {
                if let Some(dc) = self.cached_card(dep_id)
                    && matches!(dc.lane.as_str(), "building" | "validating" | "ready")
                {
                    crate::store::log_card("dep note", dep_id, "note", &format!("dependency {} moved back to building", card.code()));
                    affected.push(dc.code());
                }
            }
            if !affected.is_empty() {
                text.push_str(&format!(" (affects dependent cards: {})", affected.join(", ")));
            }
        }
        let urgent = card.urgent && card.lane == "inbox";
        let wake = move_wake(&before.lane, &card.lane, note.is_some(), worker_alive, urgent);
        MoveNotice { text, urgent, wake }
    }

    /// Whether `spawn_worker` may start card `card` now, in the order the refusals always came: lane, disk, WIP,
    /// blockers, a live worker session. `free` is the free bytes of Moe's data volume, when it was read.
    pub fn spawn_refusal(&self, project: &Path, card: &Card, free: Option<u64>) -> Result<(), Refusal> {
        self.spawn_refusal_with(project, card, free, true)
    }

    /// [`Self::spawn_refusal`], optionally without the WIP check (the start queue answers a full house itself, card #737).
    pub fn spawn_refusal_with(&self, project: &Path, card: &Card, free: Option<u64>, check_wip: bool) -> Result<(), Refusal> {
        use moe_proto::Reason;
        let id = card.id;
        if let Some(pack) = card.pack_id.filter(|p| self.cached_card(*p).is_some_and(|k| k.lane != "done")) {
            let (id_code, pack_code) = (card.code(), crate::store::code_of(pack));
            let e = format!("card {id_code} is a member of bundle {pack_code}: members do not run alone. Spawn the bundle ({pack_code}), or take the card out of it with board_bundle first");
            crate::store::log_card("spawn refused", id, "note", &format!("spawn_worker refused: {e}"));
            return Err(Refusal::new(Reason::CardInBundle, e));
        }
        if let Some(e) = moe_db::draft_refusal(card, "building") {
            crate::store::log_card("spawn refused", id, "note", &format!("spawn_worker refused: {e}"));
            return Err(Refusal::new(Reason::CardDraft, e));
        }
        let parts: Vec<String> = self.cards_sorted.iter().filter(|c| c.part_of == Some(id) && c.lane != "done").map(Card::code).collect();
        if !parts.is_empty() {
            return Err(Refusal::new(Reason::CardHasParts, format!("card {} is made of parts, and each of them is what starts: {}", card.code(), parts.join(", "))));
        }
        if let Some(who) = &card.person {
            return Err(Refusal::new(Reason::CardWithPerson, format!("card {} is with @{who}, who took it on GitHub: no worker starts on it until they give it back", card.code())));
        }
        if let Some(e) = spawn_lane_refusal(id, &card.lane) {
            crate::store::log_card("spawn refused", id, "note", &format!("spawn_worker refused: {e}"));
            return Err(Refusal::new(Reason::CardWrongLane, e));
        }
        let min = crate::orchestra::autopilot::min_free_bytes(project);
        if let Some(free) = free.filter(|f| !crate::orchestra::autopilot::disk_ok(*f, min)) {
            tracing::warn!(free, card = id, "spawn_worker refused: low disk");
            return Err(Refusal::new(Reason::DiskLow, format!("low disk: {} GB free, workers need at least {} GB. Free some space first; Autopilot resumes by itself.", free >> 30, min >> 30)));
        }
        let key = project_key(project);
        let wip = self.cards_sorted.iter().filter(|c| c.project == key && c.in_wip()).count() as i64;
        if let Some(e) = wip_refusal(wip, wip_limit(project), gates_running(), gate_slots()).filter(|_| check_wip) {
            return Err(Refusal::new(Reason::LimitReached, e));
        }
        // Card MOE-1175: the limit of the project's machine (the queue answers it when on, like the project's own).
        if check_wip && let Some(e) = MachineLoad::of(&self.cards_sorted, project).refusal() {
            return Err(Refusal::new(Reason::LimitReached, e));
        }
        if let Some(list) = blockers_list(id) {
            return Err(Refusal::new(Reason::CardBlocked, format!("card {} is blocked by {list}; finish dependencies first", card.code())));
        }
        if holds_session(card.session_key.as_deref(), self.sessions.iter().filter(|s| s.role != "coordinator").map(|s| (s.key.as_str(), s.archived))) {
            return Err(Refusal::new(Reason::CardHasWorker, format!("card {} already has a worker session; call stop_session(end) on it first, then spawn again", card.code())));
        }
        Ok(())
    }
}

/// What the personas owe a move (ADR 0046): a bounce from validation or a finished card teaches the card's persona a
/// lesson; a finished card or one back in the inbox frees it.
fn persona_step(before: &Card, card: &Card, note: Option<&str>) -> PersonaStep {
    match pe::outcome_of(&before.lane, &card.lane, note) {
        Some(moe_core::persona::Outcome::Done) => PersonaStep::LearnDone(card.clone()),
        Some(o) => PersonaStep::Learn(o),
        None if moe_db::ends_lease_on_move(&before.lane, &card.lane) => PersonaStep::Release,
        None => PersonaStep::Nothing,
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;
    use moe_acp::AgentKind;
    use crate::session::Session;
    use moe_core::Level;

    fn card(lane: &str) -> Card {
        moe_db::Card { id: 9, title: "t".into(), project: "/tmp/plan-test".into(), lane: lane.into(), ..Default::default() }
    }

    fn worker(key: &str, running: bool) -> Session {
        let mut s = Session::new(1, AgentKind::Claude, PathBuf::from("/tmp"), Level::default());
        s.key = key.into();
        s.role = "worker".into();
        s.card_id = Some(9);
        s.running = running;
        s
    }

    /// #558 (the #494 case at launch): the session's transcript is still the empty placeholder (turns 0, no resume token, no items)
    /// while its brief went out days ago. Only a loaded transcript may say the brief never went out.
    #[test]
    fn launch_resumes_only_a_loaded_worker_whose_brief_truly_never_went_out() {
        let mut h = Host::new();
        let mut waiting = worker("k", false);
        waiting.transcript_loaded = false; // read in the background after launch: items [], turns 0, resume None
        h.sessions = vec![waiting].into();
        assert!(h.unbriefed_workers().is_empty(), "needs_you card, brief delivered, transcript not in yet: not resumed");
        // The transcript lands with the brief and the agent's answers: still not resumed.
        let mut t = moe_core::Transcript::default();
        t.push_user("brief".into(), vec![]);
        t.items.push(moe_core::Item::Agent { text: "done".into(), images: vec![] });
        h.sessions[0].apply_transcript(Ok(t));
        assert!(h.unbriefed_workers().is_empty(), "loaded, agent answered");
        // Truly undelivered: loaded, only the brief Moe wrote (or nothing at all), no turn, no token.
        let mut t = moe_core::Transcript::default();
        t.push_user("brief".into(), vec![]);
        h.sessions[0].t = t;
        assert_eq!(h.unbriefed_workers(), vec![(1, 9)], "brief truly undelivered: still resumed");
        // An unreadable transcript says nothing either.
        h.sessions[0].transcript_unreadable = true;
        assert!(h.unbriefed_workers().is_empty(), "unreadable transcript: not resumed");
    }

    #[test]
    fn validating_runs_the_gates_and_ready_asks_for_the_consequences() {
        let mut h = Host::new();
        let p = h.plan_card_move(&card("building"), &card("validating"), None);
        assert!(p.run_gates && !p.consequences && p.lane_changed);
        let p = h.plan_card_move(&card("validating"), &card("ready"), None);
        assert!(p.consequences && !p.run_gates);
        // The same lane again changes nothing.
        let p = h.plan_card_move(&card("ready"), &card("ready"), None);
        assert_eq!(p, MovePlan { persona: PersonaStep::Nothing, run_gates: false, renew_lease: None, send_back: None, free_target: None, consequences: false, stop_worker: None, lane_changed: false, notice: None });
    }

    #[test]
    fn a_bounce_with_a_note_goes_to_the_idle_worker_that_owns_the_branch() {
        let mut h = Host::new();
        h.sessions = vec![worker("k", false)].into();
        let (before, mut after) = (card("validating"), card("building"));
        after.session_key = Some("k".into());
        after.lease_epoch = 4;
        after.worktree = Some("/tmp/wt".into());
        after.branch = Some("moe/card-9".into());
        let p = h.plan_card_move(&before, &after, Some("fix it"));
        let back = p.send_back.expect("sent back");
        assert_eq!((back.worker, back.warm), (1, Some((PathBuf::from("/tmp/wt"), "moe/card-9".to_string()))));
        assert!(back.message.contains("epoch 4") && back.message.contains("fix it"));
        assert_eq!(p.renew_lease, Some(4), "its lease clock starts again");
        // A running worker is not interrupted, and a move without a note sends nothing.
        h.sessions[0].running = true;
        assert!(h.plan_card_move(&before, &after, Some("fix it")).send_back.is_none());
        h.sessions[0].running = false;
        assert!(h.plan_card_move(&before, &after, None).send_back.is_none());
    }

    /// Card #495: every way out of the work lanes, planned by the host and run on fake worktrees in a temp dir, loses
    /// the target and keeps the worktree; a build alive in it keeps the target.
    #[test]
    fn every_exit_path_cleans_the_target_and_a_live_build_keeps_it() {
        use crate::orchestra::{Cleaned, clean_target_with};
        let mut h = Host::new();
        let root = crate::settings::data_dir().join("worktrees").join(format!("moe-test-exit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let fake = |n: &str| {
            let wt = root.join(n);
            std::fs::create_dir_all(wt.join("target/debug")).unwrap();
            std::fs::write(wt.join("Cargo.toml"), "").unwrap();
            std::fs::write(wt.join("target/debug/x"), "xx").unwrap();
            wt
        };
        let paths = [("building", "ready"), ("validating", "ready"), ("validating", "done"), ("needs_you", "done"), ("ready", "done"), ("building", "done"), ("building", "inbox"), ("validating", "inbox"), ("needs_you", "inbox"), ("building", "wontdo"), ("needs_you", "wontdo"), ("done", "wontdo")];
        for (i, (from, to)) in paths.into_iter().enumerate() {
            let wt = fake(&format!("card-{i}"));
            let (before, mut after) = (card(from), card(to));
            after.worktree = Some(wt.display().to_string());
            let plan = h.plan_card_move(&before, &after, None);
            let dir = plan.free_target.unwrap_or_else(|| panic!("{from} -> {to} must free the target"));
            assert_eq!(clean_target_with(&dir, &|_| true), Cleaned::Live, "{from} -> {to}: a live build is never cleaned");
            assert!(wt.join("target/debug/x").exists());
            assert_eq!(clean_target_with(&dir, &|_| false), Cleaned::Removed(2), "{from} -> {to}");
            assert!(!wt.join("target").exists() && wt.join("Cargo.toml").exists(), "{from} -> {to}: the worktree stays, without its target");
        }
        // the lanes that still need the target do not free it
        for (from, to) in [("building", "validating"), ("validating", "building"), ("building", "needs_you"), ("ready", "building")] {
            let mut after = card(to);
            after.worktree = Some("/tmp/wt".into());
            assert_eq!(h.plan_card_move(&card(from), &after, None).free_target, None, "{from} -> {to}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn back_to_the_inbox_stops_the_old_worker_and_frees_the_target() {
        let mut h = Host::new();
        h.sessions = vec![worker("k", true)].into();
        let mut before = card("building");
        before.session_key = Some("k".into());
        let mut after = card("inbox");
        after.worktree = Some("/tmp/wt".into());
        let p = h.plan_card_move(&before, &after, None);
        assert_eq!((p.stop_worker, p.free_target), (Some(1), Some(PathBuf::from("/tmp/wt"))));
        assert!(p.notice.is_some());
    }

    /// Card #711, through the real gate queue: two gates hold their slots and one worker is building; the spawn is accepted.
    #[test]
    fn a_spawn_is_accepted_with_two_gates_running_and_one_worker() {
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
        use std::sync::Arc;
        let _q = crate::orchestra::queue_test_lock();
        let (release, held) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicUsize::new(0)));
        let gates: Vec<_> = (0..2)
            .map(|_| {
                let (release, held) = (release.clone(), held.clone());
                crate::orchestra::run_in_gate_slot(|| {}, move || {
                    held.fetch_add(1, SeqCst);
                    let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
                    while !release.load(SeqCst) && std::time::Instant::now() < until {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                    }
                })
            })
            .collect();
        while held.load(SeqCst) < 2 {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(gates_running(), 2);
        let project = Path::new("/tmp/card-711-actor");
        let mut worker_card = card("building");
        worker_card.project = project_key(project);
        worker_card.id = 1;
        worker_card.session_key = Some("w1".into());
        worker_card.lease_until = Some(1);
        let mut h = Host::new();
        h.cards_sorted = std::sync::Arc::new(vec![worker_card]);
        assert_eq!(h.cards_sorted.iter().filter(|c| c.in_wip()).count(), 1, "one worker building");
        let mut next = card("inbox");
        next.id = 2;
        let res = h.spawn_refusal(project, &next, None);
        release.store(true, SeqCst);
        for g in gates {
            futures::executor::block_on(g).unwrap();
        }
        assert_eq!(res, Ok(()), "gates hold gate slots, not worker slots");
    }

    #[test]
    fn a_spawn_is_refused_in_a_lane_that_has_a_worker_or_a_live_session() {
        let h = Host::new();
        let p = Path::new("/tmp/plan-test");
        assert!(h.spawn_refusal(p, &card("ready"), None).unwrap_err().contains("only starts cards in inbox"));
        let mut c = card("inbox");
        c.session_key = Some("k".into());
        let mut h = Host::new();
        h.sessions = vec![worker("k", false)].into();
        assert!(h.spawn_refusal(p, &c, None).unwrap_err().contains("already has a worker session"));
        h.sessions[0].archived = true;
        assert!(h.spawn_refusal(p, &c, None).is_ok());
    }

    #[test]
    fn the_ui_move_changes_the_cache_in_place_and_refuses_a_bad_lane() {
        let mut h = Host::new();
        let c = card("inbox");
        h.put_card_in_cache(&c);
        std::sync::Arc::make_mut(&mut h.cards_sorted).push(c.clone());
        let edits = h.card_edits;
        let (before, after) = h.move_card_unfenced(9, "building", Some("go")).expect("moved");
        assert_eq!((before.lane.as_str(), after.lane.as_str()), ("inbox", "building"));
        assert_eq!(h.cards_by_id[&9].lane, "building");
        assert_eq!(h.cards_sorted[0].lane, "building");
        assert!(h.card_edits > edits);
        assert!(h.move_card_unfenced(9, "nowhere", None).is_err());
        assert!(h.move_card_unfenced(404, "building", None).is_err());
    }
}
