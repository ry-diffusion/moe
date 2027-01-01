//! What a person and an agent say: text with its links, drawings, charts and pictures.

use std::rc::Rc;

use moe_core::steps::fence;
use moe_core::{
    ChartKind, ChartSpec, FileKind, FileRef, Img, Segment, code, present, say, segments,
};
use moe_i18n::I18n;
use moe_kit::button::quiet_icon;
use moe_kit::talk::group::{Author, mention};
use moe_kit::talk::{self as look, Plot};
use moe_kit::{DRAWING_H, IMAGE_H, SP_1, SP_2, SP_5, STRIP_H, code_pill, icons};
use rune::{El, Link, PillStyle, Tx, col, row, text};
use rune_kit::{IconButton, Kit, Markdown, TextLink};

use super::{Talk, acts, is_group, turn};
use crate::app::{State, Surface};
use crate::cards::{self, Card, Cards};
use crate::talk::{Mark, Picture, drawing};

/// The cards the words of a conversation may name and, in a group, who they may call.
pub(in crate::view) struct Known {
    pub(super) cards: Cards,
    pub(super) people: Rc<Vec<(Author, String)>>,
    project: Option<String>,
    rev: u64,
}

impl Known {
    pub(in crate::view) fn new(s: &State, key: &str) -> Self {
        let cards = s.model.cards.shown().cloned().unwrap_or_default();
        let info = s.model.session(key);
        Self {
            project: info.and_then(|i| {
                let own = i.place.as_ref().and_then(|p| p.project.clone());
                own.or_else(|| cards::project_of(&cards, i))
            }),
            cards,
            people: Rc::new(match info {
                Some(i) if is_group(i) => crate::view::group::people(s),
                _ => Vec::new(),
            }),
            rev: s.model.cards_rev,
        }
    }
}

fn card_pill(k: &Kit, card: &Card) -> PillStyle {
    code_pill(
        k.dark,
        code::colour_of(&card.project, moe_kit::PROJECT_INKS),
    )
}

/// Before the id of who is called, in a link.
const WHO: &str = "who:";

/// The cards named in `said` and who is called in it, as links, in their order.
fn links(
    cards: &Cards,
    project: Option<&str>,
    people: &[(Author, String)],
    said: &str,
) -> Vec<TextLink> {
    let names: Vec<&str> = people.iter().map(|(a, _)| a.name.as_str()).collect();
    let found = cards::links(cards, project, said).into_iter();
    let mut all: Vec<_> = found.map(|(at, id)| (at, cards::target(id))).collect();
    let called = moe_core::mention::calls(said, &names).into_iter();
    all.extend(called.map(|(n, at)| (at, format!("{WHO}{}", people[n].1))));
    all.sort_by_key(|(at, _)| at.start);
    all.into_iter()
        .map(|(at, to)| TextLink::new(at, to))
        .collect()
}

fn follow(s: &mut State, target: &str, tx: &mut Tx) {
    if let Some(id) = cards::id_of(target) {
        s.surface = Some(Surface::Card(id));
    } else if let Some(id) = target.strip_prefix(WHO) {
        crate::view::group::show(s, tx, id);
    } else if let Err(error) = tx.open_url(target) {
        tracing::warn!(%error, "a link did not open");
    }
}

/// A button that copies `said`.
pub(super) fn copy(t: Talk<'_>, key: &str, name: &str, said: Rc<str>) -> El {
    copy_words(t.i(), t.k, key, name, said)
}

pub(in crate::view) fn copy_words(i: &I18n, k: &Kit, key: &str, name: &str, said: Rc<str>) -> El {
    let button = IconButton::new(&icons::COPY_SIMPLE)
        .label(i.t(name))
        .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(said.to_string()));
    quiet_icon(k, key, button).size(SP_5, SP_5)
}

/// An agent's words. A card's code, and who is called, are links drawn as chips; Rune leaves code and written links alone.
pub(super) fn markdown(t: Talk<'_>, k: &Kit, key: String, said: &str, live: bool) -> El {
    let known = t.known;
    let (cards, project) = (known.cards.clone(), known.project.clone());
    let (named, painted, kit) = (known.cards.clone(), known.cards.clone(), k.clone());
    let (people, faces) = (known.people.clone(), known.people.clone());
    let names: Vec<String> = people.iter().map(|(a, _)| a.name.clone()).collect();
    let copy_name = t.i().t("act-copy-content");
    let (inside, frame_kit, frame_key) = (key.clone(), k.clone(), (k.dark, copy_name.clone()));
    let words = Markdown::new(said)
        .key(key)
        .text_links((known.rev, project.clone(), names), move |run: &str| {
            links(&cards, project.as_deref(), &people, run)
        })
        .link_pill(move |url| {
            if let Some(id) = url.strip_prefix(WHO) {
                let (who, _) = faces.iter().find(|(_, its)| its == id)?;
                return Some((mention(&kit, who), None));
            }
            let card = painted.get(&cards::id_of(url)?)?;
            Some((card_pill(&kit, card), None))
        })
        .link_pill_key((known.rev, k.dark))
        .link_help(move |url| Some(named.get(&cards::id_of(url)?)?.title.clone()))
        .link_help_key(known.rev)
        .on_link_tx(follow)
        .code_frame(move |block, code| {
            let source: Rc<str> = code.source.into();
            let button = IconButton::new(&icons::COPY_SIMPLE)
                .label(copy_name.clone())
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(source.to_string()));
            let key = format!("{inside}-copy-{}", code.index);
            let button = quiet_icon(&frame_kit, &key, button).size(SP_5, SP_5);
            look::cornered(block, button)
        })
        .code_frame_key(frame_key);
    look::said(k, words, live)
}

/// A person's words, as they were typed, with the same chips.
pub(super) fn typed(k: &Kit, known: &Known, said: &str) -> El {
    let named = cards::links(&known.cards, known.project.as_deref(), said);
    let words = text(said.to_string())
        .selectable(true)
        .selection_color(k.selection());
    let words = named.into_iter().fold(words, |words, (at, id)| {
        let card = &known.cards[&id];
        let link = Link::new(at.clone(), cards::target(id)).help(card.title.clone());
        words.pill(at, card_pill(k, card)).link(link)
    });
    words.on_link(follow)
}

/// A picture of the conversation, or why it is not there yet.
pub(super) fn picture(t: Talk<'_>, of: &Picture, name: &str, high: f32) -> El {
    drawn(t.s, t.k, of, name, t.c.size_of(of), high)
}

fn drawn(s: &State, k: &Kit, of: &Picture, name: &str, room: Option<[u32; 2]>, high: f32) -> El {
    let image = s.images.get(of);
    let refused = s.model.pictures.get(of);
    let refused = refused.is_some_and(|p| p.error().is_some());
    let broken = image.is_some_and(|i| i.error().is_some());
    let failed = refused || broken;
    let why = if failed {
        "image-failed"
    } else {
        "image-loading"
    };
    look::picture(k, name, image, room, high, s.i18n.t(why), !failed)
}

/// The same, and a press shows it large.
pub(super) fn opens(t: Talk<'_>, which: String, of: &Picture, name: &str, high: f32) -> El {
    opens_in(t.s, t.k, which, of, name, t.c.size_of(of), high)
}

/// The same outside of a conversation. `room`: its size, when it is known before it comes.
pub(in crate::view) fn opens_in(
    s: &State,
    k: &Kit,
    which: String,
    of: &Picture,
    name: &str,
    room: Option<[u32; 2]>,
    high: f32,
) -> El {
    let shown = drawn(s, k, of, name, room, high);
    let broken = s.images.get(of).is_some_and(|i| i.error().is_some());
    let load = s.model.pictures.get(of);
    if broken || load.is_some_and(|p| p.error().is_some()) {
        return shown;
    }
    let says = s.i18n.t("act-picture-open");
    acts::pressable(k, &which, shown.label(name.to_string()), of).help(says)
}

pub(super) fn pictures(t: Talk<'_>, key: String, all: &[(Picture, String)]) -> Option<El> {
    match all {
        [] => None,
        [(one, name)] => Some(opens(t, key, one, name, IMAGE_H)),
        many => {
            let cells = many.iter().enumerate();
            let cells =
                cells.map(|(n, (p, name))| opens(t, format!("{key}-{n}"), p, name, STRIP_H));
            let cells = cells.collect();
            Some(look::strip(key, cells))
        }
    }
}

/// The same, of what a person sent.
pub(super) fn sent_pictures(t: Talk<'_>, key: String, all: &[(Picture, String)]) -> Option<El> {
    pictures(t, key, all).map(|p| look::matte(t.k, p))
}

pub(super) fn named(t: Talk<'_>, images: &[Img]) -> Vec<(Picture, String)> {
    let name = |n: usize| t.i().ta("ui-picture", &[("n", (n + 1).into())]);
    let all = images.iter().enumerate();
    all.map(|(n, i)| (Picture::of(i), name(n))).collect()
}

pub(super) fn chart_of(k: &Kit, key: String, chart: ChartSpec) -> El {
    let plot = match chart.kind {
        ChartKind::Bar => Plot::Bars,
        ChartKind::Line => Plot::Line,
        ChartKind::Area => Plot::Area,
        ChartKind::Pie => Plot::Pie,
    };
    look::chart(k, key, chart.title, &chart.points, plot)
}

pub(super) fn answer(t: Talk<'_>, from: usize, said: &str, images: &[Img], live: bool) -> El {
    // Sessions of before kept an error of the service as an answer.
    if images.is_empty()
        && let Some(error) = say::legacy_error_text(said)
    {
        return super::items::trouble(t, from, error);
    }
    let parts = segments(said).into_iter().enumerate().map(|(n, part)| {
        let key = format!("answer-{from}-{n}");
        match part {
            Segment::Text(said) => markdown(t, t.k, key, &said, live),
            Segment::Svg(svg) => {
                let name = t.i().ta("ui-picture", &[("n", (n + 1).into())]);
                picture(t, &Picture::of(&drawing(&svg)), &name, DRAWING_H)
            }
            Segment::Mermaid(source) => markdown(t, t.k, key, &fence(&source, "mermaid"), live),
            Segment::Chart(chart) => chart_of(t.k, key, chart),
        }
    });
    col()
        .w_full()
        .min_w(0.0)
        .gap(SP_2)
        .children(parts)
        .children(pictures(t, format!("pictures-{from}"), &named(t, images)))
}

/// How large it is, or that it is a folder.
pub(in crate::view) fn file_size(i: &I18n, f: &FileRef) -> String {
    if f.kind == FileKind::Dir {
        i.t("file-folder")
    } else {
        moe_core::text::fmt_bytes(f.size)
    }
}

pub(super) fn file_of(t: Talk<'_>, f: &FileRef, acts: Vec<El>) -> El {
    look::file(
        t.k,
        icons::at(present::file_icon(f)),
        f.name.clone(),
        file_size(t.i(), f),
        acts,
    )
}

/// What a person sent.
pub(super) struct Sent<'a> {
    pub text: &'a str,
    pub images: &'a [Img],
    pub files: &'a [FileRef],
    pub at: u64,
}

/// What came with it: its pictures, the pieces of a design and the files.
pub(super) fn with_sent(t: Talk<'_>, at: usize, m: &Sent<'_>) -> Vec<El> {
    let (designs, images): (Vec<_>, Vec<_>) =
        (m.images.iter().cloned()).partition(|i| i.design.is_some());
    let designs = designs.iter().enumerate().filter_map(|(n, i)| {
        let d = i.design.as_ref()?;
        let path = match &d.layer {
            Some((_, layer)) => format!("{} › {layer}", d.frame_name),
            None => d.frame_name.clone(),
        };
        let bare = d.facts.is_empty();
        let note = bare.then(|| t.i().t("design-chip-unavailable"));
        let image = t.s.images.get(&Picture::of(i));
        let key = format!("design-{at}-{n}");
        let card = look::design(t.k, &key, image, d.name().into(), path, note);
        let of = d.clone();
        Some(card.on_press(move |s: &mut State| crate::design::open_here(s, &of)))
    });
    let pictures = sent_pictures(t, format!("pictures-{at}"), &named(t, &images));
    pictures
        .into_iter()
        .chain(designs)
        .chain(m.files.iter().map(|f| file_of(t, f, Vec::new())))
        .collect()
}

pub(super) fn sent(t: Talk<'_>, at: usize, m: Sent<'_>) -> El {
    let (k, i, mark) = (t.k, t.i(), Mark::Item(at));
    let long = say::is_long(m.text);
    let cut = long && !t.is_open(mark, None);
    let more = long.then(|| {
        let name = i.t(if cut { "show-more" } else { "show-less" });
        look::quiet_link(k, format!("more-{at}"), name).on_press(turn(mark))
    });
    let bubble =
        (!m.text.is_empty()).then(|| look::bubble(k, typed(k, t.known, m.text), cut, more));
    let date = say::sent_now(i, m.at).map(|d| {
        let date = text(d).font(k.ty.text_small).color(k.c.text_faint);
        date.pr(SP_2)
    });
    let words =
        (!m.text.is_empty()).then(|| copy(t, &format!("copy-{at}"), "u-copy", m.text.into()));
    let actions = row()
        .h(SP_5)
        .gap(SP_1)
        .items_center()
        .children(date)
        .children(acts::of_message(t, at))
        .children(words);
    let mut parts = with_sent(t, at, &m);
    parts.extend(bubble);
    if t.is_named() {
        // The line over it has the time and what can be done to it.
        let theirs = col().w_full().min_w(0.0).items_start().gap(SP_2);
        return theirs.children(parts);
    }
    // On a phone nothing is under a pointer, and the words need the room.
    let beside = moe_kit::width(k) != moe_kit::Width::Compact;
    // Beside the last part, not under it: a line that only shows under the pointer would leave a hole.
    let last = parts
        .pop()
        .map(|l| look::yours(l, beside.then(|| look::on_hover(actions))));
    let parts = parts.into_iter().map(|p| look::yours(p, None));
    col()
        .w_full()
        .items_end()
        .gap(SP_1)
        .hover_group()
        .children(parts)
        .children(last)
}
