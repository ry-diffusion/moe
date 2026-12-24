//! The rows of a conversation, one file for each family of items: words, steps, and the rest. What each says comes from `moe-core` and
//! `moe-proto`, where the current interface reads it too; how it looks is in `moe_kit::talk`.

use moe_core::say;
use moe_core::tasks::record::State as RunState;
use moe_i18n::I18n;
use moe_kit::talk::{self, Going, Word};
use moe_kit::{SP_2, SP_4, TALK_GAP, TALK_TOP};
use moe_proto::rows::{joined_in, thinking_seed};
use moe_proto::{Item, SessionInfo};
use rune::{El, Tx, col, el, row, text};
use rune_kit::Kit;

use crate::app::State;
use crate::model::Event;
use crate::talk::{Conversation, Mark};

mod items;
mod steps;
mod words;

pub(super) use words::Known;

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

    fn i(&self) -> &'a I18n {
        &self.s.i18n
    }

    fn is_open(&self, mark: Mark, item: Option<&Item>) -> bool {
        self.s.model.is_open(mark, item)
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
    let body = match first {
        Item::Tool(tool) if to - from == 1 => steps::step(t, from, tool),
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
    let above = if from == 0 { TALK_TOP } else { TALK_GAP };
    let mut row = col().w_full().px(SP_4).pt(above).child(body);
    if to == t.c.end() {
        // In the last row, not under the list: rows that grow would pass over what is beside them.
        row = row.pb(SP_4).children(thinking(t));
    }
    if s.model.running() && from + 2 >= t.c.end() {
        talk::arrives(row)
    } else {
        row
    }
}

/// Under the last item: the agent works and nothing else says so.
fn thinking(t: Talk<'_>) -> Option<El> {
    if !t.s.model.works_in_silence() {
        return None;
    }
    let k = t.k;
    let said = text_of_verb(t);
    let line = row()
        .key("thinking")
        .role("status")
        .gap(SP_2)
        .items_center()
        .child(talk::thinking_mark(k))
        .child(talk::shimmer(k, said, k.ty.ui, k.c.text_faint));
    Some(col().w_full().pt(SP_2).child(line))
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
        vec![Word::Live(text_of_verb(t))]
    } else if live {
        vec![Word::Live(first(true))]
    } else if open {
        vec![Word::Quiet(say::thought_caption(t.i(), ms))]
    } else {
        vec![
            Word::Quiet(say::thought_caption(t.i(), ms)),
            Word::Long(first(false)),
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
