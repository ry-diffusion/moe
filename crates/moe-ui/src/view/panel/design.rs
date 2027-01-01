//! The Design tab (`moe-ui`, `design.rs`): the frames of a page, one of them large with what was said of it, and the words that take it to the
//! message being written.

use moe_core::design::{drawn, percent_of, placed, placed_point};
use moe_kit::beside::{self as look, pick};
use moe_kit::button::{button, quiet, quiet_icon, small};
use moe_kit::dialog::dialog;
use moe_kit::feedback::loading;
use moe_kit::icons;
use moe_proto::{Command, Design, DesignComment, DesignPageFrame};
use rune::{El, Icon, PointerEvent, Tx, col};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use crate::app::{State, Surface};
use crate::beside::{Answer, Ask};
use crate::design::{self as act, Large, Size};
use crate::model::{Event, Patience, Read};
use crate::talk::Picture;
use crate::view::project::ago;
use crate::view::{failure, waiting};

/// A button of the bar. `why` is why it is off.
fn tool(
    s: &State,
    k: &Kit,
    (key, icon, name): (&str, &'static Icon, &str),
    why: Option<&str>,
    act: impl Fn(&mut State, &mut Tx) + 'static,
) -> El {
    let name = s.i18n.t(name);
    let look = IconButton::new(icon)
        .label(name.clone())
        .disabled(why.is_some())
        .on_press(act);
    let help = why.map_or(name.clone(), |w| format!("{name}: {}", s.i18n.t(w)));
    quiet_icon(k, key, look).help(help)
}

pub(super) fn body(s: &State, k: &Kit, _: &mut Vec<El>, key: &str) -> El {
    let form = &s.inside.design;
    if form.large.is_none()
        && let Some(live) = crate::views::drawn_in(s, key)
    {
        return crate::view::views::beside(s, k, key, live);
    }
    let project = act::project(s).unwrap_or_default();
    let ask = Ask::Design(project, form.doc.clone());
    let read = Read::Beside(ask.clone());
    let fetch = s.model.beside.get(&ask);
    let error = fetch.and_then(|f| f.load.error());
    let trouble = error.map(|e| failure(s, k, "design-failed", "design-failed", e, read.clone()));
    let mut all: Vec<El> = vec![files(s, k, &act::project(s).unwrap_or_default())];
    match act::design(s) {
        Some(d) => {
            all.push(bar(s, k, d));
            all.extend(trouble);
            all.push(page(s, k, d));
        }
        None if trouble.is_some() => all.extend(trouble),
        None => all.push(match fetch.map_or(Patience::Quiet, |f| f.patience) {
            Patience::Quiet => col(),
            Patience::Waiting => loading(k),
            Patience::Slow => waiting(s, k, "design-slow", "design-slow", read),
        }),
    }
    look::scrolls(&format!("design-{key}"), col().w_full().children(all))
}

/// The project's `.figcraft` files: each opens in `FigCraft`'s own page, and what was edited there is saved from here.
pub(in crate::view) fn files(s: &State, k: &Kit, project: &str) -> El {
    let i = &s.i18n;
    let ask = Ask::DesignFiles(project.into());
    let Some(Answer::DesignFiles(known)) = s.model.beside.answer(&ask) else {
        let fetch = s.model.beside.get(&ask);
        let failed = fetch.and_then(|f| f.load.error());
        let failed = failed.map(|e| {
            failure(
                s,
                k,
                "design-files-failed",
                "design-failed",
                e,
                Read::Beside(ask),
            )
        });
        return col().w_full().children(failed);
    };
    if known.files.is_empty() {
        return look::hint(k, i.t("design-no-files"));
    }
    let send = |command: Command| {
        move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Write(command.clone()));
        }
    };
    let mut all = vec![look::part(k, i.t("design-files"), None)];
    let mut lacks = Vec::new();
    if known.unsupported {
        lacks.push(look::hint(k, i.t("design-no-server")));
    }
    if known.download > 0 {
        let mb = known.download.div_ceil(1_000_000);
        let name = i.ta("design-download", &[("mb", mb.into())]);
        let get = Button::new(name).on_press(send(Command::InstallDesignEditor));
        let get = button(k, "design-install", get);
        lacks.push(look::parts(vec![look::buttons(vec![get])]));
    }
    if s.inside.design.no_door {
        lacks.push(look::hint(k, i.t("design-no-door")));
    }
    all.extend(lacks);
    let rows = known.files.iter().map(|f| {
        let path = f.path.clone();
        let edit = !s.model.narrow;
        let open = Command::OpenDesignFile {
            project: project.into(),
            path: path.clone(),
            edit,
            view: true,
        };
        let mut ends = vec![button(
            k,
            &format!("design-open-{path}"),
            Button::new(i.t("design-file-open")).on_press(send(open)),
        )];
        // There is something to save only while it is open.
        let is_it = |v: &moe_proto::ViewInfo| {
            v.project.as_deref() == Some(project) && v.design.as_ref() == Some(&path)
        };
        if s.views.list.iter().any(is_it) {
            ends.extend(saves(s, k, project, &path));
        }
        look::file(k, path, ends)
    });
    all.push(look::parts(rows.collect()));
    col().w_full().children(all)
}

/// What was drawn goes to the file of the project at a press, and beside it when the file is another by now.
pub(in crate::view) fn saves(s: &State, k: &Kit, project: &str, path: &str) -> Vec<El> {
    let one = |key: &str, name: &str, copy| {
        let save = Command::SaveDesignFile {
            project: project.into(),
            path: path.into(),
            copy,
        };
        let look = Button::new(s.i18n.t(name)).variant(ButtonVariant::Ghost);
        let look = look.on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Write(save.clone()));
        });
        button(k, &format!("{key}-{path}"), look)
    };
    let changed = s.model.panes.design_copy.as_deref() == Some(path);
    let copy = changed.then(|| one("design-copy", "design-save-copy", true));
    let save = one("design-save", "design-save", false);
    [Some(save), copy].into_iter().flatten().collect()
}

fn bar(s: &State, k: &Kit, d: &Design) -> El {
    let on = act::page(&s.inside.design, d).map(|p| p.id);
    let docs = d.docs.iter().filter(|_| d.docs.len() > 1);
    let docs = docs.map(|x| {
        let id = x.id.clone();
        let look = pick(k, format!("design-doc-{id}"), x.name.clone(), x.id == d.doc);
        look.on_press(move |s: &mut State| act::choose_doc(s, id.clone()))
    });
    let pages = d.pages.iter().map(|p| {
        let id = p.id;
        let look = pick(
            k,
            format!("design-page-{id}"),
            p.name.clone(),
            on == Some(id),
        );
        look.on_press(move |s: &mut State| s.inside.design.page = Some(id))
    });
    let mut all: Vec<El> = docs.chain(pages).collect();
    all.push(look::space());
    let why = match (s.model.local, d.live) {
        (false, _) => Some("act-only-here"),
        (_, false) => Some("why-design-closed"),
        _ => None,
    };
    let less = (
        "design-less",
        &icons::MAGNIFYING_GLASS_MINUS,
        "design-thumb-smaller",
    );
    let more = (
        "design-more",
        &icons::MAGNIFYING_GLASS_PLUS,
        "design-thumb-bigger",
    );
    let again = ("design-refresh", &icons::ARROW_CLOCKWISE, "design-refresh");
    let play = ("design-preview", &icons::PLAY, "design-preview");
    all.extend([
        tool(s, k, less, None, |s, _| act::grow(s, false)),
        tool(s, k, more, None, |s, _| act::grow(s, true)),
        tool(s, k, again, None, |s, tx| act::refresh(s, tx.clock())),
        tool(s, k, play, why, |s, tx| act::preview(s, tx.clock())),
    ]);
    look::bar("design-bar", all)
}

fn page(s: &State, k: &Kit, d: &Design) -> El {
    let (i, form) = (&s.i18n, &s.inside.design);
    let mut all = Vec::new();
    let frames = act::page(form, d).map_or(&[][..], |p| &p.frames);
    if frames.is_empty() {
        all.push(look::hint(k, i.t("design-empty-page")));
    } else {
        let one = |f: &DesignPageFrame| {
            let shot = s
                .model
                .beside
                .shot(&act::of(s, d, f.id), act::grid_scale(form, f));
            let shot = shot.and_then(|img| s.images.get(&Picture::of(img)));
            let said = act::threads(d, f.id);
            let open = said.iter().filter(|c| !c.resolved).count();
            let (id, size) = (f.id, (f.width, f.height));
            let key = format!("design-frame-{id}");
            look::frame(k, key, shot, size, form.high, f.name.clone(), open)
                .on_press(move |s: &mut State| act::open(s, id))
        };
        all.push(look::frames(
            frames.iter().take(act::FRAMES).map(one).collect(),
        ));
        let left = frames.len().saturating_sub(act::FRAMES);
        if left > 0 {
            all.push(look::hint(k, i.ta("design-left", &[("n", left.into())])));
        }
    }
    let loose = act::loose(d);
    if !loose.is_empty() {
        let name = format!("{} ({})", i.t("design-comments"), loose.len());
        all.push(look::part(k, name, None));
        let said = loose.into_iter().map(|c| {
            let open = form.thread == Some(c.id);
            thread(s, k, d, c, open)
        });
        all.push(look::parts(said.collect()));
    }
    col().w_full().children(all)
}

/// What was said in one place. Closed, only its first words and the button that opens it.
fn thread(s: &State, k: &Kit, d: &Design, c: &DesignComment, open: bool) -> El {
    let i = &s.i18n;
    let (id, resolved) = (c.id, c.resolved);
    let said = |who: &str, at, words: &str, answer| {
        look::remark(k, who.into(), ago(s, at), words.into(), answer)
    };
    let mut all = vec![said(&c.author, c.created, &c.text, false)];
    all.extend(
        c.replies
            .iter()
            .map(|r| said(&r.author, r.created, &r.text, true)),
    );
    let mut ends = Vec::new();
    if open {
        let words = TextInput::new(&s.inside.design.reply.edit)
            .label(i.t("design-comment-reply"))
            .placeholder(i.t("design-comment-reply-ph"))
            .autofocus()
            .disabled(!d.live)
            .on_edit(act::reply_edit)
            .on_submit(|s: &mut State, tx: &mut Tx| act::reply(s, tx.clock()));
        all.push(words.build(k).key("comment-reply-words").w_full());
        let off = !d.live || !s.inside.design.reply.ready();
        ends.push(small(
            k,
            "comment-reply",
            i.t("design-comment-reply"),
            |b| {
                b.variant(ButtonVariant::Submit)
                    .disabled(off)
                    .on_press(|s: &mut State, tx: &mut Tx| act::reply(s, tx.clock()))
            },
        ));
    } else {
        let key = format!("comment-open-{id}");
        ends.push(small(k, &key, i.t("design-comment-reply"), |b| {
            b.on_press(move |s: &mut State| act::turn_thread(s, id))
        }));
    }
    let name = if resolved {
        "design-comment-reopen"
    } else {
        "design-comment-resolve"
    };
    let key = format!("comment-resolve-{id}");
    ends.push(small(k, &key, i.t(name), |b| {
        b.disabled(!d.live)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                act::resolve(s, tx.clock(), id, !resolved);
            })
    }));
    if !d.live {
        all.push(look::hint(k, i.t("why-design-closed")));
    }
    all.push(look::buttons(ends));
    look::thread(k, format!("comment-{id}"), all)
}

/// The frame that is large, over the window.
pub(in crate::view) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let large = s.inside.design.large.as_ref();
    let open = s.surface == Some(Surface::Frame) && large.is_some();
    let d = act::design(s);
    let found = d
        .zip(large)
        .and_then(|(d, l)| Some((d, l, act::frame(d, l.frame)?.1)));
    let title = found.map_or_else(|| s.i18n.t("panel-design"), |f| f.2.name.clone());
    let back = large.map_or_else(String::new, |l| format!("design-frame-{}", l.frame));
    dialog(k, layer, window, "design-large", &title, open, |dialog| {
        let inside = match found {
            Some((d, l, f)) => whole(s, k, d, l, f, look::stage_room(window)),
            None => missing(s, k, d.is_some()),
        };
        dialog
            .width(look::stage_w(window))
            .body_padded(true)
            .child(inside)
            .focus_return(back)
            .close_label(s.i18n.t("act-close"))
            .on_close(|s: &mut State| crate::board::shut(s))
    });
}

/// The document did not come yet, or has no such frame any more.
fn missing(s: &State, k: &Kit, read: bool) -> El {
    if read {
        return look::hint(k, s.i18n.t("design-frame-gone"));
    }
    let project = act::project(s).unwrap_or_default();
    let ask = Ask::Design(project, s.inside.design.doc.clone());
    let error = s.model.beside.get(&ask).and_then(|f| f.load.error());
    match error {
        Some(e) => failure(s, k, "design-failed", "design-failed", e, Read::Beside(ask)),
        None => look::waits(k, s.i18n.t("design-loading")),
    }
}

fn whole(s: &State, k: &Kit, d: &Design, l: &Large, f: &DesignPageFrame, room: (f32, f32)) -> El {
    let i = &s.i18n;
    let size = (f.width, f.height);
    let at = drawn(size, room, l.zoom);
    let of = act::of(s, d, f.id);
    let shot = s.model.beside.shot(&of, act::scale(l, f));
    let shot = shot.and_then(|img| s.images.get(&Picture::of(img)));
    let boxes = act::boxes(s);
    let mut over = Vec::new();
    let mut said = None;
    if let Some(root) = boxes.first() {
        let line = |n: &moe_core::design::Layer, picked, name| {
            look::outline(k, placed(root, n, at), picked, name)
        };
        let picked = l.picked.and_then(|id| boxes.iter().find(|n| n.id == id));
        over.extend(picked.map(|n| line(n, true, None)));
        let under = act::under(s, &boxes).map(|n| &boxes[n]);
        over.extend(under.map(|n| line(n, false, Some(n.name.clone()))));
        for (n, c) in act::threads(d, f.id).into_iter().enumerate() {
            let open = s.inside.design.thread == Some(c.id);
            let Some(place) = c.at.filter(|_| !c.resolved || l.resolved || open) else {
                continue;
            };
            let place = placed_point(root, place, at);
            let (id, n) = (c.id, n + 1);
            let name = i.ta(
                "design-pin",
                &[("n", n.into()), ("said", c.text.as_str().into())],
            );
            let pin = look::pin(k, format!("comment-pin-{id}"), place, n, name, c.resolved);
            over.push(pin.on_press(move |s: &mut State| act::turn_thread(s, id)));
            if open {
                said = Some((thread(s, k, d, c, true), look::past_middle(place.0, at.0)));
            }
        }
        if let Some(spot) = l.spot {
            let place = placed_point(root, spot, at);
            over.push(look::mark(k, place));
            said = Some((new_comment(s, k), look::past_middle(place.0, at.0)));
        }
    }
    let stage = look::stage(k, shot, at, over)
        .key("frame-stage")
        .role("button")
        .label(f.name.clone())
        .on_pointer_move_local(|s: &mut State, e: PointerEvent, _: &mut Tx| {
            act::over(s, (e.x, e.y), (e.w, e.h));
        })
        .on_press(|s: &mut State| act::press(s));
    let view = look::stage_view(k, room, stage, said);
    col()
        .w_full()
        .child(view)
        .child(tools(s, k, d, l, f, room, boxes.is_empty()))
}

fn new_comment(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let words = &s.inside.design.new;
    let field = TextInput::new(&words.edit)
        .label(i.t("design-comment-add"))
        .placeholder(i.t("design-comment-ph"))
        .autofocus()
        .on_edit(act::new_edit)
        .on_submit(|s: &mut State, tx: &mut Tx| act::comment(s, tx.clock()));
    let add = small(k, "comment-add", i.t("design-comment-add"), |b| {
        b.variant(ButtonVariant::Submit)
            .disabled(!words.ready())
            .on_press(|s: &mut State, tx: &mut Tx| act::comment(s, tx.clock()))
    });
    let field = field.build(k).key("comment-new-words").w_full();
    look::thread(
        k,
        "comment-new".into(),
        vec![field, look::buttons(vec![add])],
    )
}

/// What can be done with the frame, under it.
fn tools(
    s: &State,
    k: &Kit,
    d: &Design,
    l: &Large,
    f: &DesignPageFrame,
    room: (f32, f32),
    bare: bool,
) -> El {
    let i = &s.i18n;
    let to = move |size| move |s: &mut State, _: &mut Tx| act::resize(s, room, size);
    let less = (
        "frame-less",
        &icons::MAGNIFYING_GLASS_MINUS,
        "design-zoom-out",
    );
    let more = (
        "frame-more",
        &icons::MAGNIFYING_GLASS_PLUS,
        "design-zoom-in",
    );
    let fits = l.zoom == moe_core::design::Zoom::Fit(0);
    let size = if fits {
        i.t("design-zoom-fit-label")
    } else {
        let wide = drawn((f.width, f.height), room, l.zoom).0;
        percent_of((f.width, f.height), wide)
    };
    let fit = Button::new(size).on_press(to(Size::Fit));
    let real = Button::new("100%").on_press(to(Size::Real));
    let picked = l.picked.and_then(|id| {
        let all = act::boxes(s);
        all.into_iter().find(|n| n.id == id).map(|n| n.name)
    });
    let hint = if l.commenting {
        Some(i.t("design-comment-hint"))
    } else {
        picked
    };
    let solved = pick(
        k,
        "frame-solved".into(),
        i.t("design-comment-show-resolved"),
        l.resolved,
    )
    .on_press(|s: &mut State| {
        if let Some(l) = &mut s.inside.design.large {
            l.resolved = !l.resolved;
        }
    });
    let why = if d.live {
        None
    } else {
        Some("why-design-closed")
    };
    let off = why.is_some() || bare;
    let comment = Button::new(i.t("design-comment-mode"))
        .variant(if l.commenting {
            ButtonVariant::Submit
        } else {
            ButtonVariant::default()
        })
        .disabled(off)
        .on_press(act::turn_commenting);
    let comment = button(k, "frame-comment", comment);
    let comment = match why {
        Some(w) => comment.help(i.t(w)),
        None => comment,
    };
    let nowhere = s.model.open.is_none() || s.model.board.is_some();
    let send = Button::new(i.t("design-send"))
        .variant(ButtonVariant::Submit)
        .disabled(nowhere)
        .on_press(act::take);
    let send = button(k, "frame-send", send);
    let send = if nowhere {
        send.help(i.t("act-no-conversation"))
    } else {
        send
    };
    look::under(vec![
        look::said(k, hint.unwrap_or_default()),
        tool(s, k, less, None, to(Size::Smaller)),
        quiet(k, "frame-fit", fit).help(i.t("design-zoom-fit")),
        tool(s, k, more, None, to(Size::Larger)),
        quiet(k, "frame-real", real).help(i.t("design-zoom-100")),
        solved,
        comment,
        send,
    ])
}
