//! The files with the rules and the memory of the agents, as plain text.

use moe_kit::containers::empty;
use moe_kit::settings::{ends, group};
use moe_kit::{SET_TEXT_ROWS, SP_2, SP_3, icons};
use moe_proto::{Command, RuleFileInfo, RuleFileText};
use rune::{El, Tx, col};
use rune_kit::{Kit, TextArea};

use super::{Ask, State, To, choice, faint, form, press, scope, shown, stale, warns};

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
    let i = &s.i18n;
    let files = match shown(s, k, &s.model.set.rules, Ask::Rules) {
        Ok(all) => &all.files,
        Err(until) => return until,
    };
    if files.is_empty() {
        let words = i.t("set-rules-none");
        return vec![empty(k, "set-rules-none", &icons::FILE_TEXT, words, None)];
    }
    let name = |f: &RuleFileInfo| {
        let end = i.t(if f.exists {
            "set-rules-exists"
        } else {
            "set-rules-new"
        });
        let file = f.path.rsplit('/').next().unwrap_or(&f.path);
        // A file that is changed here says so in the list.
        format!("{} · {file} {end}", scope(s, f.project.as_deref()))
    };
    let all = files.iter().map(|f| (f.path.clone(), name(f))).collect();
    let now = s.model.set.rule_of.clone().unwrap_or_default();
    let pick = choice(
        s,
        k,
        layer,
        "set-rules-file",
        (i.t("set-rules-file"), Some(now.clone())),
        &now,
        all,
        To::File,
    );
    let mut lines = vec![pick];
    match shown(s, k, &s.model.set.rule, Ask::Rule(now.clone())) {
        Ok(file) => lines.push(text(s, k, file)),
        Err(until) => lines.extend(until),
    }
    let hint = Some(i.t("set-rules-hint"));
    let stale = stale(s, k, &s.model.set.rules, Ask::Rules);
    let stale = stale.or_else(|| self::stale(s, k, &s.model.set.rule, Ask::Rule(now)));
    let of = group(k, "set-rules", i.t("set-rules"), hint, lines);
    stale.into_iter().chain([of]).collect()
}

fn text(s: &State, k: &Kit, file: &RuleFileText) -> El {
    let i = &s.i18n;
    let had = file.text.clone().unwrap_or_default();
    let (path, old) = (file.path.clone(), file.text.clone());
    let edit = s.settings.text(&form::file(&file.path), &had);
    let [low, high] = SET_TEXT_ROWS;
    let area = TextArea::new(&edit)
        .label(i.t("set-rules-text"))
        .width(None)
        .auto_grow(low, high)
        .disabled(!s.model.local)
        .on_edit(move |s: &mut State| s.settings.edit_file(&path, old.as_deref()))
        .build(k)
        .w_full();
    let changed = s.settings.is_changed(&file.path, &had);
    let leaves = |c: &Command| matches!(c, Command::SetRuleFile { path, .. } if *path == file.path);
    let busy = s.model.any_leaves(leaves);
    // A file that is not there yet can be made empty.
    let off = busy || !(changed || file.text.is_none());
    let keep = press(
        s,
        k,
        "set-rules-save",
        i.t("set-rules-save"),
        off,
        |s, tx: &mut Tx| form::save_file(s, tx.clock(), false),
    );
    let leave = press(
        s,
        k,
        "set-rules-discard",
        i.t("set-rules-discard"),
        busy || !changed,
        |s, tx| form::reload_file(s, tx.clock()),
    );
    let conflict = s.settings.conflict.as_ref() == Some(&file.path);
    let conflict = conflict.then(|| {
        let reload = press(
            s,
            k,
            "set-rules-reload",
            i.t("set-rules-reload"),
            busy,
            |s, tx| form::reload_file(s, tx.clock()),
        );
        let over = press(
            s,
            k,
            "set-rules-overwrite",
            i.t("set-rules-overwrite"),
            busy,
            |s, tx| form::save_file(s, tx.clock(), true),
        );
        col()
            .key("set-rules-conflict")
            .role("alert")
            .w_full()
            .gap(SP_2)
            .child(warns(k, i.t("set-rules-conflict")))
            .child(ends([reload, over]))
    });
    let state = changed.then(|| faint(k, i.t("set-rules-changed")));
    col()
        .w_full()
        .gap(SP_3)
        .child(area)
        .children(state)
        .children(conflict)
        .child(ends([keep, leave]))
}
