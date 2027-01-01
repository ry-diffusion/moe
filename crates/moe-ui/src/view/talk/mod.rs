//! The rows of a conversation, one file for each family of items: words, steps, and the rest. What each says comes from `moe-core` and
//! `moe-proto`, where the current interface reads it too; how it looks is in `moe_kit::talk`.

use std::collections::HashSet;

use moe_core::group_chat::is_message;
use moe_core::tasks::record::State as RunState;
use moe_core::tiles::Pane;
use moe_core::{Diff, Tool, say};
use moe_i18n::I18n;
use moe_kit::button::small;
use moe_kit::diff::counts;
use moe_kit::talk::{self, Going, Word};
use moe_kit::{SP_2, SP_4, TALK_TOP, chat_look};
use moe_proto::rows::{joined_in, thinking_seed};
use moe_proto::{Item, SessionInfo};
use rune::{El, Tx, col, el, memo, row, text};
use rune_kit::Kit;

use crate::app::State;
use crate::model::Event;
use crate::panel;
use crate::talk::{Conversation, Mark, agent_name};

pub(super) mod acts;
pub(super) mod artifact;
pub(super) mod ask;
mod boxes;
pub(super) mod brief;
pub(super) mod group;
mod items;
mod queue;
mod steps;
mod who;
mod words;

pub(crate) use acts::typed;
pub(super) use acts::{find_bar, over};
pub(super) use artifact::icon_of as artifact_icon;
use steps::Goes;
pub(super) use steps::{run_body, slots_of, whole};
pub(super) use words::{Known, copy_words, file_size, opens_in};

/// What a row is drawn from.
#[derive(Clone, Copy)]
struct Talk<'a> {
    s: &'a State,
    k: &'a Kit,
    known: &'a Known,
    c: &'a Conversation,
    /// The session, by its key and as the list has it.
    key: &'a str,
    info: Option<&'a SessionInfo>,
}

impl<'a> Talk<'a> {
    fn new(s: &'a State, k: &'a Kit, known: &'a Known) -> Option<Self> {
        let (key, fetch) = s.model.conversation()?;
        let c = fetch.load.shown()?;
        let info = s.model.session(key);
        Some(Self {
            s,
            k,
            known,
            c,
            key,
            info,
        })
    }

    /// A conversation that is on screen beside the open one.
    fn beside(s: &'a State, k: &'a Kit, known: &'a Known, key: &'a str) -> Option<Self> {
        Some(Self {
            s,
            k,
            known,
            c: s.model.conversations.get(key)?.load.shown()?,
            key,
            info: s.model.session(key),
        })
    }

    fn i(&self) -> &'a I18n {
        &self.s.i18n
    }

    fn is_open(&self, mark: Mark, item: Option<&Item>) -> bool {
        self.s.model.is_open(mark, item)
    }

    fn is_group(&self) -> bool {
        self.info.is_some_and(is_group)
    }

    /// Who speaks is said over the words. A chat of several has names of its own, in every style.
    fn is_named(&self) -> bool {
        chat_look(self.k).named && !self.is_group()
    }

    /// The agent works on the last row.
    fn is_live(&self, to: usize) -> bool {
        self.s.model.running() && to == self.c.end()
    }

    /// The folder of the session, which is left out of the paths.
    fn folder(&self) -> String {
        self.info.map(|i| format!("{}/", i.cwd)).unwrap_or_default()
    }
}

/// A chat where projects and helpers may be called: its messages have rows of their own, over all the width.
pub(crate) fn is_group(info: &SessionInfo) -> bool {
    let place = info.place.as_ref();
    info.parent.is_none() && place.is_some_and(|p| p.in_chats && p.role == "chat")
}

fn turn(mark: Mark) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |s, tx| {
        s.send(tx.clock(), Event::Mark(mark));
    }
}

/// Row `n` of the open conversation.
pub(super) fn row_of(s: &State, k: &Kit, known: &Known, n: usize) -> El {
    let Some(t) = Talk::new(s, k, known) else {
        return el();
    };
    let Some((from, to)) = t.c.rows().get(n).copied() else {
        return el();
    };
    let all = t.c.window();
    let Some(first) = all.get(from) else {
        return el();
    };
    let group = t.is_group() && is_message(first);
    if group && let Some(fold) = group::folded(t, from) {
        return fold;
    }
    let body = match first {
        message if group => group::message(t, from, message),
        Item::Tool(tool) if to - from == 1 => steps::alone(t, from, tool),
        Item::Tool(_) => steps::group(t, from, to),
        Item::Agent { text, images } if to - from == 1 => {
            words::answer(t, from, text, images, t.is_live(to))
        }
        Item::Agent { .. } => match joined_in(all, from, to) {
            Item::Agent { text, images } => words::answer(t, from, &text, &images, t.is_live(to)),
            _ => el(),
        },
        other => items::item(t, from, other),
    };
    // Only the start of the whole conversation has more room above: a row that was the first one held must not move when older ones come.
    let body = match acts::is_found(s, from, to) {
        Some(here) => talk::found(k, body, here),
        None => body,
    };
    let named = t.is_named() && !matches!(first, Item::TurnEnd { .. });
    let body = match named {
        true => who::under_name(t, from, first, body),
        false => body,
    };
    let above = match from {
        0 => TALK_TOP,
        _ if group && group::goes_on(t, from) => 0.0,
        _ if named => who::above(t, from, first),
        _ => chat_look(k).row_gap,
    };
    let mut row = col().w_full().pt(above).child(body);
    if !group {
        row = row.px(SP_4);
    }
    // Not the last item: the end of a turn is one and has no row.
    if n + 1 == t.c.rows().len() {
        // In the last row, not under the list: rows that grow would pass over what is beside them.
        row = row.pb(SP_4).children(after(t));
    }
    if s.model.running() && from + 2 >= t.c.end() {
        talk::arrives(row)
    } else {
        row
    }
}

/// Why the agent failed, where the current interface says it: among the items, whose last error is the reason. This is for when that error is
/// not in the part of the conversation that is here.
fn failure(t: Talk<'_>) -> Option<El> {
    let place = t.info?.place.as_ref().filter(|p| p.failed)?;
    let why = place.failure.as_deref()?;
    let works = t.s.model.running() || t.s.model.starts();
    let told = t.c.items.iter().any(|i| matches!(i, Item::Error { .. }));
    (!works && !told).then(|| items::trouble(t, t.c.end(), why))
}

/// Under everything else: why the agent failed, that it works, what it waits for, and what waits for it.
fn after(t: Talk<'_>) -> Option<El> {
    let queue = queue::waiting(t);
    let thinking = thinking(t);
    let awaited = t.s.model.watches().iter().map(|w| acts::awaited(t, w));
    let awaited: Vec<El> = awaited.collect();
    let failure = failure(t);
    let changed = changed(t);
    let apart = chat_look(t.k).apart;
    let failed = apart.then(|| boxes::failed(t)).flatten();
    let nothing = failure.is_none() && thinking.is_none() && changed.is_none() && failed.is_none();
    if nothing && queue.is_empty() && awaited.is_empty() {
        return None;
    }
    // A message of a group reaches the edge; this does not.
    let room = if t.is_group() { SP_4 } else { 0.0 };
    let all = col().w_full().px(room).pt(SP_2).gap(SP_2);
    let all = all.children(failed).children(changed);
    let all = all.children(failure).children(thinking).children(awaited);
    // What the person wrote and waits is theirs, not of who speaks over it.
    let named = t.is_named();
    Some(match named {
        true => col()
            .w_full()
            .gap(SP_2)
            .child(who::under_the_end(t, all))
            .children(queue.into_iter().map(|q| who::theirs(t, q))),
        false => all.children(queue),
    })
}

/// What the last turn changed, once it ended.
fn changed(t: Talk<'_>) -> Option<El> {
    if t.s.model.running() || t.s.model.starts() || t.is_group() {
        return None;
    }
    let (k, i, all) = (t.k, t.i(), t.c.window());
    let from = all.range(0..t.c.end());
    let mut turn: Vec<&Tool> = Vec::new();
    for item in from {
        match item {
            Item::User { .. } => turn.clear(),
            Item::Tool(tool) if !tool.diffs.is_empty() => turn.push(tool),
            _ => {}
        }
    }
    let last = turn.last()?.id.clone();
    // Counting reads every line of every change, and this row is drawn again with each letter in the box.
    let card = memo(
        "changed-memo",
        (last, turn.len(), k.dark, i.lang.code()),
        || {
            let diffs = || turn.iter().flat_map(|t| &t.diffs);
            let files: HashSet<&str> = diffs().map(|d| d.path.as_str()).collect();
            let sum = |a: (usize, usize), b: (usize, usize)| (a.0 + b.0, a.1 + b.1);
            let (gone, come) = diffs().map(Diff::stats).fold((0, 0), sum);
            let said = i.ta("changed-n", &[("n", files.len().into())]);
            let look = small(k, "changed-review", i.t("changed-review"), |b| {
                b.on_press(|s: &mut State| panel::show(s, Pane::Changes))
            });
            talk::changed(k, said, counts(k, come as u64, gone as u64), look)
        },
    );
    Some(card)
}

/// A conversation nothing was said in yet may have messages that wait.
pub(super) fn before_the_first(s: &State, k: &Kit, known: &Known) -> Option<El> {
    after(Talk::new(s, k, known)?)
}

/// Under the last item: the agent starts, or works and nothing else says so.
fn thinking(t: Talk<'_>) -> Option<El> {
    let k = t.k;
    let said = if t.s.model.starts() {
        let agent = t.info.map_or("", |i| agent_name(&i.agent));
        t.i().ta("connecting", &[("name", agent.into())])
    } else if t.s.model.works_in_silence() {
        text_of_verb(t)
    } else {
        return None;
    };
    let time = t.s.model.turn_said().map(|secs| {
        text(say::secs_text(secs))
            .font(k.ty.ui)
            .color(k.c.text_faint)
    });
    let step = step_before(t, t.c.end()).filter(|_| !t.s.model.starts());
    let step = step.map(|s| text(s.to_string()).font(k.ty.ui).color(k.c.text_faint));
    let line = row()
        .key("thinking")
        .role("status")
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .items_center()
        .child(talk::thinking_mark(k))
        // Of the two, what gives way in a narrow window is the step.
        .child(row().child(talk::shimmer(k, said, k.ty.ui, k.c.text_faint)))
        .children(step.map(|s| s.truncate().min_w(0.0).shrink()))
        .children(time);
    Some(line)
}

/// What the agent last said it was doing in this turn, before the item `at`: what it thinks about now (card MOE-1429).
fn step_before(t: Talk<'_>, at: usize) -> Option<&str> {
    let before = t.c.items[..at.saturating_sub(t.c.base).min(t.c.items.len())].iter();
    before
        .rev()
        // A note of Moe comes in the middle of a turn.
        .take_while(|i| !matches!(i, Item::User { system: None, .. } | Item::TurnEnd { .. }))
        .find_map(|i| match i {
            Item::Tool(tool) => moe_core::steps::purpose(tool),
            _ => None,
        })
}

/// What the thought `at` led to: the first of the steps after it that says what it is for. One step alone says it in its own line, right
/// below; several are folded in one that only counts them.
fn step_after(t: Talk<'_>, at: usize) -> Option<&str> {
    let after = t.c.items.get(at.saturating_sub(t.c.base) + 1..)?.iter();
    let steps = after.map_while(|i| match i {
        Item::Tool(tool) if !crate::talk::own_card(i) => Some(tool),
        _ => None,
    });
    let folded = steps.clone().nth(1).is_some();
    steps.filter(|_| folded).find_map(moe_core::steps::purpose)
}

fn text_of_verb(t: Talk<'_>) -> String {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    let session = BuildHasherDefault::<DefaultHasher>::default().hash_one(t.key);
    let seed = thinking_seed(t.c.window(), session);
    format!("{}…", t.i().lang.thinking_verb(seed, t.s.model.verb))
}

fn going_of(state: RunState) -> Going {
    match state {
        RunState::Running => Going::Running,
        RunState::Queued => Going::Queued,
        RunState::Done => Going::Done,
        RunState::Failed => Going::Failed,
        RunState::Cancelled => Going::Stopped,
    }
}

/// A thought: hidden when there is nothing in it, its last line while it is written, how long it took afterwards.
fn thought(t: Talk<'_>, at: usize, item: &Item, said: &str, ms: u64) -> El {
    let (k, said) = (t.k, said.trim());
    let live = t.s.model.is_thinking(at);
    if said.is_empty() && !live {
        return el();
    }
    let mark = Mark::Item(at);
    let open = !said.is_empty() && t.is_open(mark, Some(item));
    let first = |last| {
        say::thought_line(said, last)
            .unwrap_or_default()
            .to_string()
    };
    let words = if live && said.is_empty() {
        let step = step_before(t, at).map(|s| Word::Long(s.to_string()));
        [Word::Live(text_of_verb(t))]
            .into_iter()
            .chain(step)
            .collect()
    } else if live {
        vec![Word::Live(first(true))]
    } else if open {
        vec![Word::Quiet(say::thought_caption(t.i(), ms))]
    } else {
        vec![
            Word::Quiet(say::thought_caption(t.i(), ms)),
            Word::Long(step_after(t, at).map_or_else(|| first(false), str::to_string)),
        ]
    };
    let folds = (!said.is_empty()).then_some(open);
    let line = talk::line(k, format!("thought-{at}"), folds, None, words, None);
    let line = if folds.is_some() {
        line.on_press(turn(mark))
    } else {
        line
    };
    let body = open.then(|| {
        let quiet = talk::quieter(k);
        let said = words::markdown(t, &quiet, format!("thought-md-{at}"), said, live);
        talk::thought_body(k, format!("thought-body-{at}"), said)
    });
    col().w_full().child(line).children(body)
}

/// The words of `item` when they are only shown, never pressed.
fn plain(k: &Kit, said: &str) -> El {
    text(said.to_string())
        .font(k.ty.text_small)
        .color(k.c.text_muted)
        .wrap()
        .w_full()
}
