//! The chip for a file or folder attached by path (card #493): an icon by type, the name, the size, a
//! warning when Moe could not open the path, and an optional trailing button (the composer's ×).
//! Clicking opens the path; the folder button shows it in the file manager. Nothing here reads the file.

use std::path::Path;

use gpui::{AnyElement, ElementId, IntoElement, div, prelude::*};
use gpui::component::h_flex;
use moe_core::{FileKind, FileRef, ph};
use moe_i18n::I18n;

use crate::kit::icon;
use crate::theme::{Pal, z};
use crate::theme::{SP_2, SP_3, RAD_MD, TXT_SM, TXT_MD, GLYPH_MD};

const DATA: &[&str] = &["csv", "tsv", "json", "jsonl", "sqlite", "db", "parquet", "xlsx", "xls", "sql"];
const CODE: &[&str] = &[
    "rs", "ts", "tsx", "js", "jsx", "py", "go", "java", "kt", "swift", "c", "h", "cpp", "hpp", "cs", "rb", "php", "sh", "zsh", "fish", "lua", "toml", "yaml", "yml", "html", "css", "scss", "vue", "svelte", "wit", "ftl", "md",
];

/// The icon for `f`, by kind and extension (only the icons the app already ships).
pub fn file_icon(f: &FileRef) -> &'static str {
    if f.kind == FileKind::Dir {
        return ph!("folder-simple");
    }
    let ext = Path::new(&f.name).extension().and_then(|e| e.to_str()).map_or_else(String::new, str::to_ascii_lowercase);
    if DATA.contains(&ext.as_str()) {
        ph!("database")
    } else if CODE.contains(&ext.as_str()) {
        ph!("terminal-window")
    } else {
        ph!("file-text")
    }
}

/// "pdf · 1.2 MB", "folder", or just the size.
pub fn file_detail(f: &FileRef, i: &I18n) -> String {
    if f.kind == FileKind::Dir {
        return i.t("file-folder");
    }
    moe_core::text::fmt_bytes(f.size)
}

/// One chip. `trailing` is the composer's remove button; the transcript passes `None`.
pub fn file_chip(id: ElementId, f: &FileRef, i: &I18n, p: &Pal, trailing: Option<AnyElement>) -> AnyElement {
    chip(id, f, i, p, trailing, false)
}

/// The composer's piece for a file: the same chip, as a pill (fully rounded) in the attachments row (card #681, C-2).
pub fn file_pill(id: ElementId, f: &FileRef, i: &I18n, p: &Pal, trailing: Option<AnyElement>) -> AnyElement {
    chip(id, f, i, p, trailing, true)
}

fn chip(id: ElementId, f: &FileRef, i: &I18n, p: &Pal, trailing: Option<AnyElement>, pill: bool) -> AnyElement {
    let (path, parent) = (f.path.clone(), Path::new(&f.path).parent().map(Path::to_path_buf));
    let tip = if f.unreachable { format!("{}\n{}", f.path, i.t("file-unreachable")) } else { f.path.clone() };
    let reveal_tip = i.t("file-reveal");
    let warn = f.unreachable;
    h_flex()
        .id(id.clone())
        .gap(z(SP_2))
        .px(z(SP_2))
        .py(z(SP_2))
        .items_center()
        .max_w(z(300.))
        .when(pill, |d| d.rounded_full().pl(z(SP_3)))
        .when(!pill, |d| d.rounded(z(RAD_MD)))
        .border_1()
        .border_color(if warn { p.amber } else { p.border })
        .bg(p.hover.opacity(0.4))
        .cursor_pointer()
        .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx))
        .on_click(move |_, _, cx| {
            if let Err(e) = crate::platform::platform(cx).open_path(std::ffi::OsStr::new(&path)) {
                tracing::warn!(path, error = %e, "open attached file failed");
            }
        })
        .child(icon(file_icon(f), 18., if warn { p.amber } else { p.subtle }))
        .child(
            gpui::component::v_flex()
                .min_w_0()
                .child(div().text_size(z(TXT_MD)).text_color(p.text).truncate().child(f.name.clone()))
                .child(div().text_size(z(TXT_SM)).text_color(p.subtle).truncate().child(file_detail(f, i))),
        )
        .when(warn, |d| d.child(icon(ph!("warning-circle"), 14., p.amber)))
        .when_some(parent, |d, dir| {
            d.child(
                div()
                    .id(ElementId::Name(format!("{id:?}-reveal").into()))
                    .size(z(GLYPH_MD))
                    .flex_none()
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .hover({
                        let h = p.hover;
                        move |st| st.bg(h)
                    })
                    .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(reveal_tip.clone()).build(window, cx))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        if let Err(e) = crate::platform::platform(cx).open_path(dir.as_os_str()) {
                            tracing::warn!(dir = %dir.display(), error = %e, "reveal attached file failed");
                        }
                    })
                    .child(icon(ph!("arrow-square-out"), 12., p.subtle)),
            )
        })
        .children(trailing)
        .into_any_element()
}
