//! The actions of a conversation on screen: the buttons of its items, the search in it, and what opens over it. What they do is in
//! [`crate::acts`].

use moe_core::ansi::strip_ansi;
use moe_core::steps::fence;
use moe_kit::button::{button, quiet_icon, small};
use moe_kit::containers::failure;
use moe_kit::dialog::dialog;
use moe_kit::feedback::skeleton;
use moe_kit::talk::{self as look, Going};
use moe_kit::viewer::{Large, viewer};
use moe_kit::{SP_2, SP_3, SP_5, SP_6, WHOLE_H, WHOLE_W, icons};
use moe_proto::{PlanStatus, Watch};
use rune::{El, Icon, Key, KeyEvent, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use super::{Talk, artifact};
use crate::actions;
use crate::acts::{self, FIND_FIELD, File, Thing};
use crate::app::{State, Surface};
use crate::load::{Load, LoadError};
use crate::model::{Event, FilesCopy, Read};
use crate::talk::Picture;

/// The button of an action for one thing of the conversation. `which` makes its key its own.
pub(super) fn act_on(
    s: &State,
    k: &Kit,
    id: &str,
    which: &str,
    i: &'static Icon,
    thing: Thing,
) -> Option<El> {
    let a = actions::find(id)?;
    let (off, name) = (a.blocked(s), a.name(&s.i18n));
    let look = IconButton::new(i)
        .label(name.clone())
        .disabled(off.is_some())
        .on_press(move |s: &mut State, tx: &mut Tx| acts::do_to(s, tx, a.id, thing.clone()));
    let button = quiet_icon(k, &format!("{}-{which}", a.path.last()?), look);
    Some(button.size(SP_5, SP_5).help(off.unwrap_or(name)))
}

/// What can be done to a message of the person, in the order of the current interface. A chat with several participants has none.
pub(super) fn of_message(t: Talk<'_>, at: usize) -> Vec<El> {
    if t.is_group() {
        return Vec::new();
    }
    let all: [(&str, &'static Icon); 4] = [
        ("message-fork", &icons::GIT_FORK),
        ("message-rewind", &icons::CLOCK),
        ("message-retry", &icons::ARROW_CLOCKWISE),
        ("message-edit", &icons::PENCIL_SIMPLE),
    ];
    let one = |(id, i)| act_on(t.s, t.k, id, &at.to_string(), i, Thing::Item(at));
    all.into_iter().filter_map(one).collect()
}

/// Under what went wrong: the message before it again, while the agent rests.
pub(super) fn retry(t: Talk<'_>, at: usize) -> Option<El> {
    let person = |i| {
        let item = t.c.window().get(i);
        matches!(item, Some(moe_proto::Item::User { system: None, .. }))
    };
    let any = (t.c.base..at).any(person);
    let which = at.to_string();
    let it = || {
        let i = &icons::ARROW_CLOCKWISE;
        act_on(t.s, t.k, "message-retry", &which, i, Thing::Item(at))
    };
    (any && !t.is_group() && !t.s.model.running())
        .then(it)
        .flatten()
}

/// The end of the log of a run, and the way to stop it while it goes on.
pub(super) fn of_run(t: Talk<'_>, at: usize, run: &str, live: bool) -> Vec<El> {
    let which = at.to_string();
    let act = |id, i| act_on(t.s, t.k, id, &which, i, Thing::Item(at));
    let output = acts::has_log(t.s, run).then(|| act("run-output", &icons::TERMINAL_WINDOW));
    // One press is enough: the Host takes a moment to stop it.
    let command = acts::cancel_command(t.key.to_string(), run.to_string());
    let cancel = (live && !t.s.model.is_sending(&command)).then(|| act("run-cancel", &icons::X));
    [output, cancel].into_iter().flatten().flatten().collect()
}

pub(super) fn of_artifact(t: Talk<'_>, at: usize, i: &'static Icon) -> Option<El> {
    act_on(
        t.s,
        t.k,
        "artifact-open",
        &at.to_string(),
        i,
        Thing::Item(at),
    )
}

/// What is done to a file the agent delivered.
pub(super) fn of_file(t: Talk<'_>, which: &str, file: &moe_core::FileRef) -> Vec<El> {
    let thing = || Thing::Files(vec![File::of(file)]);
    let act = |id, i| act_on(t.s, t.k, id, which, i, thing());
    let open = act("file-open", &icons::ARROW_SQUARE_OUT);
    let save = act("file-save", &icons::DOWNLOAD_SIMPLE);
    open.into_iter().chain(save).collect()
}

/// All that were delivered together.
pub(super) fn save_all(t: Talk<'_>, at: usize, files: &[moe_core::FileRef]) -> Option<El> {
    let a = actions::find("files-save").filter(|_| files.len() > 1)?;
    let thing = Thing::Files(files.iter().map(File::of).collect());
    let key = format!("{}-{at}", a.path[0]);
    Some(row().child(small(t.k, &key, a.name(t.i()), |b| {
        b.variant(ButtonVariant::GhostMuted)
            .on_press(move |s: &mut State, tx: &mut Tx| acts::do_to(s, tx, a.id, thing.clone()))
    })))
}

/// A picture that is pressed to be seen large.
pub(in crate::view) fn pressable(k: &Kit, which: &str, shown: El, of: &Picture) -> El {
    let of = of.clone();
    look::opens(k, format!("picture-open-{which}"), shown).on_press(
        move |s: &mut State, tx: &mut Tx| {
            acts::do_to(s, tx, "picture-open", Thing::Picture(of.clone()));
        },
    )
}

/// What the session waits for, with the way to wait no more.
pub(super) fn awaited(t: Talk<'_>, w: &Watch) -> El {
    let said = t
        .i()
        .ta("watch-waiting", &[("what", w.target.as_str().into())]);
    let i = look::small_icon(t.k, &icons::GIT_MERGE);
    let thing = Thing::Watch(w.id.clone());
    let cancel = act_on(t.s, t.k, "watch-cancel", &w.id, &icons::X, thing);
    row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(look::remark(t.k, Some(i), said, t.k.c.text_faint).shrink())
        .children(cancel)
}

// ---- the search

/// Over the words of the conversation, at the right.
pub(in crate::view) fn find_bar(s: &State, k: &Kit) -> Option<El> {
    let (_, edit) = s.finding.as_ref()?;
    let i = &s.i18n;
    let words = i.t("search-chat-ph");
    let field = TextInput::new(edit)
        .label(words.clone())
        .placeholder(words)
        .plain()
        .width(None)
        .on_edit(|s: &mut State| match &mut s.finding {
            Some((_, edit)) => edit,
            None => &mut s.query,
        })
        .on_change(acts::found_words)
        .on_key_preview(typed)
        .build(k)
        .w_full();
    let found = s.model.found.as_ref();
    let count = found.map_or(0, |f| f.all().len());
    let place = found.filter(|_| count > 0).map_or(0, |f| f.place + 1);
    let end = |key: &str, name: &str, drawn, press: fn(&mut State, &mut Tx)| {
        let name = i.t(name);
        let b = IconButton::new(drawn).label(name.clone()).on_press(press);
        quiet_icon(k, key, b).size(SP_5, SP_5).help(name)
    };
    let ends = vec![
        end("find-before", "find-before", &icons::ARROW_UP, |s, tx| {
            acts::step_find(s, tx, false)
        }),
        end("find-next", "find-next", &icons::ARROW_DOWN, |s, tx| {
            acts::step_find(s, tx, true)
        }),
        end("find-close", "act-close", &icons::X, acts::shut_find),
    ];
    let error = found.and_then(|f| f.hits.load.error());
    // The connection says so itself.
    let error = error.filter(|e| **e != LoadError::Offline);
    let trouble = error.zip(found).zip(s.model.open.clone());
    let trouble = trouble.map(|((e, f), open)| {
        let read = Read::Found(open, f.words.clone());
        let again = Button::new(i.t("u-retry")).on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Again(read.clone()));
        });
        let why = crate::connection::why(s, e);
        let again = button(k, "find-retry", again);
        failure(k, "find-failed", i.t("find-failed"), why, again)
    });
    let field = row().key(FIND_FIELD).w_full().child(field);
    Some(look::find_bar(
        k,
        field,
        format!("{place} / {count}"),
        ends,
        trouble,
    ))
}

/// Return goes on, with Shift it goes back, and Escape closes.
pub(crate) fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Enter => acts::step_find(s, tx, !ev.mods.shift),
        Key::Escape => acts::shut_find(s, tx),
        _ => return false,
    }
    true
}

/// How this row is marked: `Some(true)` where the person is, `Some(false)` where the words are too.
pub(super) fn is_found(s: &State, from: usize, to: usize) -> Option<bool> {
    let f = s.model.found.as_ref()?;
    let here = |at: &usize| (from..to).contains(at);
    let any = f.all().iter().any(here);
    any.then(|| f.all().get(f.place).is_some_and(here))
}

// ---- over the window

pub(in crate::view) fn over(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    window: (f32, f32),
    reduced: bool,
) {
    rewind(s, k, layer, window);
    artifact::over(s, k, layer, window);
    output(s, k, layer, window);
    plan(s, k, layer, window);
    large(s, k, layer, window, reduced);
}

fn shut(s: &mut State) {
    s.surface = None;
}

fn rewind(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let at = match s.surface {
        Some(Surface::Rewind(at)) => Some(at),
        _ => None,
    };
    let title = i.t("rewind-title");
    dialog(k, layer, window, "rewind", &title, at.is_some(), |d| {
        let no = Button::new(i.t("rewind-cancel")).on_press(shut);
        let chat = Button::new(i.t("rewind-chat-only"))
            .variant(ButtonVariant::Neutral)
            .on_press(|s: &mut State, tx: &mut Tx| acts::rewind(s, tx, false));
        let chat = button(k, "rewind-chat", chat).press_on_return();
        let copy = at.map_or(FilesCopy::Missing, |at| s.model.copy_at(at));
        // Until the Host says there is a copy the button is there and off, so that no other one comes under the pointer.
        let both = (copy != FilesCopy::Missing).then(|| {
            let b = Button::new(i.t("rewind-both"))
                .variant(ButtonVariant::Danger)
                .disabled(copy == FilesCopy::Asked)
                .on_press(|s: &mut State, tx: &mut Tx| acts::rewind(s, tx, true));
            button(k, "rewind-both", b).press_on_return()
        });
        let ends = row()
            .gap(SP_2)
            .child(button(k, "rewind-no", no).press_on_return())
            .child(chat)
            .children(both);
        let files = i.t(if copy == FilesCopy::Missing {
            "rewind-body-chat"
        } else {
            "ask-rewind-files"
        });
        let lost = format!("{}\n\n{files}", i.t("ask-rewind-lost"));
        let back = at.map(|at| format!("message-rewind-{at}"));
        d.role("alertdialog")
            .width(moe_kit::DIALOG_PROJECT_W)
            .description(lost)
            .footer(ends)
            .focus_return(back.unwrap_or_default())
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

/// The end of the log of a run, read again while the run goes on.
fn output(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let open = s.model.output.as_ref();
    let open = open.filter(|_| s.surface == Some(Surface::Output));
    let title = open.map_or_else(String::new, |(id, _)| {
        let run = acts::run_called(s, id);
        run.map_or_else(|| id.clone(), |r| format!("{} {}", r.name, r.args))
    });
    dialog(k, layer, window, "output", &title, open.is_some(), |d| {
        let quiet = |said: String| text(said).font(k.ty.small).color(k.c.text_faint).wrap();
        let body = open.map(|(id, fetch)| {
            let error = fetch.load.error().filter(|e| **e != LoadError::Offline);
            let session = s.model.open.clone().unwrap_or_default();
            let read = Read::Output(session, id.clone());
            let words = "output-failed";
            let error = error.map(|e| super::super::failure(s, k, "output-failed", words, e, read));
            let said = fetch.load.shown().map(|o| {
                let said = strip_ansi(&o.text);
                if said.trim().is_empty() {
                    return quiet(i.t(if s.model.goes_on(id) {
                        "tasks-no-output-yet"
                    } else {
                        "tasks-no-output"
                    }));
                }
                let cut = o.truncated.then(|| quiet(i.t("output-cut")));
                let code = look::code(k, &fence(&said, ""));
                col().w_full().gap(SP_2).children(cut).child(look::log_box(
                    k,
                    "output-text".into(),
                    WHOLE_H,
                    code,
                ))
            });
            let waits = (said.is_none() && error.is_none()).then(|| skeleton(k, 3));
            let all = col().w_full().gap(SP_3).children(error);
            all.children(said).children(waits)
        });
        d.width(WHOLE_W.min(window.0 - SP_6 - SP_6))
            .body_padded(true)
            .child(body.unwrap_or_else(col))
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

/// The steps of the plan, and the chapters, which are pressed to go there.
fn plan(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let open = s.surface == Some(Surface::Plan);
    let title = actions::find("conversation-plan").map_or_else(String::new, |a| a.name(i));
    dialog(k, layer, window, "plan", &title, open, |d| {
        let steps = acts::steps(s).iter().map(|step| {
            let is = match step.status {
                PlanStatus::Done => Going::Done,
                PlanStatus::Running => Going::Running,
                PlanStatus::Pending => Going::Pending,
            };
            look::plan_step(k, is, step.content.clone())
        });
        let chapters = acts::chapters(s);
        let head = (!chapters.is_empty()).then(|| look::part_name(k, i.t("plan-chapters")));
        let chapters = chapters.into_iter().map(|(at, title)| {
            let look = look::line(
                k,
                format!("chapter-{at}"),
                None,
                Some(look::small_icon(k, &icons::BOOKMARK_SIMPLE)),
                [look::Word::Long(title.to_string())],
                None,
            );
            look::pressed(k, look, title.to_string())
                .on_press(move |s: &mut State, tx: &mut Tx| acts::go_to(s, tx, at))
        });
        let open = s.model.conversation().and_then(|(_, f)| f.load.shown());
        let rest = open.is_some_and(|c| c.has_older()).then(|| {
            let said = text(i.t("plan-chapters-older"));
            said.font(k.ty.small).color(k.c.text_faint).wrap().w_full()
        });
        let list = col().w_full().gap(SP_2).children(steps).children(head);
        d.body_padded(true)
            .body_scrollable(true)
            .child(list.children(chapters).children(rest))
            .focus_return("conversation-plan")
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

/// The picture over the whole window, with the ones before and after it a key away.
fn large(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32), reduced: bool) {
    let i = &s.i18n;
    let open = s.surface == Some(Surface::Picture);
    let Some(of) = s.viewing.as_ref().filter(|_| open) else {
        return;
    };
    let all = acts::gallery(s);
    let named = all.iter().find(|(p, _)| p == of);
    let name = named.and_then(|(_, name)| name.clone());
    let name = name.unwrap_or_else(|| i.t("img-dialog-title"));
    let end = |key: &str, name: String, drawn, off, press: fn(&mut State, &mut Tx)| {
        let b = IconButton::new(drawn).label(name.clone());
        quiet_icon(k, key, b.disabled(off).on_press(press)).help(name)
    };
    let act = |id: &'static str, drawn| {
        let a = actions::find(id)?;
        let off = a.blocked(s);
        let b = IconButton::new(drawn)
            .label(a.name(i))
            .disabled(off.is_some());
        let b = b.on_press(move |s: &mut State, tx: &mut Tx| a.press_over(s, tx));
        Some(quiet_icon(k, a.path.last()?, b).help(off.unwrap_or(a.name(i))))
    };
    let turns = acts::place(s).filter(|(_, n)| *n > 1).map(|(at, n)| {
        let count = format!("{} {} {n}", at + 1, i.t("lightbox-of"));
        vec![
            end(
                "picture-before",
                i.t("lightbox-prev"),
                &icons::CARET_LEFT,
                at == 0,
                |s, tx| acts::turn_picture(s, tx, false),
            ),
            text(count).font(k.ty.small).color(k.c.text_muted),
            end(
                "picture-next",
                i.t("lightbox-next"),
                &icons::CARET_RIGHT,
                at + 1 == n,
                |s, tx| acts::turn_picture(s, tx, true),
            ),
        ]
    });
    let does = [
        act("picture-copy", &icons::COPY_SIMPLE),
        act("picture-save", &icons::DOWNLOAD_SIMPLE),
        act("picture-app", &icons::ARROW_SQUARE_OUT),
    ];
    let failed = s.model.pictures.get(of).and_then(Load::error).is_some();
    let image = s.images.get(of);
    let failed = failed || image.is_some_and(|i| i.error().is_some());
    let why = i.t(if failed {
        "image-failed"
    } else {
        "image-loading"
    });
    viewer(
        k,
        layer,
        window,
        reduced,
        Large {
            image,
            why,
            name,
            turns: turns.unwrap_or_default(),
            acts: does.into_iter().flatten().collect(),
            labels: ["zoom-out", "zoom-fit", "zoom-in", "lightbox-close"].map(|w| i.t(w)),
        },
        &s.zoom,
        |s: &mut State| &mut s.zoom,
        shut,
        turned,
    );
}

/// The arrows go to the picture before and after.
fn turned(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        Key::Left => acts::turn_picture(s, tx, false),
        Key::Right => acts::turn_picture(s, tx, true),
        _ => return false,
    }
    true
}
