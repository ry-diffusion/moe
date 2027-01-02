//! The board and admin tools of the sessions MCP, served over the Host handle for the desktop and the daemon (card #561, series of #541).
//!
//! `board_list`, `board_add`, `board_link_design`, `board_design_reply`, `board_decide`, `adr`, `set_base_branch`, `spawn_worker` and
//! `integrate` used to live in the shell (`orchestra/cards.rs`, `board_deferred`) because they needed the entity. They need only the Host:
//! the slow reads (git, `df`, the ADR folder, `FigCraft`) run on `smol::unblock`, the decisions on the actor. What only a window does after
//! them (refresh the board mirror, commit nothing itself) is a [`UiEffect`]; the daemon ignores it.
//!
//! The tools that need a window (the terminal's PTY, `restart_app`) are [`WindowOnly`]: the daemon answers them with that typed error.

use std::path::PathBuf;

use moe_core::contract::Contract;
use serde_json::Value;

use crate::actor::HostHandle;
use crate::mcp_serve::{Served, UiEffect};
use crate::orchestra::autopilot::queue_hold;
use crate::orchestra::cards::{BoardListInputs, board_list_body, board_reads_job, check_registered_project, own_card_only};
use crate::orchestra::{AdrCaller, base_branch, board_cards, cards_view, git, list_adrs, project_key, record_adr, release_adr_number, reserved_adr_numbers, set_base_branch, wip_limit};
use crate::store;

/// The tools this module answers.
pub const BOARD_TOOLS: [&str; 14] = ["board_list", "board_add", "board_bundle", "board_link_design", "board_design_reply", "board_decide", "board_comment", "board_review", "board_review_answer", "board_ask_review", "adr", "set_base_branch", "spawn_worker", "integrate"];

/// The tools only a window can serve (a PTY, the app's own restart).
pub const WINDOW_ONLY: [&str; 15] = ["browser_open", "browser_snapshot", "browser_console", "browser_click", "browser_type", "browser_press", "browser_select", "browser_wait", "restart_app", "run_in_terminal", "read_terminal", "open_terminal_tab", "list_terminal_tabs", "stop_terminal_tab", "terminal"];

/// A tool that needs the app's window, asked of the daemon.
#[derive(Debug, thiserror::Error)]
#[error("{tool} is window only: it needs the Moe app's window, which the daemon does not have")]
pub struct WindowOnly {
    pub tool: String,
}

/// `Some` when `tool` needs a window.
pub fn window_only(tool: &str) -> Option<WindowOnly> {
    WINDOW_ONLY.contains(&tool).then(|| WindowOnly { tool: tool.to_string() })
}

/// Whether [`serve_board`] answers `tool`.
pub fn serves(tool: &str) -> bool {
    BOARD_TOOLS.contains(&tool)
}

const CLOSING: &str = "moe is closing";

fn card_arg(a: &Value) -> Result<i64, String> {
    a["card"].as_i64().ok_or_else(|| "card is required".to_string())
}

fn plain(text: Result<String, String>) -> Served {
    Served { text, effects: vec![] }
}

fn board_changed(text: Result<String, String>) -> Served {
    Served { text, effects: vec![UiEffect::BoardChanged { after: None }] }
}

/// Runs one board tool for a caller the Host already proved (`from` its session, `role` its role).
pub async fn serve_board(h: HostHandle, tool: &str, a: Value, from: Option<u64>, role: String) -> Served {
    // Every kanban tool names its project (the caller's own when it is not given).
    let given = a["project"].as_str().map(PathBuf::from);
    let project = match given.clone() {
        Some(p) => Some(p),
        None => match from {
            Some(f) => match h.call_async("mcp_project_of", move |host| host.project_of(f)).await {
                Some(p) => p,
                None => return plain(Err(CLOSING.into())),
            },
            None => None,
        },
    };
    let Some(project) = project else { return plain(Err("project is required (absolute path)".into())) };
    // Read off this thread: the desktop runs this future on its UI thread.
    let code = match a["card"].as_i64() {
        Some(id) => smol::unblock(move || store::code_of(id)).await,
        None => String::new(),
    };
    match tool {
        "board_decide" => {
            let (who, name) = written_by(&h, from).await;
            plain(card_arg(&a).and_then(|id| {
                let text = a["text"].as_str().ok_or("text is required")?;
                // `leu o diff <card>: ...` releases a held card (card #618): only the orchestrator writes it, about the card it names.
                if text.trim_start().get(..moe_core::consequences::READ_MARK.len()).is_some_and(|h| h.eq_ignore_ascii_case(moe_core::consequences::READ_MARK)) {
                    match moe_core::consequences::parse_read_record(text) {
                        Some((card, _)) if card.id != id || card.code.is_some() && moe_core::code::parse(&code).as_ref() != Some(&card) => {
                            return Err(format!("the record names card {} but the card argument is {code}", moe_core::code::write(card.code.as_deref(), card.id)));
                        }
                        Some(_) if role == "coordinator" => {}
                        Some(_) => return Err("only the orchestrator records that it read the diff".into()),
                        None => return Err(format!("a read record looks like: {}", moe_core::consequences::read_record(&code, "<your decision>"))),
                    }
                }
                store::log_decision("decision", id, text, who, &name);
                Ok(format!("decision logged on card {code}"))
            }))
        }
        "board_comment" => plain(match from {
            None => Err("this tool only works from inside a Moe session".into()),
            Some(from) => h.call_async("mcp_board_comment", move |host| host.board_comment(from, &a)).await.unwrap_or_else(|| Err(CLOSING.into())),
        }),
        "board_review" => plain(match from {
            None => Err("this tool only works from inside a Moe session".into()),
            Some(from) => board_review(&h, from, &a).await,
        }),
        "board_review_answer" => plain(match from {
            None => Err("this tool only works from inside a Moe session".into()),
            Some(from) => board_review_answer(&h, from, &a).await,
        }),
        "board_ask_review" => plain(match from {
            None => Err("this tool only works from inside a Moe session".into()),
            Some(from) => h.call_async("mcp_ask_review", move |host| host.ask_review(from, &a)).await.unwrap_or_else(|| Err(CLOSING.into())),
        }),
        "board_list" => board_list(&h, &project, &a).await,
        "board_add" => board_add(&h, &project, given.is_some(), &a).await,
        "board_bundle" => board_bundle(&h, &project, &a).await,
        "board_link_design" => board_link_design(&h, &a, &code).await,
        "board_design_reply" => board_design_reply(&h, from, &role, &a, &code).await,
        "set_base_branch" => {
            let Some(b) = a["branch"].as_str().map(|b| b.trim().to_string()) else { return plain(Err("branch is required".into())) };
            let (p, b2) = (project.clone(), b.clone());
            let known = smol::unblock(move || git(&p, &["rev-parse", "--verify", "--quiet", &b2]).is_ok()).await;
            if !known {
                return plain(Err(format!("{b} is not a branch of this project")));
            }
            set_base_branch(&project, &b);
            plain(Ok(format!("base branch is now {b}: workers start from it and integration merges into it")))
        }
        "adr" => adr(&h, &project, from, &role, a).await,
        "spawn_worker" => spawn_worker(&h, project, from, &role, &a).await,
        "integrate" => plain(match card_arg(&a) {
            Err(e) => Err(e),
            // The Host decides and starts it (card #511): the reply is the refusal or "integrating ...", the end comes by `Done`.
            Ok(id) => h.call_async("integrate", move |host| host.integrate_start(id, &project).map_err(String::from)).await.unwrap_or_else(|| Err(CLOSING.into())),
        }),
        other => plain(Err(format!("unknown board tool {other}"))),
    }
}

/// The verdict of a reviewer (MOE-1591). The commits and the lines are read by git here, off the actor.
async fn board_review(h: &HostHandle, from: u64, a: &Value) -> Result<String, String> {
    let (id, mut given) = (card_arg(a)?, crate::review::given(a)?);
    let (dir, _) = h.call_async("mcp_review_seat", move |host| host.seat_of(from, id)).await.ok_or(CLOSING)??;
    let (given, head) = smol::unblock(move || {
        given.commit = crate::review::commit_of(&dir, &given.commit).ok_or_else(|| format!("{} is no commit of this branch", given.commit))?;
        crate::review::quote_lines(&dir, &given.commit, &mut given.comments);
        Ok::<_, String>((given, crate::orchestra::cards::head_of_guarded(&dir)))
    })
    .await?;
    h.call_async("mcp_review", move |host| host.review_given(from, id, given, head.as_deref())).await.ok_or(CLOSING)?
}

/// What who made the work says of each comment of its review.
async fn board_review_answer(h: &HostHandle, from: u64, a: &Value) -> Result<String, String> {
    let (id, mut answers) = (card_arg(a)?, crate::review::answers(a)?);
    let card = h.call_async("mcp_review_card", move |host| host.cached_card(id)).await.ok_or(CLOSING)?.ok_or("no such card")?;
    let dir = crate::orchestra::cards::card_dir(&card);
    let answers = smol::unblock(move || {
        for a in &mut answers {
            if let crate::review::Answer::Fixed(of, commit) = a {
                let whole = crate::review::commit_of(&dir, commit).filter(|c| git(&dir, &["merge-base", "--is-ancestor", c, "HEAD"]).is_ok());
                *commit = whole.ok_or_else(|| format!("comment {of}: {commit} is not in this branch. Commit the fix first, and give its commit"))?;
            }
        }
        Ok::<_, String>(answers)
    })
    .await?;
    h.call_async("mcp_review_answer", move |host| host.review_answered(from, id, answers)).await.ok_or(CLOSING)?
}

async fn board_list(h: &HostHandle, project: &std::path::Path, a: &Value) -> Served {
    let snap = h.snapshot();
    let query = crate::orchestra::BoardQuery::from_args(a);
    let p = project.to_path_buf();
    let (recent_head, disk_low) = h.call_async("mcp_recent_head", move |host| (host.autopilot.recent_head(&p), host.autopilot.disk_low)).await.unwrap_or_default();
    let project = project.to_path_buf();
    let projects = snap.projects.clone();
    let text = smol::unblock(move || {
        let cards = board_cards(&project);
        let inputs = BoardListInputs {
            project: project.clone(),
            base: base_branch(&project),
            wip: store::read("wip", |db| db.wip(&project_key(&project))).unwrap_or(0),
            wip_limit: wip_limit(&project),
            queue_hold: queue_hold(&project, &cards, disk_low, || store::read("cards", |db| db.cards(None)).unwrap_or_default()),
            projects,
            cards: cards_view(&cards, &snap.sessions, &query),
        };
        let p = project.clone();
        let reads = board_reads_job(recent_head, move || crate::orchestra::hold::checked_out(&project), move || list_adrs(&p))();
        board_list_body(&inputs, reads)
    })
    .await;
    plain(Ok(text))
}

async fn board_add(h: &HostHandle, project: &std::path::Path, project_given: bool, a: &Value) -> Served {
    if let Some(id) = a["card"].as_i64() {
        return match a["part_of"].as_i64() {
            None => rewrite_draft(id, a).await,
            Some(_) if !a["spec"].is_null() => plain(Err("give spec to write the text again, or part_of to put the card inside another: one at a time".into())),
            Some(of) => make_part(id, of).await,
        };
    }
    let Some(title) = a["title"].as_str() else { return plain(Err("title is required".into())) };
    if project_given {
        let registered = h.snapshot().projects.clone();
        if let Err(e) = check_registered_project(project, &registered) {
            return plain(Err(e));
        }
    }
    let new = moe_db::NewCard {
        project: project_key(project),
        title: title.into(),
        spec: a["spec"].as_str().unwrap_or_default().into(),
        urgent: a["urgent"].as_bool().unwrap_or(false),
        budget_tokens: a["budget_tokens"].as_i64(),
        model: a["model"].as_str().map(str::trim).filter(|m| !m.is_empty()).map(str::to_string),
        agent: a["agent"].as_str().map(str::trim).filter(|m| !m.is_empty()).map(str::to_string),
        ..Default::default()
    };
    if let Some(bad) = new.agent.as_deref().filter(|c| moe_acp::AgentKind::from_code(c).is_none()) {
        return plain(Err(format!("agent {bad:?} is not an engine: claude, codex or agy")));
    }
    let deps: Vec<i64> = a["depends_on"].as_array().map_or_default(|arr| arr.iter().filter_map(Value::as_i64).collect());
    let bundle = a["bundle"].as_i64();
    // A part comes with the issue it is of: the yes to that one is the yes to it.
    let part_of = a["part_of"].as_i64();
    let draft = part_of.is_some() || a["draft"].as_bool().unwrap_or(false);
    let added = store::call("add card", move |db| {
        let id = db.add_card(&new)?;
        let refused = draft.then(|| db.draft_card(id, part_of).err()).flatten().map(|e| e.to_string());
        let deps_ok = deps.is_empty() || db.set_card_deps(id, &deps).is_ok();
        // Card #696: `bundle` puts the new card in that bundle in the same call; a refusal leaves the card in the inbox, alone.
        let joined = bundle.map(|p| db.bundle_add_members(p, &[id]).map_err(|e| e.to_string()));
        Ok((id, db.card_code(id), (deps_ok, refused), joined))
    })
    .await;
    let Some((id, code, (deps_ok, refused), joined)) = added else { return plain(Err("could not add the card".into())) };
    if let Some(e) = refused {
        return board_changed(Err(format!("card {code} added to the inbox and NOT as a draft: {e}")));
    }
    if !deps_ok {
        return board_changed(Err(format!("card {code} added, but could not set depends_on (check for missing card or cycle)")));
    }
    if let Some(Err(e)) = joined {
        return board_changed(Err(format!("card {code} added to the inbox, but it did not join the bundle: {e}")));
    }
    let refs = match crate::design_link::parse_refs(&a["design"]) {
        Ok(r) => r,
        Err(e) => return board_changed(Err(format!("card {code} added, but {e}"))),
    };
    let after = link_in_background(id, refs);
    let said = match (draft, part_of) {
        (false, _) => format!("card {code} added to the inbox"),
        (true, None) => format!("card {code} added as a draft: nothing of it starts before the user's yes. {SHOW}"),
        (true, Some(_)) => format!("card {code} added as a draft, a part of the other: the user's yes to that one is the yes to this one."),
    };
    Served { text: Ok(said), effects: vec![UiEffect::BoardChanged { after }] }
}

/// What an agent does next with a draft.
const SHOW: &str = "Once it has its parts and its text says everything, show it with artifact (plan: true and card: this one) and end your turn.";

/// `board_add` with `card`: the agent writes a draft again, or what the user approved and nobody started.
async fn make_part(id: i64, of: i64) -> Served {
    let done = store::call("make part", move |db| Ok(db.make_part(id, of).map(|c| (c.code(), db.card_code(of), c.draft)).map_err(|e| e.to_string()))).await;
    match done {
        Some(Ok((code, whole, draft))) => {
            let waits = if draft { "it is a draft: the user's yes is what starts it" } else { "it is as it was" };
            board_changed(Ok(format!("card {code} is a part of {whole}; {waits}")))
        }
        Some(Err(e)) => plain(Err(e)),
        None => plain(Err(CLOSING.into())),
    }
}

async fn rewrite_draft(id: i64, a: &Value) -> Served {
    let Some(spec) = a["spec"].as_str().map(str::to_string) else { return plain(Err("spec is required: the whole text, as the user will read it".into())) };
    let title = a["title"].as_str().map(str::to_string);
    let done = store::call("rewrite draft", move |db| Ok(db.rewrite_draft(id, title.as_deref(), &spec).map(|c| c.code()).map_err(|e| e.to_string()))).await;
    match done {
        Some(Ok(code)) => board_changed(Ok(format!("card {code} is a draft with the new text, and waits for the user's yes. {SHOW}"))),
        Some(Err(e)) => plain(Err(e)),
        None => plain(Err(CLOSING.into())),
    }
}

/// `board_bundle` (card #696, ADR 0095): creates a bundle of inbox cards, or adds members to one / takes them out.
async fn board_bundle(h: &HostHandle, project: &std::path::Path, a: &Value) -> Served {
    let ids = |k: &str| -> Vec<i64> { a[k].as_array().map_or_default(|arr| arr.iter().filter_map(Value::as_i64).collect()) };
    let (cards, add, remove) = (ids("cards"), ids("add"), ids("remove"));
    let pack = a["bundle"].as_i64();
    let note = a["note"].as_str().map(str::to_string);
    let (project, title, spec) = (project_key(project), a["title"].as_str().map(str::to_string), a["spec"].as_str().unwrap_or_default().to_string());
    let edit = match pack {
        None => {
            let Some(title) = title else { return plain(Err("title is required to create a bundle (or pass bundle=<id> to change one)".into())) };
            if cards.is_empty() {
                return plain(Err("cards is required: the inbox cards that become the bundle's members (1 to 6)".into()));
            }
            crate::orchestra::bundle::BundleEdit::Create { title, spec, cards }
        }
        Some(pack) => crate::orchestra::bundle::BundleEdit::Change { pack, add, remove, note },
    };
    let done = store::call("change bundles", move |db| Ok(crate::orchestra::bundle::apply_edit(db, &project, &edit))).await;
    let text = match done {
        None => return plain(Err("could not change the bundle".into())),
        Some(Err(e)) => return plain(Err(e)),
        Some(Ok(text)) => text,
    };
    h.post(crate::host::Host::board_dirty);
    board_changed(Ok(text))
}

/// Links the frames off the caller's thread and tells (through the receiver) when it is done, so a window refreshes the board then.
fn link_in_background(card: i64, refs: Vec<crate::design_link::DesignRef>) -> Option<futures::channel::oneshot::Receiver<()>> {
    if refs.is_empty() {
        return None;
    }
    let (tx, rx) = futures::channel::oneshot::channel();
    smol::spawn(async move {
        smol::unblock(move || {
            for r in refs {
                if let Err(e) = crate::design_link::link_frame_to_card(card, &r.doc, r.frame) {
                    tracing::warn!(card, doc = %r.doc, frame = r.frame, error = %e, "design link failed");
                }
            }
        })
        .await;
        let _ = tx.send(());
    })
    .detach();
    Some(rx)
}

async fn card_exists(h: &HostHandle, id: i64) -> Result<(), String> {
    match h.call_async("card_exists", move |host| host.cached_card(id).is_some()).await {
        Some(true) => Ok(()),
        Some(false) => Err("no such card".into()),
        None => Err(CLOSING.into()),
    }
}

async fn board_link_design(h: &HostHandle, a: &Value, code: &str) -> Served {
    let id = match card_arg(a) {
        Ok(id) => id,
        Err(e) => return plain(Err(e)),
    };
    let refs = match crate::design_link::parse_refs(&a["design"]) {
        Ok(r) if r.is_empty() => return plain(Err("design needs at least one {doc, frame}".into())),
        Ok(r) => r,
        Err(e) => return plain(Err(e)),
    };
    if let Err(e) = card_exists(h, id).await {
        return plain(Err(e));
    }
    let n = refs.len();
    let after = link_in_background(id, refs);
    Served { text: Ok(format!("linking {n} frame(s) to card {code}; FigCraft is read in the background")), effects: vec![UiEffect::BoardChanged { after }] }
}

async fn board_design_reply(h: &HostHandle, from: Option<u64>, role: &str, a: &Value, code: &str) -> Served {
    let id = match card_arg(a) {
        Ok(id) => id,
        Err(e) => return plain(Err(e)),
    };
    let Some(caller_card) = h.call_async("mcp_caller_card", move |host| from.and_then(|f| host.session(f)).and_then(|s| s.card_id)).await else { return plain(Err(CLOSING.into())) };
    if let Err(e) = own_card_only(role, caller_card, id) {
        return plain(Err(e));
    }
    let Some(thread) = a["thread"].as_i64() else { return plain(Err("thread (the comment thread id) is required".into())) };
    let Some(text) = a["text"].as_str().map(str::trim).filter(|t| !t.is_empty()).map(str::to_string) else { return plain(Err("text is required".into())) };
    let agent = if role == "coordinator" { "Moe orchestrator".to_string() } else { format!("Moe {role} {code}") };
    if let Err(e) = card_exists(h, id).await {
        return plain(Err(e));
    }
    let (tx, rx) = futures::channel::oneshot::channel();
    smol::spawn(async move {
        let r = smol::unblock(move || crate::design_link::reply_as_agent(id, thread, &text, &agent)).await;
        if let Err(e) = &r {
            tracing::warn!(card = id, thread, error = %e, "design reply failed");
            store::log_card("design reply note", id, "note", &format!("could not reply to FigCraft thread {thread}: {e}"));
        }
        let _ = tx.send(());
    })
    .detach();
    Served { text: Ok(format!("replying to FigCraft thread {thread} as the agent; a failure shows up as a note on card {code}")), effects: vec![UiEffect::BoardChanged { after: Some(rx) }] }
}

/// Who `from` is on an issue. A caller that is no conversation is an agent with no name.
pub(crate) async fn written_by(h: &HostHandle, from: Option<u64>) -> (&'static str, String) {
    let known = h.call_async("mcp_written_by", move |host| from.and_then(|f| host.session(f)).map(|s| host.writes_as(s))).await;
    known.flatten().unwrap_or((crate::comment::AGENT, String::new()))
}

async fn adr(h: &HostHandle, project: &std::path::Path, from: Option<u64>, role: &str, a: Value) -> Served {
    let base = base_branch(project);
    let project = project.to_path_buf();
    if let Some(n) = a["release"].as_u64() {
        if role == "worker" {
            return plain(Err("only the orchestrator releases a reserved ADR number".into()));
        }
        let Ok(n) = u32::try_from(n) else { return plain(Err("release is not an ADR number".into())) };
        let freed = smol::unblock(move || release_adr_number(&project, n)).await;
        return plain(if freed { Ok(format!("ADR number {n:04} released")) } else { Err(format!("ADR number {n:04} is not reserved")) });
    }
    let is_worker = role == "worker";
    let worker_card = if is_worker {
        match h.call_async("mcp_caller_card", move |host| from.and_then(|f| host.session(f)).and_then(|s| s.card_id)).await {
            Some(c) => c,
            None => return plain(Err(CLOSING.into())),
        }
    } else {
        None
    };
    if is_worker && worker_card.is_none() {
        return plain(Err("this worker has no card, so there is no worktree to write the ADR in".into()));
    }
    let card = a["card"].as_i64().or(worker_card);
    let p = project.clone();
    let (recorded, held) = smol::unblock(move || {
        let who = match worker_card {
            Some(c) => {
                let wt = store::read("card worktree", |db| db.card(c)).and_then(|k| k.worktree).map_or_else(|| crate::orchestra::worktree_dir(&p, c), PathBuf::from);
                AdrCaller::Worker { worktree: wt }
            }
            None => AdrCaller::Orchestrator,
        };
        let recorded = record_adr(&p, base.as_deref(), &who, card, &a);
        let held = reserved_adr_numbers(&p).iter().map(|(n, c, _)| format!("{n:04}{}", c.map_or(String::new(), |c| format!(" ({})", store::code_of(c))))).collect::<Vec<_>>().join(", ");
        (recorded, held)
    })
    .await;
    let rec = match recorded {
        Ok(r) => r,
        Err(e) => return plain(Err(e)),
    };
    if let Some(c) = card {
        let (who, name) = written_by(h, from).await;
        store::log_decision("decision", c, &format!("ADR {}", rec.file.display()), who, &name);
    }
    let reserved = format!("Numbers reserved so far (unreleased): {held}.");
    let Some(commit) = rec.commit else {
        return plain(Ok(format!("ADR {:04} written in your worktree: {}. Commit it with your work, it goes with the card's branch. {reserved}", rec.number, rec.file.display())));
    };
    // The Host decides on its own state (an integrate holds the checkout: commit once it ends).
    let (number, file) = (rec.number, rec.file);
    h.post(move |host| {
        host.adr_written(project, card, commit);
    });
    plain(Ok(format!("ADR {number:04} written: {} (committed as docs(adr) in the background, or right after an integrate that holds the checkout; a failure is logged as a note on the card). {reserved}", file.display())))
}

/// Free bytes of Moe's data volume: what Autopilot read a moment ago, else read now.
pub(crate) async fn data_free(h: &HostHandle) -> Option<u64> {
    match h.call_async("mcp_recent_data_free", |host| host.autopilot.recent_data_free()).await.flatten() {
        Some(f) => Some(f),
        None => smol::unblock(|| crate::orchestra::autopilot::free_bytes(&moe_db::data_dir())).await,
    }
}

async fn spawn_worker(h: &HostHandle, project: PathBuf, from: Option<u64>, role: &str, a: &Value) -> Served {
    if role == "worker" {
        return plain(Err("spawn depth is 1: a worker cannot spawn workers. Ask the orchestrator with a note on your card.".into()));
    }
    // The disk reading (`df`) is the only slow step before the session is made; every refusal runs after it, on the state of that moment.
    let free = data_free(h).await;
    let card = match card_arg(a) {
        Ok(c) => c,
        Err(e) => return plain(Err(e)),
    };
    let Some(brief) = a["brief"].as_str().or(a["prompt"].as_str()).map(str::to_string) else { return plain(Err("brief is required".into())) };
    let contract = match Contract::asked(a, &Contract::whole()) {
        Ok(Some(c)) if c.files.is_empty() => return plain(Err("files is empty: leave it out for a worker that may change all of its copy".into())),
        Ok(c) => c,
        Err(e) => return plain(Err(e)),
    };
    let req = crate::orchestra::spawn::SpawnRequest {
        project,
        card,
        brief,
        agent: a["agent"].as_str().and_then(moe_acp::AgentKind::from_code),
        model: a["model"].as_str().map(str::to_string),
        from,
        free,
        queue: match a["queue"].as_str() {
            None => None,
            Some(m) => match crate::orchestra::queue::QueueMode::parse(m) {
                Some(m) => Some(m),
                None => return plain(Err(format!("queue must be end, next or now, not {m}"))),
            },
        },
        contract,
    };
    plain(match h.call_async("spawn_worker", move |host| host.spawn_worker(req)).await {
        Some(inner) => inner.await.unwrap_or_else(|_| Err(CLOSING.into())),
        None => Err(CLOSING.into()),
    })
}
