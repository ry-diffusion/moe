//! FSD council (ADR 0029, card #152): with FSD on for a project, open questions go to three
//! members of mixed agents/models instead of waiting for the user. The pure parts (guardrails,
//! prompts, tally, budget) are in moe-core; here: the model calls, the budget, the triggers
//! and what a decision does. Any failure leaves the question with the user, as before.
//!
//! Sources: a worker's or Moe's question that sent a card to `needs_you`, the consequences gate,
//! and a worker's tool-permission prompt. A council never answers an `AskUserQuestion` form.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui::Context;
use moe_core::council::{self as cn, Answer, Engine, Framing, Member, Opt, Question};
use moe_db::Card;
use moe_proto::ErrorCode;

use crate::app::Moe;
use crate::store;
use super::resume::{COUNCIL_FINISHED, COUNCIL_PENDING};
use super::{autopilot_enabled, list_adrs, project_key, short};

/// Event timestamp (ms) of a reply sent from a task.
fn ts() -> u64 {
    u64::try_from(moe_db::now()).unwrap_or(0) * 1000
}

const PERMISSION_QUESTION: &str = "The worker asks to run the tool ";
const TIMEOUT: Duration = Duration::from_secs(150);
/// One council: a framing call and two rounds of three members.
const CALLS: i64 = 7;
/// What one call is assumed to cost when budgeting, before the real size is known.
const CALL_ESTIMATE: i64 = 3_000;
/// A card that already had this many live council decisions waits for the user.
const MAX_PER_CARD: usize = 3;

#[derive(Default)]
pub struct Council {
    /// Questions already sent to a council (card, question): a worker repeating itself is not re-asked.
    asked: HashSet<(i64, String)>,
    inflight: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A free-text question for the card's worker.
    Escalation,
    /// The consequences gate: start the card anyway?
    Gate,
    /// A worker's tool-permission prompt.
    Permission { sid: u64, idx: usize },
}

/// Council decisions of a card that the user has not overturned.
fn live_count(decisions: &[moe_db::CouncilDecision], card: i64) -> usize {
    decisions.iter().filter(|d| d.card_id == card && !d.overturned).count()
}

// ---- settings ----------------------------------------------------------------------------

/// FSD is off by default and needs Autopilot.
pub fn fsd_enabled(project: &Path, has_orchestrator: bool) -> bool {
    store::setting(&format!("fsd:{}", project_key(project))).as_deref() == Some("1") && autopilot_enabled(project, has_orchestrator)
}

pub fn set_fsd(project: &Path, on: bool) {
    tracing::info!(project = %project.display(), on, "fsd toggled");
    store::set_setting("fsd", &format!("fsd:{}", project_key(project)), if on { "1" } else { "0" });
}

impl Moe {
    /// Turns FSD on or off and says right away what changes, since it applies to running workers too.
    pub fn toggle_fsd(&mut self, project: &Path, on: bool, cx: &mut Context<Self>) {
        use moe_plugins::wit_ui::{Color, Notification, Progress};
        set_fsd(project, on);
        let title = self.i18n.t(if on { "fsd-toast-on" } else { "fsd-toast-off" });
        let mut body = if on { self.i18n.ta("fsd-toast-on-body", &[("k", (budget(project) / 1000).into())]) } else { self.i18n.t("fsd-toast-off-body") };
        if on && !autopilot_enabled(project, self.coordinator(project).is_some()) {
            body = format!("{body} {}", self.i18n.t("fsd-toast-needs-autopilot"));
        }
        self.notify("fsd-toggled", Notification { title, body: Some(body), color: if on { Color::Accent } else { Color::Amber }, progress: Progress::None, sticky: false, buttons: vec![] });
        self.board_changed(cx);
    }
}

fn budget(project: &Path) -> i64 {
    store::setting(&format!("fsd_budget:{}", project_key(project))).and_then(|v| v.parse().ok()).unwrap_or(cn::DEFAULT_BUDGET)
}

fn spent_key(project: &Path) -> String {
    format!("fsd_spent:{}:{}", project_key(project), moe_db::now() / 86_400)
}

fn spent_today(project: &Path) -> i64 {
    store::setting(&spent_key(project)).and_then(|v| v.parse().ok()).unwrap_or(0)
}

fn add_spent(project: &Path, tokens: i64) {
    // One SQL UPDATE: councils finishing in parallel must not overwrite each other's total.
    store::add_to_setting("fsd spent", &spent_key(project), tokens);
}

// ---- the model calls ---------------------------------------------------------------------

/// Unique per call: concurrent councils (and members of one) must never read or delete each other's answer.
fn output_path(role: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!("moe-council-{}-{}-{}.txt", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), role))
}

/// Whether one more council fits today's budget, counting the ones still running (their spend is written only when they finish).
fn council_fits(spent: i64, inflight: usize, budget: i64) -> bool {
    let one = CALLS * CALL_ESTIMATE;
    cn::within_budget(spent + inflight as i64 * one, budget, one)
}

fn run_member(m: &Member, prompt: &str) -> Result<String, String> {
    match m.engine {
        Engine::Claude => super::consequences::run_claude(&m.model, prompt, TIMEOUT),
        Engine::Codex => {
            let bin = moe_acp::which("codex").ok_or("the codex CLI was not found")?;
            let out = output_path(m.role);
            let mut command = Command::new(bin);
            // The user's config may say xhigh (minutes per answer) and a notify hook that opens other apps.
            command.args(["exec", "--skip-git-repo-check", "--ephemeral", "-s", "read-only", "-c", "model_reasoning_effort=\"low\"", "-c", "notify=[]", "-C"]).arg(std::env::temp_dir()).arg("-o").arg(&out).arg("-").current_dir(std::env::temp_dir());
            // The user's MCP servers and hooks start before codex answers; spawned by Moe, some never come up (150 s timeouts).
            match CODEX_HOME.get_or_init(council_codex_home) {
                Ok(home) => {
                    command.env("CODEX_HOME", home);
                }
                Err(e) => tracing::warn!(error = %e, "council: no isolated codex home; using the user's"),
            }
            if !m.model.is_empty() {
                command.args(["-m", &m.model]);
            }
            let (status, stdout, stderr) = crate::platform::run_in_process_group_with_input(command, "codex", TIMEOUT, Some(prompt.to_owned()))?;
            let text = std::fs::read_to_string(&out);
            let _ = std::fs::remove_file(&out);
            if status.success() { text.map_err(|e| e.to_string()) } else { Err(failure_reason(&status.to_string(), &stdout, &stderr)) }
        }
    }
}

/// Why a CLI member failed, in one line: the exit status and the last meaningful lines of its output.
/// The head of codex's output is its banner and the echoed prompt, which say nothing about the cause.
pub(super) fn failure_reason(status: &str, stdout: &str, stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().chain(stdout.lines()).map(str::trim).filter(|l| !l.is_empty()).collect();
    let is_error = |l: &&str| {
        let l = l.to_ascii_lowercase();
        l.starts_with("error") || l.starts_with("fatal") || l.starts_with("warning: ") || l.contains("rate limit") || l.contains("unauthorized") || l.contains("timed out")
    };
    let mut picked: Vec<&str> = lines.iter().rev().copied().filter(is_error).take(2).collect();
    picked.reverse();
    if picked.is_empty() {
        // No error line: the tail, unless it is still the echoed prompt (a "user" marker with nothing after it) or banner.
        let after_prompt = lines.iter().rposition(|l| *l == "user").map_or(&lines[..], |_| &lines[..0]);
        let banner = |l: &&str| l.starts_with("OpenAI Codex") || l.starts_with("-----") || l.split_once(": ").is_some_and(|(k, _)| matches!(k, "workdir" | "model" | "provider" | "approval" | "sandbox" | "reasoning effort" | "reasoning summaries" | "session id"));
        picked = after_prompt.iter().rev().copied().filter(|l| !banner(l)).take(3).collect();
        picked.reverse();
    }
    let detail = short(&picked.join(" | "), 300);
    if detail.is_empty() { status.to_owned() } else { format!("{status}: {detail}") }
}

/// Built once per launch: parallel members would otherwise rewrite the same config.toml at once.
static CODEX_HOME: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();

/// A `CODEX_HOME` for council members: the user's login and model choice, none of their MCP servers, hooks or notify.
fn council_codex_home() -> Result<PathBuf, String> {
    let user = std::env::var_os("CODEX_HOME").map_or_else(|| moe_acp::home_dir().join(".codex"), PathBuf::from);
    let home = crate::settings::data_dir().join("codex-council");
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let auth = home.join("auth.json");
    if std::fs::symlink_metadata(&auth).is_err() {
        link(&user.join("auth.json"), &auth)?;
    }
    let config = std::fs::read_to_string(user.join("config.toml")).unwrap_or_default();
    std::fs::write(home.join("config.toml"), model_config(&config)).map_err(|e| e.to_string())?;
    Ok(home)
}

#[cfg(unix)]
fn link(from: &Path, to: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(from, to).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn link(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to).map(drop).map_err(|e| e.to_string())
}

/// Only the keys that pick the model and how to reach it, from the user's codex config.
fn model_config(user: &str) -> String {
    let Ok(toml::Value::Table(t)) = user.parse::<toml::Value>() else { return String::new() };
    let kept: toml::map::Map<String, toml::Value> = t.into_iter().filter(|(k, _)| matches!(k.as_str(), "model" | "model_provider" | "model_providers" | "service_tier")).collect();
    toml::to_string(&kept).unwrap_or_default()
}

/// The result of a council: what was asked, who voted, what won.
struct Outcome {
    framing: Framing,
    votes: Vec<(String, Answer)>,
    verdict: cn::Verdict,
    tokens: i64,
}

/// One round: every member answers in parallel; a member that fails or answers badly is out.
fn round(roster: &[Member], q: &Question, f: &Framing, previous: &[(String, Answer)], tokens: &mut i64) -> Vec<(String, Answer)> {
    let results: Vec<_> = std::thread::scope(|s| {
        let handles: Vec<_> = roster
            .iter()
            .map(|m| {
                let others: Vec<_> = previous.iter().filter(|(r, _)| r != m.role).cloned().collect();
                let prompt = cn::member_prompt(m.role, q, f, &others);
                s.spawn(move || {
                    let r = run_member(m, &prompt);
                    (m.role, cn::tokens(&prompt, r.as_deref().unwrap_or_default()), r.and_then(|t| cn::parse_answer(&t, f).ok_or_else(|| format!("not an answer: {}", short(&t, 160)))))
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    let mut votes = vec![];
    for (role, used, r) in results {
        *tokens += used;
        match r {
            Ok(a) => votes.push((role.to_owned(), a)),
            Err(e) => tracing::warn!(role, error = %e, "council: member out"),
        }
    }
    votes
}

/// Who sits on this project's council: the default roster with the picks from the board (`council_<role>_agent` / `_model`).
pub fn council_roster(project: &Path) -> Vec<Member> {
    cn::roster_with(moe_acp::which("claude").is_some(), moe_acp::which("codex").is_some(), |role| {
        let engine = match super::project_pick(project, &format!("council_{role}_agent"))?.as_str() {
            "claude" => Engine::Claude,
            "codex" => Engine::Codex,
            _ => return None,
        };
        Some((engine, super::project_pick(project, &format!("council_{role}_model")).unwrap_or_default()))
    })
}

fn deliberate(roster: &[Member], q: &Question, preset: Option<Framing>) -> Result<Outcome, String> {
    let Some(first) = roster.first() else { return Err("no agent CLI (claude or codex) was found".into()) };
    let mut tokens = 0;
    let framing = if let Some(f) = preset {
        f
    } else {
        let prompt = cn::framing_prompt(q);
        let text = run_member(first, &prompt)?;
        tokens += cn::tokens(&prompt, &text);
        cn::parse_framing(&text).ok_or_else(|| format!("could not frame the question: {}", short(&text, 160)))?
    };
    if framing.guarded {
        return Err("an option is irreversible or outward-facing: the user decides".into());
    }
    let first_round = round(roster, q, &framing, &[], &mut tokens);
    // Only members that answered get a rebuttal round: one that timed out would just time out again.
    let answered: Vec<Member> = roster.iter().filter(|m| first_round.iter().any(|(r, _)| r == m.role)).cloned().collect();
    let votes = if first_round.len() < 2 { first_round } else { round(&answered, q, &framing, &first_round, &mut tokens) };
    // A member that fell out in the rebuttal round keeps its first answer.
    let votes: Vec<_> = roster.iter().filter_map(|m| votes.iter().find(|(r, _)| r == m.role).cloned()).collect();
    let verdict = cn::tally(&votes, &framing).ok_or("fewer than two members answered")?;
    Ok(Outcome { framing, votes, verdict, tokens })
}

fn preset(subject: &Subject) -> Option<Framing> {
    let opts = |no: &str, yes: &str| Framing { options: vec![Opt { letter: 'A', text: no.into(), conservative: true }, Opt { letter: 'B', text: yes.into(), conservative: false }], guarded: false };
    match subject {
        Subject::Escalation => None,
        Subject::Gate => Some(opts("Do not start the card; keep it waiting for the user", "Start the card, applying the listed mitigations")),
        Subject::Permission { .. } => Some(opts("Reject this tool call", "Allow this tool call once")),
    }
}

// ---- triggers and effects ----------------------------------------------------------------

struct Job {
    subject: Subject,
    project: PathBuf,
    card: Option<Card>,
    question: String,
    adrs: Vec<String>,
}

/// Who moved the card on: the latest move or lease event in its log (text only, newest last).
fn moved_by<'a>(events: impl DoubleEndedIterator<Item = (&'a str, &'a str)>) -> String {
    events.rev().find(|(k, _)| matches!(*k, "move" | "lease")).map_or_else(|| "unknown".into(), |(_, t)| short(t, 160))
}

/// A council outcome is valid only for the state it saw (#277's idea): it may act on a card only
/// while the card is still where the council started (waiting for the user) and nobody took the
/// lease since (a new lease bumps the epoch). `None` for the lane means the card is gone.
fn outcome_applies(lane_start: &str, lane_now: Option<&str>, epoch_start: i64, epoch_now: i64) -> bool {
    lane_now == Some("needs_you") && lane_now == Some(lane_start) && epoch_start == epoch_now
}

impl Moe {
    /// Sends a question that is waiting for the user to the council, when FSD is on and the
    /// guardrails, the budget and the per-card limit allow. Otherwise nothing changes.
    pub(crate) fn council_consider(&mut self, card: &Card, subject: Subject, question: String, cx: &mut Context<Self>) {
        let project = PathBuf::from(&card.project);
        self.council_start(&project, Some(card.clone()), subject, question, cx);
    }

    /// A tool-permission prompt of a worker in an FSD project.
    pub(crate) fn council_permission(&mut self, sid: u64, idx: usize, cx: &mut Context<Self>) {
        let Some(project) = self.project_of(sid) else { return };
        let Some(s) = self.host.sessions.iter().find(|s| s.id == sid).filter(|s| s.role == "worker") else { return };
        let Some(moe_core::Item::Permission(p)) = s.t.items.get(idx).filter(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none() && p.questions.is_empty())) else { return };
        // Default-deny: Bash, network and MCP tools can publish or delete; the user answers those.
        if !p.tool.as_deref().is_some_and(cn::permission_eligible) {
            return;
        }
        let question = format!("{PERMISSION_QUESTION} to run the tool {} on: {}", p.tool.as_deref().unwrap_or(&p.title), p.command.as_deref().or(p.target.as_deref()).unwrap_or(&p.title));
        let card = s.card_id.and_then(|id| self.cached_card(id));
        self.council_start(&project, card, Subject::Permission { sid, idx }, question, cx);
    }

    fn council_start(&mut self, project: &Path, card: Option<Card>, subject: Subject, question: String, cx: &mut Context<Self>) {
        if super::is_worker_worktree(project) || !fsd_enabled(project, self.coordinator(project).is_some()) {
            return;
        }
        let id = card.as_ref().map_or(0, |c| c.id);
        let note = |text: &str| {
            tracing::info!(card = id, why = text, "council: question stays with the user");
            if let Some(c) = &card {
                crate::store::log_card("council note", c.id, "note", &format!("Council not used: {text}"));
            }
        };
        // The card's own text counts too: a spec about publishing is not the council's to approve.
        if let Some(why) = cn::guardrail(&question).or_else(|| card.as_ref().and_then(|c| cn::guardrail(&format!("{} {}", c.title, c.spec))).filter(|_| subject != Subject::Gate)) {
            return note(&format!("guardrail ({why})"));
        }
        let key = short(&question, 400);
        if !self.council.asked.insert((id, key)) {
            return;
        }
        let live = live_count(&store::read("council", |db| db.council_decisions(&project.display().to_string())).unwrap_or_default(), id);
        if id != 0 && live >= MAX_PER_CARD {
            return note("this card already had several council decisions");
        }
        if !council_fits(spent_today(project), self.council.inflight, budget(project)) {
            return note("the daily council budget is spent");
        }
        let adrs = list_adrs(project).into_iter().filter(|(_, _, status, _)| status == "accepted").map(|(n, title, _, _)| format!("ADR {n:04} {title}")).collect();
        let roster = council_roster(project);
        let job = Job { subject, project: project.to_path_buf(), card, question, adrs };
        self.council.inflight += 1;
        // Persisted before it starts: a restart finds a pending council with no end and tells the user.
        if id != 0 {
            crate::store::log_card("council pending", id, "council", &format!("{COUNCIL_PENDING}: {:?}", job.subject));
        }
        tracing::info!(card = id, subject = ?job.subject, "council: deliberating");
        cx.spawn(async move |this, cx| {
            let r = cx
                .background_executor()
                .spawn(async move {
                    let (title, spec) = job.card.as_ref().map_or((String::new(), String::new()), |c| (c.title.clone(), short(&c.spec, 3000)));
                    let q = Question { card_title: &title, card_spec: &spec, question: &job.question, adrs: &job.adrs };
                    let r = deliberate(&roster, &q, preset(&job.subject));
                    if let Ok(o) = &r {
                        add_spent(&job.project, o.tokens);
                    }
                    (job, r)
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.council.inflight -= 1;
                this.council_done(r.0, r.1, cx);
            });
        })
        .detach();
    }

    fn council_done(&mut self, job: Job, r: Result<Outcome, String>, cx: &mut Context<Self>) {
        let _g = crate::slow::guard("council_done");
        let id = job.card.as_ref().map_or(0, |c| c.id);
        if id != 0 {
            crate::store::log_card("council finished", id, "council", COUNCIL_FINISHED);
        }
        let project = job.project.display().to_string();
        let o = match r {
            Ok(o) => o,
            Err(e) => {
                tracing::warn!(card = id, error = %e, "council: no decision; the user decides");
                if id != 0 {
                    crate::store::log_card("council note", id, "note", &format!("Council could not decide: {}", short(&e, 300)));
                }
                return;
            }
        };
        let adrs: Vec<String> = vec![];
        let (title, spec) = job.card.as_ref().map_or((String::new(), String::new()), |c| (c.title.clone(), c.spec.clone()));
        let q = Question { card_title: &title, card_spec: &spec, question: &job.question, adrs: &adrs };
        let record = cn::record(&q, &o.framing, &o.votes, &o.verdict);
        let choice = format!("{}) {}", o.verdict.choice, o.framing.text(o.verdict.choice));
        tracing::info!(card = id, %choice, basis = o.verdict.basis, "council: decided");
        {
            let (p, q, ch, rec) = (project.clone(), job.question.clone(), choice.clone(), record.clone());
            store::send("council decision", move |db| db.add_council_decision(id, &p, &q, &ch, &rec).map(|_| ()));
        }
        if id != 0 {
            // A note, not a decision: the decision log feeds the consequences hold.
            crate::store::log_card("council note", id, "note", &record);
        }
        let yes = o.verdict.choice == 'B';
        // The council can take minutes: act on the card as it is now, not as it was when asked.
        let fresh = job.card.as_ref().and_then(|c| self.cached_card(c.id));
        let moved_on = matches!(job.subject, Subject::Gate | Subject::Escalation)
            && job.card.as_ref().is_some_and(|c0| !outcome_applies(&c0.lane, fresh.as_ref().map(|c| c.lane.as_str()), c0.lease_epoch, fresh.as_ref().map_or(-1, |c| c.lease_epoch)));
        if moved_on {
            let now = fresh.as_ref().map_or("gone", |c| c.lane.as_str());
            tracing::info!(card = id, lane = now, "council: outcome ignored, card moved on");
            let by = store::read("council events", |db| db.events(id)).map_or_else(|| "unknown".into(), |ev| moved_by(ev.iter().map(|e| (e.kind.as_str(), e.text.as_str()))));
            let text = format!("council decided {choice}, but the card had already moved on (now in {now}, by {by}); not applied");
            crate::store::log_card("council note", id, "note", &text);
            self.board_changed(cx);
            return;
        }
        let job = Job { card: fresh.or(job.card), ..job };
        match &job.subject {
            Subject::Permission { sid, idx } => {
                let note = self.i18n.ta(if yes { "council-allowed" } else { "council-rejected" }, &[("choice", choice.into())]);
                if let Some(s) = self.session_mut(*sid)
                    && matches!(s.t.items.get(*idx), Some(moe_core::Item::Permission(p)) if p.answer.is_none())
                {
                    crate::app::perm::answer_permission_by_council(s, *idx, yes, note);
                }
            }
            Subject::Gate => {
                if let Some(c) = job.card.as_ref().filter(|_| yes) {
                    crate::store::log_card("ack", c.id, "decision", &super::consequences::ack_mark(c));
                    // Back to the inbox: Autopilot starts it and the gate finds the acknowledgement.
                    let _ = self.move_card(c.id, "inbox", Some("Decided by council: start despite the consequences"), cx);
                }
            }
            Subject::Escalation => {
                if let Some(c) = &job.card {
                    self.council_resume(c, &record, cx);
                }
            }
        }
        self.board_changed(cx);
    }

    /// The worker that asked gets the answer and the card goes back to work; without a live
    /// worker the card returns to the inbox with the answer in its notes.
    fn council_resume(&mut self, card: &Card, record: &str, cx: &mut Context<Self>) {
        let worker = card.session_key.as_ref().and_then(|k| self.host.sessions.iter().find(|s| &s.key == k && s.role == "worker" && !s.archived)).map(|s| s.id);
        let lane = if worker.is_some() { "building" } else { "inbox" };
        if self.move_card(card.id, lane, None, cx).is_err() {
            return;
        }
        if let Some(wid) = worker {
            self.send_system(wid, format!("[moe] The council answered your question (the user can overturn it). Continue with it:\n{}", short(record, 3000)), "note", cx);
        }
    }

    /// Overturn (the `CouncilOverturn` command): the decision is marked, the card (if any) goes back to `needs_you` for
    /// the user. Refused at once when there is no such decision (`NotFound`) or it was overturned already (`Conflict`).
    /// The flag flips atomically on moe-io and everything after it depends on whether it did, so the flip is an awaited
    /// `store::call`, never a `send`, and the reply of command `rid` (client `cid`) goes out only after it landed.
    pub fn council_overturn(&mut self, cid: u64, rid: String, id: i64, cx: &mut Context<Self>) {
        let refuse = |this: &Self, code, message: &str| {
            this.hub.reply(cid, rid.clone(), Err((code, message.to_string())), ts());
            this.hub.flush(ts());
        };
        let Some((d, project)) = store::read("council decision", |db| db.council_decision(id)).flatten() else {
            tracing::info!(decision = id, "council: overturn refused, no such decision");
            return refuse(self, ErrorCode::NotFound, "there is no such council decision");
        };
        if d.overturned {
            return refuse(self, ErrorCode::Conflict, "the decision was overturned already");
        }
        cx.spawn(async move |this, cx| {
            let flipped = store::call("overturn", move |db| db.overturn_council_decision(id)).await;
            let _ = this.update(cx, move |this, cx| {
                let reply = match flipped {
                    Some(true) => {
                        this.council_overturned(d, id, cx);
                        let mut values = serde_json::Map::new();
                        values.insert("council_overturned".into(), id.into());
                        this.hub.settings_changed(Some(project), values);
                        Ok(serde_json::json!({"decision": id, "overturned": true}))
                    }
                    // Somebody else flipped it between the check and the write: the flip is the one atomic step.
                    Some(false) => Err((ErrorCode::Conflict, "the decision was overturned already".to_string())),
                    None => Err((ErrorCode::Internal, "the overturn could not be saved".to_string())),
                };
                this.hub.reply(cid, rid, reply, ts());
                this.hub.flush(ts());
            });
        })
        .detach();
    }

    fn council_overturned(&mut self, d: moe_db::CouncilDecision, id: i64, cx: &mut Context<Self>) {
        tracing::info!(decision = id, card = d.card_id, "council: decision overturned");
        if d.card_id != 0
            && let Some(c) = self.cached_card(d.card_id) {
                let (cid, mark) = (c.id, super::consequences::ack_mark(&c));
                store::send("unack", move |db| db.delete_events(cid, "decision", &mark));
                self.council.asked.retain(|(card, _)| *card != c.id);
                let was_permission = d.question.starts_with(PERMISSION_QUESTION);
                let note = format!("The user overturned the council's decision ({}). Question: {}{}", d.choice, short(&d.question, 400), if was_permission { ". The tool call was already allowed or rejected; overturning cannot undo it" } else { "" });
                let _ = self.move_card(c.id, "needs_you", Some(&note), cx);
                if let Some(wid) = c.session_key.as_ref().and_then(|k| self.host.sessions.iter().find(|s| &s.key == k && s.role == "worker" && !s.archived)).map(|s| s.id) {
                    self.send_system(wid, format!("[moe] The user overturned the council's decision ({}). Stop and wait: the user will answer this question: {}", d.choice, short(&d.question, 600)), "note", cx);
                }
            }
        // The decision list the board draws is cached: rebuild it, also when no card moved.
        self.refresh_cards_cache();
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn outcome_applies_only_to_the_state_the_council_saw() {
        use super::outcome_applies as ok;
        assert!(ok("needs_you", Some("needs_you"), 1, 1));
        assert!(!ok("needs_you", Some("building"), 1, 1));
        assert!(!ok("needs_you", Some("building"), 1, 2));
        assert!(!ok("needs_you", Some("needs_you"), 1, 2));
        assert!(!ok("needs_you", Some("inbox"), 1, 1));
        assert!(!ok("needs_you", None, 1, -1));
        assert!(!ok("building", Some("needs_you"), 1, 1));
    }

    #[test]
    fn failure_reason_skips_the_codex_banner_and_the_echoed_prompt() {
        let banner = "OpenAI Codex v0.172.0\n--------\nworkdir: /tmp\nmodel: gpt-5\nprovider: openai\napproval: never\nsandbox: read-only\n--------\nuser\nYou are the engineering member of a council.\nAnswer with A) or B).\n";
        let err = format!("{banner}mcp startup: no servers\nERROR: unexpected status 401 Unauthorized: token expired\n");
        let r = super::failure_reason("exit status: 1", "", &err);
        assert_eq!(r, "exit status: 1: ERROR: unexpected status 401 Unauthorized: token expired");
        // Nothing after the prompt: only the status, never the banner or prompt.
        assert_eq!(super::failure_reason("exit status: 1", "", banner), "exit status: 1");
        // Plain stdout message from another CLI.
        assert_eq!(super::failure_reason("exit status: 1", "Credit balance is too low\n", ""), "exit status: 1: Credit balance is too low");
        assert!(super::failure_reason("s", "", &format!("ERROR: {}", "x".repeat(900))).len() < 320);
    }

    #[test]
    fn council_codex_config_keeps_only_the_model_choice() {
        let user = "model = \"m1\"\nmodel_reasoning_effort = \"xhigh\"\nnotify = [\"x\"]\nmodel_provider = \"p\"\n[model_providers.p]\nbase_url = \"http://h\"\n[mcp_servers.a]\ncommand = \"a\"\n";
        let kept: toml::Value = super::model_config(user).parse().unwrap();
        assert_eq!(kept["model"].as_str(), Some("m1"));
        assert_eq!(kept["model_providers"]["p"]["base_url"].as_str(), Some("http://h"));
        for gone in ["mcp_servers", "notify", "model_reasoning_effort"] {
            assert!(kept.get(gone).is_none(), "{gone}");
        }
        assert_eq!(super::model_config("not toml ["), "");
    }

    use super::*;

    #[test]
    fn a_gate_council_started_after_the_move_to_needs_you_applies() {
        // The Gate path hands the council the card returned by move_card: lane needs_you, current epoch.
        let held = moe_db::Card { lane: "needs_you".into(), lease_epoch: 0, ..Default::default() };
        let now = held.clone();
        assert!(outcome_applies(&held.lane, Some(&now.lane), held.lease_epoch, now.lease_epoch));
    }

    #[test]
    fn moved_by_names_the_latest_move_or_lease() {
        let ev = [("move", "needs_you → building"), ("lease", "leased to k (epoch 2, attempt 1)"), ("note", "x")];
        assert_eq!(moved_by(ev.iter().copied()), "leased to k (epoch 2, attempt 1)");
        assert_eq!(moved_by([("note", "x")].into_iter()), "unknown");
    }

    #[test]
    fn a_council_outcome_only_acts_on_a_card_still_in_needs_you() {
        for lane in ["inbox", "building", "validating", "ready", "done"] {
            assert!(!outcome_applies("needs_you", Some(lane), 1, 1), "{lane}");
        }
        assert!(!outcome_applies("needs_you", None, 1, -1), "a card that vanished is not acted on");
    }

    #[test]
    fn overturned_decisions_do_not_count_against_a_card() {
        let db = moe_db::Db::memory().unwrap();
        let a = db.add_council_decision(5, "p", "q1", "A) x", "r").unwrap();
        db.add_council_decision(5, "p", "q2", "B) y", "r").unwrap();
        db.add_council_decision(6, "p", "q3", "A) z", "r").unwrap();
        assert_eq!(live_count(&db.council_decisions("p").unwrap(), 5), 2);
        db.overturn_council_decision(a).unwrap();
        assert_eq!(live_count(&db.council_decisions("p").unwrap(), 5), 1);
    }

    #[test]
    fn the_budget_counts_councils_still_running() {
        let one = CALLS * CALL_ESTIMATE;
        assert!(council_fits(0, 0, one));
        assert!(!council_fits(0, 1, one), "one in flight already takes the whole budget");
        assert!(council_fits(0, 4, 5 * one));
        assert!(!council_fits(0, 5, 5 * one), "five concurrent escalations no longer all pass");
        assert!(!council_fits(one, 0, one));
    }

    #[test]
    fn output_paths_differ_per_call() {
        assert_ne!(output_path("a"), output_path("a"));
    }

    #[test]
    fn parallel_spent_updates_are_not_lost() {
        let dir = moe_tmp::TempPath::new("moe-spent-test", "");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.db");
        moe_db::Db::open(&path).unwrap();
        let hs: Vec<_> = (0..8).map(|_| { let p = path.clone(); std::thread::spawn(move || { let db = moe_db::Db::open(&p).unwrap(); for _ in 0..25 { db.add_to_setting("k", 10).unwrap(); } }) }).collect();
        for h in hs { h.join().unwrap(); }
        assert_eq!(moe_db::Db::open(&path).unwrap().setting("k").unwrap().as_deref(), Some("2000"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_gate_and_permission_framings_make_the_conservative_option_a() {
        for s in [Subject::Gate, Subject::Permission { sid: 1, idx: 0 }] {
            let f = preset(&s).unwrap();
            assert_eq!((f.conservative(), f.options.len(), f.guarded), ('A', 2, false));
        }
        assert!(preset(&Subject::Escalation).is_none(), "free text is framed by a model");
    }

}
