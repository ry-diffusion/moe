//! What goes on in a project: the line that is always in sight, and its page (MOE-1584). When it opens and what is asked for is in
//! `crate::overview`; the numbers are from `crate::glance`.

use std::collections::HashSet;

use moe_core::say::{day_now, day_start, hour_now};
use moe_core::text::model_label;
use moe_kit::button::{send, small, small_tonal};
use moe_kit::nav::Room;
use moe_kit::overview::{self as look, At};
use moe_kit::{
    BAR_LINE_AGE_W, BAR_LINE_BESIDE_W, BAR_LINE_SHORT_W, BAR_LINE_W, SP_2, SP_5, TOUCH_H, Width,
    icons, width,
};
use moe_proto::{DiaryEntry, PlanStatus, SessionInfo};
use rune::{El, Tx, col, row, text};
use rune_kit::{ButtonVariant, IconButton, Kit, TextInput};

use crate::app::State;
use crate::board;
use crate::cards::Card;
use crate::columns::Place;
use crate::glance::{Glance, Plan, Wait, delivered};
use crate::load::LoadError;
use crate::model::Read;
use crate::overview::{self, QUIET};
use crate::project;
use crate::tree::{in_chats, project_of, unix_now};
use crate::writes::orchestrates;

/// How many agents there are at first, and how many more each time.
const AGENTS: usize = 8;

/// How long ago it was. It never says "now": what is read may be from a while ago.
fn ago(s: &State, at: i64) -> String {
    if unix_now() - at < 60 {
        return s.i18n.t("overview-lt-min");
    }
    super::project::ago(s, at)
}

/// How old all of it is, while there is no connection.
fn age(s: &State) -> Option<String> {
    aged(s, "overview-as-of")
}

fn aged(s: &State, id: &str) -> Option<String> {
    let at = s.model.fell_at?;
    let ago = ago(s, at);
    Some(s.i18n.ta(id, &[("ago", ago.into())]))
}

/// The line of this project. `None`: there is nothing to say there, or it is turned off.
pub(super) fn line(s: &State, k: &Kit, of: &str, at: At) -> Option<El> {
    if s.overview.off || s.model.sessions.load.shown().is_none() {
        return None;
    }
    let i = &s.i18n;
    let g = s.model.glance(of);
    // In the bar, beside the name of a conversation, only the numbers may have room; what they are of is read out, and said under the pointer.
    let room = k.ext::<Room>().0;
    let short = at == At::Bar && room < needs(s);
    // With less than that, one of the numbers: who waits for the person, or else who works.
    let least = at == At::Bar && is_least(s, k);
    if least && g.is_quiet() {
        return None;
    }
    let tight = short || at == At::Phone || (at == At::Bar && moe_kit::nav::tight(k));
    let old = match at {
        At::Bar | At::Phone if tight => aged(s, "overview-seen"),
        _ => age(s),
    };
    // Over the conversation it is always there, and elsewhere it takes no room for nothing.
    if g.is_quiet() && at != At::Bar {
        return None;
    }
    let many = |id: &str, n: usize| (n > 0).then(|| i.ta(id, &[("n", n.into())]));
    let works = many("sb-running", g.works.len());
    let waits = many("overview-waits", g.waits.len());
    let asleep = (works.is_none() && waits.is_none())
        .then(|| many("overview-sleep", g.asleep.len()))
        .flatten();
    let rest = asleep.or_else(|| g.is_quiet().then(|| i.t("overview-quiet")));
    let rest = [rest, old].into_iter().flatten().collect::<Vec<_>>();
    let rest = (!rest.is_empty()).then(|| rest.join(" · "));
    let all = [works.clone(), waits.clone(), rest.clone()];
    let all = all.into_iter().flatten().collect::<Vec<_>>().join(", ");
    let label = i.ta("overview-open", &[("what", all.into())]);
    // A phone and a tab as narrow have room for two of them, and what is old says so. What is read out is all of it.
    let two = tight && waits.is_some() && s.model.fell_at.is_some();
    let works = works.filter(|_| !two);
    let (works, waits) = match short {
        false => (works, waits),
        true => (
            works
                .filter(|_| !least || g.waits.is_empty())
                .map(|_| g.works.len().to_string()),
            many("overview-waits-short", g.waits.len()),
        ),
    };
    let words = look::Line { works, waits, rest };
    let key = match at {
        At::Bar => "overview-line",
        At::List => "overview-line-list",
        At::Phone => "overview-line-phone",
    };
    let of = of.to_string();
    let help = short.then(|| label.clone());
    let line = look::line(k, key, label, at, words);
    let line = match help {
        Some(help) => line.help(help),
        None => line,
    };
    Some(line.on_press(move |s: &mut State, tx: &mut Tx| overview::go(s, tx, of.clone())))
}

/// The width of a conversation whose bar has room for the whole line beside its name and its buttons.
fn needs(s: &State) -> f32 {
    match s.model.fell_at {
        None => BAR_LINE_W,
        Some(_) => BAR_LINE_AGE_W,
    }
}

/// Whether the bar of a conversation has room for one of the numbers only, beside its name whole and its buttons.
pub(super) fn is_least(s: &State, k: &Kit) -> bool {
    let needs = match s.model.columns.all.is_empty() {
        true => BAR_LINE_SHORT_W,
        false => BAR_LINE_BESIDE_W,
    };
    k.ext::<Room>().0 < needs
}

/// On a phone the line goes in a row of its own under the bar. Anywhere else it would cover the words that pass.
pub(super) fn has_row(k: &Kit) -> bool {
    width(k) == Width::Compact
}

/// What goes on in this project, in the line of a list: what waits first, and how old it is while there is no connection.
pub(super) fn in_short(s: &State, of: &str) -> String {
    let (i, g, old) = (&s.i18n, s.model.glance(of), age(s));
    let many = |id: &str, n: usize| (n > 0).then(|| i.ta(id, &[("n", n.into())]));
    let waits = many("overview-waits", g.waits.len());
    // There is room for two.
    let works = many("sb-running", g.works.len()).filter(|_| old.is_none() || waits.is_none());
    let none = (waits.is_none() && works.is_none()).then(|| i.t("overview-quiet"));
    let all = [waits, works, none, old].into_iter().flatten();
    all.collect::<Vec<_>>().join(" · ")
}

/// The line of the project of this conversation.
pub(super) fn of_talk(s: &State, k: &Kit, key: &str, at: At) -> Option<El> {
    let info = s.model.session(key)?;
    let chats = in_chats(info) || crate::hub::is_open(s);
    let of = (!chats).then(|| project_of(info, s.model.grouped()))?;
    line(s, k, &of, at)
}

/// The key of the first thing on the page that the keyboard goes to.
pub(crate) fn first(s: &State, of: &str) -> Option<String> {
    let g = s.model.glance(of);
    let wait = g.waits.first().map(|w| match w {
        Wait::Talk(id) => format!("overview-answer-{id}"),
        Wait::Issue(id, _) => {
            let draft = |c: &&Card| c.draft && c.answer.is_none();
            let plan = s.model.card_of(*id).filter(draft).is_some();
            format!("overview-{}-{id}", if plan { "later" } else { "answer" })
        }
    });
    let agent = || {
        let mut all = g.works.iter().filter_map(|id| s.model.session(id));
        let late = all.clone().find(|i| since(s, i).late);
        let first = late.or_else(|| all.next())?;
        Some(format!("overview-agent-{}", first.session_id))
    };
    let asleep = || g.asleep.first().map(|id| format!("overview-agent-{id}"));
    let plan = || g.plans.first().map(|p| format!("overview-plan-{}", p.id));
    wait.or_else(agent).or_else(asleep).or_else(plan)
}

/// Goes to this place, and the page stays.
fn leads(e: El, to: Place) -> El {
    e.on_press(move |s: &mut State, tx: &mut Tx| overview::lead(s, tx, to.clone()))
}

fn issue(c: &Card) -> Place {
    Place::Issue(c.id, c.project.clone())
}

fn button(
    k: &Kit,
    key: &str,
    name: String,
    off: bool,
    press: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let e = small(k, key, name, |b| {
        let b = b.variant(ButtonVariant::GhostMuted);
        b.disabled(off).on_press(press)
    });
    match width(k) {
        Width::Compact => e.min_h(TOUCH_H),
        _ => e,
    }
}

/// What waits for the person, with the ways to answer it.
fn asks(s: &State, k: &Kit, w: &Wait) -> Option<El> {
    let i = &s.i18n;
    let to = |key: &str, name: &str, place: Place| {
        let go = move |s: &mut State, tx: &mut Tx| overview::lead(s, tx, place.clone());
        small_tonal(k, key, i.t(name), |b| b.on_press(go))
    };
    let id = match w {
        Wait::Talk(id) => {
            let info = s.model.session(id)?;
            let last = info.last_message.as_deref().unwrap_or_default();
            let last = moe_core::text::clean_status_line(last).0;
            let go = to(
                &format!("overview-answer-{id}"),
                super::inbox::asks_for(&s.model, info),
                Place::Talk(id.clone()),
            );
            let key = format!("overview-wait-{id}");
            return Some(look::asks(k, &key, name_of(s, info), last, vec![go]));
        }
        Wait::Issue(id, _) => *id,
    };
    let c = s.model.card_of(id)?;
    let key = format!("overview-issue-{id}");
    if !(c.draft && c.answer.is_none()) {
        let title = format!("{} · {}", c.code, c.title);
        let go = to(&format!("overview-answer-{id}"), "inbox-answer", issue(c));
        return Some(look::asks(k, &key, title, c.note.clone(), vec![go]));
    }
    let title = i.ta("overview-plan-name", &[("title", c.title.as_str().into())]);
    let steps = board::parts(s, id).len();
    let steps = (steps > 0).then(|| i.ta("overview-steps", &[("n", steps.into())]));
    let report = c.consequences.as_ref().map(|r| super::board::impact(s, r));
    let about = steps.into_iter().chain(report).collect::<Vec<_>>();
    let going = overview::answering(s, &s.board, id);
    let later = button(
        k,
        &format!("overview-later-{id}"),
        i.t("overview-later"),
        going || s.model.cut_off(),
        move |s: &mut State, _: &mut Tx| overview::put_off(s, id),
    );
    let review = to(
        &format!("overview-review-{id}"),
        "overview-review",
        issue(c),
    );
    let acts = vec![later, review];
    Some(look::asks(k, &key, title, about.join(" · "), acts))
}

/// The persona that has the issue, or else the name of the conversation.
fn name_of(s: &State, info: &SessionInfo) -> String {
    if orchestrates(info) {
        return s.i18n.t("orchestrator");
    }
    let card = info.place.as_ref().and_then(|p| s.model.card_of(p.card?));
    let who = card
        .and_then(|c| c.persona.as_ref())
        .map(|p| p.name.clone());
    who.unwrap_or_else(|| info.title.clone())
}

/// What an agent does in its own words. Moe makes none up.
fn said(s: &State, info: &SessionInfo) -> String {
    let place = info.place.as_ref();
    let own = place.and_then(|p| p.now.as_ref()).map(|n| n.said.clone());
    let step = info.plan.iter().find(|p| p.status == PlanStatus::Running);
    let step = step.map(|p| p.content.clone());
    let doing = place.and_then(|p| p.doing.clone());
    let all = [own, step, doing].into_iter().flatten();
    let mut all = all.filter(|w| !w.trim().is_empty());
    all.next().unwrap_or_else(|| s.i18n.t("ui-mark-working"))
}

/// An agent at work: since when it does this, and whether it said nothing new for a while.
struct Since {
    at: Option<i64>,
    late: bool,
}

fn since(s: &State, info: &SessionInfo) -> Since {
    let place = info.place.as_ref();
    let own = place.and_then(|p| p.now.as_ref()).map(|n| n.since);
    let last = own.or_else(|| place.and_then(|p| p.last_activity));
    // With no connection nobody knows what came after.
    let now = s.model.fell_at.unwrap_or_else(unix_now);
    let late = last.is_some_and(|at| now - at > QUIET);
    let began = own.or_else(|| place.and_then(|p| p.turn_started));
    Since {
        at: if late { last } else { began.or(last) },
        late,
    }
}

fn agent(s: &State, k: &Kit, info: &SessionInfo, asleep: bool) -> El {
    let i = &s.i18n;
    let place = info.place.as_ref();
    let role = place.map(|p| p.role.as_str()).unwrap_or_default();
    let role = match role {
        "worker" => Some(i.t("role-worker")),
        "reviewer" => Some(i.t("role-reviewer")),
        _ => None,
    };
    let model = place.and_then(|p| p.model.as_deref()).map(model_label);
    let card = place.and_then(|p| s.model.card_of(p.card?));
    let about = [role, model, card.map(|c| c.code.clone())];
    let about = about.into_iter().flatten().collect::<Vec<_>>().join(" · ");
    let Since { at, late } = since(s, info);
    let late = late && !asleep;
    // A phone has no room for both, and that there is no news says more.
    let about = if late && width(k) == Width::Compact {
        String::new()
    } else {
        about
    };
    let ago = at.map(|at| ago(s, at)).unwrap_or_default();
    let when = if late {
        i.ta("overview-silent", &[("ago", ago.into())])
    } else if asleep {
        String::new()
    } else {
        ago
    };
    let until = place.and_then(|p| p.asleep_until).filter(|_| asleep);
    let said = match until {
        Some(at) => {
            let hour = moe_core::sleep::clock(at, None);
            i.ta("overview-asleep", &[("hour", hour.into())])
        }
        None => said(s, info),
    };
    let who = look::Agent {
        name: name_of(s, info),
        about,
        when,
        late,
        works: !asleep,
        said,
    };
    let id = info.session_id.clone();
    let line = look::agent(k, &format!("overview-agent-{id}"), who);
    leads(line, Place::Talk(id))
}

/// The ones with no news are first: they are what the person may want to look at.
fn agents(s: &State, k: &Kit, g: &Glance) -> Vec<El> {
    let of = |ids: &[String]| -> Vec<&SessionInfo> {
        ids.iter().filter_map(|id| s.model.session(id)).collect()
    };
    let mut works = of(&g.works);
    works.sort_by_key(|i| !since(s, i).late);
    let all = works.into_iter().map(|i| (i, false));
    let all: Vec<_> = all
        .chain(of(&g.asleep).into_iter().map(|i| (i, true)))
        .collect();
    let most = AGENTS * (s.files.pages + 1);
    let rest = all.len().saturating_sub(most);
    let more = (rest > 0).then(|| {
        let name = s.i18n.ta("overview-more", &[("n", rest.into())]);
        let turn = |s: &mut State, _: &mut Tx| s.files.pages += 1;
        row().child(button(k, "overview-more", name, false, turn))
    });
    let lines = all.into_iter().take(most);
    lines
        .map(|(i, asleep)| agent(s, k, i, asleep))
        .chain(more)
        .collect()
}

fn plan(s: &State, k: &Kit, p: &Plan) -> Option<El> {
    let i = &s.i18n;
    let c = s.model.card_of(p.id)?;
    let count = [("done", p.done.into()), ("of", p.of().into())];
    let names = p.left.iter().filter_map(|id| s.model.card_of(*id));
    let names = names.map(|c| c.title.clone()).collect::<Vec<_>>();
    let left =
        (!names.is_empty()).then(|| i.ta("overview-left", &[("what", names.join(", ").into())]));
    let (key, count) = (
        format!("overview-plan-{}", p.id),
        i.ta("overview-of", &count),
    );
    let line = look::plan(k, &key, c.title.clone(), (p.done, p.of()), count, left);
    Some(leads(line, issue(c)))
}

fn done(s: &State, k: &Kit, n: usize, e: &DiaryEntry, today: bool) -> El {
    let c = e.card.and_then(|id| s.model.card_of(id));
    let title = c.map_or_else(|| e.text.clone(), |c| c.title.clone());
    let hour = u64::try_from(e.at).ok().filter(|_| !e.day_only);
    let when = if today {
        hour.and_then(hour_now)
    } else {
        day_now(&s.i18n, e.at)
    };
    let line = look::done(
        k,
        &format!("overview-done-{n}"),
        title,
        when.unwrap_or_default(),
    );
    match c {
        Some(c) => leads(line, issue(c)),
        None => line.disabled(true),
    }
}

/// An issue that ended twice was delivered once.
fn once(all: Vec<&DiaryEntry>) -> Vec<&DiaryEntry> {
    let mut seen = HashSet::new();
    let new = |e: &&DiaryEntry| e.card.is_none_or(|id| seen.insert(id));
    all.into_iter().filter(new).collect()
}

/// Where something is asked for, when nothing goes on.
fn asks_for(s: &State, k: &Kit, of: &str) -> Option<El> {
    project::orchestrator(s, of)?;
    let name = s.i18n.t("home-ask");
    let (enter, press) = (of.to_string(), of.to_string());
    let field = TextInput::new(&s.board.ask)
        .label(name.clone())
        .placeholder(s.i18n.t(board::ask_hint(k)))
        .width(None)
        .plain()
        .on_edit(|s: &mut State| &mut s.board.ask)
        .on_submit(move |s: &mut State, tx: &mut Tx| board::ask_in(s, tx, &enter));
    let go = IconButton::new(&icons::PAPER_PLANE_TILT)
        .label(name.clone())
        .disabled(s.board.ask.text.trim().is_empty())
        .on_press(move |s: &mut State, tx: &mut Tx| board::ask_in(s, tx, &press));
    let go = send(k, "overview-ask-send", go).help(name);
    let field = field.build(k).key("overview-ask");
    Some(moe_kit::board::ask(k, "overview-ask-line", field, Some(go)))
}

/// What is on the page, under its bar. A part with nothing in it is not there.
pub(super) fn page(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let g = s.model.glance(of);
    let asked = s.model.sheets.diary(of).map(|d| &d.load);
    let diary = asked.and_then(|d| d.shown());
    let today = day_start(unix_now());
    let some = diary.map(|d| once(delivered(d, today)));
    let some = some.unwrap_or_default();
    let quiet = g.is_quiet() && g.plans.is_empty();
    let last = diary.filter(|_| quiet && some.is_empty());
    let last = last.and_then(|d| delivered(d, 0).into_iter().next());
    let now = match s.model.fell_at {
        None => "overview-agents",
        Some(_) => "overview-agents-was",
    };
    let parts: [(&str, &str, Vec<El>); 5] = [
        (
            "overview-needs",
            "overview-needs",
            g.waits.iter().filter_map(|w| asks(s, k, w)).collect(),
        ),
        ("overview-agents", now, agents(s, k, g)),
        (
            "overview-plans",
            "overview-plans",
            g.plans.iter().filter_map(|p| plan(s, k, p)).collect(),
        ),
        (
            "overview-today",
            "overview-today",
            some.iter()
                .enumerate()
                .map(|(n, e)| done(s, k, n, e, true))
                .collect(),
        ),
        (
            "overview-last",
            "overview-last",
            last.into_iter().map(|e| done(s, k, 0, e, false)).collect(),
        ),
    ];
    let parts = parts.into_iter().filter(|p| !p.2.is_empty());
    let parts = parts.map(|(key, name, all)| look::part(k, key, i.t(name), all));
    let faint = |said: String| text(said).font(k.ty.small).color(k.c.text_faint).wrap();
    let old = age(s).map(|said| faint(said).key("overview-age").w_full());
    let known = s.model.sessions.load.shown().is_some();
    let none = (quiet && known).then(|| {
        let said = text(i.t("overview-quiet")).font(k.ty.ui);
        let said = said.color(k.c.text_muted).wrap().w_full();
        col()
            .key("overview-none")
            .w_full()
            .gap(SP_2)
            .child(said)
            .children(asks_for(s, k, of))
    });
    // The connection says so itself.
    let error = asked
        .and_then(|d| d.error())
        .filter(|e| **e != LoadError::Offline);
    let failed = error.map(|e| {
        let read = Read::Diary(of.into());
        super::failure(s, k, "overview-failed", "diary-failed", e, read)
    });
    col()
        .w_full()
        .gap(SP_5)
        .children(old)
        .children(none)
        .children(parts)
        .children(failed)
}
