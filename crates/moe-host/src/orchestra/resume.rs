//! What Moe picks up again after a crash, freeze or restart (card #253).
//!
//! Gates, reviewers, an integrate and councils live only in memory, so a restart strands
//! their cards. Every decision here is pure over (lane, card events, live sessions, what git
//! shows); the markers it reads are written to `card_events` *before* the work they describe,
//! so a second crash resumes the same way. Applying the plans is `Host::resume_on_launch` (`launch_resume.rs`).

use std::path::Path;

use super::git;

/// Logged (kind "gate") when the gates pass, before the reviewer starts: `gates passed at <sha>`.
pub const GATES_PASSED: &str = "gates passed at ";
/// Between the sha and the tree hash of that same line: `gates passed at <sha> tree <tree>`. The tree is what ADR 0043 (amended) ties the
/// result to, so an integrate whose merge has the identical tree skips its second gate.
pub const GATES_TREE: &str = " tree ";

/// (sha, tree) of a `gates passed at ...` line; the tree is absent on lines written before the amendment.
pub fn parse_gates_passed(text: &str) -> Option<(&str, Option<&str>)> {
    let rest = text.strip_prefix(GATES_PASSED)?;
    Some(match rest.split_once(GATES_TREE) {
        Some((sha, tree)) => (sha.trim(), Some(tree.trim()).filter(|t| !t.is_empty())),
        None => (rest.trim(), None),
    })
}
/// Logged (kind "gate") each time startup re-runs gates or re-spawns a reviewer for a card.
pub const RESUMED: &str = "resumed at startup";
/// Logged (kind "gate") before an integrate merges: `integrate started base=<sha> head=<sha>`.
pub const INTEGRATE_STARTED: &str = "integrate started ";
/// Logged (kind "gate") when an integrate ends, whatever the result.
pub const INTEGRATE_FINISHED: &str = "integrate finished";
/// Logged (kind "council") before a council deliberates a card's question.
pub const COUNCIL_PENDING: &str = "council pending";
/// Logged (kind "council") when that council ended, with or without a decision.
pub const COUNCIL_FINISHED: &str = "council finished";
/// The system message an idle worker with a card in building gets once.
pub const WORKER_NUDGE: &str = "[moe] Moe restarted; if your last board_move or tool call failed, retry it now.";
/// Startup resumes of one validating card before a person looks at it.
const MAX_RESUMES: usize = 2;

/// (kind, text) of a card event, oldest first.
pub type Ev = (String, String);

/// Dry-run: only log what would be resumed (`MOE_RESUME_DRY_RUN=1`).
pub fn dry_run() -> bool {
    std::env::var("MOE_RESUME_DRY_RUN").is_ok_and(|v| !v.is_empty() && v != "0")
}

/// The events since the card last moved lane.
fn since_last_move(events: &[Ev]) -> &[Ev] {
    let start = events.iter().rposition(|(k, _)| k == "move").map_or(0, |i| i + 1);
    &events[start..]
}

#[derive(Debug, PartialEq, Eq)]
pub enum ValidatingPlan {
    /// A reviewer runs, or the card is not ours to touch.
    Leave,
    /// The gates never finished (or finished on other code): run them again.
    Regate,
    /// The gates passed on this exact sha but no reviewer is running: start one.
    Reviewer(String),
    /// Not resumed automatically; a person decides, with this note.
    NeedsYou(String),
}

/// A card in validating after a restart. `head` is the worktree's HEAD, `over_budget` the
/// card's token budget guard, `reviewer_live` a reviewer session with a client.
pub fn plan_validating(lane: &str, events: &[Ev], head: Option<&str>, reviewer_live: bool, over_budget: bool) -> ValidatingPlan {
    if lane != "validating" || reviewer_live {
        return ValidatingPlan::Leave;
    }
    let recent = since_last_move(events);
    if over_budget {
        return ValidatingPlan::NeedsYou("Moe restarted while this card was in validating and its token budget is spent; it was not re-run. A person decides.".into());
    }
    let resumes = recent.iter().filter(|(k, t)| k == "gate" && t.contains(RESUMED)).count();
    if resumes >= MAX_RESUMES {
        return ValidatingPlan::NeedsYou(format!("Moe restarted {resumes} times with this card in validating and it never finished; a person needs to look."));
    }
    let passed = recent.iter().rev().find_map(|(k, t)| (k == "gate").then(|| parse_gates_passed(t).map(|(sha, _)| sha)).flatten());
    match (passed, head) {
        (Some(sha), Some(head)) if sha == head => ValidatingPlan::Reviewer(head.to_string()),
        _ => ValidatingPlan::Regate,
    }
}

/// The base and card-branch shas of an integrate that started and never finished.
pub fn pending_integrate(events: &[Ev]) -> Option<(String, String)> {
    let last = events.iter().rposition(|(k, t)| k == "gate" && t.starts_with(INTEGRATE_STARTED))?;
    if events[last + 1..].iter().any(|(k, t)| k == "gate" && t.starts_with(INTEGRATE_FINISHED)) {
        return None;
    }
    let rest = events[last].1.strip_prefix(INTEGRATE_STARTED)?;
    let field = |name: &str| rest.split_whitespace().find_map(|w| w.strip_prefix(name)).map(str::to_string);
    Some((field("base=")?, field("head=")?))
}

/// A batch step that started and never finished (card #971): its base and each member with the commit it merges, from the marker
/// `integrate started base=<sha> batch=<card>:<sha>,...`.
pub fn pending_batch(events: &[Ev]) -> Option<(String, Vec<(i64, String)>)> {
    let last = events.iter().rposition(|(k, t)| k == "gate" && t.starts_with(INTEGRATE_STARTED))?;
    if events[last + 1..].iter().any(|(k, t)| k == "gate" && t.starts_with(INTEGRATE_FINISHED)) {
        return None;
    }
    let rest = events[last].1.strip_prefix(INTEGRATE_STARTED)?;
    let field = |name: &str| rest.split_whitespace().find_map(|w| w.strip_prefix(name));
    let members = field("batch=")?.split(',').map(|m| m.split_once(':').and_then(|(card, head)| Some((card.parse().ok()?, head.to_string())))).collect::<Option<Vec<_>>>()?;
    Some((field("base=")?.to_string(), members))
}

/// Undoes what an unfinished batch step left in the checkout: an unfinished merge of a member, and the member merges on top of `base`.
/// Anything else there (another commit, another merge, local changes) is never touched: Err says so.
/// The base branch itself never had them (MOE-1180): the checkout goes back to `branch`, the project's base branch.
pub fn undo_batch(project: &Path, branch: Option<&str>, base: &str, heads: &[&str]) -> Result<String, String> {
    let foreign = |why: &str| Err(format!("Moe restarted mid-integrate of a batch: {why}; check the project checkout by hand (it was at {base} before the batch)"));
    let co = read_checkout(project, branch)?;
    if co.merge_head.as_deref().is_some_and(|m| !heads.contains(&m)) {
        return foreign("a merge of another commit is in progress");
    }
    // From HEAD down the first parents to the base, every commit must be the merge of a member.
    let mut at = co.head.clone();
    for line in git(project, &["rev-list", "--first-parent", "--parents", &format!("{base}..HEAD")])?.lines() {
        match line.split_whitespace().collect::<Vec<_>>()[..] {
            [sha, first, second] if sha == at && heads.contains(&second) => at = first.to_string(),
            _ => return foreign("the checkout has a commit that is not one of the batch's merges"),
        }
    }
    if at != base {
        return foreign("the checkout is not the batch's merges on its base");
    }
    let mut done = "the merge never started; nothing to undo".to_string();
    if co.merge_head.is_some() {
        git(project, &["merge", "--abort"])?;
        done = "an unfinished merge was aborted".into();
    }
    if co.head == base {
        return reattach(project, branch).map(|()| done);
    }
    if co.landed() {
        reattach(project, branch)?;
        return foreign("the merges are already in the base branch, so their gate had passed; if the cards' work is right, move them to done");
    }
    if !git(project, &["status", "--porcelain"])?.is_empty() {
        return foreign("the merges are in the checkout but it has local changes, so they were not undone");
    }
    reattach(project, branch)?;
    Ok(format!("the merges left by the interrupted batch were undone (reset to {base})"))
}

/// What the project checkout looks like.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct Checkout {
    pub head: String,
    /// `MERGE_HEAD`, when a merge is in progress.
    pub merge_head: Option<String>,
    /// Parents of HEAD.
    pub parents: Vec<String>,
    /// `git status --porcelain` is empty.
    pub clean: bool,
    /// Where the project's base branch is.
    pub base_tip: Option<String>,
}

impl Checkout {
    /// The base branch is at HEAD: it only gets there after a gate passed.
    fn landed(&self) -> bool {
        self.base_tip.as_ref() == Some(&self.head)
    }
}

/// Puts a checkout an integrate left detached back on `branch`; one that is on a branch stays there.
fn reattach(project: &Path, branch: Option<&str>) -> Result<(), String> {
    if super::hold::attached(project).is_some() {
        return Ok(());
    }
    let branch = branch.ok_or("Moe restarted mid-integrate and the project has no base branch set, so its checkout was left on a detached HEAD: switch it back by hand (git switch <branch>)")?;
    super::hold::switch_back(project, branch).map_err(|e| format!("Moe restarted mid-integrate and could not put the checkout back on {branch}: {e}"))
}

#[derive(Debug, PartialEq, Eq)]
pub enum IntegrateAction {
    /// The merge never happened (or the card is not mid-integrate).
    Nothing,
    /// `git merge --abort`: the merge was still in progress and is the card's.
    AbortMerge,
    /// Back to the base branch, which never had it: a merge commit of exactly this card on a clean checkout.
    UndoMerge,
    /// The base branch has the merge, so its gate had passed, but the card did not move: a person moves it.
    Landed,
    /// Anything else: never touched automatically.
    NeedsYou(String),
}

/// Decides what to do with a checkout left by an integrate of (`base`, `head`) that never finished.
pub fn plan_integrate(base: &str, head: &str, co: &Checkout) -> IntegrateAction {
    match &co.merge_head {
        Some(m) if m == head && co.head == base => return IntegrateAction::AbortMerge,
        Some(m) => return IntegrateAction::NeedsYou(format!("a merge of {m} is in progress in the project checkout, not the card's {head}; finish or abort it by hand")),
        None => {}
    }
    if co.head == base {
        return IntegrateAction::Nothing;
    }
    let is_ours = co.parents.len() == 2 && co.parents[0] == base && co.parents[1] == head;
    if is_ours && co.landed() {
        IntegrateAction::Landed
    } else if is_ours && co.clean {
        IntegrateAction::UndoMerge
    } else if is_ours {
        IntegrateAction::NeedsYou(format!("Moe restarted mid-integrate: the merge {} is in the project checkout but the checkout has local changes, so it was not undone. The base branch does not have it: keep the changes, then git switch back to it", co.head))
    } else {
        IntegrateAction::NeedsYou(format!("Moe restarted mid-integrate: the project checkout is at {} and is not the card's merge of {head} on {base}; check it by hand", co.head))
    }
}

/// Reads the checkout; Err when git cannot be asked.
pub fn read_checkout(project: &Path, branch: Option<&str>) -> Result<Checkout, String> {
    let head = git(project, &["rev-parse", "HEAD"])?;
    let merge_head = git(project, &["rev-parse", "-q", "--verify", "MERGE_HEAD"]).ok().filter(|s| !s.is_empty());
    let parents = git(project, &["rev-list", "--parents", "-n", "1", "HEAD"])?.split_whitespace().skip(1).map(str::to_string).collect();
    let clean = git(project, &["status", "--porcelain"])?.is_empty();
    let base_tip = branch.and_then(|b| git(project, &["rev-parse", "-q", "--verify", &format!("refs/heads/{b}^{{commit}}")]).ok());
    Ok(Checkout { head, merge_head, parents, clean, base_tip })
}

/// Applies an integrate plan to the checkout; returns the line for the card's log.
pub fn apply_integrate(project: &Path, branch: Option<&str>, plan: &IntegrateAction) -> Result<String, String> {
    match plan {
        IntegrateAction::Nothing => reattach(project, branch).map(|()| "the merge never started; nothing to undo".into()),
        IntegrateAction::AbortMerge => git(project, &["merge", "--abort"]).and_then(|_| reattach(project, branch)).map(|()| "an unfinished merge was aborted".into()),
        IntegrateAction::UndoMerge => reattach(project, branch).map(|()| "the merge left by the interrupted integrate was undone".into()),
        IntegrateAction::Landed => reattach(project, branch).and_then(|()| Err("Moe restarted at the end of an integrate: the card's merge is already in the base branch, so its gate had passed; if the work is right, move the card to done".into())),
        IntegrateAction::NeedsYou(why) => Err(why.clone()),
    }
}

/// A council that began and never ended.
pub fn council_interrupted(events: &[Ev]) -> bool {
    let pending = events.iter().rposition(|(k, t)| k == "council" && t.starts_with(COUNCIL_PENDING));
    let finished = events.iter().rposition(|(k, t)| k == "council" && t.starts_with(COUNCIL_FINISHED));
    match (pending, finished) {
        (Some(p), Some(f)) => p > f,
        (Some(_), None) => true,
        _ => false,
    }
}

/// A worker idle (no turn, nothing queued, already briefed) that owns a card in building.
pub fn should_nudge_worker(lane: &str, owns_card: bool, running: bool, queued: bool, briefed: bool, archived: bool) -> bool {
    lane == "building" && owns_card && !running && !queued && briefed && !archived
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(k: &str, t: &str) -> Ev {
        (k.into(), t.into())
    }

    #[test]
    fn gates_passed_line_carries_the_tree_and_old_lines_still_parse() {
        assert_eq!(parse_gates_passed("gates passed at abc tree def"), Some(("abc", Some("def"))));
        assert_eq!(parse_gates_passed("gates passed at abc"), Some(("abc", None)));
        assert_eq!(parse_gates_passed("gates passed; clean-context review started"), None);
        let e = [ev("move", "→ validating"), ev("gate", "gates passed at abc tree def")];
        assert_eq!(plan_validating("validating", &e, Some("abc"), false, false), ValidatingPlan::Reviewer("abc".into()));
    }

    #[test]
    fn validating_without_markers_regates() {
        let e = [ev("move", "ready? no: building → validating"), ev("gate", "waiting for a slot")];
        assert_eq!(plan_validating("validating", &e, Some("abc"), false, false), ValidatingPlan::Regate);
        assert_eq!(plan_validating("validating", &[], None, false, false), ValidatingPlan::Regate);
    }

    #[test]
    fn a_live_reviewer_or_another_lane_is_left_alone() {
        assert_eq!(plan_validating("validating", &[], None, true, false), ValidatingPlan::Leave);
        for lane in ["inbox", "building", "ready", "needs_you", "done"] {
            assert_eq!(plan_validating(lane, &[], None, false, false), ValidatingPlan::Leave, "{lane}");
        }
    }

    #[test]
    fn passed_gates_on_the_same_sha_respawn_the_reviewer() {
        let e = [ev("move", "→ validating"), ev("gate", "gates passed at abc"), ev("gate", "gates passed; clean-context review started")];
        assert_eq!(plan_validating("validating", &e, Some("abc"), false, false), ValidatingPlan::Reviewer("abc".into()));
    }

    #[test]
    fn passed_gates_on_other_code_run_again() {
        let e = [ev("move", "→ validating"), ev("gate", "gates passed at abc")];
        assert_eq!(plan_validating("validating", &e, Some("def"), false, false), ValidatingPlan::Regate);
        assert_eq!(plan_validating("validating", &e, None, false, false), ValidatingPlan::Regate);
    }

    #[test]
    fn a_pass_from_before_the_last_move_does_not_count() {
        let e = [ev("gate", "gates passed at abc"), ev("move", "validating → building"), ev("move", "building → validating")];
        assert_eq!(plan_validating("validating", &e, Some("abc"), false, false), ValidatingPlan::Regate);
    }

    #[test]
    fn the_budget_and_the_resume_cap_stop_the_loop() {
        assert!(matches!(plan_validating("validating", &[], None, false, true), ValidatingPlan::NeedsYou(_)));
        let e = [ev("move", "→ validating"), ev("gate", RESUMED), ev("gate", RESUMED)];
        assert!(matches!(plan_validating("validating", &e, None, false, false), ValidatingPlan::NeedsYou(_)));
        let one = [ev("move", "→ validating"), ev("gate", RESUMED)];
        assert_eq!(plan_validating("validating", &one, None, false, false), ValidatingPlan::Regate);
    }

    /// The cap must count the text cards.rs really logs, where the marker is at the end.
    #[test]
    fn the_resume_cap_counts_the_real_log_text() {
        let regate = format!("Moe restarted while this card was in validating: running the gates again ({RESUMED})");
        let e = [ev("move", "→ validating"), ev("gate", &regate), ev("gate", &regate)];
        assert!(matches!(plan_validating("validating", &e, None, false, false), ValidatingPlan::NeedsYou(_)));
        assert_eq!(plan_validating("validating", &e[..2], None, false, false), ValidatingPlan::Regate);
    }

    /// Kill the app after each step of validating: every prefix resumes in a defined way.
    #[test]
    fn crash_at_every_step_of_validating() {
        let steps = [ev("move", "building → validating"), ev("gate", "waiting for a slot"), ev("gate", "pass ok"), ev("gate", "gates passed at abc"), ev("gate", "gates passed; clean-context review started")];
        let want = [ValidatingPlan::Regate, ValidatingPlan::Regate, ValidatingPlan::Regate, ValidatingPlan::Reviewer("abc".into()), ValidatingPlan::Reviewer("abc".into())];
        for (n, want) in want.into_iter().enumerate() {
            assert_eq!(plan_validating("validating", &steps[..=n], Some("abc"), false, false), want, "killed after step {n}");
        }
    }

    #[test]
    fn a_pending_integrate_is_read_from_its_marker() {
        let started = ev("gate", "integrate started base=b1 head=h1");
        assert_eq!(pending_integrate(std::slice::from_ref(&started)), Some(("b1".into(), "h1".into())));
        assert_eq!(pending_integrate(&[started.clone(), ev("gate", "integrate finished: ok")]), None);
        let again = [started, ev("gate", "integrate finished"), ev("gate", "integrate started base=b2 head=h2")];
        assert_eq!(pending_integrate(&again), Some(("b2".into(), "h2".into())));
        assert_eq!(pending_integrate(&[ev("gate", "pass")]), None);
        assert_eq!(pending_integrate(&[ev("gate", "integrate started garbage")]), None);
    }

    fn co(head: &str, merge_head: Option<&str>, parents: &[&str], clean: bool) -> Checkout {
        Checkout { head: head.into(), merge_head: merge_head.map(str::to_string), parents: parents.iter().map(ToString::to_string).collect(), clean, base_tip: Some("b".into()) }
    }

    #[test]
    fn integrate_crash_cases() {
        // Died before the merge: HEAD is still the base.
        assert_eq!(plan_integrate("b", "h", &co("b", None, &["p"], true)), IntegrateAction::Nothing);
        // Died with the merge in progress, the card's own: abort.
        assert_eq!(plan_integrate("b", "h", &co("b", Some("h"), &["p"], false)), IntegrateAction::AbortMerge);
        // Somebody else's merge in progress: hands off.
        assert!(matches!(plan_integrate("b", "h", &co("b", Some("x"), &["p"], false)), IntegrateAction::NeedsYou(_)));
        // The merge commit was made (gates unfinished): undo, only on a clean checkout.
        assert_eq!(plan_integrate("b", "h", &co("m", None, &["b", "h"], true)), IntegrateAction::UndoMerge);
        assert!(matches!(plan_integrate("b", "h", &co("m", None, &["b", "h"], false)), IntegrateAction::NeedsYou(_)));
        // The base branch is at the merge, so its gate had passed: never undone.
        for clean in [true, false] {
            assert_eq!(plan_integrate("b", "h", &Checkout { base_tip: Some("m".into()), ..co("m", None, &["b", "h"], clean) }), IntegrateAction::Landed);
        }
        // A merge commit of something else, or a plain commit on top: hands off.
        assert!(matches!(plan_integrate("b", "h", &co("m", None, &["b", "z"], true)), IntegrateAction::NeedsYou(_)));
        assert!(matches!(plan_integrate("b", "h", &co("c", None, &["m"], true)), IntegrateAction::NeedsYou(_)));
    }

    #[test]
    fn council_pending_without_finish_is_interrupted() {
        assert!(!council_interrupted(&[]));
        assert!(council_interrupted(&[ev("council", "council pending: Gate")]));
        assert!(!council_interrupted(&[ev("council", "council pending: Gate"), ev("council", "council finished")]));
        assert!(council_interrupted(&[ev("council", "council pending: Gate"), ev("council", "council finished"), ev("council", "council pending: Escalation")]));
        assert!(!council_interrupted(&[ev("note", "council pending")]));
    }

    #[test]
    fn only_idle_briefed_workers_with_a_building_card_are_nudged() {
        assert!(should_nudge_worker("building", true, false, false, true, false));
        assert!(!should_nudge_worker("validating", true, false, false, true, false));
        assert!(!should_nudge_worker("building", false, false, false, true, false));
        assert!(!should_nudge_worker("building", true, true, false, true, false));
        assert!(!should_nudge_worker("building", true, false, true, true, false));
        assert!(!should_nudge_worker("building", true, false, false, false, false));
        assert!(!should_nudge_worker("building", true, false, false, true, true));
    }

    fn sh(d: &Path, args: &[&str]) -> String {
        git(d, &[&["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"], args].concat()).unwrap()
    }

    /// Crash injection against a real checkout: kill after the merge commit and mid-merge.
    #[test]
    fn crash_injection_on_a_real_checkout() {
        let d = moe_tmp::TempPath::new("moe-resume", "");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        sh(&d, &["init", "-q", "-b", "main"]);
        std::fs::write(d.join("a"), "a").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "a"]);
        sh(&d, &["checkout", "-qb", "feat"]);
        std::fs::write(d.join("b"), "b").unwrap();
        sh(&d, &["add", "."]);
        sh(&d, &["commit", "-qm", "b"]);
        sh(&d, &["checkout", "-q", "main"]);
        let base = sh(&d, &["rev-parse", "HEAD"]);
        let head = sh(&d, &["rev-parse", "feat"]);

        let read = || read_checkout(&d, Some("main")).unwrap();
        let on_main = || super::super::hold::attached(&d).as_deref() == Some("main");
        let co0 = read();
        assert_eq!(plan_integrate(&base, &head, &co0), IntegrateAction::Nothing);

        // Killed right after HEAD was detached.
        sh(&d, &["switch", "-q", "--detach"]);
        apply_integrate(&d, Some("main"), &plan_integrate(&base, &head, &read())).unwrap();
        assert!(read() == co0 && on_main());

        // Killed mid-merge.
        sh(&d, &["switch", "-q", "--detach"]);
        sh(&d, &["merge", "--no-ff", "--no-commit", "feat"]);
        let plan = plan_integrate(&base, &head, &read());
        assert_eq!(plan, IntegrateAction::AbortMerge);
        apply_integrate(&d, Some("main"), &plan).unwrap();
        assert!(read() == co0 && on_main());

        // Killed after the merge commit, gates unfinished.
        sh(&d, &["switch", "-q", "--detach"]);
        sh(&d, &["merge", "--no-ff", "--no-edit", "feat"]);
        let plan = plan_integrate(&base, &head, &read());
        assert_eq!(plan, IntegrateAction::UndoMerge);
        assert!(apply_integrate(&d, None, &plan).unwrap_err().contains("no base branch"), "nowhere to go back to: said, not guessed");
        apply_integrate(&d, Some("main"), &plan).unwrap();
        assert!(read() == co0 && on_main());

        // The merge commit plus a local edit: never undone.
        sh(&d, &["switch", "-q", "--detach"]);
        sh(&d, &["merge", "--no-ff", "--no-edit", "feat"]);
        std::fs::write(d.join("a"), "edited").unwrap();
        let plan = plan_integrate(&base, &head, &read());
        assert!(matches!(plan, IntegrateAction::NeedsYou(_)));
        assert!(apply_integrate(&d, Some("main"), &plan).is_err());
        sh(&d, &["checkout", "-q", "a"]);

        // Killed after the branch moved to the tested merge, before HEAD was back on it: the merge stays, a person moves the card.
        let merged = sh(&d, &["rev-parse", "HEAD"]);
        sh(&d, &["update-ref", "refs/heads/main", &merged]);
        let plan = plan_integrate(&base, &head, &read());
        assert_eq!(plan, IntegrateAction::Landed);
        assert!(apply_integrate(&d, Some("main"), &plan).unwrap_err().contains("already in the base branch"));
        assert!(on_main() && read().head == merged && read().clean);
        let _ = std::fs::remove_dir_all(&d);
    }
}
