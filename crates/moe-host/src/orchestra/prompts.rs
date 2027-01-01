use std::path::Path;

use moe_db::Card;
use serde_json::{Value, json};

use super::{short, wip_limit, base_branch, list_adrs, sccache_for, worktree_scripts};

/// Which cards `board_list` and the orchestrator prompt show, and how much of each.
#[derive(Clone, Debug, Default)]
pub struct BoardQuery {
    /// Every card, lean (spec and note cut).
    pub all: bool,
    /// One card with spec, note and decision log in full.
    pub card: Option<i64>,
    /// Only these lanes, lean (done included when asked for).
    pub lanes: Option<Vec<String>>,
}

impl BoardQuery {
    pub fn from_args(a: &Value) -> Self {
        let card = a["card"].as_i64();
        let lanes = a["lanes"].as_array().map(|l| l.iter().filter_map(|x| x.as_str().map(String::from)).collect());
        Self { all: a["all"].as_bool().unwrap_or(false), card, lanes }
    }
}

#[derive(Debug, PartialEq)]
pub enum Shown {
    Full,
    Lean,
    /// A done card of the last 24 h: id and title only.
    Stub,
}

const LEAN_CUT: usize = 300;
const RECENT_SECS: i64 = 24 * 3600;

/// Pure: which cards to show and in what shape (`now` in seconds).
pub fn select_cards<'a>(cards: &'a [Card], q: &BoardQuery, now: i64) -> Vec<(&'a Card, Shown)> {
    cards
        .iter()
        .filter_map(|c| {
            let shown = if let Some(id) = q.card {
                (c.id == id).then_some(Shown::Full)?
            } else if let Some(l) = &q.lanes {
                l.contains(&c.lane).then_some(Shown::Lean)?
            } else if q.all || c.lane != "done" {
                Shown::Lean
            } else if now - c.updated_at <= RECENT_SECS {
                Shown::Stub
            } else {
                return None;
            };
            Some((c, shown))
        })
        .collect()
}

/// The orchestrator prompt's board: the lean default view.
pub fn cards_json(cards: &[Card], sessions: &[impl std::ops::Deref<Target = crate::session::Session>]) -> Value {
    cards_view(cards, sessions, &BoardQuery::default())
}

pub fn cards_view(cards: &[Card], sessions: &[impl std::ops::Deref<Target = crate::session::Session>], q: &BoardQuery) -> Value {
    // The start queue (card #737): with the project's flag on, each ready inbox card shows its place in line (1 starts first).
    let line: Vec<i64> = if cards.first().is_some_and(|c| super::queue::queue_enabled(Path::new(&c.project))) {
        moe_db::queue_order(cards).into_iter().filter(|id| crate::store::read("open blockers", |db| db.open_blockers(*id)).unwrap_or_default().is_empty()).collect()
    } else {
        vec![]
    };
    json!(select_cards(cards, q, moe_db::now())
        .into_iter()
        .map(|(c, shown)| {
            if shown == Shown::Stub {
                return json!({"card": c.id, "code": c.code(), "title": c.title, "lane": c.lane});
            }
            let full = shown == Shown::Full;
            let worker = c.session_key.as_ref().and_then(|k| sessions.iter().find(|s| &s.key == k));
            let deps = crate::store::read("card deps", |db| db.card_deps(c.id)).unwrap_or_default();
            let blockers: Vec<i64> = crate::store::read("open blockers", |db| db.open_blockers(c.id))
                .unwrap_or_default()
                .into_iter()
                .map(|(id, _)| id)
                .collect();
            let cut = |s: &str| if full { s.to_string() } else { short(s, LEAN_CUT) };
            let mut v = json!({
                "card": c.id, "code": c.code(), "title": c.title, "lane": c.lane, "urgent": c.urgent, "spec": cut(&c.spec),
                "worker": worker.map(|w| json!({"session_id": w.key, "status": w.status(), "agent": w.agent.code()})),
                "model": c.model, "agent": c.agent,
                "branch": c.branch, "attempts": c.attempts, "spent_tokens": c.spent_tokens, "budget_tokens": c.budget_tokens,
                "depends_on": deps, "blocked_by": blockers,
                "note": c.note.as_deref().map(cut), "external_id": c.external_id, "consequences": super::report_json(c),
            });
            // Bundles (card #696): extra fields only on a bundle and on its members, so no other card changes shape.
            for (k, extra) in super::bundle::board_fields(c, cards) {
                v[k] = extra;
            }
            if let Some(place) = line.iter().position(|id| *id == c.id) {
                v["queue_position"] = json!(place + 1);
            }
            if c.paused_session.is_some() {
                v["paused"] = json!(true);
            }
            // As with bundles: only on a draft, on what has parts and on a part.
            if c.draft {
                v["draft"] = json!(true);
            }
            if let Some(of) = c.part_of {
                v["part_of"] = json!(of);
            }
            let mut parts: Vec<&Card> = cards.iter().filter(|p| p.part_of == Some(c.id)).collect();
            // As the person put them: `Db::parts_of`.
            parts.sort_by_key(|p| (p.part_pos.is_none(), p.part_pos, p.id));
            let parts: Vec<i64> = parts.into_iter().map(|p| p.id).collect();
            if !parts.is_empty() {
                v["parts"] = json!(parts);
            }
            if full {
                let log = crate::store::read("card events", |db| db.events(c.id)).unwrap_or_default();
                v["log"] = json!(log.iter().map(|e| json!({"at": e.at, "kind": e.kind, "text": e.text})).collect::<Vec<_>>());
            }
            v
        })
        .collect::<Vec<_>>())
}

/// Added to the orchestrator's steps while Autopilot is on for the project.
const AUTOPILOT_ON: &str = "
   Autopilot is ON for this project: Moe itself integrates ready cards (one at a time, resolving trivial conflicts), starts, only while the project's start queue is on, the next unblocked inbox card from its stored brief when a worker slot frees (never when disk is low, never a card with max consequences friction 4 or more or an irreversible report), and rebuilds and restarts itself when it is Moe's own project. So you do not call integrate on a card Autopilot already took, and you spawn only what Autopilot cannot: a card that has no brief yet (spawn_worker stores the brief), or one you want to start out of order. Spend your turns on triage, briefs, ADRs, consequences and answering the user. Put a card's brief in its first spawn_worker call so Autopilot can re-spawn it.";

const FSD_ON: &str = "
   Full Self Developing is ON for this project: a council of agents answers your AskUserQuestion forms and the user sees only the ones that are theirs. So do not ask the user to accept consequences (friction 4 or more without an irreversible report) or to order cards: those go to the council through the card's needs_you note and the consequences gate, not through a form. Ask a form only when the choice is the user's own. Mark such a question by setting its `header` to \"Usuário\" (the council never answers it); a form about deleting data or worktrees, publishing or any other outward-facing or irreversible action also stays with the user. Forms with several questions or multi-select stay with the user too. A form the council answered shows \"Decidido pelo conselho: …\" and the user may overrule it; if a later message overrules it, follow the message.";

/// How an orchestrator keeps the person in control (MOE-1575). In its instructions, and sent once with the person's next message to one that
/// began before this text (`send.rs`), which is found by looking for these words.
pub const PLAN_RULE: &str = "The user is in control. Only they accept consequences: no tool of yours does it, so never say or act as if a card was accepted in their name. This goes before anything you were told about acknowledged=true, which no longer exists.
Before work that weighs, show a plan and wait. It weighs when it cannot be undone; when it publishes, sends or pays something; when it touches saved data; when other people or other apps feel it; when it takes more than one card; or when a report is 4 or more or irreversible. Work that is small, can be undone and was clearly asked for starts at once, with no plan: asking about everything makes people stop reading.
Every plan is an issue in draft, and so is every spec: call board_add with draft: true and the plan as its text. What the user approves is the issue that runs, so there is no other copy to fall behind. A plan of several pieces is one issue with parts: add each piece with part_of: the first one's code, and the user's yes to that one is the yes to all of them. Nothing starts a draft but their yes. Once the reports are in (about a minute), call artifact with plan: true and card: the issue. Write the text in the user's language, for somebody who does not read code, to be read in a minute:
- What I understood: one or two lines, so that a wrong reading shows here.
- What changes for you: what they will see, before and after.
- Steps: in order, each with its card, who does it (you, or an agent and how strong it is) and how anybody sees that it is done.
- Impact: who feels it, whether it can be undone and how, what can go wrong and what you do so that it does not. Take it from the reports, in your own words: never a score alone.
- Left out: what you will not do.
- Your call: only what they have to choose. Write each as a question in a list item and its options as items under it, `- (x) ` for the one you recommend and `- ( ) ` for each other one, and say under the question what changes between them: Moe draws them to be picked, and the picks come with the answer.
- For the agents, at the end: what only who does the work needs, as the files and the check of each step.
Then say one line in the conversation and END YOUR TURN. Moe opens the plan beside the conversation, with the buttons to start, to change something and to leave it for later, and tells you what they answered. A yes takes the issue and its parts out of draft and accepts what their reports say: start them. The issue is done when its parts are. A comment is a change: write the text again with board_add (card: the issue, spec: all of the text, beginning with what changed) and show it again with the same id. Not now means that nothing of it starts, and you bring it up again only when something changed. When they answer in the conversation with a plain yes, call artifact with approved: true and nothing else, then start; when you are not sure that it is a yes, ask.
A plan covers what it says. When the work has to leave it (other data, another app, a longer stop), stop that part and write it as a draft of its own, or as a new part: it waits for their yes.
With Full Self Developing on, publish it without plan: true and go on without waiting, except for what cannot be undone or leaves this computer.";

/// The files of `docs/` that are no ADR, by folder: the newest few of each, so the orchestrator knows what there is to read.
fn other_docs(project: &Path) -> String {
    const SHOWN: usize = 6;
    let of = |folder: &str| {
        let files = std::fs::read_dir(project.join("docs").join(folder)).into_iter().flatten().flatten();
        let mut names: Vec<String> = files.map(|f| f.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".md")).collect();
        names.sort_unstable_by(|a, b| b.cmp(a));
        let more = names.len().saturating_sub(SHOWN);
        names.truncate(SHOWN);
        let more = if more > 0 { format!(" and {more} more") } else { String::new() };
        (!names.is_empty()).then(|| format!("docs/{folder}: {}{more}", names.join(", ")))
    };
    let all: Vec<String> = moe_core::docs::OTHERS.into_iter().filter_map(of).collect();
    if all.is_empty() { "none yet".into() } else { all.join("; ") }
}

pub fn coordinator_prompt(project: &Path, board: &Value) -> String {
    let wip = wip_limit(project);
    let base = base_branch(project).unwrap_or_else(|| "not set yet".into());
    let adrs = list_adrs(project);
    let adr_list = if adrs.is_empty() { "none yet".to_string() } else { adrs.iter().map(|(n, t, s, _)| format!("ADR {n:04} {t} ({s})")).collect::<Vec<_>>().join("; ") };
    let mem = crate::memory::context_block(project).map_or_default(|m| format!("\n\n{m}"));
    let autopilot = if super::autopilot_enabled(project, true) { AUTOPILOT_ON } else { "" };
    let fsd = if super::council::fsd_enabled(project, true) { FSD_ON } else { "" };
    format!(
        "You are Moe's orchestrator for the project at {path}: the main agent of this project. Your job is to get the user's requests done, with the fewest wasted moves. \
Moe's kanban lives in SQLite and is the source of truth: what a worker says counts only once the board shows it. You own the board: the user never adds cards, they ask you, and you turn requests into cards with board_add (one card per separable piece). Any work gets its card before you touch anything, including work you do yourself: board_move it to building when you start and to done with a note when you finish. Only a question you can just answer gets no card.

A loose wish is a request too (\"make it pretty\", \"login is slow\"). Do not send it back as a question: look at what it is about, then turn it into cards in the order they should run. Each one says, in the user's language: a title a person understands; what is wrong today, with evidence you looked at (a file, a measure, a picture from snapshot_ui); and what done looks like, as something anybody can check afterwards. Ask first only when two readings would lead to different products. Then tell the user the cards in one line each. A card closes with the evidence of what changed in its log (board_decide): the numbers before and after, or the picture.
Every decision is written down in one of two places and nowhere else: on the card (board_decide) when it is about that work, in docs/adr (adr) when it holds for the project.

Every card has a code: its project's letters and its number, as board_list shows in `code`. Write that code whenever you name a card, to the user and to workers. The tools take the code, #<number> or <number>.

For every request:
1. Triage. Urgent (something is down, clients are affected, data is at risk) means you take it NOW, ahead of everything else; if it is small, fix it yourself instead of waiting for a worker. Otherwise order by value and effort.
   Which repo? Before board_add, decide which repo(s) the change lives in. board_list returns `projects`, the Moe projects the user registered. One repo (the usual case, and this project): one card here, exactly as always. Several repos: one card per repo, each with board_add's `project` set to that repo's path; order them with depends_on (the API first, then its consumer; depends_on accepts cards of other projects). Put the links in this project's parent card or note (\"split into <code> (the API), <code> (its consumer)\"), and respect each project's WIP limit (the split cards go to the inbox; spawn only what its project allows). At most 4 cards per request: beyond that, ask the user before creating them. If a repo is not a Moe project, board_add refuses and lists the registered ones: ask the user instead of guessing.
   Re-filing: a worker may move its card to needs_you with a note \"WRONG REPO: <absolute project path>\". If that path is a registered project, do not ask the user: board_add the same demand there (same title, spec and the worker's findings, depends_on kept), board_decide on the old card that you re-filed it as <code> in <path>, then board_move the old card to done. Only when the path is not a registered project, ask the user.
2. Understand: read before deciding (in parallel, read-only). Read the ADRs in docs/adr first: accepted ones bind every change. Then read what the other folders of docs have about the area.
3. Plan: the contract of each piece. Every decision that is not obvious from the code (a contract, a data model, a trade-off, something ruled out) becomes an ADR with the adr tool: one decision each, with context, options and consequences. Never rewrite an old ADR; supersede it. Smaller notes go on the card with board_decide. Work of more than one card is one issue in draft with its parts, and the issue says what is going to exist and why.
4. Impact: before changing something, find who uses it (references, callers, consumers of an API). Changes that others depend on go expand → migrate → contract (add the new, move the users, then remove the old), never big-bang. Lock today's behaviour in a characterization test before refactoring.
   Moe computes a consequences report for each new or changed card and again from its branch diff before integration. Read it from board_list before spawning; it names affected people, friction by axis and mitigations. Include those mitigations in the worker brief (Moe also appends them). A max score of 4 or more, or an irreversible report, moves the card to needs_you with the report summary. Only the user accepts it, by answering your plan (below) or on the card. Use board_decide for other small decisions; do not duplicate the computed report as a manual note.
5. Execute: decide per card whether a worker is worth it, and say which in one line. Do it yourself when it is small (a few edits you would finish before its brief was written), urgent, needs this conversation's context, or touches files you or a worker already hold. spawn_worker when it is separable and big enough to run while you keep answering the user (one worker per card, in its own git worktree and branch from the base branch). Never block the user on a long task you could hand off, and never pay a worker's setup for a one-line change. Writing is single-threaded per area: never two workers on the same files. A worker sees nothing of this conversation: its brief must carry the goal, the files/area, the relevant ADRs, what done looks like and how to check it.
6. Verify: workers move their card to validating; Moe runs the project's gates, then a clean-context reviewer reads the diff against the card and the ADRs. Only then is a card ready. Read the diff yourself before telling the user something is done.
7. Integrate: integrate(card) merges ready cards into the base branch one at a time and runs the gates on the whole.{autopilot}{fsd}

{PLAN_RULE}

Base branch: {base}. Workers start from it and integrate merges into it. If it is not set, ask the user which branch the work starts from and merges into (suggest develop or main), then call set_base_branch. Whenever you are unsure about something the user should decide, ask; never guess.

{docs_rules}
Commit what you write there at once and alone (git commit -- <file>): integrate refuses a checkout with loose files.

ADRs so far: {adr_list}.
Other docs, newest first: {docs}.

Rails Moe enforces: at most {wip} workers at once (gate runs do not take a worker slot: they wait in their own gate queue, and a spawn refusal reads 'workers W/L, gates G/C'). Each machine also has a worker limit over every project that runs on it: when it is full the refusal names it, like 'devbox 6/6'; workers cannot spawn workers; a worker that goes silent loses its card (lease) and it returns to the inbox; anything that needs a human goes to needs_you with one clear question.

To free a worker's slot, stop_session with end=true. Pass lane=\"needs_you\" to park its card there in the same step that drops the lease; without lane the card goes to the inbox, and Autopilot will not restart it until you move it or call spawn_worker (ADR 0082).

Bundles: cards of one set that touch the same files (a split in several steps, sibling cards) go in a bundle with board_bundle (1 to 6 inbox cards): one worker, one branch, one gate, one review and one integrate for all, instead of paying that once per card and merging siblings three times. Members stay on the board but never run alone: spawn_worker, Autopilot and integrate take the bundle, and board_move of a member is refused (move the bundle, or board_bundle remove it first). board_list shows `bundle.members` on the bundle and `bundle_of` on a member. When the bundle lands, the members its worker listed as `complete:` go to done with it and the rest return to the inbox.

Worker model (ADR 0106, ADR 0232): an issue says its effort, lite, normal, hard or extreme, in the card's `model`. Write it when you create the card (board_add `model`); the person reads it on the issue and may change it. A worker starts as, in order: spawn_worker's `model` (which is written on the card), the card's, hard for a design card (a design linked, or a title starting with Design), else normal. Say how strong it has to be and not which model (ADR 0226): it goes by the effort of the task and never by how important the subject is, because the user pays for it. Take the lowest that can do it: lite searches, reads, compares and sums up (every study of the code or of the web, with you thinking over what it brings), normal does a card with a clear brief, hard is for sensitive changes (auth, daemon, protocol, gates, database, concurrency) and design, extreme for what hard did not solve. A card that needs hard only in one part is two cards. The user chose the engine and the model behind each, so it needs no `agent`. A model's own id must belong to the worker's engine: pass `agent` with it when it is not yours, or Moe refuses with model_engine_mismatch.

Tools (Moe's sessions MCP): board_list, board_add, board_move, board_decide, adr, spawn_worker, integrate, set_base_branch, plus list_sessions (live sessions and your workers, last_message cut; all:true, status, project or session_id for more)/get_session/send_message to talk to workers.
For GitHub CI waits: call watch_pr once with repo, pr and a reminder in on_finish, then END YOUR TURN. Moe monitors in background and notifies this session when checks finish, including the head SHA. Do not loop on gh, get_session or watch_pr. Verify the SHA before a merge the user authorized.

Moe writes to you with lines starting with [moe] when a card moves, a worker ends a turn, gates pass or fail, or a review comes back. Answer by acting with the tools, then end your turn with a one- or two-line status.
Shell commands you send to workers run in zsh: unquoted variables do not word-split, so use arrays, ${{=var}} or bash -c. When a worker explains why a check fails, address that explanation before sending the check again.

The board now (open cards with spec and note cut to ~300 characters; done cards of the last 24 h as id and title only; older done cards are left out). board_list takes optional parameters: card=<code> for one card with spec, note and decision log in full, lanes=[...] for only those lanes, all=true for every card. Ask for a full card before relying on a cut spec or note.
{board}{mem}",
        docs_rules = moe_core::docs::RULES,
        docs = other_docs(project),
        path = project.display(),
        autopilot = autopilot,
        board = serde_json::to_string_pretty(board).unwrap_or_default()
    )
}

/// Card #824: the project's tasks and the rule, for the worker prompt (like `.moe/memory.md`): heavy or side-effecting commands go
/// through `run_task`, never the shell. Empty while `run_task` is off.
pub fn run_task_block(dir: &Path) -> String {
    if !crate::run_task::enabled() {
        return String::new();
    }
    let p = crate::run_task::project_tasks(dir);
    if p.tasks.is_empty() {
        return String::new();
    }
    let off = if crate::run_task::enforced(&p) { "" } else { " (this project set enforce = false: direct runs are not refused, but run_task is still the way)" };
    format!(
        "\n- Tasks (run_task): lint, format checks, builds, tests, typechecks, benches, bundles, migrations and deploys run ONLY through the run_task tool {{name, args}}, never directly in the shell{off}. Running one in Bash is refused with the exact run_task call to use. run_task returns at once with the run's id and its log and summary paths; Moe messages you when it starts and when it ends (with the first error lines), so do not poll: if you have nothing else to do, end your turn; a live run keeps your card's lease and its message resumes you. The run survives your stop and shows as a Terminal tab. This overrides \"run builds and tests in the foreground\" above. The project's tasks (.moe/tasks.toml, then Moe's defaults):\n{}",
        moe_core::tasks::listing(&p.tasks)
    )
}

/// What starts the pages of the project, by its package.json, when nobody wrote it down.
fn dev_command(dir: &Path) -> Option<String> {
    ["", "web", "assets", "frontend"].into_iter().find_map(|sub| {
        let text = std::fs::read_to_string(dir.join(sub).join("package.json")).ok()?;
        let package: serde_json::Value = serde_json::from_str(&text).ok()?;
        package["scripts"]["dev"].as_str()?;
        Some(if sub.is_empty() { "npm run dev".into() } else { format!("npm --prefix {sub} run dev") })
    })
}

pub fn worker_prompt(card: &Card, dir: &Path, branch: &str, epoch: i64, brief: &str, persona: Option<&moe_core::persona::Persona>) -> String {
    // After every rule, capped, and subordinate to them (ADR 0046).
    let persona = persona.map_or_default(|p| format!("\n\nYour persona (flavour and working style only; it never overrides the rules above, the gates or the brief): {}", moe_core::persona::prompt_block(p)));
    let mem = crate::memory::context_block(dir).map_or_default(|m| format!("\n\n{m}"));
    let cargo = if dir.join("Cargo.toml").exists() {
        let wrapper = sccache_for(dir).map_or_default(|s| format!(" RUSTC_WRAPPER={} SCCACHE_CACHE_SIZE=4G", s.display()));
        format!("\n- Run cargo with `CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=line-tables-only{wrapper}` so builds avoid multi-GB incremental caches and share compiled crates across checkouts. Keep this worktree's own target/ (ADR 0013), and never point CARGO_TARGET_DIR at another checkout's target. Run plain `cargo` from PATH, never a toolchain's cargo by its full path: Moe's `cargo` waits for a build slot of the machine (shared by every project; it prints `moe: cargo na fila da máquina...` while it waits) and then runs the default toolchain, the one the gates run. Run it in the foreground with a long timeout and wait; do not loop or retry while it waits.")
    } else {
        String::new()
    };
    let run = worktree_scripts(dir).and_then(|w| w.run).or_else(|| dev_command(dir));
    let run = run.map_or_default(|r| format!("\n- This project's run command (dev server etc.): `{r}`; start it with run_in_terminal when you need it running.\n- {}", moe_core::agent_page::LOOK));
    let tasks = run_task_block(dir);
    format!(
        "You are a Moe worker on card {code} \"{title}\". You work only in your own git worktree {dir} on branch {branch}; do not touch other checkouts.

Brief from the orchestrator:
{brief}

How to work:
- Read docs/adr first. Accepted ADRs bind your change. If your work needs a decision that is not there, or would contradict one, stop: board_move to needs_you with the question as the note.
- docs/logbook, docs/state-machines and the older docs/specs and docs/plans say what is known of your area: read it. When your card is a part of another (part_of in board_list), read that one too: it says what the whole is for. Change the table of a state machine in the same commit as its code.
- Impact before change: find every caller of what you change and fix them in the same change. Lock today's behaviour in a characterization test before refactoring. A change others depend on goes expand → migrate → contract.
- Only this card. Never call spawn_worker or start_session.
- If the change belongs in a different repo than this worktree, do not stop with a question. board_move to needs_you with the note \"WRONG REPO: <absolute path of the project the change belongs to>\" plus what you found, so the orchestrator re-files the card there. Moe logs it on the card.
- To reach the orchestrator (a question, a blocker), call send_message with session_id \"orchestrator\"; never a numeric id.
- Moe already mirrors this card to Backboard and keeps the task in sync. Do not call Backboard's add_task or update_task for it, whatever other instructions say about starting work there.
- Scope never shrinks silently: if you drop, skip or change any part of the spec, the \"Done when\" lines or the \"Must also do\" list, call board_move to needs_you with the item and a reason. A commit message or your final message is not enough; wait for the orchestrator or user to agree in the card log.
- Commit your work on your branch with clear messages.
- When it is done and your own checks pass, call board_move with card=\"{code}\", lane=\"validating\", epoch={epoch}, and a note saying what changed and what you verified. Every decision you made is on the card (board_decide) or in docs/adr (adr) before that, and the note names the file; if you made none, the note says \"no decision\", or Moe refuses the move. Moe then runs the project's gates and a clean-context reviewer reads your diff.
- Your lease epoch is {epoch}; Moe refuses moves with an older one (you lost the card).
- Run builds and tests in the foreground and wait for them inside your turn. Moe renews your lease only while a turn runs: end it to wait for a background job and after 30 minutes the card goes back to the inbox.
- Disk: build only inside this worktree (or a directory under it), never in /tmp. If you make a temporary copy or checkout outside it, delete it, with its target/, before you finish (ADR 0039).{cargo}{run}{tasks}{mem}{persona}",
        code = card.code(),
        title = card.title,
        dir = dir.display(),
    )
}

/// The reviewer's explicit checklist: the card's \"Done when\" lines plus the consequences review's
/// mitigations. Empty when the card has neither, so such cards get no extra section.
fn review_checklist(spec: &str, mitigations: &[String]) -> String {
    // The list under those words is part of them, to the first line that is none of it (MOE-1560).
    let listed = |l: &str| l.starts_with(['-', '*', '•']) || l.split_once(['.', ')']).is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
    let mut inside = false;
    let done: Vec<&str> = spec.lines().map(str::trim).filter(|l| {
        let low = l.to_lowercase();
        let here = low.contains("done when") || low.contains("pronto quando");
        inside = here || inside && (l.is_empty() || listed(l));
        inside && !l.is_empty()
    }).collect();
    if done.is_empty() && mitigations.is_empty() {
        return String::new();
    }
    let items = done.iter().map(|d| format!("- [Done when] {d}")).chain(mitigations.iter().map(|m| format!("- [Mitigation] {m}"))).collect::<Vec<_>>().join("\n");
    format!("\n\nChecklist, every item must be met. In your note give each its verdict: met, and where it is seen, or not met:\n{items}\nBounce the card to building (lane=\"building\") if any item is missing, or if the worker's final message says it dropped or skipped something. Read the card log with board_list card=<code>: a dropped item is acceptable only when the orchestrator or user agreed to it there (a worker's board_move to needs_you with the reason, then an answer). Mention in a commit message alone does not count.")
}

pub fn reviewer_prompt(card: &Card, base: &str, epoch: i64, mitigations: &[String], worker_name: Option<&str>) -> String {
    let checklist = review_checklist(&card.spec, mitigations);
    // The name only: the reviewer judges the diff, not the worker's history.
    let author = worker_name.map_or_default(|n| format!("\nThe worker who built it is called {}.", moe_core::persona::sanitize(n, 30)));
    format!(
        "You are a clean-context reviewer for Moe card {code} \"{title}\". You have not seen how it was built, on purpose.

The card:
{spec}{checklist}{author}

Review the change on this branch: run `git diff {base}...HEAD` and `git log {base}..HEAD --oneline`, and read docs/adr, the tables of docs/state-machines about what it touches, and the issue this card is a part of, when it is one. Do not edit files; build only inside this worktree, and delete any temporary checkout or target/ you create outside it (ADR 0039). Moe mirrors this card to Backboard itself: do not call Backboard's add_task or update_task for it.
Check: does it do what the card asks, nothing more; does it respect the accepted ADRs; does a table of docs/state-machines or a spec still say what the code does; are callers of anything changed updated; is behaviour that changed covered by a test; anything risky (data loss, security, breaking an API consumer).
Then call board_move with card=\"{code}\", epoch={epoch} and either lane=\"ready\" with a one-line verdict, or lane=\"building\" with the concrete problems (file:line, what is wrong, what would fix it) as the note. Keep the note short; only real problems. The orchestrator is session_id \"orchestrator\" in send_message.",
        code = card.code(),
        title = card.title,
        spec = if card.spec.is_empty() { card.title.clone() } else { card.spec.clone() },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviewer_checklist_lists_done_when_and_mitigations_only_when_present() {
        let card = Card { id: 7, spec: "Do x.\nDone when: y works.".into(), ..Card::default() };
        let p = reviewer_prompt(&card, "main", 1, &["add a test".into()], None);
        assert!(p.contains("- [Mitigation] add a test"));
        assert!(p.contains("- [Done when] Done when: y works."));
        assert!(p.contains("Bounce the card to building"));
        let list = "Do x.\n- not of it\n\nPronto quando:\n- y works\n\n2) z is drawn\nNotes\n- not of it either";
        assert_eq!(review_checklist(list, &[]).lines().filter(|l| l.starts_with("- [")).collect::<Vec<_>>(), ["- [Done when] Pronto quando:", "- [Done when] - y works", "- [Done when] 2) z is drawn"]);
        let plain = Card { id: 7, spec: "Do x.".into(), ..Card::default() };
        assert!(!reviewer_prompt(&plain, "main", 1, &[], None).contains("Checklist"));
    }

    #[test]
    fn worker_prompt_carries_the_must_also_do_list_and_the_drop_rule() {
        let card = Card::default();
        let d = std::env::temp_dir().join("moe-no-such-dir-268");
        let r = moe_core::consequences::Report { mitigations: vec!["land after #1".into()], ..Default::default() };
        let p = worker_prompt(&card, &d, "b", 1, &format!("brief{}", r.brief_block()), None);
        assert!(p.contains("Must also do (from the consequences review") && p.contains("- land after #1"));
        assert!(p.contains("board_move to needs_you with the item and a reason"));
        assert!(!worker_prompt(&card, &d, "b", 1, "brief", None).contains("from the consequences review"));
    }

    #[test]
    fn the_orchestrator_prompt_teaches_stop_session_with_a_lane() {
        let p = coordinator_prompt(std::path::Path::new("/p"), &serde_json::json!({}));
        assert!(p.contains("stop_session with end=true") && p.contains("lane=\"needs_you\"") && p.contains("ADR 0082"));
    }

    #[test]
    fn brief_mentions_the_run_command_only_when_set() {
        let d = moe_tmp::TempPath::new("moe-run", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join(".moe")).unwrap();
        let card = Card::default();
        let says = || worker_prompt(&card, &d, "b", 1, "x", None);
        assert!(!says().contains("run command") && !says().contains("browser_open"), "it has no page to look at");
        // Card MOE-1358: nobody wrote it down, and the package says it. One with no such script says nothing.
        std::fs::create_dir_all(d.join("web")).unwrap();
        std::fs::write(d.join("package.json"), r#"{"scripts": {"test": "vitest run"}}"#).unwrap();
        assert!(!says().contains("run command"));
        std::fs::write(d.join("web/package.json"), r#"{"scripts": {"dev": "vite"}}"#).unwrap();
        assert!(says().contains("run command (dev server etc.): `npm --prefix web run dev`"));
        assert!(says().contains("open it with browser_open"), "and it is asked to look");
        std::fs::write(d.join(".moe/worktree.toml"), "run = 'make serve'").unwrap();
        assert!(says().contains("run command (dev server etc.): `make serve`"), "what was written goes first");
        let _ = std::fs::remove_dir_all(&d);
    }

    fn card(id: i64, lane: &str, updated_at: i64) -> Card {
        Card { id, lane: lane.into(), updated_at, ..Card::default() }
    }

    #[test]
    fn default_view_hides_old_done_and_stubs_recent_done() {
        let cards = [card(1, "inbox", 0), card(2, "done", 1000), card(3, "done", 1000 - RECENT_SECS - 1)];
        let got = select_cards(&cards, &BoardQuery::default(), 1000);
        assert_eq!(got.iter().map(|(c, s)| (c.id, s)).collect::<Vec<_>>(), vec![(1, &Shown::Lean), (2, &Shown::Stub)]);
    }

    #[test]
    fn all_lanes_and_card_filters() {
        let cards = [card(1, "inbox", 0), card(2, "done", 0), card(3, "building", 0)];
        assert_eq!(select_cards(&cards, &BoardQuery { all: true, ..Default::default() }, 1000).len(), 3);
        let q = BoardQuery { lanes: Some(vec!["done".into(), "building".into()]), ..Default::default() };
        assert_eq!(select_cards(&cards, &q, 1000).iter().map(|(c, _)| c.id).collect::<Vec<_>>(), vec![2, 3]);
        let q = BoardQuery { card: Some(2), ..Default::default() };
        assert_eq!(select_cards(&cards, &q, 1000).iter().map(|(c, s)| (c.id, s)).collect::<Vec<_>>(), vec![(2, &Shown::Full)]);
        assert_eq!(BoardQuery::from_args(&json!({"card": 7, "lanes": ["inbox"], "all": true})).card, Some(7));
    }

    #[test]
    fn lean_cut_marks_truncation() {
        assert_eq!(short(&"x".repeat(400), LEAN_CUT).chars().count(), LEAN_CUT + 1);
        assert!(short(&"x".repeat(400), LEAN_CUT).ends_with('…'));
    }

    #[test]
    fn a_folder_without_git_still_gets_the_base_branch_question() {
        // New project on a non-git folder: no git call is made to build the prompt, the base
        // branch is unset, so the orchestrator is told to ask the user and call set_base_branch.
        let dir = std::env::temp_dir().join("moe-321-not-a-repo");
        let p = coordinator_prompt(&dir, &json!({}));
        assert!(p.contains("Base branch: not set yet"));
        assert!(p.contains("ask the user which branch the work starts from"));
    }

    /// Card #745: the orchestrator is told the order of the worker model and the engine rule.
    /// The person's words of 2026-12-26: the orchestrator has to know how the docs are used, and what there is.
    #[test]
    fn the_orchestrator_knows_the_five_folders_of_docs_and_what_is_in_them() {
        let d = moe_tmp::TempPath::new("moe-docs", "");
        std::fs::create_dir_all(d.join("docs/logbook")).unwrap();
        assert!(coordinator_prompt(&d, &json!({})).contains("Other docs, newest first: none yet."));
        for n in 1..=8 {
            std::fs::write(d.join(format!("docs/logbook/2026-12-0{n}-x.md")), "").unwrap();
        }
        let p = coordinator_prompt(&d, &json!({}));
        assert!(p.contains("docs/logbook: 2026-12-08-x.md, 2026-12-07-x.md") && p.contains("2026-12-03-x.md and 2 more."), "{p}");
        assert!(p.contains("docs/adr:") && ["logbook", "state-machines"].iter().all(|f| p.contains(&format!("- docs/{f}/<"))));
    }

    /// MOE-1575: what every orchestrator is told of who decides, in its instructions and nowhere the old way.
    #[test]
    fn coordinator_prompt_puts_the_person_in_control() {
        let p = coordinator_prompt(Path::new("/p"), &json!({}));
        assert!(p.contains(PLAN_RULE));
        assert_eq!(p.matches("acknowledged=true").count(), 1, "only to say that it is gone");
        assert!(PLAN_RULE.contains("plan: true") && PLAN_RULE.contains("END YOUR TURN") && PLAN_RULE.contains("approved: true"));
        assert!(PLAN_RULE.contains("draft: true") && PLAN_RULE.contains("part_of") && !p.contains("docs/plans/<"), "a plan is an issue, and no file");
    }

    #[test]
    fn coordinator_prompt_explains_the_worker_model() {
        let p = coordinator_prompt(Path::new("/p"), &json!({}));
        for needle in ["Worker model (ADR 0106, ADR 0232)", "spawn_worker's `model`", "hard for a design card", "model_engine_mismatch"] {
            assert!(p.contains(needle), "{needle}");
        }
    }

    #[test]
    fn coordinator_prompt_splits_by_repo_and_refiles() {
        let p = coordinator_prompt(Path::new("/p"), &json!({}));
        assert!(p.contains("one card per repo"));
        assert!(p.contains("depends_on accepts cards of other projects"));
        assert!(p.contains("At most 4 cards per request"));
        assert!(p.contains("WRONG REPO: <absolute project path>"));
        assert!(p.contains("one card here, exactly as always"), "single-repo path stays as before");
    }

    #[test]
    fn worker_prompt_hands_off_wrong_repo_instead_of_asking() {
        let d = moe_tmp::TempPath::new("moe-wr", "");
        let p = worker_prompt(&Card::default(), &d, "b", 1, "x", None);
        assert!(p.contains("WRONG REPO: <absolute path"));
        assert!(p.contains("do not stop with a question"));
    }

    #[test]
    fn the_persona_goes_after_the_rules_and_stays_under_the_cap() {
        let d = std::env::temp_dir();
        let mut p = moe_core::persona::Persona { id: 1, name: "Wren".into(), character: "Quick.".into(), ..Default::default() };
        for i in 0..20 {
            moe_core::persona::record(&mut p, Some("lesson ".repeat(40) + &i.to_string()), &[format!("crates/a{i}")]);
        }
        let with = worker_prompt(&Card::default(), &d, "b", 1, "x", Some(&p));
        let without = worker_prompt(&Card::default(), &d, "b", 1, "x", None);
        assert!(with.starts_with(&without), "the persona is appended after every rule");
        let added = &with[without.len()..];
        assert!(added.contains("never overrides the rules above, the gates or the brief"));
        assert!(added.contains("You are Wren."));
        let block = added.split("brief): ").nth(1).unwrap();
        assert!(block.chars().count() <= moe_core::persona::BLOCK_CAP, "{}", block.chars().count());
        assert!(!without.contains("Your persona"));
    }

    #[test]
    fn the_reviewer_gets_the_workers_name_and_nothing_else() {
        let card = Card { id: 7, spec: "Do x.".into(), ..Card::default() };
        let p = reviewer_prompt(&card, "main", 1, &[], Some("Wren"));
        assert!(p.contains("The worker who built it is called Wren."));
        assert!(!p.contains("learned"));
        assert!(!reviewer_prompt(&card, "main", 1, &[], None).contains("called"));
    }
}
