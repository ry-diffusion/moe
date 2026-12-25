//! An artifact the agent made (`moe-ui`, `artifacts.rs`): its card among the items, and what is in it, which a press on the card opens.

use moe_core::steps::fence;
use moe_core::{Artifact, parse_chart};
use moe_i18n::I18n;
use moe_kit::dialog::dialog;
use moe_kit::talk as look;
use moe_kit::{ARTIFACT_DRAWING_H, SP_1, SP_3, SP_6, WHOLE_W, icons};
use moe_proto::Item;
use rune::{El, Icon, col, el, row, text};
use rune_kit::Kit;

use super::words::{Known, chart_of, copy, markdown, picture};
use super::{Talk, acts};
use crate::app::{State, Surface};
use crate::talk::{Picture, drawing};

pub(in crate::view) fn icon_of(kind: &str) -> &'static Icon {
    match kind {
        "chart" => &icons::DATABASE,
        "svg" | "mermaid" => &icons::TREE_STRUCTURE,
        "diff" => &icons::GIT_MERGE,
        "code" | "html" => &icons::TERMINAL_WINDOW,
        _ => &icons::FILE_TEXT,
    }
}

/// "Gráfico · v2". A kind of a newer Host has no name here.
fn about(i: &I18n, a: &Artifact) -> String {
    if moe_core::artifact::KINDS.contains(&a.kind.as_str()) {
        format!("{} · v{}", i.t(&format!("art-{}", a.kind)), a.version)
    } else {
        format!("v{}", a.version)
    }
}

pub(super) fn card(t: Talk<'_>, at: usize, id: &str, version: u32) -> El {
    let Some(a) = t.c.artifact(id, version) else {
        // An older Host tells only that it is there.
        let open = acts::of_artifact(t, at, &icons::ARROW_SQUARE_OUT);
        let version = format!("v{version}");
        let open = open.into_iter().collect();
        return look::file(t.k, &icons::FILE_TEXT, id.to_string(), version, open);
    };
    look::artifact(
        t.k,
        format!("artifact-{at}"),
        icon_of(&a.kind),
        a.title.clone(),
        about(t.i(), a),
        t.s.surface == Some(Surface::Artifact(at)),
    )
    .on_press(move |s: &mut State| s.surface = Some(Surface::Artifact(at)))
}

/// What is in the artifact that is open.
pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let at = match s.surface {
        Some(Surface::Artifact(at)) => Some(at),
        _ => None,
    };
    let known = at.and_then(|_| Some(Known::new(s, s.model.open.as_deref()?)));
    let open = at.zip(known.as_ref()).and_then(|(at, known)| {
        let t = Talk::new(s, k, known)?;
        match t.c.window().get(at)? {
            Item::Artifact { id, version } => Some((t, at, t.c.artifact(id, *version)?)),
            _ => None,
        }
    });
    let title = open.map_or_else(String::new, |(_, _, a)| a.title.clone());
    dialog(k, layer, window, "artifact", &title, open.is_some(), |d| {
        let body = open.map(|(t, at, a)| {
            let browser = a.opens_in_browser();
            let browser = browser.then(|| acts::of_artifact(t, at, &icons::GLOBE_SIMPLE));
            let copy = copy(
                t,
                &format!("copy-artifact-{at}"),
                "act-copy-content",
                a.content.as_str().into(),
            );
            let about = text(about(t.i(), a))
                .font(k.ty.text_small)
                .color(k.c.text_faint);
            let head = row()
                .w_full()
                .gap(SP_1)
                .items_center()
                .child(about)
                .child(el().grow(1.0))
                .children(browser.flatten())
                .child(copy);
            col().w_full().gap(SP_3).child(head).child(inside(t, a))
        });
        d.width(WHOLE_W.min(window.0 - SP_6 - SP_6))
            .body_padded(true)
            .body_scrollable(true)
            .child(body.unwrap_or_else(col))
            .focus_return(at.map_or_else(String::new, |at| format!("artifact-{at}")))
            .close_label(s.i18n.t("act-close"))
            .on_close(|s: &mut State| s.surface = None)
    });
}

fn inside(t: Talk<'_>, a: &Artifact) -> El {
    let k = t.k;
    match a.kind.as_str() {
        "chart" => match parse_chart(&a.content) {
            Some(chart) => chart_of(k, "artifact-chart".into(), chart),
            None => text(t.i().t("art-bad-chart"))
                .font(k.ty.ui)
                .color(k.c.danger.fg)
                .wrap()
                .w_full(),
        },
        "svg" => {
            let of = Picture::of(&drawing(&a.content));
            picture(t, &of, &a.title, ARTIFACT_DRAWING_H)
        }
        "mermaid" => look::source_box(k, "mermaid", &fence(&a.content, "")),
        "diff" => look::patch(k, &a.content),
        "code" | "html" => look::code(k, &fence(&a.content, "")),
        _ => markdown(t, k, "artifact-md".into(), &a.content, false),
    }
}
