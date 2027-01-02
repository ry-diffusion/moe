//! The page of an issue in parts (MOE-1592): what was said, the code with its comments on the lines, and the review with what it lacks to go in.
//! Its state and what is done from it are in [`crate::pr`].

use std::borrow::Cow;
use std::collections::HashSet;

use moe_core::diff::{DLine, Kind};
use moe_kit::button::{button, quiet_icon, small};
use moe_kit::controls::{Tone, tabs};
use moe_kit::diff::{self as code, Inked, Sort};
use moe_kit::review as look;
use moe_kit::{
    CHECK_NAME_NARROW_W, CHECK_NAME_W, DECISION_LINES, LEAD_SM, SP_1, SP_2, SP_3, SP_4, SP_5,
    TALK_W, TEST_LOG_H, Width, bar_h, icons, width,
};
use moe_proto::{CardComment, CardReviews, Lane, ReviewRound, ReviewTest, ReviewVerdict};
use rune::{El, GrowthSpec, ScrollSpec, Tx, col, row};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, Markdown, TextArea};

use super::project::ago;
use crate::app::State;
use crate::board::OpenCard;
use crate::cards::Card;
use crate::model::Event;
use crate::pr::{self, Merge, Part, Spot, who_said};
use crate::tabs as window;

/// How many lines are coloured at once, as in the changes of a folder.
const INKED: usize = 64;

/// Everything under the bar of the page.
pub(super) fn page(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    c: &Card,
    title: El,
    window_size: (f32, f32),
) -> El {
    let compact = width(k) == Width::Compact;
    let id = c.id;
    let part = pr::part(s, id);
    let (words, props) = match part {
        Part::Talk => {
            let (words, props) = super::card::body(s, k, layer, c);
            (words, Some(props))
        }
        _ => (Vec::new(), None),
    };
    let area = crate::panel::area(s, window_size).0;
    // Beside a wide column of projects the page is as tight as a phone, and its lines are laid out the same way.
    let narrow = compact || area < TALK_W;
    let side = part == Part::Talk
        && area >= moe_kit::ISSUE_SIDE + moe_kit::ISSUE_WORDS + moe_kit::ISSUE_WORDS;
    let (side_props, own_props) = match props {
        Some(p) if side => (Some(p), Vec::new()),
        Some(p) => (None, p),
        None => (None, Vec::new()),
    };
    let head = col()
        .w_full()
        .gap(SP_3)
        .child(title)
        .child(head(s, k, c, narrow))
        .child(picks(s, k, c.id, part));
    let content: Vec<El> = match part {
        Part::Talk => {
            // What is asked comes first, before what it is set to.
            let mut all = words.into_iter();
            let first = all.next();
            first.into_iter().chain(own_props).chain(all).collect()
        }
        Part::Code => code_part(s, k, c),
        Part::Review => review_part(s, k, c, narrow),
    };
    let main = col().w_full().gap(SP_4).child(head).children(content);
    // The code takes all the room there is.
    let main = match part {
        Part::Code => main,
        _ => main.max_w(TALK_W),
    };
    let main = col()
        .w_full()
        .px(if compact { SP_4 } else { SP_5 })
        .pt(bar_h(k) + SP_2)
        .scroll_margin(bar_h(k))
        .pb(SP_5)
        .items_center()
        .child(main);
    let scrolls = |e: El| e.h_full().min_h(0.0).scroll(ScrollSpec::default());
    // Each part keeps its own place.
    let main = window::scrolls(s, &format!("card-{}", part.slug()), scrolls(main))
        .grow(1.0)
        .shrink();
    let foot = foot(s, k, c, part, narrow);
    let column = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .min_h(0.0)
        .h_full()
        .child(main)
        .children(foot);
    let inside = match side_props {
        Some(props) => {
            let props = col()
                .w(moe_kit::ISSUE_SIDE)
                .px(SP_4)
                .pt(bar_h(k) + SP_2)
                .scroll_margin(bar_h(k))
                .pb(SP_4)
                .gap(SP_4)
                .child(moe_kit::talk::part_name(k, s.i18n.t("card-props")))
                .child(moe_kit::containers::card(
                    k,
                    col().w_full().gap(SP_4).children(props),
                ));
            let props = window::scrolls(s, "card-side", scrolls(props));
            row().child(column).child(props)
        }
        None => col().child(column),
    };
    inside.w_full().grow(1.0).min_h(0.0)
}

/// The three parts, as tabs.
fn picks(s: &State, k: &Kit, id: i64, on: Part) -> El {
    let labels: Vec<String> = Part::ALL
        .iter()
        .map(|p| s.i18n.t(&format!("issue-part-{}", p.slug())))
        .collect();
    let on = Part::ALL.iter().position(|p| *p == on).unwrap_or(0);
    let all = tabs(
        k,
        "issue-tabs",
        &labels,
        on,
        move |s: &mut State, n, _: &mut Tx| {
            pr::pick(s, id, Part::ALL[n.min(2)]);
        },
    );
    row().w_full().child(all)
}

fn head(s: &State, k: &Kit, c: &Card, narrow: bool) -> El {
    let said = pr::headline(s, c);
    let draft = c.draft.then(|| (s.i18n.t("lane-draft"), Tone::Warning));
    let lane = draft.unwrap_or_else(|| {
        // A ready one is being checked, and has its word.
        let lane = if c.lane == Lane::Ready {
            Lane::Validating
        } else {
            c.lane
        };
        let tone = match lane {
            Lane::Done => Tone::Success,
            Lane::NeedsYou => Tone::Warning,
            _ => Tone::Accent,
        };
        (super::board::lane_name(s, lane), tone)
    });
    let ready = (c.lane == Lane::Ready).then(|| (s.i18n.t("lane-ready"), Tone::Success));
    let chips = std::iter::once(lane)
        .chain(ready)
        .map(|(said, tone)| moe_kit::board::chip(k, None, said, tone))
        .collect();
    let turn = || look::turn(k, said.turn.clone()).key("issue-turn");
    // The name of who makes it opens their conversation in the column beside. When it is their turn, it says so too.
    let turn = match super::board::worker_of(s, c) {
        Some(worker) => {
            let session = worker.session_id.clone();
            let who = crate::board::who(s, c).unwrap_or_default();
            let help = s.i18n.ta("issue-open-talk", &[("who", who.clone().into())]);
            let words = if said.theirs { said.turn.clone() } else { who };
            let open = small(k, "issue-worker", words, |b| {
                b.on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::columns::beside(s, tx, session.clone());
                })
            })
            .help(help);
            match said.theirs {
                true => open,
                false => row().gap(SP_2).items_center().child(turn()).child(open),
            }
        }
        None => turn(),
    };
    look::head(k, chips, said.words, turn, narrow)
}

/// What stays under the part, whatever is scrolled.
fn foot(s: &State, k: &Kit, c: &Card, part: Part, narrow: bool) -> Option<El> {
    match part {
        Part::Talk => {
            let writing = !c.draft || s.board.commenting == Some(c.id);
            let answers = crate::issue::asks(c).then(|| super::card::answers(s, k, c));
            let words = writing.then(|| {
                let at = col().w_full().items_center().px(SP_4).pb(SP_3);
                at.child(super::card::decision(s, k).max_w(TALK_W))
            });
            let ask = (!writing).then(|| {
                let id = c.id;
                let open = small(k, "card-comment-open", s.i18n.t("act-card-decide"), |b| {
                    b.on_press(move |s: &mut State| s.board.commenting = Some(id))
                });
                row().px(SP_5).py(SP_2).child(open)
            });
            let all = col()
                .w_full()
                .children(words)
                .children(ask)
                .children(answers);
            Some(all)
        }
        Part::Review => {
            let reviews = pr::reviews(s, c.id)?;
            (c.lane != Lane::Done).then(|| held_integrate(s, k, c, reviews, narrow))
        }
        _ => None,
    }
}

/// The verdict of one who reviews: its word and its tone.
fn verdict(s: &State, v: &ReviewVerdict, open: bool) -> (String, Tone) {
    let (id, tone) = match v.verdict.as_str() {
        "approved" => ("issue-verdict-approved", Tone::Success),
        "changes" => ("issue-verdict-changes", Tone::Warning),
        "refused" => ("issue-verdict-refused", Tone::Danger),
        "failed" => ("issue-verdict-failed", Tone::Neutral),
        _ if open => ("issue-verdict-reading", Tone::Accent),
        _ => ("issue-verdict-silent", Tone::Neutral),
    };
    (s.i18n.t(id), tone)
}

fn verdicts(s: &State, k: &Kit, r: &ReviewRound) -> Vec<El> {
    let open = r.outcome.is_empty();
    r.reviews
        .iter()
        .enumerate()
        .map(|(n, v)| {
            let (said, tone) = verdict(s, v, open);
            let note = match v.line.as_str() {
                "" if v.verdict.is_empty() && open => ago(s, r.started_at),
                line => line.to_string(),
            };
            let mut of = vec![
                look::name(k, who_said(s, &v.who, &v.name)),
                look::rest(k, note),
            ];
            of.push(moe_kit::board::chip(k, None, said.clone(), tone));
            let line = look::line(k, of).key(format!("issue-verdict-{}-{n}", r.round));
            if v.proof.is_empty() {
                return line;
            }
            let proof = look::machine(k, Tone::Neutral, v.proof.clone());
            col()
                .w_full()
                .gap(SP_1)
                .child(line)
                .child(col().w_full().px(SP_3).child(proof))
        })
        .collect()
}

/// A test of a commit that is not the last one does not count, and says so.
fn test_state(s: &State, t: &ReviewTest, old: bool) -> (String, Tone) {
    let (id, tone) = match t.state.as_str() {
        _ if old => ("issue-test-old", Tone::Neutral),
        "passed" => ("issue-test-passed", Tone::Success),
        "failed" => ("issue-test-failed", Tone::Danger),
        "running" => ("issue-test-running", Tone::Accent),
        "queued" => ("issue-test-queued", Tone::Neutral),
        _ => ("issue-test-cancelled", Tone::Neutral),
    };
    (s.i18n.t(id), tone)
}

fn secs(s: &State, n: i64) -> String {
    match n {
        0..=59 => s.i18n.ta("issue-secs", &[("n", n.into())]),
        _ => s.i18n.ta(
            "issue-minutes",
            &[("m", (n / 60).into()), ("s", (n % 60).into())],
        ),
    }
}

/// The tests of a round, the ones that failed first.
fn tests(s: &State, k: &Kit, c: &Card, r: &ReviewRound, head: &str, compact: bool) -> Vec<El> {
    let mut all: Vec<&ReviewTest> = r.tests.iter().collect();
    all.sort_by_key(|t| t.state != "failed");
    let id = c.id;
    all.into_iter()
        .map(|t| {
            let old = !head.is_empty() && t.commit != head;
            let (said, tone) = test_state(s, t, old);
            let shown = pr::data(s, id).and_then(|d| d.log.as_ref());
            let shown = shown.filter(|l| l.0.0 == r.round && l.0.1 == t.name);
            let time = t.secs.map(|n| secs(s, n));
            // Only what failed asks to be looked into.
            let filled = t.state == "failed" && !old;
            let log = (!t.log.is_empty()).then(|| {
                let (round, name) = (r.round, t.name.clone());
                let open = shown.is_some();
                let words = if open {
                    "issue-log-hide"
                } else {
                    "issue-log-show"
                };
                let key = format!("issue-log-{}-{}", r.round, t.name);
                small(k, &key, s.i18n.t(words), |b| {
                    let look = match filled {
                        true => ButtonVariant::default(),
                        false => ButtonVariant::GhostMuted,
                    };
                    b.variant(look).on_press(move |s: &mut State, tx: &mut Tx| {
                        let of = (!open).then(|| (round, name.clone()));
                        s.send(tx.clock(), Event::TestLog(of));
                    })
                })
            });
            let mut of = vec![look::state(k, tone, said), look::name(k, t.name.clone())];
            // A phone has no room for the commit and the time beside the name: they go under it.
            let under = compact.then(|| {
                let of = [Some(short(&t.commit)), time.clone()];
                look::quiet(k, of.into_iter().flatten().collect::<Vec<_>>().join(" · "))
            });
            if compact {
                of.push(row().grow(1.0));
            } else {
                of.push(look::rest(k, short(&t.commit)));
                of.extend(time.map(|t| look::quiet(k, t)));
            }
            of.extend(log);
            let line = row().w_full().gap(SP_2).items_center().children(of);
            let why = t
                .why
                .iter()
                .map(|w| look::machine(k, Tone::Danger, w.clone()));
            let again = (t.state == "failed" && !old)
                .then(|| retry(s, k, r.round, &t.name))
                .flatten();
            let mut of = vec![line];
            of.extend(under);
            of.extend(why);
            of.extend(again.map(|b| row().child(b)));
            of.extend(shown.map(|l| test_log(s, k, &l.1)));
            look::tall(k, of).key(format!("issue-test-{}-{}", r.round, t.name))
        })
        .collect()
}

/// Runs the checks of the issue again, where that can be done.
fn retry(s: &State, k: &Kit, round: i64, test: &str) -> Option<El> {
    let action = crate::actions::find("card-retry").filter(|a| a.is_listed(s))?;
    let off = action.blocked(s).is_some();
    let key = format!("issue-retry-{round}-{test}");
    Some(small(k, &key, s.i18n.t("issue-retry"), |b| {
        b.disabled(off).on_press(move |s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            action.press_over(s, tx);
        })
    }))
}

fn test_log(s: &State, k: &Kit, of: &crate::model::Fetch<moe_proto::TestLog>) -> El {
    let i = &s.i18n;
    let Some(log) = of.shown() else {
        let words = match of.load {
            crate::load::Load::Failed { .. } => "issue-log-gone",
            _ => "issue-log-waiting",
        };
        return look::quiet(k, i.t(words)).key("issue-log-wait");
    };
    let cut = log.truncated.then(|| look::quiet(k, i.t("issue-log-cut")));
    let words = look::machine(k, Tone::Neutral, log.text.clone());
    let words = col()
        .key("issue-log-text")
        .w_full()
        .max_h(TEST_LOG_H)
        .scroll(ScrollSpec::default())
        .child(words);
    col().w_full().gap(SP_1).children(cut).child(words)
}

fn short(commit: &str) -> String {
    commit.chars().take(7).collect()
}

/// What an older round came to, in a sentence.
fn outcome(s: &State, r: &ReviewRound) -> String {
    let i = &s.i18n;
    let by = |verdict: &str| {
        r.reviews
            .iter()
            .find(|v| v.verdict == verdict)
            .map(|v| who_said(s, &v.who, &v.name))
    };
    let who = |verdict| by(verdict).unwrap_or_else(|| i.t("issue-reviewer"));
    let said = |id: &str, who: String| i.ta(id, &[("who", who.into())]);
    match r.outcome.as_str() {
        "approved" => i.t("issue-round-approved"),
        "changes" => said("issue-round-changes", who("changes")),
        "refused" => said("issue-round-refused", who("refused")),
        "tests" => i.t("issue-round-tests"),
        "person" => i.t("issue-round-person"),
        "failed" => i.t("issue-round-failed"),
        "moved" => i.t("issue-round-moved"),
        "skipped" => i.t("issue-round-skipped"),
        "stopped" => i.t("issue-round-stopped"),
        _ => i.t("issue-round-open"),
    }
}

/// The rounds of the conversation, each with the hour it began: what was tested and what came of it.
pub(super) fn talk_rounds(s: &State, k: &Kit, id: i64) -> Vec<(i64, El)> {
    let Some(reviews) = pr::reviews(s, id) else {
        return Vec::new();
    };
    reviews
        .rounds
        .iter()
        .map(|r| {
            let i = &s.i18n;
            let name = i.ta("issue-round", &[("n", r.round.into())]);
            let first = row()
                .w_full()
                .gap(SP_2)
                .child(look::name(k, name))
                .child(look::quiet(k, ago(s, r.started_at)));
            let passed = r.tests.iter().filter(|t| t.state == "passed").count();
            let failed = r.tests.iter().filter(|t| t.state == "failed").count();
            let mut facts = vec![i.ta("issue-commit", &[("c", short(&r.commit).into())])];
            if failed > 0 {
                facts.push(i.ta("issue-tests-failed", &[("n", failed.into())]));
            } else if passed > 0 {
                facts.push(i.ta("issue-tests-passed", &[("n", passed.into())]));
            }
            let mut of = vec![first, look::quiet(k, facts.join("  ·  "))];
            if !r.said.is_empty() {
                of.push(moe_kit::talk::said(k, Markdown::new(r.said.clone()), false));
            }
            if !r.outcome.is_empty() {
                of.push(look::sentence(k, outcome(s, r)).w_full());
            }
            let sheet = look::sheet(k, of).key(format!("issue-round-{}", r.round));
            (r.started_at, sheet)
        })
        .collect()
}

/// Which of the rounds is open: the last one, and the older one that was pressed.
fn rounds(s: &State, k: &Kit, c: &Card, all: &CardReviews, head: &str, compact: bool) -> Vec<El> {
    let i = &s.i18n;
    let id = c.id;
    let last = all.rounds.len();
    all.rounds
        .iter()
        .enumerate()
        .flat_map(|(n, r)| {
            let now = n + 1 == last;
            let open = now || s.pr.unfolded == Some((id, r.round));
            let (name, note) = if now {
                let name = i.ta("issue-round-now", &[("n", r.round.into())]);
                let note = i.ta("issue-commit", &[("c", short(&r.commit).into())]);
                (name, note)
            } else {
                let name = i.ta("issue-round", &[("n", r.round.into())]);
                let note = format!("{} · {}", outcome(s, r), ago(s, r.started_at));
                (name, note)
            };
            let label = format!("{name} {note}");
            let round = r.round;
            let fold = look::fold(
                k,
                &format!("issue-fold-{round}"),
                label,
                open,
                vec![look::name(k, name), look::rest(k, note)],
            );
            let fold = match now {
                true => fold,
                false => fold.on_press(move |s: &mut State| {
                    let there = s.pr.unfolded == Some((id, round));
                    s.pr.unfolded = (!there).then_some((id, round));
                }),
            };
            let mut of = vec![fold];
            if open {
                let reviews = verdicts(s, k, r);
                if !reviews.is_empty() {
                    of.push(look::list(reviews));
                }
                let mine = tests(s, k, c, r, if now { head } else { &r.commit }, compact);
                if mine.is_empty() {
                    of.push(look::quiet(k, i.t("issue-no-tests")).key("issue-no-tests"));
                } else {
                    of.push(look::list(mine));
                }
            }
            of
        })
        .collect()
}

/// One of the things that stand between an issue and the base, and what is known of it.
struct Check {
    what: &'static str,
    ok: bool,
    said: String,
}

/// What there is to say of each of the things the Host looks at. Whether it is missing is what the Host says; the words are from the round.
fn checks(s: &State, c: &Card, all: &CardReviews) -> Vec<Check> {
    let i = &s.i18n;
    let lacks = |what: &str| all.missing.iter().any(|m| m.what == what);
    let last = all.rounds.last();
    let tests = last.map_or(&[][..], |r| &r.tests);
    let count = |state: &str| tests.iter().filter(|t| t.state == state).count();
    let verdicts = last.map_or(&[][..], |r| &r.reviews);
    let names = |want: &dyn Fn(&str) -> bool| {
        let of = verdicts.iter().filter(|v| want(&v.verdict));
        let of: Vec<_> = of.map(|v| who_said(s, &v.who, &v.name)).collect();
        of.join(", ")
    };
    let (open, total) = pr::open_comments(pr::comments(s, c.id));
    let base = pr::changes(s, c.id)
        .map(|ch| ch.base.clone())
        .unwrap_or_default();
    let n = |id: &str, n: usize| i.ta(id, &[("n", n.into())]);
    let tests_said = match (count("failed"), count("passed")) {
        _ if tests.is_empty() => i.t("issue-no-tests"),
        (0, passed) if passed == tests.len() => n("issue-tests-passed", passed),
        // Of a ready issue the Host does not ask for them: the integration runs them on the whole.
        (0, _) if !lacks("tests") => i.t("issue-check-tests-later"),
        (0, _) => i.t("issue-check-tests-wait"),
        (failed, _) => n("issue-tests-failed", failed),
    };
    let review_said = if lacks("review") {
        let no = names(&|v| matches!(v, "changes" | "refused" | "failed"));
        let waiting = names(&|v| v.is_empty());
        match (no.is_empty(), waiting.is_empty()) {
            (false, _) => i.ta("issue-check-review-no", &[("who", no.into())]),
            (true, false) => i.ta("issue-check-review-wait", &[("who", waiting.into())]),
            _ => i.t("issue-check-review-none"),
        }
    } else {
        match names(&|v| v == "approved") {
            who if who.is_empty() => i.t("issue-check-review-ok"),
            who => i.ta("issue-check-review-yes", &[("who", who.into())]),
        }
    };
    let comments_said = if lacks("comments") {
        n("issue-check-comments-open", open)
    } else if total > 0 {
        n("issue-check-comments-closed", total)
    } else {
        i.t("issue-check-comments-none")
    };
    let line = |what: &'static str, said: String| Check {
        what,
        ok: !lacks(what),
        said,
    };
    let mut out = vec![
        line("tests", tests_said),
        line("review", review_said),
        line("comments", comments_said),
        line(
            "conflict",
            match lacks("conflict") {
                true => i.ta("issue-check-conflicts", &[("base", base.into())]),
                false => i.t("issue-check-no-conflict"),
            },
        ),
        line(
            "read",
            i.t(if lacks("read") {
                "issue-check-read-wait"
            } else {
                "issue-check-read-ok"
            }),
        ),
        line(
            "impact",
            i.t(if lacks("impact") {
                "issue-check-impact-wait"
            } else {
                "issue-check-impact-ok"
            }),
        ),
    ];
    // These are only said while they keep it out. The integration that runs may be its own:
    // that is not something this issue lacks.
    let merging = runs(s, c.id);
    for what in ["bundle", "lane", "blocked", "busy", "branch"] {
        if lacks(what) && !(merging && what == "busy") {
            out.push(line(what, i.t(&format!("issue-check-{what}-no"))));
        }
    }
    out
}

fn runs(s: &State, id: i64) -> bool {
    matches!(pr::merge_of(s, id), Merge::Runs(_))
}

fn check_name(s: &State, what: &str) -> String {
    match what {
        "conflict" => s.i18n.t("issue-check-conflict-name"),
        what => s.i18n.t(&format!("issue-check-{what}")),
    }
}

fn check_lines(s: &State, k: &Kit, all: &[Check], compact: bool) -> El {
    let name_w = if compact {
        CHECK_NAME_NARROW_W
    } else {
        CHECK_NAME_W
    };
    let lines = all
        .iter()
        .map(|c| {
            let (word, tone) = match c.ok {
                true => ("issue-check-ready", Tone::Success),
                false => ("issue-check-missing", Tone::Warning),
            };
            let of = vec![
                look::state(k, tone, s.i18n.t(word)),
                look::name(k, check_name(s, c.what)).w(name_w),
                look::rest(k, c.said.clone()),
            ];
            look::line(k, of).key(format!("issue-check-{}", c.what))
        })
        .collect();
    look::list(lines)
}

/// Why it cannot be integrated now, in a sentence, or what integrating does.
fn why(s: &State, c: &Card, all: &CardReviews, checks: &[Check]) -> (String, bool) {
    let i = &s.i18n;
    if let Merge::Runs(note) = pr::merge_of(s, c.id) {
        let said = i.t("issue-head-merging");
        let said = match note {
            "" => said,
            note => format!("{said} {note}"),
        };
        return (said, false);
    }
    if !s.model.local {
        return (i.t("act-only-here"), false);
    }
    if s.model.cut_off() {
        return (i.t("issue-offline"), false);
    }
    if !all.missing.is_empty() {
        let names: Vec<_> = checks
            .iter()
            .filter(|c| !c.ok)
            .map(|c| check_name(s, c.what))
            .collect();
        return (
            i.ta("issue-lacks", &[("what", names.join(", ").into())]),
            true,
        );
    }
    if let Merge::Failed(e) = pr::merge_of(s, c.id) {
        let first = e.lines().next().unwrap_or_default();
        return (i.ta("issue-merge-failed", &[("why", first.into())]), true);
    }
    (i.t("issue-integrate-does"), false)
}

fn integrate_button(s: &State, k: &Kit, c: &Card, all: &CardReviews) -> El {
    let runs = runs(s, c.id);
    let can = all.missing.is_empty() && s.model.local && !s.model.cut_off() && !runs;
    let id = c.id;
    let words = if runs {
        "issue-merging"
    } else {
        "act-card-integrate"
    };
    let look = Button::new(s.i18n.t(words)).variant(if can {
        ButtonVariant::Submit
    } else {
        ButtonVariant::default()
    });
    // It is pressed also when it cannot: it says what is missing instead of doing nothing.
    button(
        k,
        "issue-integrate",
        look.on_press(move |s: &mut State| pr::integrate(s, id)),
    )
}

fn title_of(s: &State, id: i64, missing: usize) -> String {
    match missing {
        _ if runs(s, id) => s.i18n.t("issue-merging"),
        0 => s.i18n.t("issue-ready-title"),
        n => s.i18n.ta("issue-lacks-title", &[("n", n.into())]),
    }
}

/// The foot of the review: how it stands, the button and why. In a narrow place the list of what it looks at opens from it.
fn held_integrate(s: &State, k: &Kit, c: &Card, all: &CardReviews, narrow: bool) -> El {
    let checks = checks(s, c, all);
    let lacking = checks.iter().filter(|c| !c.ok).count();
    let (said, bad) = why(s, c, all, &checks);
    let id = c.id;
    let told = s.pr.told == Some(id);
    let title = title_of(s, id, lacking);
    let mut of = Vec::new();
    if narrow {
        let words = look::sentence(k, title.clone()).grow(1.0).shrink();
        let fold = look::fold(k, "issue-box-title", title, told, vec![words]);
        of.push(fold.on_press(move |s: &mut State| {
            s.pr.told = (s.pr.told != Some(id)).then_some(id);
        }));
        of.extend(told.then(|| {
            col()
                .key("issue-held-list")
                .w_full()
                .max_h(TEST_LOG_H)
                .scroll(ScrollSpec::default())
                .child(check_lines(s, k, &checks, true))
        }));
    } else {
        of.push(look::title(k, title, lacking == 0).key("issue-box-title"));
    }
    let hint = look::rest(k, said).key("issue-why");
    // Pressed while it cannot: what is missing is read out too.
    let hint = match told && bad {
        true => hint.role("alert"),
        false => hint,
    };
    let end = row()
        .w_full()
        .gap(SP_3)
        .items_center()
        .child(integrate_button(s, k, c, all))
        .child(hint);
    of.push(end);
    let inside = col().w_full().max_w(TALK_W).gap(SP_2).children(of);
    look::held(k, vec![inside])
        .items_center()
        .key("issue-integrate-box")
}

/// What the person does about it: accept it as it is, ask for a change or say it is the wrong way.
fn opinion(s: &State, k: &Kit, c: &Card, all: &CardReviews) -> Option<El> {
    let open = matches!(c.lane, Lane::Validating | Lane::Ready | Lane::NeedsYou);
    if !open || c.draft {
        return None;
    }
    let i = &s.i18n;
    let over = all
        .missing
        .iter()
        .any(|m| m.what == "review" || m.what == "comments");
    let over = over && c.lane != Lane::Ready;
    let acts = [
        over.then(|| super::card::act(s, k, "card-approve"))
            .flatten(),
        super::card::act(s, k, "card-ask-change"),
        super::card::act(s, k, "card-refuse"),
    ];
    let acts = row()
        .w_full()
        .flex_wrap()
        .gap(SP_2)
        .children(acts.into_iter().flatten());
    let note = (s.pr.asking == Some(c.id)).then(|| change_box(s, k));
    let hint = over.then(|| look::quiet(k, i.t("issue-opinion-over")).w_full());
    let mut of = vec![look::name(k, i.t("issue-opinion")), acts];
    of.extend(note);
    of.extend(hint);
    Some(look::sheet(k, of).key("issue-opinion"))
}

fn change_box(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let area = TextArea::new(&s.pr.note)
        .label(i.t("issue-change-label"))
        .placeholder(i.t("issue-change-hint"))
        .auto_grow(2, DECISION_LINES * 2)
        .width(None)
        .on_edit(|s: &mut State| &mut s.pr.note)
        .on_submit(pr::ask_change);
    let send = small(k, "issue-change-send", i.t("issue-change-send"), |b| {
        b.variant(ButtonVariant::Submit)
            .disabled(
                s.pr.note.text.trim().is_empty()
                    || s.model.cut_off()
                    || pr::sending(s, &s.pr.sent_note),
            )
            .on_press(pr::ask_change)
    });
    let cancel = small(k, "issue-change-cancel", i.t("ask-cancel"), |b| {
        b.variant(ButtonVariant::GhostMuted)
            .on_press(|s: &mut State| s.pr.asking = None)
    });
    let area = area.plain().build(k).key(pr::NOTE_FIELD).w_full();
    let ends = code::line_of(vec![code::gap(), cancel, send]);
    code::boxed(k, vec![area, ends])
}

/// How it came into the base, and what is done to take it out.
fn landed(s: &State, k: &Kit, c: &Card, all: &CardReviews) -> Vec<El> {
    let i = &s.i18n;
    let Some(l) = pr::changes(s, c.id).and_then(|ch| ch.landed.clone()) else {
        return Vec::new();
    };
    let fact = |name: &str, said: String| {
        let of = vec![
            look::quiet(k, i.t(name)).w(CHECK_NAME_NARROW_W),
            look::name(k, said),
        ];
        look::fact(k, of).key(name.to_string())
    };
    let mut facts = Vec::new();
    if !l.version.is_empty() {
        facts.push(fact("issue-version", l.version.clone()));
    }
    facts.push(fact("issue-commit-name", short(&l.commit)));
    let id = c.id;
    let undo = Button::new(i.t("issue-undo"))
        .on_press(move |s: &mut State, tx: &mut Tx| pr::undo(s, tx, id));
    let end = row()
        .w_full()
        .gap(SP_3)
        .items_center()
        .child(button(k, "issue-undo", undo))
        .child(look::rest(k, i.t("issue-undo-hint")));
    let title = i.ta("issue-landed-at", &[("when", ago(s, l.at).into())]);
    let sheet = look::sheet(
        k,
        vec![
            look::title(k, title, true).key("issue-landed"),
            look::list(facts),
            end,
        ],
    );
    let history = all
        .rounds
        .iter()
        .map(|r| {
            let name = i.ta("issue-round", &[("n", r.round.into())]);
            let of = vec![
                look::name(k, name),
                look::rest(k, outcome(s, r)),
                look::quiet(k, ago(s, r.started_at)),
            ];
            look::line(k, of).key(format!("issue-was-{}", r.round))
        })
        .collect();
    let title = moe_kit::talk::part_name(k, i.t("issue-how"));
    vec![sheet, title, look::list(history)]
}

fn review_part(s: &State, k: &Kit, c: &Card, narrow: bool) -> Vec<El> {
    let Some(all) = pr::reviews(s, c.id) else {
        return Vec::new();
    };
    if c.lane == Lane::Done {
        let done = landed(s, k, c, all);
        if !done.is_empty() {
            return done;
        }
    }
    let head = pr::changes(s, c.id)
        .map(|ch| ch.commit.clone())
        .unwrap_or_default();
    let mut out = vec![
        col()
            .w_full()
            .gap(SP_2)
            .children(rounds(s, k, c, all, &head, narrow)),
    ];
    if c.lane != Lane::Done {
        // The button is held at the foot. Where there is room, all it looks at is here too; where not, one press away from it.
        if !narrow {
            let all = check_lines(s, k, &checks(s, c, all), false);
            out.push(all.key("issue-checks"));
        }
        out.extend(opinion(s, k, c, all));
    }
    out
}

/// A line of the text is the one the comment was made on.
fn same_line(l: &DLine, c: &CardComment) -> bool {
    let words = l.text.get(1..).unwrap_or_default();
    // A long line is kept cut.
    let quote = c.quote.trim_end_matches('…').trim_end();
    l.kind != Kind::Del
        && c.line == Some(i64::from(l.no))
        && (quote.is_empty()
            || words.trim_end() == quote
            || words.starts_with(quote) && c.quote.ends_with('…'))
}

/// The comments on the lines of a file, the ones that answer under the ones they answer.
fn of_file<'a>(all: &'a [CardComment], file: &'a str) -> impl Iterator<Item = &'a CardComment> {
    all.iter()
        .filter(move |c| c.file == file && c.line.is_some() && c.reply_to.is_none())
}

/// A mark, which is what became of a comment.
pub(super) fn mark(s: &State, c: &CardComment) -> Option<(String, Tone)> {
    let (id, tone) = match c.mark.as_str() {
        "open" => ("issue-mark-open", Tone::Warning),
        "fixed" => ("issue-mark-fixed", Tone::Success),
        "disagreed" => ("issue-mark-disagreed", Tone::Warning),
        "closed" => ("issue-mark-closed", Tone::Neutral),
        _ => return None,
    };
    let said = s.i18n.t(id);
    let said = match (c.mark.as_str(), c.answer.as_str()) {
        ("fixed", commit) if !commit.is_empty() => format!("{said} · {}", short(commit)),
        _ => said,
    };
    Some((said, tone))
}

fn note(s: &State, k: &Kit, all: &[CardComment], c: &CardComment) -> El {
    let mut head = vec![
        super::comments::face_of(s, k, &c.who, &c.name),
        look::name(k, who_said(s, &c.who, &c.name)),
        look::rest(k, ago(s, c.at)),
    ];
    head.extend(mark(s, c).map(|(said, tone)| moe_kit::board::chip(k, None, said, tone)));
    let head = row().w_full().gap(SP_2).items_center().children(head);
    let words = moe_kit::talk::said(k, Markdown::new(c.text.clone()), false);
    let mut of = vec![head, words];
    // Why it was not done is said where it was asked.
    if c.mark == "disagreed" && !c.answer.is_empty() {
        of.push(look::quiet(k, c.answer.clone()).w_full());
    }
    for r in all.iter().filter(|r| r.reply_to == Some(c.id)) {
        let head = row().w_full().gap(SP_2).items_center().children([
            super::comments::face_of(s, k, &r.who, &r.name),
            look::name(k, who_said(s, &r.who, &r.name)),
            look::rest(k, ago(s, r.at)),
        ]);
        let words = moe_kit::talk::said(k, Markdown::new(r.text.clone()), false);
        of.push(col().w_full().pl(SP_4).child(head).child(words));
    }
    look::sheet(k, of).key(format!("issue-note-{}", c.id))
}

enum Row {
    File(usize),
    /// A line of the open file, by its place in it.
    Line(usize),
    /// A comment whose line is not where it was.
    Stale(i64),
}

/// The issue a row of the code is of. The rows are built after their tab was drawn, when the active one, which may show another
/// issue or none, has its place again.
fn of_tab(s: &State, tab: u32, id: i64) -> Option<&OpenCard> {
    s.model.card_in(tab).filter(|open| open.id == id)
}

/// The files and, under the open one, its lines. Only what is in sight is drawn.
fn code_part(s: &State, k: &Kit, c: &Card) -> Vec<El> {
    let i = &s.i18n;
    let id = c.id;
    let Some(changes) = pr::changes(s, id) else {
        let words = look::quiet(k, i.t("issue-code-waiting"));
        return vec![words.key("issue-code-waiting")];
    };
    if changes.files.is_empty() {
        let words = look::quiet(k, i.t("issue-code-none"));
        return vec![words.key("issue-code-none")];
    }
    let open = pr::data(s, id).and_then(|d| d.diff.as_ref());
    let at = open.and_then(|d| changes.files.iter().position(|f| f.path == d.0));
    let lines = open.and_then(|d| d.1.shown()).map_or(0, |d| d.lines.len());
    let lines = if at.is_some() { lines } else { 0 };
    // The comments whose line is not the one it was, or is not in what is shown.
    let stale: Vec<i64> = match open {
        Some((path, diff)) if at.is_some() && diff.shown().is_some() => {
            let all = pr::comments(s, id);
            let shown = diff.shown().map_or(&[][..], |d| &d.lines);
            let mut found = HashSet::new();
            let wanted: Vec<&CardComment> = of_file(all, path).collect();
            if !wanted.is_empty() {
                for l in shown {
                    found.extend(wanted.iter().filter(|c| same_line(l, c)).map(|c| c.id));
                }
            }
            wanted
                .iter()
                .filter(|c| !found.contains(&c.id))
                .map(|c| c.id)
                .collect()
        }
        _ => Vec::new(),
    };
    let files = changes.files.len();
    let count = files + lines + stale.len();
    let row_of = move |n: usize| match at {
        Some(at) if n > at + lines + stale.len() => Row::File(n - lines - stale.len()),
        Some(at) if n > at + lines => Row::Stale(stale[n - at - lines - 1]),
        Some(at) if n > at => Row::Line(n - at - 1),
        _ => Row::File(n),
    };
    let row_of = std::rc::Rc::new(row_of);
    let (keys, draws) = (row_of.clone(), row_of);
    let (kit, tab) = (k.clone(), s.tabs.no);
    let rows = col()
        .w_full()
        .growth(GrowthSpec::default())
        .virtual_rows(
            count,
            LEAD_SM,
            move |s: &State, n| {
                Cow::Owned(match keys(n) {
                    Row::File(f) => {
                        let all = of_tab(s, tab, id).and_then(|open| open.pr.changes.shown());
                        match all.and_then(|c| c.files.get(f)) {
                            Some(f) => format!("issue-file-{}", f.path),
                            None => format!("issue-file-{f}"),
                        }
                    }
                    Row::Line(l) => format!("issue-line-{l}"),
                    Row::Stale(c) => format!("issue-stale-{c}"),
                })
            },
            move |s: &State, n| {
                let Some(open) = of_tab(s, tab, id) else {
                    return col();
                };
                match draws(n) {
                    Row::File(f) => file_row(&kit, open, f),
                    Row::Line(l) => diff_line(s, &kit, open, l),
                    Row::Stale(c) => stale_row(s, &kit, open, c),
                }
            },
        )
        .key("issue-code");
    let cut = changes
        .truncated
        .then(|| code::hint(k, i.t("changes-cut"), false));
    let trouble = open
        .filter(|d| at.is_some() && d.1.shown().is_none())
        .map(|d| {
            let words = match d.1.load {
                crate::load::Load::Failed { .. } => "ui-failed-diff",
                _ => "issue-code-waiting",
            };
            look::quiet(k, i.t(words)).key("issue-diff-wait")
        });
    let short = open
        .and_then(|d| d.1.shown())
        .is_some_and(|d| d.truncated)
        .then(|| code::hint(k, i.t("changes-diff-cut"), false));
    let mut out = Vec::new();
    out.extend(cut);
    out.extend(trouble);
    out.extend(short);
    out.push(rows);
    out
}

fn file_row(k: &Kit, open: &OpenCard, n: usize) -> El {
    let Some(f) = open.pr.changes.shown().and_then(|c| c.files.get(n)) else {
        return col();
    };
    let on = open.pr.open_file().as_ref() == Some(&f.path);
    let end = code::counts(k, f.added, f.removed);
    let path = f.path.clone();
    let row = code::changed(
        k,
        &format!("issue-file-{path}"),
        path.clone(),
        on,
        None,
        end,
    );
    row.on_press(move |s: &mut State, tx: &mut Tx| {
        s.pr.line = None;
        let of = (!on).then(|| path.clone());
        s.send(tx.clock(), Event::CardFile(of));
    })
}

fn diff_line(s: &State, k: &Kit, open: &OpenCard, n: usize) -> El {
    let id = open.id;
    let Some((file, diff)) = open
        .pr
        .diff
        .as_ref()
        .and_then(|(f, d)| Some((f, d.shown()?)))
    else {
        return col();
    };
    let Some(l) = diff.lines.get(n) else {
        return col();
    };
    let is = match l.kind {
        Kind::Add => Sort::Added,
        Kind::Del => Sort::Removed,
        Kind::Hunk => Sort::Place,
        Kind::Header | Kind::Ctx => Sort::Other,
    };
    let can = matches!(l.kind, Kind::Add | Kind::Ctx) && !s.model.cut_off();
    let add = can.then(|| {
        let no = l.no;
        let at = Spot {
            card: id,
            file: file.clone(),
            line: no,
            quote: l.text.get(1..).unwrap_or_default().to_string(),
        };
        let name = s.i18n.ta("issue-comment-line", &[("n", no.into())]);
        let b = IconButton::new(&icons::PLUS).label(name.clone()).on_press(
            move |s: &mut State, tx: &mut Tx| {
                pr::edit_line(s, tx, at.clone());
            },
        );
        moe_kit::talk::on_hover(quiet_icon(k, &format!("issue-comment-{n}"), b).help(name))
    });
    let words = if l.kind == Kind::Hunk {
        crate::changes::place(&l.text)
            .map(|(line, of)| {
                let said = s.i18n.ta("changes-line", &[("n", line.into())]);
                match of.is_empty() {
                    true => said,
                    false => format!("{said} · {of}"),
                }
            })
            .unwrap_or_else(|| l.text.clone())
    } else {
        l.text.clone()
    };
    let inked = l.commentable().then(|| {
        let near = diff.lines[n - n % INKED..].iter().take(INKED);
        let near: Vec<String> = near
            .map(|l| {
                let code = l.commentable().then(|| l.text.get(1..)).flatten();
                code.unwrap_or_default().to_string()
            })
            .collect();
        Inked::new(k, file, near.iter().map(String::as_str))
    });
    let inked = inked.as_ref().map(|all| (all, n % INKED));
    let no = (l.kind != Kind::Hunk).then_some(l.no);
    let drawn = code::numbered(k, format!("issue-diff-{n}"), is, &words, inked, add, no);
    let all = pr::comments_of(Some(open));
    let mut under: Vec<El> = of_file(all, file)
        .filter(|c| same_line(l, c))
        .map(|c| code::under(note(s, k, all, c)))
        .collect();
    if can
        && s.pr
            .line
            .as_ref()
            .is_some_and(|at| at.card == id && at.file == *file && at.line == l.no)
    {
        under.push(code::under(editor(s, k)));
    }
    col().w_full().child(drawn).children(under)
}

/// A comment on a line that is not where it was: closed to a line, with who made it and what.
fn stale_row(s: &State, k: &Kit, open: &OpenCard, comment: i64) -> El {
    let all = pr::comments_of(Some(open));
    let Some(c) = all.iter().find(|c| c.id == comment) else {
        return col();
    };
    let i = &s.i18n;
    let name = i.ta(
        "issue-commented-line",
        &[
            ("who", who_said(s, &c.who, &c.name).into()),
            ("n", c.line.unwrap_or_default().into()),
        ],
    );
    let words = c.text.lines().next().unwrap_or_default().to_string();
    let chip = moe_kit::board::chip(k, None, i.t("issue-line-moved"), Tone::Neutral);
    let top = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(look::name(k, name).shrink())
        .child(row().grow(1.0))
        .child(chip);
    let of = vec![top, look::quiet(k, words)];
    let line = look::tall(k, of).key(format!("issue-stale-{comment}"));
    col().w_full().py(SP_1).child(line)
}

fn editor(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let area = TextArea::new(&s.pr.words)
        .label(i.t("changes-comment"))
        .placeholder(i.t("issue-comment-hint"))
        .auto_grow(1, DECISION_LINES)
        .width(None)
        .on_edit(|s: &mut State| &mut s.pr.words)
        .on_submit(pr::comment_line);
    let save = small(k, "issue-line-save", i.t("issue-comment-send"), |b| {
        b.variant(ButtonVariant::Submit)
            .disabled(s.pr.words.text.trim().is_empty() || pr::sending(s, &s.pr.sent_line))
            .on_press(pr::comment_line)
    });
    let cancel = small(k, "issue-line-cancel", i.t("ask-cancel"), |b| {
        b.variant(ButtonVariant::GhostMuted)
            .on_press(|s: &mut State| s.pr.line = None)
    });
    let area = area.plain().build(k).key(pr::LINE_FIELD).w_full();
    let ends = code::line_of(vec![code::gap(), cancel, save]);
    code::boxed(k, vec![area, ends])
}
