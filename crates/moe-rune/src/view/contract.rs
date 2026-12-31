//! What an agent that another one made may change and what it never does, over the box of its conversation (MOE-1522): one line, and with a
//! press what Moe holds of it and what it can only tell.

use moe_core::contract::Contract;
use moe_kit::beside as look;
use moe_proto::SessionInfo;
use rune::El;
use rune_kit::Kit;

use crate::app::State;

/// The files, in a few words.
fn files(s: &State, c: &Contract) -> String {
    match &c.files[..] {
        [] => s.i18n.t("contract-no-file"),
        [all] if all == "." => s.i18n.t("contract-every-file"),
        some => some.join(", "),
    }
}

/// All of it in one line, for where there is room for no more.
pub(super) fn in_short(s: &State, of: &SessionInfo) -> Option<String> {
    let c = of.place.as_ref()?.contract.as_ref()?;
    let files = files(s, c);
    Some(s.i18n.ta("contract-line", &[("files", files.into())]))
}

pub(super) fn lines(s: &State, k: &Kit, id: &str) -> Vec<El> {
    let i = &s.i18n;
    let of = s.model.session(id);
    let c = of.and_then(|of| of.place.as_ref()?.contract.as_ref());
    let (Some(of), Some(c)) = (of, c) else {
        return Vec::new();
    };
    let open = s.contract_open;
    let files = |key: &str| i.ta(key, &[("files", files(s, c).into())]);
    let said = if open {
        i.t("contract-name")
    } else {
        files("contract-line")
    };
    let line = look::notice_line(k, "contract-line", said, open);
    let line = line.on_press(|s: &mut State| s.contract_open = !s.contract_open);
    if !open {
        return vec![line];
    }
    // An engine with tools of its own does not pass by Moe.
    let held = matches!(of.agent.as_str(), "claude" | "codex");
    let mut all = vec![files("contract-files")];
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
    vec![line, look::notice_whole(k, all, Vec::new())]
}
