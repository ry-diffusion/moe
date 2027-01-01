//! FSD council (ADR 0029, card #152): with FSD on for a project, open questions go to three
//! members of mixed agents/models instead of waiting for the user. The pure parts (guardrails,
//! prompts, tally, budget) are in moe-core; here: the model calls, the budget, the triggers
//! and what a decision does. Any failure leaves the question with the user, as before.
//!
//! Sources: a worker's or Moe's question that sent a card to `needs_you`, the consequences gate,
//! and a worker's tool-permission prompt. An `AskUserQuestion` form goes to the council only when it is the orchestrator's,
//! FSD is on and it is not the user's own to answer (ADR 0069, amending 0029): a worker's or a chat's form never does.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use moe_acp::AgentKind;
use moe_core::council::{self as cn, Answer, Engine, Framing, Member, Opt, Question};
use moe_db::Card;

use crate::host::Host;
use crate::store;
use super::{autopilot_enabled, project_key, short};

/// Event timestamp (ms) of a reply sent from a task.
pub fn ts() -> u64 {
    u64::try_from(moe_db::now()).unwrap_or(0) * 1000
}

pub const PERMISSION_QUESTION: &str = "The worker asks to run the tool ";
pub const TIMEOUT: Duration = Duration::from_secs(150);
/// A card that already had this many live council decisions waits for the user.
pub const MAX_PER_CARD: usize = 3;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
    /// A free-text question for the card's worker.
    Escalation,
    /// The consequences gate: start the card anyway?
    Gate,
    /// A worker's tool-permission prompt.
    Permission { sid: u64, idx: usize },
    /// The orchestrator's `AskUserQuestion` form (ADR 0069): the options of the form are the framing.
    Form { sid: u64, idx: usize, options: Vec<String> },
}

/// Council decisions of a card that the user has not overturned.
pub fn live_count(decisions: &[moe_db::CouncilDecision], card: i64) -> usize {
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


/// The plan's usage limit as a council sees it (card #707): the reset moment (unix seconds) when `msg` is a plan limit.
/// The same checks and the same reset parser the sessions use (`moe_core::sleep`), not a second one.
pub fn limit_until(msg: &str, now: i64) -> Option<i64> {
    (moe_core::sleep::is_plan_limit(msg) || moe_core::sleep::is_codex_plan_limit(msg)).then(|| moe_core::sleep::choose_until(None, moe_core::sleep::parse_reset(msg, now, None), now))
}

/// "the plan's usage limit is reached (resets 13:00)": why a question stays with the user.
pub fn limit_note(until: i64) -> String {
    format!("the plan's usage limit is reached (resets {})", moe_core::sleep::clock(until, None))
}

// ---- the model calls ---------------------------------------------------------------------

/// Unique per call: concurrent councils (and members of one) must never read or delete each other's answer.
pub fn output_path(role: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::env::temp_dir().join(format!("moe-council-{}-{}-{}.txt", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed), role))
}

pub fn run_member(m: &Member, prompt: &str) -> Result<String, String> {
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
pub fn failure_reason(status: &str, stdout: &str, stderr: &str) -> String {
    let lines: Vec<&str> = stderr.lines().chain(stdout.lines()).map(str::trim).filter(|l| !l.is_empty()).collect();
    // The plan's limit says so in its own words (and when it resets): keep that line, `council_finished` reads it.
    if let Some(l) = lines.iter().find(|l| l.len() < 400 && limit_until(l, 0).is_some()) {
        return (*l).to_owned();
    }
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
pub static CODEX_HOME: std::sync::OnceLock<Result<PathBuf, String>> = std::sync::OnceLock::new();

/// A `CODEX_HOME` for council members: the user's login and model choice, none of their MCP servers, hooks or notify.
pub fn council_codex_home() -> Result<PathBuf, String> {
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
pub fn link(from: &Path, to: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(from, to).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
pub fn link(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::copy(from, to).map(drop).map_err(|e| e.to_string())
}

/// Only the keys that pick the model and how to reach it, from the user's codex config.
pub fn model_config(user: &str) -> String {
    let Ok(toml::Value::Table(t)) = user.parse::<toml::Value>() else { return String::new() };
    let kept: toml::map::Map<String, toml::Value> = t.into_iter().filter(|(k, _)| matches!(k.as_str(), "model" | "model_provider" | "model_providers" | "service_tier")).collect();
    toml::to_string(&kept).unwrap_or_default()
}

/// The result of a council: what was asked, who voted, what won.
pub struct Outcome {
    pub framing: Framing,
    pub votes: Vec<(String, Answer)>,
    pub verdict: cn::Verdict,
    pub tokens: i64,
}

/// One round: every member answers in parallel; a member that fails or answers badly is out.
pub fn round(roster: &[Member], q: &Question, f: &Framing, previous: &[(String, Answer)], tokens: &mut i64, limit: &mut Option<String>) -> Vec<(String, Answer)> {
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
            Err(e) => {
                tracing::warn!(role, error = %e, "council: member out");
                if limit_until(&e, 0).is_some() {
                    limit.get_or_insert(e);
                }
            }
        }
    }
    votes
}

impl Host {
    /// Who sits on this project's council: the default roster with the picks from the board (`council_<role>_agent`, `_grade` and `_model`).
    pub fn council_roster(&self, project: &Path) -> Vec<Member> {
        let (claude, codex) = (moe_acp::which("claude").is_some(), moe_acp::which("codex").is_some());
        cn::roster_with(claude, codex, |role| {
            let pick = |what: &str| super::project_pick(project, &format!("council_{role}_{what}"));
            let chose = match pick("agent").as_deref() {
                Some("claude") => Some((Engine::Claude, AgentKind::Claude)),
                Some("codex") => Some((Engine::Codex, AgentKind::Codex)),
                _ => None,
            };
            let Some(grade) = pick("grade").as_deref().and_then(super::picks::grade_named) else {
                return Some((chose?.0, pick("model").unwrap_or_default()));
            };
            let runs = self.runs(chose.map(|c| c.1), grade, AgentKind::Claude);
            // The council has no Antigravity: Claude does it.
            let (engine, model) = match runs.agent {
                AgentKind::Codex => (Engine::Codex, runs.model),
                AgentKind::Claude => (Engine::Claude, runs.model),
                AgentKind::Agy => (Engine::Claude, super::picks::profile_model(grade, AgentKind::Claude)),
            };
            Some((engine, model.unwrap_or_default()))
        })
    }
}

pub fn deliberate(roster: &[Member], q: &Question, preset: Option<Framing>) -> Result<Outcome, String> {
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
    // A member that hit the plan's usage limit ends the council: it does not decide with the rest (card #707).
    let mut limit = None;
    let first_round = round(roster, q, &framing, &[], &mut tokens, &mut limit);
    if let Some(e) = limit {
        return Err(e);
    }
    // Only members that answered get a rebuttal round: one that timed out would just time out again.
    let answered: Vec<Member> = roster.iter().filter(|m| first_round.iter().any(|(r, _)| r == m.role)).cloned().collect();
    let votes = if first_round.len() < 2 { first_round } else { round(&answered, q, &framing, &first_round, &mut tokens, &mut limit) };
    if let Some(e) = limit {
        return Err(e);
    }
    // A member that fell out in the rebuttal round keeps its first answer.
    let votes: Vec<_> = roster.iter().filter_map(|m| votes.iter().find(|(r, _)| r == m.role).cloned()).collect();
    let verdict = cn::tally(&votes, &framing).ok_or("fewer than two members answered")?;
    Ok(Outcome { framing, votes, verdict, tokens })
}

pub fn preset(subject: &Subject) -> Option<Framing> {
    let opts = |no: &str, yes: &str| Framing { options: vec![Opt { letter: 'A', text: no.into(), conservative: true }, Opt { letter: 'B', text: yes.into(), conservative: false }], guarded: false };
    match subject {
        Subject::Escalation => None,
        Subject::Gate => Some(opts("Do not start the card; keep it waiting for the user", "Start the card, applying the listed mitigations")),
        Subject::Permission { .. } => Some(opts("Reject this tool call", "Allow this tool call once")),
        // The form's own options, the first one standing for the conservative side (a tie never decides a form: see `council_finished`).
        Subject::Form { options, .. } => Some(Framing { options: options.iter().zip('A'..).map(|(text, letter)| Opt { letter, text: text.clone(), conservative: letter == 'A' }).collect(), guarded: false }),
    }
}

/// "B 2 · A 1": how the members voted, for the visible record of a form.
pub fn score(votes: &[(String, Answer)], f: &Framing) -> String {
    f.options.iter().map(|o| (o.letter, votes.iter().filter(|(_, a)| a.choice == o.letter).count())).filter(|(_, n)| *n > 0).map(|(l, n)| format!("{l} {n}")).collect::<Vec<_>>().join(" · ")
}

// ---- triggers and effects ----------------------------------------------------------------

pub struct Job {
    pub subject: Subject,
    pub project: PathBuf,
    pub card: Option<Card>,
    pub question: String,
    pub adrs: Vec<String>,
}

/// What [`Host::council_admit`] decided about a question.
pub enum Admit {
    /// Nothing to do: FSD is off, the question was asked before, or the card is a worker's own worktree.
    Ignore,
    /// The question stays with the user; the reason is already on the card's log.
    StaysWithUser,
    /// Deliberate: the shell runs [`Run::deliberate`] off the UI thread and hands the result to [`Host::council_finished`].
    Run(Run),
}

/// A council admitted to run: the job and the members, counted in flight until [`Host::council_finished`].
pub struct Run {
    pub job: Job,
    pub roster: Vec<Member>,
}

impl Run {
    /// The model calls, blocking: run it on a background thread.
    pub fn deliberate(self) -> (Job, Result<Outcome, String>) {
        let Run { job, roster } = self;
        let (title, spec) = job.card.as_ref().map_or((String::new(), String::new()), |c| (c.title.clone(), short(&c.spec, 3000)));
        let q = Question { card_title: &title, card_spec: &spec, question: &job.question, adrs: &job.adrs };
        let r = deliberate(&roster, &q, preset(&job.subject));
        (job, r)
    }
}

/// What a finished council asks the shell to do (the verdict is already stored and logged).
pub enum Action {
    /// No decision came out of the council (a failure, already logged): nothing changes, nothing repaints.
    Failed,
    /// The card moved on while the council deliberated (noted on its log): not applied.
    MovedOn,
    /// Answer the orchestrator's form with option `pick`; `note` is the visible record with the tally.
    Form { sid: u64, idx: usize, pick: usize, note: String },
    /// Answer the worker's permission prompt.
    Permission { sid: u64, idx: usize, yes: bool, choice: String },
    /// The gate was approved: move the card back to the inbox so Autopilot starts it.
    StartCard { card: Card },
    /// An escalation was answered: resume the card ([`Host::resume_plan`]) with the record.
    Resume { card: Card, record: String },
    /// Decided, nothing to apply (the council said no, or the card is gone).
    Recorded,
}

/// Where a card goes after a council answered its worker's question.
pub struct ResumePlan {
    /// The live worker that asked, when there is one.
    pub worker: Option<u64>,
    pub lane: &'static str,
}

/// Why an overturn is refused.
#[derive(Debug, PartialEq, Eq)]
pub enum OverturnRefusal {
    NoSuchDecision,
    AlreadyOverturned,
}

impl From<OverturnRefusal> for moe_proto::ProtoError {
    fn from(e: OverturnRefusal) -> Self {
        use moe_proto::{ErrorCode, Reason};
        match e {
            OverturnRefusal::NoSuchDecision => Self::because(ErrorCode::NotFound, Reason::DecisionNotFound, "there is no such council decision"),
            OverturnRefusal::AlreadyOverturned => Self::because(ErrorCode::Conflict, Reason::AlreadyOverturned, "the decision was overturned already"),
        }
    }
}

/// What an overturn that landed asks the shell to do.
pub struct OverturnPlan {
    /// The card to send back to `needs_you` with `note`, when the decision had one.
    pub card: Option<(Card, String)>,
    /// The live worker to tell to stop and wait.
    pub worker: Option<(u64, String)>,
}

impl Host {
    /// Sends a question that is waiting for the user to the council, when FSD is on and the guardrails and
    /// the per-card limit allow (ADR 0029; the plan's own usage limit is the only ceiling, ADR 0043 amended). Counts the council as running until [`Host::council_finished`].
    pub fn council_admit(&mut self, project: &Path, card: Option<Card>, subject: Subject, question: String) -> Admit {
        if super::is_worker_worktree(project) || !fsd_enabled(project, self.coordinator(project).is_some()) {
            return Admit::Ignore;
        }
        let id = card.as_ref().map_or(0, |c| c.id);
        let stays = |text: &str| {
            tracing::info!(card = id, why = text, "council: question stays with the user");
            if let Some(c) = &card {
                store::log_card("council note", c.id, "note", &format!("Council not used: {text}"));
            }
            Admit::StaysWithUser
        };
        // The card's own text counts too: a spec about publishing is not the council's to approve.
        if let Some(why) = cn::guardrail(&question).or_else(|| card.as_ref().and_then(|c| cn::guardrail(&format!("{} {}", c.title, c.spec))).filter(|_| subject != Subject::Gate)) {
            return stays(&format!("guardrail ({why})"));
        }
        if !self.council.asked.insert((id, short(&question, 400))) {
            return Admit::Ignore;
        }
        let live = live_count(&store::read("council", |db| db.council_decisions(&project.display().to_string())).unwrap_or_default(), id);
        if id != 0 && live >= MAX_PER_CARD {
            return stays("this card already had several council decisions");
        }
        // The limit is the plan's (card #707): when a member already came back with the usage limit, no more calls until it resets.
        let now = moe_db::now();
        if let Some(until) = self.council.limit_until.filter(|u| *u > now) {
            self.council_limited(card.as_ref(), &subject, until);
            return stays(&limit_note(until));
        }
        let adrs = super::list_adrs(project).into_iter().filter(|(_, _, status, _)| status == "accepted").map(|(n, title, _, _)| format!("ADR {n:04} {title}")).collect();
        let roster = self.council_roster(project);
        let job = Job { subject, project: project.to_path_buf(), card, question, adrs };
        self.council.inflight += 1;
        // Persisted before it starts: a restart finds a pending council with no end and tells the user.
        if id != 0 {
            store::log_card("council pending", id, "council", &format!("{}: {:?}", super::resume::COUNCIL_PENDING, job.subject));
        }
        tracing::info!(card = id, subject = ?job.subject, "council: deliberating");
        Admit::Run(Run { job, roster })
    }

    /// A question of `card` stays with the user because of the plan's limit: remember to hand it back when the limit resets.
    /// Only escalations and gate holds are the card's own waiting in `needs_you`; a form or a permission prompt is not.
    fn council_limited(&mut self, card: Option<&Card>, subject: &Subject, until: i64) {
        if let Some(c) = card.filter(|_| matches!(subject, Subject::Escalation | Subject::Gate)) {
            self.council.limited.insert(c.id, (until, c.lease_epoch));
        }
    }

    /// The plan's limit reset (called by every Autopilot tick): a card that went to `needs_you` only because the council could not run
    /// goes back to the inbox with a note and may be asked again. A card the user or anyone else moved meanwhile is left alone.
    pub fn council_limit_reset(&mut self, now: i64) {
        if self.council.limit_until.is_some_and(|u| u <= now) {
            self.council.limit_until = None;
        }
        let due: Vec<(i64, i64)> = self.council.limited.iter().filter(|(_, (until, _))| *until <= now).map(|(id, (_, epoch))| (*id, *epoch)).collect();
        for (id, epoch) in due {
            self.council.limited.remove(&id);
            let Some(c) = self.cached_card(id) else { continue };
            if c.lane != "needs_you" || c.lease_epoch != epoch {
                continue;
            }
            self.council.asked.retain(|(card, _)| *card != id);
            if self.council_moves(id, "inbox", Some("The plan's usage limit was reset: the council can answer this question again")) {
                tracing::info!(card = id, "council: the plan's limit reset, the card is back in the inbox");
            }
        }
    }

    /// A council ended: stores its verdict and decides what the shell applies. The council can take minutes, so the
    /// outcome applies to the card as it is now, not as it was when asked (the lane and the lease epoch must still match).
    pub fn council_finished(&mut self, job: Job, r: Result<Outcome, String>) -> Action {
        self.council.inflight = self.council.inflight.saturating_sub(1);
        let id = job.card.as_ref().map_or(0, |c| c.id);
        if id != 0 {
            store::log_card("council finished", id, "council", super::resume::COUNCIL_FINISHED);
        }
        let project = job.project.display().to_string();
        let o = match r {
            Ok(o) => o,
            Err(e) if limit_until(&e, moe_db::now()).is_some() => {
                let until = limit_until(&e, moe_db::now()).unwrap_or_default();
                tracing::warn!(card = id, until, "council: the plan's usage limit is reached; the user decides until it resets");
                self.council.limit_until = Some(until);
                self.council_limited(job.card.as_ref(), &job.subject, until);
                if id != 0 {
                    store::log_card("council note", id, "note", &format!("Council not used: {}", limit_note(until)));
                }
                return Action::Failed;
            }
            Err(e) => {
                tracing::warn!(card = id, error = %e, "council: no decision; the user decides");
                if id != 0 {
                    store::log_card("council note", id, "note", &format!("Council could not decide: {}", short(&e, 300)));
                }
                return Action::Failed;
            }
        };
        // A form is decided by a clear majority only: a tie or low confidence leaves it with the user (ADR 0069).
        if matches!(job.subject, Subject::Form { .. }) && o.verdict.basis != "majority" {
            tracing::info!(basis = o.verdict.basis, "council: form not decided, the user answers");
            return Action::Failed;
        }
        let adrs: Vec<String> = vec![];
        let (title, spec) = job.card.as_ref().map_or((String::new(), String::new()), |c| (c.title.clone(), c.spec.clone()));
        let q = Question { card_title: &title, card_spec: &spec, question: &job.question, adrs: &adrs };
        let record = cn::record(&q, &o.framing, &o.votes, &o.verdict);
        let choice = format!("{}) {}", o.verdict.choice, o.framing.text(o.verdict.choice));
        tracing::info!(card = id, %choice, basis = o.verdict.basis, "council: decided");
        {
            let (p, q, ch, rec) = (project, job.question.clone(), choice.clone(), record.clone());
            store::send("council decision", move |db| db.add_council_decision(id, &p, &q, &ch, &rec).map(|_| ()));
        }
        if id != 0 {
            // A note, not a decision: the decision log feeds the consequences hold.
            store::log_card("council note", id, "note", &record);
        }
        let yes = o.verdict.choice == 'B';
        let fresh = job.card.as_ref().and_then(|c| self.cached_card(c.id));
        let moved_on = matches!(job.subject, Subject::Gate | Subject::Escalation)
            && job.card.as_ref().is_some_and(|c0| !outcome_applies(&c0.lane, fresh.as_ref().map(|c| c.lane.as_str()), c0.lease_epoch, fresh.as_ref().map_or(-1, |c| c.lease_epoch)));
        if moved_on {
            let now = fresh.as_ref().map_or("gone", |c| c.lane.as_str());
            tracing::info!(card = id, lane = now, "council: outcome ignored, card moved on");
            let by = store::read("council events", |db| db.events(id)).map_or_else(|| "unknown".into(), |ev| moved_by(ev.iter().map(|e| (e.kind.as_str(), e.text.as_str()))));
            store::log_card("council note", id, "note", &format!("council decided {choice}, but the card had already moved on (now in {now}, by {by}); not applied"));
            return Action::MovedOn;
        }
        let card = fresh.or(job.card);
        match job.subject {
            Subject::Form { sid, idx, .. } => {
                let score = score(&o.votes, &o.framing);
                let note = self.i18n.ta("council-form-decided", &[("choice", choice.into()), ("score", score.into())]);
                Action::Form { sid, idx, pick: usize::from(u8::try_from(o.verdict.choice).unwrap_or(b'A') - b'A'), note }
            }
            Subject::Permission { sid, idx } => Action::Permission { sid, idx, yes, choice },
            Subject::Gate => match card.filter(|_| yes) {
                Some(c) => {
                    store::log_card("ack", c.id, "decision", &super::consequences::ack_mark(&c));
                    Action::StartCard { card: c }
                }
                None => Action::Recorded,
            },
            Subject::Escalation => card.map_or(Action::Recorded, |card| Action::Resume { card, record }),
        }
    }

    /// The worker that asked gets the answer and the card goes back to work; without a live worker the card returns to the
    /// inbox with the answer in its notes.
    pub fn resume_plan(&self, card: &Card) -> ResumePlan {
        let worker = self.live_worker_of(card);
        ResumePlan { worker, lane: if worker.is_some() { "building" } else { "inbox" } }
    }

    /// A question waiting for the user goes to the council for `card` (card #511): admitted, deliberated off the actor, decided back on it.
    pub fn council_consider(&mut self, card: Card, subject: Subject, question: String) {
        let project = PathBuf::from(&card.project);
        self.council_start(&project, Some(card), subject, question);
    }

    /// The whole council on the actor (card #511, ADR 0052): [`Self::council_admit`] decides (guardrails, per-card limit, the plan's
    /// usage limit), the model calls run on a blocking thread, and the end comes back as a mailbox message ([`Self::council_done`]). Nothing
    /// here waits and the shell is told only through [`crate::work::Done`].
    pub fn council_start(&mut self, project: &Path, card: Option<Card>, subject: Subject, question: String) {
        let Admit::Run(run) = self.council_admit(project, card, subject, question) else { return };
        let Some(me) = self.mailbox.clone() else {
            // No actor to land on: the council counted itself in flight at admit; give the slot back.
            self.council.inflight = self.council.inflight.saturating_sub(1);
            tracing::debug!("council not started: the host has no mailbox");
            return;
        };
        self.runtime
            .spawn(async move {
                let (job, r) = smol::unblock(move || run.deliberate()).await;
                me.post_named("council_done", move |h| h.council_done(job, r));
            })
            .detach();
    }

    /// A council ended (one actor message): the verdict is stored, and what it does to the card, the worker and the board is applied here.
    /// What only the shell can do (tell a worker, repaint) is parked in [`crate::work::Done`].
    pub fn council_done(&mut self, job: Job, r: Result<Outcome, String>) {
        match self.council_finished(job, r) {
            Action::Failed => return,
            Action::MovedOn | Action::Recorded => {}
            Action::Form { sid, idx, pick, note } => {
                let _ = self.edit(sid, crate::edit::SessionEdit::CouncilForm { idx, pick, note });
            }
            Action::Permission { sid, idx, yes, choice } => {
                let note = self.i18n.ta(if yes { "council-allowed" } else { "council-rejected" }, &[("choice", choice.into())]);
                let _ = self.edit(sid, crate::edit::SessionEdit::CouncilAnswer { idx, yes, note });
            }
            // Back to the inbox: Autopilot starts it and the gate finds the acknowledgement.
            Action::StartCard { card } => {
                self.council_moves(card.id, "inbox", Some("Decided by council: start despite the consequences"));
            }
            Action::Resume { card, record } => {
                let plan = self.resume_plan(&card);
                if self.council_moves(card.id, plan.lane, None)
                    && let Some(wid) = plan.worker
                {
                    let text = format!("[moe] The council answered your question (the user can overturn it). Continue with it:\n{}", short(&record, 3000));
                    self.send_system(wid, text, "note");
                }
            }
        }
        self.board_dirty();
    }

    /// The council's move of a card: the Host moves and plans, the shell runs what follows (parked). `false` when the Host refused it.
    fn council_moves(&mut self, id: i64, lane: &str, note: Option<&str>) -> bool {
        match self.move_card_planned(id, lane, note) {
            Ok(moved) => {
                self.park_card_moved(moved);
                true
            }
            Err(e) => {
                tracing::warn!(card = id, lane, error = %e, "council: the card was not moved");
                false
            }
        }
    }

    fn live_worker_of(&self, card: &Card) -> Option<u64> {
        card.session_key.as_ref().and_then(|k| self.sessions.iter().find(|s| &s.key == k && s.role == "worker" && !s.archived)).map(|s| s.id)
    }

    /// A prompt that is still open after the rules and the mode, at `idx` of `sid` in `project`: the council answers it when it is the council's
    /// to answer (FSD, #152).
    pub fn council_on_prompt(&mut self, project: &Path, sid: u64, idx: usize) {
        if let Some((question, options)) = self.form_question(sid, idx) {
            self.council_start(project, None, Subject::Form { sid, idx, options }, question);
            return;
        }
        let Some((question, card_id)) = self.permission_question(sid, idx) else { return };
        let card = card_id.and_then(|id| self.cached_card(id));
        self.council_start(project, card, Subject::Permission { sid, idx }, question);
    }

    /// The question the council would be asked for a worker's tool-permission prompt (`idx` of its transcript) and the worker's card; `None`
    /// when the prompt is not the council's to answer (not a worker, answered, a question, or a tool the guardrails keep for the user).
    pub fn permission_question(&self, sid: u64, idx: usize) -> Option<(String, Option<i64>)> {
        let s = self.sessions.iter().find(|s| s.id == sid).filter(|s| s.role == "worker")?;
        let Some(moe_core::Item::Permission(p)) = s.t.items.get(idx).filter(|it| matches!(it, moe_core::Item::Permission(p) if p.answer.is_none() && p.questions.is_empty())) else { return None };
        // Default-deny: Bash, network and MCP tools can publish or delete; the user answers those.
        if !p.tool.as_deref().is_some_and(moe_core::council::permission_eligible) {
            return None;
        }
        let question = format!("{} to run the tool {} on: {}", PERMISSION_QUESTION, p.tool.as_deref().unwrap_or(&p.title), p.command.as_deref().or(p.target.as_deref()).unwrap_or(&p.title));
        Some((question, s.card_id))
    }

    /// The council's question for an orchestrator's `AskUserQuestion` form (`idx` of its transcript) and its framing options; `None` when the form
    /// is not the council's to answer: not the orchestrator's, already answered, several questions or a multi-select, or a question the
    /// orchestrator marked as the user's (the reserved header, ADR 0069). The guardrails run on the question text, which carries every option.
    pub fn form_question(&self, sid: u64, idx: usize) -> Option<(String, Vec<String>)> {
        let s = self.sessions.iter().find(|s| s.id == sid).filter(|s| s.role == "coordinator")?;
        let Some(moe_core::Item::Permission(p)) = s.t.items.get(idx).filter(|it| matches!(it, moe_core::Item::Permission(p) if p.council_answerable())) else { return None };
        let q = &p.questions[0];
        let options: Vec<String> = q.options.iter().map(|(l, d)| if d.is_empty() { l.clone() } else { format!("{l}: {d}") }).collect();
        let listed = options.iter().zip('A'..).map(|(o, l)| format!("{l}) {o}")).collect::<Vec<_>>().join("\n");
        Some((format!("The orchestrator asks the user: {}\nOptions:\n{listed}", q.question), options))
    }

    /// Checks an overturn before the atomic flip: the decision and its project, or why it is refused.
    pub fn overturn_check(&self, id: i64) -> Result<(moe_db::CouncilDecision, String), OverturnRefusal> {
        let Some((d, project)) = store::read("council decision", |db| db.council_decision(id)).flatten() else {
            tracing::info!(decision = id, "council: overturn refused, no such decision");
            return Err(OverturnRefusal::NoSuchDecision);
        };
        if d.overturned {
            return Err(OverturnRefusal::AlreadyOverturned);
        }
        Ok((d, project))
    }

    /// The flip landed: the acknowledgement is withdrawn, the question may be asked again, and the card (if any) goes back
    /// to `needs_you` for the user. The shell moves it and tells the worker.
    pub fn overturned(&mut self, d: &moe_db::CouncilDecision, id: i64) -> OverturnPlan {
        tracing::info!(decision = id, card = d.card_id, "council: decision overturned");
        if d.card_id == 0 {
            return OverturnPlan { card: None, worker: None };
        }
        let Some(c) = self.cached_card(d.card_id) else { return OverturnPlan { card: None, worker: None } };
        let (cid, mark) = (c.id, super::consequences::ack_mark(&c));
        store::send("unack", move |db| db.delete_events(cid, "decision", &mark));
        self.council.asked.retain(|(card, _)| *card != c.id);
        let was_permission = d.question.starts_with(PERMISSION_QUESTION);
        let note = format!("The user overturned the council's decision ({}). Question: {}{}", d.choice, short(&d.question, 400), if was_permission { ". The tool call was already allowed or rejected; overturning cannot undo it" } else { "" });
        let worker = self.live_worker_of(&c).map(|wid| (wid, format!("[moe] The user overturned the council's decision ({}). Stop and wait: the user will answer this question: {}", d.choice, short(&d.question, 600))));
        OverturnPlan { card: Some((c, note)), worker }
    }
}

/// Who moved the card on: the latest move or lease event in its log (text only, newest last).
pub fn moved_by<'a>(events: impl DoubleEndedIterator<Item = (&'a str, &'a str)>) -> String {
    events.rev().find(|(k, _)| matches!(*k, "move" | "lease")).map_or_else(|| "unknown".into(), |(_, t)| short(t, 160))
}

/// A council outcome is valid only for the state it saw (#277's idea): it may act on a card only
/// while the card is still where the council started (waiting for the user) and nobody took the
/// lease since (a new lease bumps the epoch). `None` for the lane means the card is gone.
pub fn outcome_applies(lane_start: &str, lane_now: Option<&str>, epoch_start: i64, epoch_now: i64) -> bool {
    lane_now == Some("needs_you") && lane_now == Some(lane_start) && epoch_start == epoch_now
}

#[cfg(test)]
mod moved_on_tests {
    use super::outcome_applies;

    /// Card #486: the council ends after a hand move to building: its "start" is ignored (no second worker).
    #[test]
    fn a_start_after_a_manual_move_to_building_is_ignored() {
        assert!(outcome_applies("needs_you", Some("needs_you"), 1, 1));
        assert!(!outcome_applies("needs_you", Some("building"), 1, 1));
    }
}

#[cfg(test)]
mod host_tests {
    use super::*;
    use crate::host::tests::ONE_AT_A_TIME;
    use moe_acp::AgentKind;
    use moe_core::Level;

    /// A host whose project has an orchestrator (so FSD's Autopilot condition holds) and FSD on, over temp state only.
    fn fsd_host(tag: &str) -> (Host, PathBuf) {
        let project = std::env::temp_dir().join(format!("moe-council-host-test-{tag}-{}", std::process::id()));
        let mut h = Host::new();
        let mut s = crate::session::Session::new(2, AgentKind::Claude, project.clone(), Level::default());
        s.role = "coordinator".into();
        h.sessions = vec![s].into();
        set_fsd(&project, true);
        store::flush();
        (h, project)
    }

    fn card(id: i64, project: &Path, lane: &str) -> Card {
        Card { id, project: project.display().to_string(), lane: lane.into(), title: "t".into(), spec: "s".into(), ..Default::default() }
    }

    fn gate_outcome(choice: char) -> Outcome {
        Outcome { framing: preset(&Subject::Gate).unwrap(), votes: vec![], verdict: cn::Verdict { choice, basis: "majority", dissent: vec![] }, tokens: 0 }
    }

    const LIMIT: &str = "You've hit your usage limit. Try again at 7:08 PM.";

    /// Card #707: no daily budget. Councils are admitted one after another (each its own question) however many are in flight.
    #[test]
    fn no_daily_budget_stops_a_council_only_the_plan_limit_does() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("nobudget");
        for n in 0..5 {
            assert!(matches!(h.council_admit(&project, None, Subject::Escalation, format!("which way {n}?")), Admit::Run(_)));
        }
        assert_eq!(h.council.inflight, 5);
        assert!(matches!(h.council_admit(&project, None, Subject::Escalation, "which way 0?".into()), Admit::Ignore), "the same question is not asked twice");
    }

    /// A member with the usage limit leaves the question with the user and says when it resets; nothing is counted in flight.
    #[test]
    fn a_member_at_the_plan_limit_leaves_the_question_with_the_user_with_the_note() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("limit");
        let held = card(777_101, &project, "needs_you");
        let Admit::Run(run) = h.council_admit(&project, Some(held), Subject::Escalation, "q1".into()) else { panic!("admitted") };
        assert!(matches!(h.council_finished(run.job, Err(LIMIT.into())), Action::Failed));
        assert_eq!(h.council.inflight, 0);
        let until = h.council.limit_until.expect("the limit is remembered");
        assert!(until > moe_db::now());
        let ev = store::read("events", |db| db.events(777_101)).unwrap_or_default();
        store::flush();
        let note = format!("Council not used: {}", limit_note(until));
        assert!(note.contains("the plan's usage limit is reached (resets "), "{note}");
        assert!(store::read("events", |db| db.events(777_101)).unwrap_or_default().iter().chain(ev.iter()).any(|e| e.kind == "note" && e.text == note));
        // Until it resets no member is called: the next question stays with the user, with the same reason.
        assert!(matches!(h.council_admit(&project, None, Subject::Escalation, "q2".into()), Admit::StaysWithUser));
        assert_eq!(h.council.inflight, 0);
    }

    /// The other brakes hold while the plan is at its limit: no loop of asking, guardrail first, the per-card cap, one question once.
    #[test]
    fn the_other_brakes_hold_when_the_plan_runs_out() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("brakes");
        h.council.limit_until = Some(moe_db::now() + 3_600);
        assert!(matches!(h.council_admit(&project, None, Subject::Escalation, "should we git push --force to main and delete the production database?".into()), Admit::StaysWithUser), "guardrail");
        assert!(matches!(h.council_admit(&project, None, Subject::Escalation, "q".into()), Admit::StaysWithUser));
        assert!(matches!(h.council_admit(&project, None, Subject::Escalation, "q".into()), Admit::Ignore), "asked: once");
        assert_eq!(h.council.inflight, 0, "inflight: nothing ran");
    }

    #[test]
    fn fsd_off_or_a_guardrail_keeps_the_question_with_the_user() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("off");
        set_fsd(&project, false);
        store::flush();
        assert!(matches!(h.council_admit(&project, None, Subject::Escalation, "q".into()), Admit::Ignore));
        set_fsd(&project, true);
        store::flush();
        assert!(matches!(h.council_admit(&project, None, Subject::Escalation, "should we git push --force to main and delete the production database?".into()), Admit::StaysWithUser));
        assert_eq!(h.council.inflight, 0);
    }

    #[test]
    fn a_failed_council_changes_nothing_and_frees_its_slot() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("fail");
        let Admit::Run(run) = h.council_admit(&project, None, Subject::Escalation, "q1".into()) else { panic!("admitted") };
        assert_eq!(h.council.inflight, 1);
        assert!(matches!(h.council_finished(run.job, Err("no cli".into())), Action::Failed));
        assert_eq!(h.council.inflight, 0);
    }

    #[test]
    fn a_gate_yes_acknowledges_and_starts_the_card_only_while_it_still_waits() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("gate");
        let held = card(777_001, &project, "needs_you");
        h.put_card_in_cache(&held);
        let job = || Job { subject: Subject::Gate, project: project.clone(), card: Some(held.clone()), question: "start?".into(), adrs: vec![] };
        h.council.inflight = 2;
        match h.council_finished(job(), Ok(gate_outcome('B'))) {
            Action::StartCard { card } => assert_eq!(card.id, 777_001),
            _ => panic!("a yes on a held card starts it"),
        }
        assert!(matches!(h.council_finished(job(), Ok(gate_outcome('A'))), Action::Recorded), "a no leaves it held");
        assert_eq!(h.council.inflight, 0);
        // The user moved the card meanwhile: the decision is not applied.
        h.put_card_in_cache(&card(777_001, &project, "building"));
        assert!(matches!(h.council_finished(job(), Ok(gate_outcome('B'))), Action::MovedOn));
    }

    #[test]
    fn an_answered_escalation_resumes_the_live_worker_else_the_inbox() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("resume");
        let mut c = card(777_002, &project, "needs_you");
        c.session_key = Some("w".into());
        let plan = h.resume_plan(&c);
        assert_eq!((plan.worker, plan.lane), (None, "inbox"));
        let mut w = crate::session::Session::new(5, AgentKind::Claude, project.clone(), Level::default());
        w.role = "worker".into();
        w.key = "w".into();
        h.sessions.push(w);
        let plan = h.resume_plan(&c);
        assert_eq!((plan.worker, plan.lane), (Some(5), "building"));
        h.sessions[1].archived = true;
        assert_eq!(h.resume_plan(&c).lane, "inbox", "an archived worker is not alive");
    }

    #[test]
    fn an_overturn_is_refused_when_unknown_or_done_and_the_flip_is_atomic() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (h, project) = fsd_host("overturn");
        assert_eq!(h.overturn_check(999_999_999).err(), Some(OverturnRefusal::NoSuchDecision));
        let p = project_key(&project);
        let id = store::with("test: decision", |db| db.add_council_decision(0, &p, "q", "A) x", "rec")).expect("stored");
        let (d, from) = h.overturn_check(id).expect("a live decision");
        assert_eq!((d.overturned, from), (false, p));
        // The one atomic step: the first flip wins, the second sees it done.
        assert_eq!(store::with("test: flip", |db| db.overturn_council_decision(id)), Some(true));
        assert_eq!(store::with("test: flip again", |db| db.overturn_council_decision(id)), Some(false));
        assert_eq!(h.overturn_check(id).err(), Some(OverturnRefusal::AlreadyOverturned));
    }

    #[test]
    fn an_overturn_sends_the_card_back_to_the_user_and_the_worker_to_wait() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("overturned");
        let mut c = card(777_003, &project, "building");
        c.session_key = Some("w".into());
        h.put_card_in_cache(&c);
        let mut w = crate::session::Session::new(5, AgentKind::Claude, project.clone(), Level::default());
        w.role = "worker".into();
        w.key = "w".into();
        h.sessions.push(w);
        h.council.asked.insert((777_003, "q".into()));
        h.council.asked.insert((1, "other".into()));
        let d = moe_db::CouncilDecision { id: 1, card_id: 777_003, question: format!("{PERMISSION_QUESTION}Edit"), choice: "B) yes".into(), at: 0, record: String::new(), overturned: false };
        let plan = h.overturned(&d, 1);
        let (moved, note) = plan.card.expect("the card goes back");
        assert_eq!(moved.id, 777_003);
        assert!(note.contains("overturned the council's decision (B) yes)") && note.contains("cannot undo"), "{note}");
        assert_eq!(plan.worker.map(|(wid, m)| (wid, m.starts_with("[moe] The user overturned"))), Some((5, true)));
        assert_eq!(h.council.asked.len(), 1, "the card may be asked again; others untouched");
        // A decision with no card moves nothing.
        let none = h.overturned(&moe_db::CouncilDecision { card_id: 0, ..d }, 2);
        assert!(none.card.is_none() && none.worker.is_none());
    }

    // ---- the orchestrator's AskUserQuestion form (ADR 0069) ----

    fn form(questions: serde_json::Value) -> moe_core::Item {
        let qs: Vec<moe_core::Question> = serde_json::from_value(questions).unwrap();
        let p = serde_json::json!({"rpc_id": 7, "title": "AskUserQuestion", "answer": null, "options": [], "questions": qs});
        moe_core::Item::Permission(serde_json::from_value(p).unwrap())
    }

    fn ask(header: &str, multi: bool) -> serde_json::Value {
        serde_json::json!({"header": header, "question": "Start #561 despite friction 4?", "multi": multi, "options": [["Yes", "go"], ["No", "wait"]]})
    }

    fn with_form(h: &mut Host, role: &str, item: moe_core::Item) {
        h.sessions[0].role = role.into();
        h.sessions[0].t.items = vec![item].into();
    }

    fn vote(choice: char, confidence: u8) -> Answer {
        Answer { choice, rationale: "r".into(), confidence }
    }

    fn form_outcome(subject: &Subject, votes: Vec<(String, Answer)>) -> Outcome {
        let framing = preset(subject).unwrap();
        let verdict = cn::tally(&votes, &framing).unwrap();
        Outcome { framing, votes, verdict, tokens: 0 }
    }

    #[test]
    fn only_the_orchestrators_plain_single_question_form_is_the_councils() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, _project) = fsd_host("form-which");
        with_form(&mut h, "coordinator", form(serde_json::json!([ask("Scope", false)])));
        let (q, options) = h.form_question(2, 0).expect("an ordinary orchestrator form goes to the council");
        assert!(q.contains("A) Yes: go") && q.contains("B) No: wait"), "{q}");
        assert_eq!(options, ["Yes: go", "No: wait"]);
        for header in ["User", "Usuário", " usuario "] {
            with_form(&mut h, "coordinator", form(serde_json::json!([ask(header, false)])));
            assert!(h.form_question(2, 0).is_none(), "the reserved header {header:?} keeps it with the user");
        }
        with_form(&mut h, "coordinator", form(serde_json::json!([ask("Scope", true)])));
        assert!(h.form_question(2, 0).is_none(), "a multi-select stays with the user");
        with_form(&mut h, "coordinator", form(serde_json::json!([ask("Scope", false), ask("Order", false)])));
        assert!(h.form_question(2, 0).is_none(), "a form with several questions stays with the user");
        for role in ["worker", "chat"] {
            with_form(&mut h, role, form(serde_json::json!([ask("Scope", false)])));
            assert!(h.form_question(2, 0).is_none(), "a {role}'s form never goes to the council");
        }
    }

    #[test]
    fn a_form_is_admitted_with_fsd_on_and_stays_with_the_user_on_a_guardrail_or_with_fsd_off() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("form-admit");
        with_form(&mut h, "coordinator", form(serde_json::json!([ask("Scope", false)])));
        let (q, options) = h.form_question(2, 0).unwrap();
        let subject = Subject::Form { sid: 2, idx: 0, options };
        assert!(matches!(h.council_admit(&project, None, subject.clone(), q), Admit::Run(_)));
        assert_eq!(h.council.inflight, 1);
        let risky = serde_json::json!([{"header": "Scope", "question": "Delete the worktrees?", "multi": false, "options": [["Yes", "git push --force to main"], ["No", ""]]}]);
        with_form(&mut h, "coordinator", form(risky));
        let (q, options) = h.form_question(2, 0).unwrap();
        assert!(matches!(h.council_admit(&project, None, Subject::Form { sid: 2, idx: 0, options }, q), Admit::StaysWithUser), "a guardrail hit stays with the user");
        set_fsd(&project, false);
        store::flush();
        assert!(matches!(h.council_admit(&project, None, subject, "another question?".into()), Admit::Ignore), "FSD off: nothing changes");
    }

    #[test]
    fn a_clear_majority_answers_the_form_and_anything_else_leaves_it_with_the_user() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, project) = fsd_host("form-finish");
        let subject = Subject::Form { sid: 2, idx: 0, options: vec!["Yes: go".into(), "No: wait".into()] };
        let job = || Job { subject: subject.clone(), project: project.clone(), card: None, question: "Start?".into(), adrs: vec![] };
        let votes = |a, b, c| vec![("product".to_owned(), vote(a, 80)), ("engineering".to_owned(), vote(b, 80)), ("risk".to_owned(), vote(c, 80))];
        h.council.inflight = 3;
        match h.council_finished(job(), Ok(form_outcome(&subject, votes('B', 'B', 'A')))) {
            Action::Form { sid, idx, pick, note } => {
                assert_eq!((sid, idx, pick), (2, 0, 1));
                assert!(note.contains("B 2") && note.contains("A 1"), "the note carries the tally: {note}");
            }
            _ => panic!("a majority answers the form"),
        }
        let tie = vec![("product".to_owned(), vote('A', 80)), ("risk".to_owned(), vote('B', 80))];
        assert!(matches!(h.council_finished(job(), Ok(form_outcome(&subject, tie))), Action::Failed), "a tie leaves the form with the user");
        let unsure = vec![("product".to_owned(), vote('B', 20)), ("risk".to_owned(), vote('B', 20))];
        assert!(matches!(h.council_finished(job(), Ok(form_outcome(&subject, unsure))), Action::Failed), "low confidence leaves it with the user");
        assert!(matches!(h.council_finished(job(), Err("timed out".into())), Action::Failed), "a council failure leaves it with the user");
        assert_eq!(h.council.inflight, 0);
    }

    #[test]
    fn the_council_answers_a_form_once_and_keeps_the_record() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (mut h, _project) = fsd_host("form-edit");
        with_form(&mut h, "coordinator", form(serde_json::json!([ask("Scope", false)])));
        let edit = |pick, note: &str| crate::edit::SessionEdit::CouncilForm { idx: 0, pick, note: note.into() };
        h.edit(2, edit(5, "out of range"));
        assert!(matches!(&h.sessions[0].t.items[0], moe_core::Item::Permission(p) if p.answer.is_none()), "a pick out of range answers nothing");
        h.edit(2, edit(1, "Decidido pelo conselho: B"));
        h.edit(2, edit(0, "second"));
        let moe_core::Item::Permission(p) = &h.sessions[0].t.items[0] else { panic!() };
        assert_eq!(p.answer.as_deref(), Some("No"));
        assert_eq!(p.council.as_deref(), Some("Decidido pelo conselho: B"), "an answered form is not answered again");
    }

    #[test]
    fn the_orchestrator_prompt_names_the_user_marker_only_with_fsd_on() {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (_h, project) = fsd_host("form-prompt");
        let on = super::super::prompts::coordinator_prompt(&project, &serde_json::json!({}));
        assert!(on.contains("Usuário") && on.contains("answers your AskUserQuestion forms"));
        set_fsd(&project, false);
        store::flush();
        let off = super::super::prompts::coordinator_prompt(&project, &serde_json::json!({}));
        assert!(!off.contains("answers your AskUserQuestion forms"));
    }
}
