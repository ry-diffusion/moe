//! What the agent waits for, over the box: a permission or a form of questions (`moe-ui`: `ask.rs`). What an answer does is in [`crate::ask`].

use moe_core::{Permission, ToolKind, mcp_parts, one_line, text as words_of, tool_kind};
use moe_kit::ask::{self as look, Choice};
use moe_kit::button::{button as large, quiet_icon, small};
use moe_kit::{ASK_BUTTON_H, SP_5, TOUCH_H, Width, icons, width};
use moe_proto::Remember;
use rune::{El, Icon, Key, KeyEvent, Tx};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, TextInput};

use super::{Known, Talk, words};
use crate::app::State;
use crate::ask::Reply;
use crate::model::Event;
use crate::view::composer::focus_box;

/// The part that has the keyboard while a form is open.
pub(crate) const FORM: &str = "ask-form";
const OTHER: &str = "ask-other";

pub(crate) fn asked(s: &State, k: &Kit, known: &Known, key: &str) -> Option<El> {
    let (at, p) = s.model.of(key).asks()?;
    let t = Talk::new(s, k, known, key)?;
    Some(if p.questions.is_empty() {
        permission(t, at, p)
    } else {
        form(t, at, p)
    })
}

/// Answers, and keeps the keyboard where the next answer is given.
pub(crate) fn reply(s: &mut State, tx: &mut Tx, with: Reply) {
    s.send(tx.clock(), Event::Reply(with));
    let Some((_, p)) = s.model.asks().filter(|_| !s.model.answering()) else {
        return focus_box(s, tx);
    };
    if p.questions.is_empty() {
        return;
    }
    let last = p.questions.get(p.page).map_or(0, |q| q.options.len());
    let writes = matches!(with, Reply::Pick(o) if o == last) && p.is_picked(p.page, last);
    tx.focus_when_shown(if writes { OTHER } else { FORM }, false);
}

/// A form that just arrived takes the keyboard, once, unless something is being written.
pub(crate) fn meet(s: &mut State, tx: &mut Tx) {
    let form = s.model.asks().filter(|(_, p)| !p.questions.is_empty());
    let form = form.map(|(at, _)| at);
    let form = s.model.open.clone().zip(form);
    if s.form_seen == form {
        return;
    }
    s.form_seen = form;
    let writing = s.model.draft().is_some_and(|d| !d.is_empty());
    if s.form_seen.is_some() && !writing && s.surface.is_none() && s.renaming.is_none() {
        tx.focus_when_shown(FORM, false);
    }
}

fn act(with: Reply) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |s, tx| reply(s, tx, with)
}

fn button(t: Talk<'_>, key: &str, name: String, main: bool, off: bool, with: Reply) -> El {
    let variant = if main {
        ButtonVariant::Submit
    } else {
        ButtonVariant::GhostMuted
    };
    // A yes and a no side by side, as high as a finger.
    if width(t.k) == Width::Compact {
        let b = Button::new(name).variant(variant).disabled(off);
        return large(t.k, key, b.on_press(act(with)));
    }
    small(t.k, key, name, |b| {
        b.variant(variant).disabled(off).on_press(act(with))
    })
    .h(ASK_BUTTON_H)
}

fn permission(t: Talk<'_>, at: usize, p: &Permission) -> El {
    let i = t.i();
    let title = one_line(&words_of::display_command(&p.title).replace(&t.folder(), ""));
    let kind = tool_kind(p);
    let (drawn, heading, subject): (&'static Icon, _, _) = match kind {
        ToolKind::Command => (&icons::TERMINAL_WINDOW, "perm-run", String::new()),
        ToolKind::Edit => {
            let to = p.target.as_ref().map(|to| to.replace(&t.folder(), ""));
            (
                &icons::PENCIL_SIMPLE,
                "perm-edit",
                to.unwrap_or(title.clone()),
            )
        }
        ToolKind::Mcp => {
            let (server, name) = mcp_parts(p.tool.as_deref().unwrap_or_default());
            let of = if server.is_empty() {
                name
            } else {
                format!("{server} · {name}")
            };
            (&icons::WRENCH, "perm-mcp", of)
        }
        ToolKind::Other => (&icons::SHIELD, "permission", title.clone()),
    };
    let body = match (kind, &p.command) {
        (ToolKind::Command, Some(c)) => words_of::display_command(c),
        (ToolKind::Command, None) => title,
        (_, c) => c.clone().unwrap_or_default(),
    };
    let off = t.of().answering();
    let options = p.options.iter().enumerate().map(|(n, o)| {
        let main = o.kind == "allow_once";
        let key = format!("perm-option-{n}");
        button(t, &key, o.name.clone(), main, off, Reply::Option(n))
    });
    let keeps = [
        ("perm-always-project", Remember::Always),
        ("perm-never", Remember::Never),
    ];
    let keeps = keeps.into_iter().filter(|_| p.can_be_remembered());
    let keeps =
        keeps.map(|(name, how)| button(t, name, i.t(name), false, off, Reply::Remember(how)));
    look::permission(
        t.k,
        format!("permission-{at}"),
        drawn,
        i.t(heading),
        subject,
        (!body.is_empty()).then_some(body),
        options.chain(keeps).collect(),
    )
}

/// The keys of a form: the arrows and the numbers choose, Return goes on (of several, it marks), and with ⌘ it always goes on.
pub(crate) fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let Some((_, p)) = s.model.asks() else {
        return false;
    };
    let Some(q) = p.questions.get(p.page) else {
        return false;
    };
    let writing = tx.text_focused();
    let with = match &ev.key {
        Key::Enter if ev.mods.cmd || !q.multi => Reply::Next,
        Key::Enter if !writing => Reply::Pick(p.cursor),
        Key::Up => Reply::Cursor { down: false },
        Key::Down => Reply::Cursor { down: true },
        Key::Text(n) if !writing => match n.parse::<usize>() {
            Ok(n @ 1..=9) if n <= q.options.len() + 1 => Reply::Pick(n - 1),
            _ => return false,
        },
        _ => return false,
    };
    reply(s, tx, with);
    true
}

fn form(t: Talk<'_>, at: usize, p: &Permission) -> El {
    let (k, i) = (t.k, t.i());
    let (total, page) = (p.questions.len(), p.page.min(p.questions.len() - 1));
    let q = &p.questions[page];
    let (last, off) = (p.is_last(), t.of().answering());
    let ready = if last {
        p.unanswered().is_none()
    } else {
        p.answered(page)
    };
    let named = q.options.iter().cloned();
    let named = named.chain([(i.t("ask-other-row"), String::new())]);
    let mut rows = Vec::new();
    for (o, (name, about)) in named.enumerate() {
        let (on, other) = (p.is_picked(page, o), o == q.options.len());
        let field = t.of().other().filter(|_| other && on).map(|edit| {
            TextInput::new(edit)
                .label(i.t("ask-other-row"))
                .placeholder(i.t("ask-other-placeholder"))
                .plain()
                .width(None)
                .on_edit_opt(|s: &mut State| s.model.other_mut())
                .build(k)
                .key(OTHER)
        });
        let writes = field.is_some();
        let help = if about.is_empty() {
            name.clone()
        } else {
            format!("{name}\n{about}")
        };
        let choice = Choice {
            name,
            about,
            on,
            lit: q.multi && p.cursor == o,
            other,
            field,
        };
        let row = look::choice(k, format!("ask-option-{o}"), o, choice);
        // The field is inside the row, and a press there is for the field.
        rows.push(if off || writes {
            row
        } else {
            row.on_press(act(Reply::Pick(o))).help(help)
        });
        let shown = p.preview(page).filter(|_| on && !other);
        rows.extend(shown.map(|said| {
            let said = words::markdown(t, k, format!("ask-md-{at}-{page}"), said, false);
            look::preview(said)
        }));
    }
    let turn = |key: &str, drawn: &'static Icon, name: &str, off: bool, with: Reply| {
        let name = i.t(name);
        let b = IconButton::new(drawn).label(name.clone()).disabled(off);
        let b = quiet_icon(k, key, b.on_press(act(with)));
        let size = match width(k) {
            Width::Compact => TOUCH_H,
            _ => SP_5,
        };
        b.size(size, size).help(name)
    };
    let mut corner = Vec::new();
    if total > 1 {
        let (before, after) = (Reply::Go(page.saturating_sub(1)), Reply::Go(page + 1));
        let first = page == 0;
        corner.push(turn(
            "ask-before",
            &icons::CARET_LEFT,
            "ask-prev-q",
            first,
            before,
        ));
        corner.push(turn(
            "ask-after",
            &icons::CARET_RIGHT,
            "ask-next-q",
            last,
            after,
        ));
    }
    let no = p.options.iter().position(|o| o.kind.starts_with("reject"));
    corner.extend(no.map(|n| {
        turn(
            "ask-dismiss",
            &icons::X,
            "ask-dismiss",
            off,
            Reply::Option(n),
        )
    }));
    let place = (total > 1).then(|| {
        let args = [("position", (page + 1).into()), ("count", total.into())];
        i.ta("ask-position", &args)
    });
    let go = i.t(if last { "ask-submit" } else { "ask-next" });
    let mut go = button(t, "ask-next", go, true, off || !ready, Reply::Next);
    if !ready {
        go = go.help(if p.answered(page) {
            let n = p.unanswered().unwrap_or(0) + 1;
            i.ta("ask-unanswered", &[("n", n.into())])
        } else {
            i.t("ask-choose")
        });
    }
    let skip = button(t, "ask-skip", i.t("ask-skip"), false, off, Reply::Skip);
    // It is about keys, and a phone has none.
    let phone = moe_kit::width(k) == moe_kit::Width::Compact;
    let hint = match (phone, q.multi) {
        (true, _) => String::new(),
        (_, true) => i.t("ask-hint-multi"),
        _ => i.t("ask-hint"),
    };
    look::form(
        k,
        FORM.into(),
        place,
        q.question.clone(),
        corner,
        rows,
        hint,
        vec![skip, go],
    )
    .on_key(typed)
}
