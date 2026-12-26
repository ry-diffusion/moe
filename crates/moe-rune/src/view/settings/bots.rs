//! The bots a conversation can call: the two of Moe, and the person's own.

use moe_kit::settings::{ends, group, line};
use moe_kit::{SET_TEXT_ROWS, SP_2};
use moe_proto::{BotEdit, BotView, Command};
use rune::{El, Tx, col};
use rune_kit::{Kit, TextArea};

use super::main_press;
use super::{
    Ask, Option_, Sheet, State, To, choice, doubts, engines, faint, flag, form, input, press, save,
    shown, stale,
};

/// The most bots of the person's own (`moe-host`: `bots::MAX_CUSTOM`).
const MAX: usize = 12;
const NEW: &str = "";
const ON: &str = "on";

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let p = match shown(s, k, &s.model.set.prefs, Ask::Preferences) {
        Ok(p) => p,
        Err(until) => return until,
    };
    let own: Vec<&BotView> = p.bots.iter().filter(|b| !b.builtin).collect();
    let cap = i.ta(
        "set-bot-cap",
        &[("n", own.len().into()), ("max", MAX.into())],
    );
    let full = own.len() >= MAX;
    let add = press(s, k, "set-bot-add", i.t("set-bot-add"), full, |s, _| {
        s.settings.open = Some(form::bot(NEW))
    });
    let head = line(k, i.t("set-bots-title"), Some(cap), Some(add));
    let hint = Some(i.t("set-bots-hint"));
    let mut out: Vec<El> = stale(s, k, &s.model.set.prefs, Ask::Preferences)
        .into_iter()
        .collect();
    out.push(group(k, "set-bots", i.t("set-bots-page"), hint, vec![head]));
    for b in own {
        let of = form::bot(&b.id);
        let edit = BotEdit::Delete { id: b.id.clone() };
        let (key, words) = (format!("set-drop-{of}"), i.t("set-bot-delete"));
        let delete = doubts(s, k, &key, words, Command::EditBots { edit });
        let key = format!("set-edit-bot-{}", b.id);
        let words = i.t("set-permissions-edit");
        let change = press(s, k, &key, words, false, move |s, _| {
            s.settings.open = Some(of.clone());
        });
        let both = Some(ends([change, delete]));
        let lines = vec![line(k, cost(s, b), None, both)];
        let key = format!("set-bot-{}", b.id);
        out.push(group(k, &key, format!("@{}", b.name), None, lines));
    }
    for b in p.bots.iter().filter(|b| b.builtin) {
        // One this version does not know has only its name.
        let about = i.t_or(&format!("bot-{}-about", b.id), "");
        let about = (!about.is_empty()).then_some(about);
        let about = line(k, i.t("set-bot-builtin"), about, None);
        let key = format!("set-bot-{}", b.id);
        let lines = vec![about, faint(k, cost(s, b))];
        out.push(group(k, &key, format!("@{}", b.name), None, lines));
    }
    out
}

/// The form that is open: a new bot, or one of the list.
pub(super) fn sheet(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<Sheet> {
    let i = &s.i18n;
    let open = s.settings.open.as_ref()?;
    let new = BotView::default();
    let (b, title, back) = if *open == form::bot(NEW) {
        (&new, i.t("set-bot-add"), "set-bot-add".into())
    } else {
        let mut own = s.model.set.prefs.shown()?.bots.iter();
        let b = own.find(|b| !b.builtin && form::bot(&b.id) == *open)?;
        (b, format!("@{}", b.name), format!("set-edit-bot-{}", b.id))
    };
    Some(Sheet {
        start: open.clone(),
        title,
        back,
        lines: fields(s, k, layer, b),
        ends: buttons(s, k, b, &draft(s, b)),
    })
}

/// Whose plan an answer of this bot uses.
fn cost(s: &State, b: &BotView) -> String {
    let i = &s.i18n;
    let Some(agent) = &b.agent else {
        return i.t("set-bot-cost-own");
    };
    let engine = engines(s).into_iter().find(|(code, _)| code == agent);
    let engine = engine.map_or_else(|| agent.clone(), |(_, name)| name);
    let account = b.account.as_ref().and_then(|id| {
        let all = accounts(s, agent).into_iter();
        all.filter(|(a, _)| a == id).map(|(_, name)| name).next()
    });
    let account = account.unwrap_or_else(|| i.t("set-bot-account-default"));
    i.ta(
        "set-bot-cost",
        &[("engine", engine.into()), ("account", account.into())],
    )
}

fn accounts(s: &State, agent: &str) -> Vec<Option_> {
    let all = s.model.set.accounts.shown().into_iter();
    let of = all.flat_map(|a| &a.engines).filter(|e| e.agent == agent);
    let of = of.flat_map(|e| &e.accounts);
    of.map(|a| (a.id.clone(), a.label.clone())).collect()
}

fn board(b: &BotView) -> &'static str {
    if b.board { ON } else { "" }
}

/// The bot with what was typed and picked, as it would be saved.
fn draft(s: &State, b: &BotView) -> BotView {
    let start = form::bot(&b.id);
    let now = |name: &str, had: &str| s.settings.now(&format!("{start}{name}"), had);
    let some = |v: String| (!v.is_empty()).then_some(v);
    let agent = some(now("agent", b.agent.as_deref().unwrap_or_default()));
    let account = some(now("account", b.account.as_deref().unwrap_or_default()));
    // An account is of one engine.
    let of = |a: &String| {
        let engine = agent.as_deref().unwrap_or_default();
        accounts(s, engine).iter().any(|(id, _)| id == a)
    };
    BotView {
        id: b.id.clone(),
        name: now("name", &b.name).trim().to_string(),
        avatar: now("avatar", &b.avatar).trim().to_string(),
        account: account.filter(of),
        agent,
        instructions: now("instructions", &b.instructions),
        board: now("board", board(b)) == ON,
        builtin: false,
    }
}

fn fields(s: &State, k: &Kit, layer: &mut Vec<El>, b: &BotView) -> Vec<El> {
    let i = &s.i18n;
    let start = form::bot(&b.id);
    let at = |name: &str| format!("{start}{name}");
    let key = |name: &str| format!("set-of-{start}{name}");
    let now = draft(s, b);
    let with_hint = |name: &str, id: &str, saved: &str| {
        col()
            .w_full()
            .gap(SP_2)
            .child(input(s, k, &at(name), &i.t(id), saved, |t| t))
            .child(faint(k, i.t(&format!("{id}-hint"))))
    };
    let first = |name: &str| (String::new(), i.t(name));
    let with = |first: Option_, all: Vec<Option_>| std::iter::once(first).chain(all).collect();
    let mut lines = vec![
        with_hint("name", "set-bot-name", &b.name),
        with_hint("avatar", "set-bot-avatar", &b.avatar),
        choice(
            s,
            k,
            layer,
            &key("agent"),
            (i.t("set-bot-engine"), None),
            now.agent.as_deref().unwrap_or_default(),
            with(first("set-bot-engine-own"), engines(s)),
            |v| To::Put(at("agent"), v),
        ),
    ];
    if let Some(agent) = &now.agent {
        lines.push(choice(
            s,
            k,
            layer,
            &key("account"),
            (i.t("set-bot-account"), None),
            now.account.as_deref().unwrap_or_default(),
            with(first("set-bot-account-default"), accounts(s, agent)),
            |v| To::Put(at("account"), v),
        ));
    }
    lines.push(faint(k, cost(s, &now)));
    lines.push(instructions(s, k, &at("instructions"), &b.instructions));
    let (words, switch) = (
        (i.t("set-bot-board"), Some(i.t("set-bot-board-hint"))),
        at("board"),
    );
    lines.push(flag(s, k, &key("board"), words, now.board, move |on| {
        To::Put(switch.clone(), if on { ON } else { "" }.into())
    }));
    lines
}

fn instructions(s: &State, k: &Kit, name: &str, saved: &str) -> El {
    let (of, had) = (name.to_string(), saved.to_string());
    let label = s.i18n.t("set-bot-instructions");
    let edit = s.settings.text(name, saved);
    let [low, high] = SET_TEXT_ROWS;
    let area = TextArea::new(&edit)
        .label(label.clone())
        .width(None)
        .auto_grow(low, high)
        .disabled(!s.model.local)
        .on_edit(move |s: &mut State| s.settings.edit(&of, &had))
        .build(k)
        .w_full();
    col()
        .key(format!("set-in-{name}"))
        .w_full()
        .gap(SP_2)
        .child(super::title(k, label))
        .child(area)
}

fn buttons(s: &State, k: &Kit, b: &BotView, now: &BotView) -> El {
    let i = &s.i18n;
    let start = form::bot(&b.id);
    let command = Command::EditBots {
        edit: BotEdit::Save { bot: now.clone() },
    };
    let off = now == b || now.name.is_empty() || s.model.is_sending(&command);
    let of = start.clone();
    let keep = main_press(
        s,
        k,
        &format!("set-save-{start}"),
        i.t("set-permissions-save"),
        off,
        move |s: &mut State, tx: &mut Tx| save(s, tx.clock(), &of, command.clone()),
    );
    let of = start.clone();
    let words = i.t("set-permissions-cancel");
    let leave = press(s, k, &format!("set-leave-{start}"), words, false, {
        move |s, _| s.settings.give_up(&of)
    });
    ends([leave, keep])
}
