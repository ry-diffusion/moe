//! A new tab (MOE-1621): it asks what to open, and what is picked opens in it. The same search as the one over the window, with the pages of the
//! project before it.

use moe_kit::containers::{ListRow, list_row};
use moe_kit::home::grid;
use moe_kit::{BAR_H, SP_2, SP_4, SP_5, TAB_PAGE_W, TALK_W, icons};
use rune::{El, Key, KeyEvent, ScrollSpec, Tx, col, row, text};
use rune_kit::Kit;

use super::conversation::{bar_of, framed};
use super::sidebar::{tool_icon, tool_name};
use crate::actions;
use crate::app::State;
use crate::columns::{self, Place};
use crate::commands::asked;
use crate::files::Shelf;
use crate::tree::Tool;

/// The key of the field.
pub(crate) const NEW_TAB: &str = "tab-query";

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let name = s.i18n.t("tab-new");
    let said = text(name.clone()).font(k.ty.ui).color(k.c.text_base);
    let bar = bar_of(s, k, layer, vec![said.truncate()], Vec::new());
    let (field, list) = asked(s, k, &name, "tab-new-ask");
    let empty = s.query.text.trim().is_empty();
    let pages = s.model.focused().filter(|_| empty);
    let pages = pages.map(|of| pages_of(s, k, of));
    let inside = col()
        .w_full()
        .max_w(TALK_W)
        .grow(1.0)
        .shrink()
        .min_h(0.0)
        .px(SP_4)
        .pt(BAR_H + SP_5)
        .gap(SP_4)
        .child(row().w_full().child(field.key(NEW_TAB)))
        .child(match pages {
            // In a low window all of it scrolls under the field. What is found has its own room.
            Some(pages) => col()
                .key(crate::tabs::part(s, "tab-new-all"))
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(SP_4)
                .scroll(ScrollSpec::default())
                .child(pages)
                .child(list),
            None => list,
        });
    let inside = col()
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .child(inside);
    framed(s, k, "tab-new-page", bar, inside).on_key_preview(
        |s: &mut State, ev: &KeyEvent, tx: &mut Tx| {
            let leaves = ev.key == Key::Escape && s.surface.is_none();
            if leaves && s.query.text.is_empty() {
                columns::close(s, tx);
            } else if leaves {
                s.query.replace_text("");
                crate::commands::changed(s, tx);
            }
            leaves
        },
    )
}

/// The pages of the project the list is of.
fn pages_of(s: &State, k: &Kit, of: &str) -> El {
    let named = crate::project::name(s, of);
    let named = s.i18n.ta("tab-pages", &[("name", named.into())]);
    let one = |(tool, name): (Tool, String)| {
        let of = of.to_string();
        let look = ListRow {
            title: name,
            icon: icons::named(tool_icon(tool)),
            ..ListRow::default()
        };
        let key = format!("tab-page-{}", tool.slug());
        let e = list_row(k, "tab-pages", &key, look).w(TAB_PAGE_W);
        e.on_press(move |s: &mut State, tx: &mut Tx| {
            if tool == Tool::OVERVIEW {
                return crate::overview::pick(s, tx, of.clone());
            }
            columns::open_place(s, tx, Place::Tool(tool, of.clone()));
        })
    };
    let views = actions::find("views").map(|a| {
        let look = ListRow {
            title: a.name(&s.i18n),
            icon: a.icon(),
            ..ListRow::default()
        };
        let e = list_row(k, "tab-pages", "tab-page-views", look).w(TAB_PAGE_W);
        e.on_press(move |s: &mut State, tx: &mut Tx| {
            columns::in_new(s, tx, |s, tx| a.press(s, tx));
        })
    });
    let first = (!s.overview.off).then(|| (Tool::OVERVIEW, tool_name(s, Tool::OVERVIEW)));
    let code = Tool::CODE.iter().map(|tool| (*tool, tool_name(s, *tool)));
    // One way to all that is written of it: the page has the others.
    let docs = (Tool::Shelf(Shelf::Decisions), s.i18n.t("projects-docs"));
    let all = first.into_iter().chain(code).chain([docs]).map(one);
    let all = all.chain(views).collect();
    let name = moe_kit::talk::part_name(k, named);
    col().w_full().gap(SP_2).child(name).child(grid(all))
}
