//! Under the conversation: the box where its next message is written (`moe-ui`: `composer.rs`). What becomes of the words is decided in
//! [`crate::composer`].

use std::path::PathBuf;

use moe_core::FileRef;
use moe_core::present;
use moe_core::slash::{MoeCmd, moe_command};
use moe_core::steps as said;
use moe_core::text::fmt_bytes;
use moe_kit::button::button;
use moe_kit::composer::{self as look, Dress, Pill};
use moe_kit::dialog::dialog;
use moe_kit::floating::on_glass;
use moe_kit::icons;
use moe_kit::talk::{code, scroll_box};
use moe_kit::{SP_2, SP_6, WHOLE_H, WHOLE_W, Width, width};
use moe_proto::Draft as Words;
use rune::{ClipboardContent, El, FileHandle, Key, KeyEvent, Mods, Tx, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextArea};

use super::talk::{Known, acts, ask, file_size, group, is_group};
use super::{failure, talk_key, waiting};
use crate::actions;
use crate::app::{State, Surface};
use crate::attach::{self, Piece, Source};
use crate::columns;
use crate::composer::Draft;
use crate::load::Load;
use crate::model::{Event, Read};
use crate::talk::Picture;

pub(crate) const FIELD: &str = "composer-text";

/// `k` is the one of what floats, and `under_h` the height of what is under the box.
pub(super) fn composer(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    id: &str,
    under_h: f32,
) -> Option<El> {
    // Under the box there is no surface: those words keep their colours.
    let (ground, k) = (k, &on_glass(k));
    let of = s.model.of(id);
    if s.model.going(id).is_some() {
        let pieces = of.draft().map(|d| pieces(s, k, d)).unwrap_or_default();
        return super::moving::held(s, k, ground, id, under_h, pieces);
    }
    let draft = of.draft()?;
    // Each box is of its own conversation, whichever is the active one when something happens to it.
    let own = |id: &str| id.to_string();
    let wide = s.model.session(id).is_some_and(is_group);
    let i = &s.i18n;
    let running = of.running();
    let (written, sent, keyed, pasted) = (own(id), own(id), own(id), own(id));
    let field = TextArea::new(&draft.text)
        .label(i.t("composer-label"))
        .placeholder(placeholder(s, id, (wide, width(k) == Width::Compact)))
        .on_edit_opt(move |s: &mut State| {
            s.model.draft_in(&written).map(|d: &mut Draft| &mut d.text)
        })
        .on_submit(move |s: &mut State, tx: &mut Tx| {
            columns::enter_talk(s, tx.clock(), &sent);
            submit(s, tx, false)
        })
        .on_key_preview(move |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            columns::enter_talk(s, tx.clock(), &keyed);
            typed(s, ev, tx)
        })
        .on_input_paste(
            move |s: &mut State, copied: &ClipboardContent, tx: &mut Tx| {
                columns::enter_talk(s, tx.clock(), &pasted);
                attach::paste(s, copied, tx)
            },
        );
    // Each conversation has a box of its own: the caret and what can be undone stay with the words.
    let field = look::words(k, field).key(format!("{FIELD}-{id}"));
    let stop = running.then(|| {
        let name = i.t("m-stop");
        let id = own(id);
        let press = move |s: &mut State, tx: &mut Tx| {
            columns::enter_talk(s, tx.clock(), &id);
            s.send(tx.clock(), Event::Halt);
        };
        look::tool(
            k,
            "composer-stop",
            &icons::STOP,
            name.clone(),
            Dress::Outlined,
            false,
            |b| b.on_press(press),
        )
        .help(name)
    });
    let empty = draft.is_empty();
    // It waits for what is being read, which its own piece says.
    let off = empty || !draft.reading.is_empty();
    let send = (!running || !empty).then(|| {
        let name = i.t(if running { "queue-send" } else { "u-send" });
        let id = own(id);
        let press = move |s: &mut State, tx: &mut Tx| {
            columns::enter_talk(s, tx.clock(), &id);
            submit(s, tx, false)
        };
        look::tool(
            k,
            "composer-send",
            &icons::ARROW_UP,
            name.clone(),
            Dress::Solid,
            off,
            |b| b.on_press(press),
        )
        .help(name)
    });
    let many = draft.text.text.contains('\n');
    let after = stop.into_iter().chain(send).collect();
    let add = look::tool(
        k,
        "composer-attach",
        &icons::PLUS,
        i.t("act-attach"),
        Dress::Quiet,
        false,
        |b| b.on_press(attach::pick),
    )
    .help(i.t("attach"));
    let pieces = pieces(s, k, draft);
    let attached = (!pieces.is_empty()).then(|| look::attached(pieces));
    let frame = look::frame(
        k,
        s.over_box.as_deref() == Some(id),
        super::chin::going_on(of),
        many,
        attached,
        Some(add),
        field,
        after,
    )
    .key("composer")
    .on_drop_hover({
        let id = own(id);
        move |s: &mut State, over, _| s.over_box = over.then(|| id.clone())
    });
    let over = own(id);
    // A desktop gives paths, and a folder can be one of them.
    let frame = if s.handles {
        frame.on_drop_file_handles(move |s: &mut State, files: &[FileHandle], tx| {
            s.over_box = None;
            columns::enter_talk(s, tx.clock(), &over);
            let all = files.iter().cloned().map(Source::Handle);
            attach::attach(s, tx.clock(), all.collect());
        })
    } else {
        frame.on_drop_files(move |s: &mut State, paths: &[PathBuf], tx| {
            s.over_box = None;
            columns::enter_talk(s, tx.clock(), &over);
            let all = paths.iter().cloned().map(Source::Path);
            attach::attach(s, tx.clock(), all.collect());
        })
    };
    let asked = ask::asked(s, k, &Known::new(s, id), id);
    let asked = asked.map(|card| look::above(k, card));
    let sleeps = super::chin::sleeps(s, k, of);
    let lacks = super::chin::lacks(s, k, of);
    let chin = (!wide).then(|| {
        // A phone has no toolbar for them at the top.
        let small = width(k) == Width::Compact;
        let plugins = small.then(|| super::plugins::tools(s, ground, layer));
        super::chin::chin(s, ground, layer, of, plugins.flatten())
    });
    let replying = draft.quote.as_ref().filter(|_| wide);
    let replying = replying.map(|quote| group::replying(s, k, id, quote));
    let told = super::plugins::notices(s, k, id).into_iter();
    let contract = super::contract::lines(s, k, id);
    let lines: Vec<El> = told
        .chain(contract)
        .chain(lacks)
        .chain(sleeps)
        .chain(replying)
        .collect();
    let strip = (!lines.is_empty()).then(|| look::strip(k, lines));
    // What "/" and "@" list is for who is writing, which is only in the active one.
    let offered = of.is_active().then(|| offered(s, k)).flatten();
    let over = asked.into_iter().chain(offered).chain(strip);
    let typing = of.is_active().then(|| super::group::typing(s, ground));
    let typing = typing.flatten();
    let under = chin.flatten().into_iter().chain(typing).collect();
    Some(look::place(
        ground,
        wide,
        over.collect(),
        frame,
        under,
        under_h,
    ))
}

/// What is attached to the draft, each with its ×.
fn pieces(s: &State, k: &Kit, draft: &Draft) -> Vec<El> {
    let i = &s.i18n;
    let detach = |key: &str, name: &str, on_picture: bool, piece: Piece| {
        let label = i.ta("attach-remove", &[("name", name.into())]);
        let key = format!("detach-{key}");
        look::round(k, &key, &icons::X, label, on_picture, |b| {
            b.on_press(move |s: &mut State, _: &mut Tx| s.model.detach(&piece))
        })
    };
    let pictures = draft.images.iter().enumerate().map(|(n, image)| {
        let of = Picture::Content(image.sha256.clone());
        let key = format!("attached-{}", image.sha256);
        let name = i.ta("ui-picture", &[("n", (n + 1).into())]);
        let out = detach(
            &n.to_string(),
            &name,
            true,
            Piece::Image(image.sha256.clone()),
        );
        let opens = |cell| acts::pressable(k, &format!("attached-{n}"), cell, &of);
        look::picture(k, &key, name, s.images.get(&of), opens, out)
    });
    let pictures: Vec<El> = pictures.collect();
    let from = draft.images.len();
    let files = draft.files.iter().enumerate().map(|(n, f)| {
        let key = format!("attached-{}", f.path);
        let name = i.t("file-reveal");
        let path = f.path.clone();
        // Only here is the path the one of this computer.
        let shows = s.model.local.then(|| {
            let press = move |_: &mut State, tx: &mut Tx| {
                if let Err(error) = tx.reveal_path(&path) {
                    tracing::warn!(%error, "an attached file was not shown");
                }
            };
            let key = format!("reveal-{}", from + n);
            let icon = &icons::ARROW_SQUARE_OUT;
            look::round(k, &key, icon, name, false, |b| b.on_press(press))
        });
        let path = f.path.clone();
        let open = s.model.local.then_some(move |b: Button| {
            b.on_press(move |_: &mut State, tx: &mut Tx| {
                if let Err(error) = tx.open_path(&path) {
                    tracing::warn!(%error, "an attached file was not opened");
                }
            })
        });
        let tip = if f.unreachable {
            format!("{}\n{}", f.path, i.t("file-unreachable"))
        } else {
            f.path.clone()
        };
        let pill = Pill {
            icon: icons::at(present::file_icon(f)),
            name: f.name.clone(),
            about: file_size(i, f),
            tip,
            warns: f.unreachable,
        };
        let out = Piece::File(f.path.clone());
        let out = detach(&(from + n).to_string(), &f.name, false, out);
        look::pill(
            k,
            &key,
            pill,
            open,
            shows.into_iter().chain([out]).collect(),
        )
    });
    let files: Vec<El> = files.collect();
    let from = from + files.len();
    let plain = |key: String, at: usize, name: &str, about: String, piece: Piece| {
        let of = FileRef {
            name: name.into(),
            ..FileRef::default()
        };
        let pill = Pill {
            icon: icons::at(present::file_icon(&of)),
            name: name.into(),
            about,
            tip: name.into(),
            warns: false,
        };
        let out = detach(&at.to_string(), name, false, piece);
        look::pill(k, &key, pill, None::<fn(Button) -> Button>, vec![out])
    };
    let uploads = draft.uploads.iter().enumerate().filter_map(|(n, sha256)| {
        let held = s.model.boxes.held.get(sha256)?;
        let about = fmt_bytes(held.bytes.bytes.len() as u64);
        let (key, name) = (format!("attached-{sha256}"), held.name.as_deref()?);
        Some(plain(
            key,
            from + n,
            name,
            about,
            Piece::Upload(sha256.clone()),
        ))
    });
    let uploads: Vec<El> = uploads.collect();
    let from = from + draft.uploads.len();
    let reading = draft.reading.iter().enumerate().map(|(n, (id, name))| {
        let (key, about) = (format!("attached-reading-{id}"), i.t("attach-reading"));
        plain(key, from + n, name, about, Piece::Reading(*id))
    });
    let reading: Vec<El> = reading.collect();
    let all = pictures.into_iter().chain(files).chain(uploads);
    all.chain(reading).collect()
}

/// What "/" or "@" lists, or that it is still being looked for, or why it did not come.
fn offered(s: &State, k: &Kit) -> Option<El> {
    let of = s.model.offered()?;
    let i = &s.i18n;
    let none = match &of.failed {
        Some(error) => {
            let why = crate::connection::why(s, error);
            i.ta("ui-names-failed", &[("why", why.into())])
        }
        None => i.t("ui-names-wait"),
    };
    let mark = of.mark;
    let lines = of.rows.into_iter().map(|c| look::Offer {
        name: format!("{mark}{}", c.name),
        about: [c.hint, c.description].join(" ").trim().to_string(),
    });
    let label = i.t(if mark == '/' {
        "ui-offers-commands"
    } else {
        "ui-offers-names"
    });
    Some(look::offered(
        k,
        label,
        none,
        lines.collect(),
        of.at,
        |s: &mut State, at| s.model.point(Some(at)),
        |s: &mut State, at, tx: &mut Tx| {
            s.model.pick(at);
            focus_box(s, tx);
        },
        |s: &mut State| s.model.point(None),
    ))
}

/// What `/map` found, to copy or to put in the box.
pub(super) fn map(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let of = s.model.boxes.map.as_ref();
    let of = of.filter(|_| s.surface == Some(Surface::Map));
    let i = &s.i18n;
    dialog(
        k,
        layer,
        window,
        "map",
        &i.t("map-title"),
        of.is_some(),
        |d| {
            let shut = |s: &mut State| s.surface = None;
            let d = d
                .width(WHOLE_W.min(window.0 - SP_6 - SP_6))
                .body_padded(true)
                .close_label(i.t("act-close"))
                .on_close(shut);
            let Some((session, of)) = of else { return d };
            let read = Read::Map(session.clone());
            let map = match &of.load {
                Load::Failed { error, .. } => {
                    return d.child(failure(s, k, "map-failed", "ui-map-failed", error, read));
                }
                load => match load.shown() {
                    Some(map) => map,
                    None => return d.child(waiting(s, k, "map-waiting", "ui-map-wait", read)),
                },
            };
            if map.trim().is_empty() {
                let none = text(i.t("map-empty")).font(k.ty.ui).color(k.c.text_muted);
                return d.child(none.key("map-empty").wrap().w_full());
            }
            let (copied, put, session) = (map.clone(), map.clone(), session.clone());
            let copy = Button::new(i.t("act-copy-content"))
                .on_press(move |_: &mut State, tx: &mut Tx| tx.copy(copied.clone()));
            let insert = Button::new(i.t("map-insert"))
                .variant(ButtonVariant::Submit)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    let with = Words {
                        text: format!("[Symbol Map]\n{put}"),
                        images: vec![],
                        files: vec![],
                    };
                    s.model.fill(&session, with);
                    s.surface = None;
                    focus_box(s, tx);
                });
            let buttons = [button(k, "map-copy", copy), button(k, "map-insert", insert)];
            let words = code(k, &said::fence(map, ""));
            d.child(scroll_box(k, "map-words".into(), WHOLE_H, words))
                .footer(row().gap(SP_2).children(buttons))
        },
    );
}

fn placeholder(s: &State, id: &str, (wide, phone): (bool, bool)) -> String {
    let title = s.model.session(id).filter(|_| wide);
    title.map_or_else(
        || {
            let example = s.i18n.t("suggest-example");
            let said = s.model.of(id).suggested(&example).map(str::to_string);
            // One line, on a phone too.
            let words = if phone {
                "composer-placeholder-short"
            } else {
                "composer-placeholder"
            };
            // With others beside it, the box says whose it is.
            let beside = !phone && s.model.columns.has(id);
            let named = s.model.session(id).filter(|_| beside);
            let named = named.map(|i| ("name", i.title.as_str().into()));
            named.map_or_else(
                || said.unwrap_or_else(|| s.i18n.t(words)),
                |name| s.i18n.ta("column-placeholder", &[name]),
            )
        },
        |i| {
            if i.place.as_ref().is_some_and(|p| p.hub.is_some()) {
                return s.i18n.t("hub-placeholder");
            }
            let name = i.title.as_str().into();
            s.i18n.ta("group-placeholder", &[("name", name)])
        },
    )
}

/// The active tab shows a page: no box of another tab keeps the keyboard, and a key is for the page.
fn is_away(s: &State) -> bool {
    crate::tabs::has_tabs(s) && crate::tabs::is_page(s)
}

/// The keyboard goes to the box of the open conversation.
pub(crate) fn focus_box(s: &State, tx: &mut Tx) {
    if is_away(s) {
        tx.blur();
    } else if let Some(id) = &s.model.open {
        tx.focus_when_shown(format!("{FIELD}-{id}"), false);
    }
}

/// The same at once, when the box is there already.
pub(super) fn focus_now(s: &State, tx: &mut Tx) {
    if is_away(s) {
        // The press may be on a part that takes the keyboard, and only then is that known.
        s.tabs.lets_go.set(true);
    } else if let Some(id) = &s.model.open {
        tx.focus(format!("{FIELD}-{id}"), false);
    }
}

pub(crate) fn submit(s: &mut State, tx: &mut Tx, later: bool) {
    if s.model.may_send() {
        let asks = s.model.draft().map(|d| moe_command(d.text.text.trim()));
        if asks.flatten() == Some(MoeCmd::Map) {
            s.surface = Some(Surface::Map);
        }
        s.send(tx.clock(), Event::Submit(later));
        if let Some(id) = &s.model.open {
            tx.scroll_to_bottom(talk_key(id));
        }
    }
}

/// Puts in the empty box what it suggests, without sending it.
fn takes_suggestion(s: &mut State) -> bool {
    let example = s.i18n.t("suggest-example");
    let wide = s.model.open.as_deref().and_then(|id| s.model.session(id));
    let said = s.model.suggested(&example).map(str::to_string);
    let said = said.filter(|_| !wide.is_some_and(is_group));
    let empty = |d: &&mut Draft| d.text.text.is_empty();
    let (Some(said), Some(draft)) = (said, s.model.draft_mut().filter(empty)) else {
        return false;
    };
    draft.text.insert(&said);
    true
}

/// The keys of the columns, which a field of words has other uses for. The ones that move a column select up to the end of the line while there
/// are words, as everywhere on this system: with none there is nothing to select.
fn moves_column(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let empty = s.model.draft().is_none_or(|d| d.text.text.is_empty());
    let moves = ["column-move-left", "column-move-right"];
    let goes = ["column-left", "column-right"];
    let all = goes.iter().chain(moves.iter().filter(|_| empty));
    let here = |a: &&actions::Action| a.keybind().matches_tx(ev, tx) && a.blocked(s).is_none();
    let Some(a) = all.filter_map(|id| actions::find(id)).find(here) else {
        return false;
    };
    a.press(s, tx);
    true
}

/// The keys the box has before the words do.
pub(crate) fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if moves_column(s, ev, tx) {
        return true;
    }
    if ev.mods == Mods::default()
        && let Some(of) = s.model.offered()
    {
        let some = !of.rows.is_empty();
        match ev.key {
            Key::Up | Key::Down if some => {
                s.model.point_by(if ev.key == Key::Up { -1 } else { 1 });
                return true;
            }
            Key::Enter | Key::Tab if some => {
                s.model.pick(of.at);
                return true;
            }
            Key::Escape => {
                s.model.point(None);
                return true;
            }
            _ => {}
        }
    }
    match ev.key {
        Key::Tab | Key::Right if ev.mods == Mods::default() => takes_suggestion(s),
        Key::Enter if ev.mods.cmd => {
            submit(s, tx, true);
            true
        }
        Key::Escape if s.surface.is_none() && s.model.running() => {
            s.send(tx.clock(), Event::Halt);
            true
        }
        _ => false,
    }
}
