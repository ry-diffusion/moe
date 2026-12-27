//! Where the board and the notices go outside this Moe: a phone and GitHub. The other Moes are drawn on the page of the devices.

use moe_kit::settings::{ends, group, line};
use moe_kit::{SP_2, SP_3};
use moe_proto::{Command, ConnectionEdit, Preference};
use rune::{El, col};
use rune_kit::Kit;

use super::{Ask, State, doubts, faint, form, input, press, projects, sends, shown, stale, warns};
use crate::settings::push_address;

const ADDRESS: &str = "connection/address";

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let set = &s.model.set;
    let push = match shown(s, k, &set.prefs, Ask::Preferences) {
        Ok(p) => p.push,
        Err(until) => return until,
    };
    let mut out: Vec<El> = stale(s, k, &set.prefs, Ask::Preferences)
        .into_iter()
        .collect();
    out.push(phone(s, k, push));
    out.extend(github(s, k));
    out
}

/// The address is a secret: the Host says only that there is one.
fn phone(s: &State, k: &Kit, on: bool) -> El {
    let i = &s.i18n;
    let typed = s.settings.now(form::PUSH, "");
    let bad = push_address(&typed).err().filter(|_| !typed.is_empty());
    let off = typed.is_empty() || bad.is_some();
    let words = if on { "set-push-on" } else { "set-push-off" };
    let forget = Command::SetPreference {
        preference: Preference::PushAddress(None),
    };
    let forget = on.then(|| sends(s, k, "set-push-forget", i.t("gh-set-turn-off"), forget));
    let state = line(k, i.t(words), None, forget);
    let label = i.t("set-push-address");
    let field = input(s, k, form::PUSH, &label, "", |t| {
        t.secure().placeholder("https://example.com/topico")
    });
    let keep = press(
        s,
        k,
        "set-push-save",
        i.t("set-permissions-save"),
        off,
        |s, tx| form::save_push(s, tx.clock()),
    );
    let edit = col()
        .w_full()
        .gap(SP_3)
        .child(field)
        .children(bad.map(|id| warns(k, i.t(id))))
        .child(faint(k, i.t("set-push-warning")))
        .child(ends([keep]));
    let hint = Some(i.t("set-push-hint"));
    group(k, "set-push", i.t("set-push"), hint, vec![state, edit])
}

/// The board of each project on GitHub, in the dialog the project's own menu opens.
fn github(s: &State, k: &Kit) -> Option<El> {
    let i = &s.i18n;
    let lines = projects(s).into_iter().map(|(project, name)| {
        let key = format!("set-of-github-{project}");
        let open = press(s, k, &key, i.t("gh-set-setup"), false, move |s, tx| {
            s.open_github(tx.clock(), project.clone());
        });
        line(k, name, None, Some(open))
    });
    let lines: Vec<El> = lines.collect();
    let hint = Some(i.t("gh-set-hint"));
    (!lines.is_empty()).then(|| group(k, "set-github", i.t("gh-set-title"), hint, lines))
}

/// Another Moe by its address and token.
pub(super) fn moes(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let set = &s.model.set;
    let all = match shown(s, k, &set.connections, Ask::Connections) {
        Ok(all) => &all.connections,
        Err(until) => return until,
    };
    let lines = all.iter().map(|c| {
        let address = c.address.clone();
        let test = Command::TestConnection {
            address: address.clone(),
        };
        let key = |what: &str| format!("set-{what}-moe-{address}");
        let test = c
            .token
            .then(|| sends(s, k, &key("test"), i.t("set-machines-test"), test));
        let edit = ConnectionEdit::Remove {
            address: address.clone(),
        };
        let forget = Command::EditConnections { edit };
        let forget = doubts(s, k, &key("drop"), i.t("set-connect-forget"), forget);
        let state = i.t(if c.token {
            "set-connect-kept"
        } else {
            "set-connect-no-token"
        });
        let both = ends(test.into_iter().chain([forget]));
        line(k, address.clone(), Some(state), Some(both))
    });
    let mut lines: Vec<El> = lines.collect();
    if lines.is_empty() {
        lines.push(faint(k, i.t("set-connect-none")));
    }
    let now = |field: &str| s.settings.now(field, "").trim().to_string();
    let leaves = |c: &Command| matches!(c, Command::EditConnections { .. });
    let off = now(ADDRESS).is_empty() || now(form::TOKEN).is_empty() || s.model.any_leaves(leaves);
    let keep = press(
        s,
        k,
        "set-connect-save",
        i.t("set-permissions-save"),
        off,
        |s, tx| form::save_connection(s, tx.clock()),
    );
    let address = input(s, k, ADDRESS, &i.t("set-connect-address"), "", |t| {
        t.placeholder("127.0.0.1:7777")
    });
    let token = i.t("set-connect-token");
    let token = input(s, k, form::TOKEN, &token, "", |t| t.secure());
    lines.push(
        col()
            .w_full()
            .gap(SP_2)
            .child(address)
            .child(token)
            .child(faint(k, i.t("set-connect-token-hint")))
            .child(ends([keep])),
    );
    let hint = Some(i.t("set-connect-hint"));
    let of = group(k, "set-connect", i.t("set-connect"), hint, lines);
    let stale = stale(s, k, &set.connections, Ask::Connections);
    stale.into_iter().chain([of]).collect()
}
