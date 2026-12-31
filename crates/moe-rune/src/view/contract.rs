//! What an agent that another one made may change and what it never does, over the box of its conversation (MOE-1522): one line, and with a
//! press what Moe holds of it and what it can only tell.

use moe_core::contract::Contract;
use moe_kit::beside as look;
use moe_kit::button::small;
use moe_kit::controls::field;
use moe_kit::dialog::dialog;
use moe_kit::{DIALOG_PROJECT_W, SP_2};
use moe_proto::SessionInfo;
use rune::{El, Tx, col, text};
use rune_kit::{Kit, TextInput};

use super::project::ends;
use crate::app::{State, Surface};
use crate::contract;

/// The files, in a few words.
fn files(s: &State, c: &Contract) -> String {
    match &c.files[..] {
        [] => s.i18n.t("contract-no-file"),
        [all] if all == "." => s.i18n.t("contract-every-file"),
        some => some.join(", "),
    }
}

/// What it is, by the word the person knows it by.
fn kind(s: &State, of: &SessionInfo) -> String {
    let mate = crate::tree::helper(of);
    s.i18n.t(if mate { "kind-mate" } else { "kind-executor" })
}

/// All of it in one line, for where there is room for no more.
pub(super) fn in_short(s: &State, of: &SessionInfo) -> Option<String> {
    let c = of.place.as_ref()?.contract.as_ref()?;
    let files = files(s, c);
    let args = [("kind", kind(s, of).into()), ("files", files.into())];
    Some(s.i18n.ta("contract-line", &args))
}

pub(super) fn lines(s: &State, k: &Kit, id: &str) -> Vec<El> {
    let i = &s.i18n;
    let of = s.model.session(id);
    let c = of.and_then(|of| of.place.as_ref()?.contract.as_ref());
    let (Some(of), Some(c)) = (of, c) else {
        return Vec::new();
    };
    let open = s.contract_open;
    let said = if open {
        i.ta("contract-name", &[("kind", kind(s, of).into())])
    } else {
        in_short(s, of).unwrap_or_default()
    };
    let line = look::notice_line(k, "contract-line", said, open);
    let line = line.on_press(|s: &mut State| s.contract_open = !s.contract_open);
    if !open {
        return vec![line];
    }
    // An engine with tools of its own does not pass by Moe.
    let held = matches!(of.agent.as_str(), "claude" | "codex");
    let may = i.ta("contract-files", &[("files", files(s, c).into())]);
    let mut all = vec![may];
    if held {
        all.push(i.t("contract-held"));
    }
    all.extend(
        c.never
            .iter()
            .map(|r| i.ta("contract-never", &[("rule", r.as_str().into())])),
    );
    all.push(i.t(if held {
        "contract-told"
    } else {
        "contract-told-all"
    }));
    if c.files.is_empty() {
        all.push(i.t("contract-asks"));
    }
    let change = small(k, "contract-change", i.t("contract-change"), |b| {
        b.on_press(|s: &mut State| contract::ask(s))
    });
    vec![line, look::notice_whole(k, all, vec![change])]
}

/// Where the person writes the files.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let save = |s: &mut State, tx: &mut Tx| contract::save(s, tx.clock());
    let of = s.model.open.as_deref().and_then(|id| s.model.session(id));
    let name = of.map_or("", |of| moe_core::persona::parts(&of.title).0);
    let open = s.surface == Some(Surface::Contract) && contract::open(s).is_some();
    let title = i.ta("contract-title", &[("name", name.into())]);
    dialog(k, layer, window, "contract", &title, open, |d| {
        let off = contract::typed(s).is_none();
        let files = TextInput::new(&s.asked.name)
            .placeholder("docs/specs, src/loja")
            .autofocus()
            .on_edit(|s: &mut State| &mut s.asked.name)
            .on_submit(save);
        let wrong = off.then(|| i.t("contract-not-a-file"));
        let hint = text(i.t("contract-hint")).font(k.ty.small);
        let form = col()
            .key("contract-files")
            .w_full()
            .gap(SP_2)
            .child(field(k, &i.t("contract-field"), files, wrong))
            .child(hint.color(k.c.text_muted).wrap().w_full());
        d.width(DIALOG_PROJECT_W)
            .body_padded(true)
            .child(form)
            .footer(ends(s, k, "contract", off, save))
            .focus_return("contract-change")
            .close_label(i.t("act-close"))
            .on_close(|s: &mut State| s.surface = None)
    });
}
