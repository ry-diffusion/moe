//! What the page of an issue reads of its branch (MOE-1592): the files it changes, one of them as git writes it, what a test of a round wrote, and
//! how it came into the base. Git and the files are read off the actor, and nothing here changes anything.

use std::path::{Path, PathBuf};

use moe_db::Card;
use moe_db::review::Round;
use moe_proto::{CardChanges, CardFile, CardLanded, ErrorCode, FileDiff, ProtoError, Reason, TestLog};

use crate::actor::HostHandle;
use crate::client_board::on;
use crate::client_write::refuse;
use crate::orchestra::{base_branch, git, short};
use crate::store;

/// As the changes of a session.
const FILES_MAX: usize = 3_000;
const DIFF_MAX: usize = 512 * 1024;
/// The end of what a test wrote that goes to a screen.
const LOG_MAX: usize = 64 * 1024;
/// The lines that say why a test failed.
const WHY_MAX: usize = 3;

/// What is read of a card: from one commit to another, in the folder of its project.
struct Span {
    root: PathBuf,
    base: String,
    from: String,
    /// Empty: the card has no work yet.
    to: String,
    landed: Option<CardLanded>,
}

fn failed(why: String) -> ProtoError {
    refuse(ErrorCode::Internal, Reason::SystemFailed, why)
}

fn commit(root: &Path, rev: &str) -> Option<String> {
    git(root, &["rev-parse", "--verify", "--quiet", "--end-of-options", &format!("{rev}^{{commit}}")]).ok()
}

/// Blocks. The branch of a card that is done may be gone: the last commit that was reviewed is what it was.
fn span(card: &Card, rounds: &[Round]) -> Result<Span, ProtoError> {
    let root = PathBuf::from(&card.project);
    let base = base_branch(&root).unwrap_or_else(|| "HEAD".into());
    let own = card.branch.as_deref().and_then(|b| commit(&root, &format!("refs/heads/{b}")));
    let Some(to) = own.or_else(|| rounds.last().and_then(|r| commit(&root, &r.commit))) else {
        return Ok(Span { root, base, from: String::new(), to: String::new(), landed: None });
    };
    let there = git(&root, &["merge-base", "--is-ancestor", &to, &base]).is_ok();
    if !(there && card.lane == "done") {
        let from = git(&root, &["merge-base", &base, &to]).map_err(failed)?;
        return Ok(Span { root, base, from, to, landed: None });
    }
    // The first merge over it is the one that brought it. With none, the base was moved to it, and where it began is not known any more.
    let merges = git(&root, &["rev-list", "--ancestry-path", "--merges", &format!("{to}..{base}")]).unwrap_or_default();
    let brought = merges.lines().last().unwrap_or(&to).to_string();
    let from = if brought == to { to.clone() } else { git(&root, &["merge-base", &format!("{brought}^1"), &to]).unwrap_or_else(|_| to.clone()) };
    let at = git(&root, &["show", "-s", "--format=%ct", &brought]).ok().and_then(|t| t.parse().ok()).unwrap_or(0);
    let version = version_after(&root, &brought, &base);
    Ok(Span { landed: Some(CardLanded { commit: brought, at, version }), root, base, from, to })
}

/// The first version that has this commit, where the project writes one in VERSION. Blocks.
fn version_after(root: &Path, brought: &str, base: &str) -> String {
    let later = git(root, &["log", "--reverse", "--format=%H", &format!("{brought}..{base}"), "--", "VERSION"]).unwrap_or_default();
    let of = later.lines().next().and_then(|c| git(root, &["show", &format!("{c}:VERSION")]).ok());
    of.and_then(|v| v.lines().next().map(|l| l.trim().chars().take(40).collect())).unwrap_or_default()
}

/// The files between two commits. shortcut: a file that was renamed is one that left and one that came; follow them when somebody reviews a
/// large move. Blocks.
fn files(s: &Span) -> Result<Vec<CardFile>, ProtoError> {
    if s.from == s.to {
        return Ok(vec![]);
    }
    let out = git(&s.root, &["diff", "--numstat", "-z", "--no-renames", "--no-ext-diff", &s.from, &s.to]).map_err(failed)?;
    let one = |r: &str| {
        let mut t = r.splitn(3, '\t');
        let (added, removed) = (t.next()?.parse().unwrap_or(0), t.next()?.parse().unwrap_or(0));
        Some(CardFile { path: t.next()?.to_string(), added, removed })
    };
    Ok(out.split('\0').filter_map(one).collect())
}

async fn of<T: Send + 'static>(h: &HostHandle, id: i64, read: impl FnOnce(&Card, &[Round]) -> Result<T, ProtoError> + Send + 'static) -> Result<T, ProtoError> {
    let card = on(h, move |h| h.card(id)).await?;
    smol::unblock(move || {
        let rounds = store::read("rounds", |db| db.rounds(id)).unwrap_or_default();
        read(&card, &rounds)
    })
    .await
}

pub(crate) async fn changes(h: &HostHandle, id: i64) -> Result<CardChanges, ProtoError> {
    of(h, id, move |card, rounds| {
        let s = span(card, rounds)?;
        let mut all = files(&s)?;
        let truncated = all.len() > FILES_MAX;
        all.truncate(FILES_MAX);
        Ok(CardChanges { card: id, base: s.base, commit: s.to, files: all, truncated, landed: s.landed })
    })
    .await
}

pub(crate) async fn diff(h: &HostHandle, id: i64, path: String) -> Result<FileDiff, ProtoError> {
    of(h, id, move |card, rounds| {
        let s = span(card, rounds)?;
        if !files(&s)?.iter().any(|f| f.path == path) {
            return Err(refuse(ErrorCode::NotFound, Reason::FileUnchanged, "the branch does not change this file"));
        }
        let mut text = crate::changes::git_out(&s.root, &["diff", "--no-renames", "--no-ext-diff", "--no-color", &s.from, &s.to, "--", &format!(":(top,literal){path}")]);
        let truncated = text.len() > DIFF_MAX;
        if truncated {
            text.truncate(text.floor_char_boundary(DIFF_MAX));
            text.truncate(text.rfind('\n').map_or(text.len(), |i| i + 1));
        }
        Ok(FileDiff { path, text, truncated })
    })
    .await
}

/// The part of the output of a gate that a step wrote: each ends with its mark, also when they ran at once. All of it in a gate with no steps.
pub(super) fn part<'a>(out: &'a str, test: &str) -> &'a str {
    use crate::orchestra::gate_plan::STEP_MARK;
    let mut from = 0;
    let mut at = 0;
    for line in out.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix(STEP_MARK) {
            if rest.split_whitespace().next() == Some(test) {
                return &out[from..at];
            }
            from = at + line.len();
        }
        at += line.len();
    }
    &out[from..]
}

/// Why a test failed, in its first lines. Blocks.
pub(super) fn why(log: &str, test: &str) -> Vec<String> {
    let Ok(out) = std::fs::read_to_string(log) else { return vec![] };
    let mut lines = moe_core::tasks::summary::errors(&moe_core::ansi::strip_ansi(part(&out, test)), true);
    lines.truncate(WHY_MAX);
    lines
}

pub(crate) async fn test_log(h: &HostHandle, id: i64, round: i64, test: String) -> Result<TestLog, ProtoError> {
    of(h, id, move |_, rounds| {
        let gone = || refuse(ErrorCode::NotFound, Reason::FileUnreadable, "what this test wrote is not here any more");
        let of = rounds.iter().find(|r| r.n == round).ok_or_else(gone)?.id;
        let tests = store::read("round tests", |db| db.round_tests(id)).unwrap_or_default();
        // One that ran again wrote another file, and the last is the one that counts.
        let it = tests.into_iter().rfind(|t| t.round_id == of && t.name == test && !t.log.is_empty()).ok_or_else(gone)?;
        let out = std::fs::read_to_string(&it.log).map_err(|_| gone())?;
        let text = moe_core::ansi::strip_ansi(part(&out, &test));
        let from = text.len().saturating_sub(LOG_MAX);
        let from = text.ceil_char_boundary(from);
        Ok(TestLog { text: text[from..].to_string(), truncated: from > 0 })
    })
    .await
}

/// Where a comment of the person is, with the words of its line: the ones they saw, when the screen says them. Blocks.
pub(crate) fn place(card: &Card, file: &str, line: Option<i64>, seen: Option<String>) -> Result<(String, Option<i64>, String), ProtoError> {
    let file = file.trim().trim_start_matches("./").to_string();
    if file.is_empty() || file.starts_with('/') || file.split('/').any(|p| p == "..") {
        return Err(refuse(ErrorCode::BadRequest, Reason::FileNotListed, "the file is not one of the project"));
    }
    let rounds = store::read("rounds", |db| db.rounds(card.id)).unwrap_or_default();
    let s = span(card, &rounds)?;
    let mut one = [moe_db::comment::Comment { file, line: line.filter(|n| *n > 0), ..Default::default() }];
    super::quote_lines(&s.root, &s.to, &mut one);
    let [c] = one;
    let quote = seen.map_or(c.quote, |words| short(&words, super::QUOTE_MAX));
    Ok((c.file, c.line, quote))
}
