//! The Rules page (card #698): CLAUDE.md / AGENTS.md as plain text, global and per project. The editor and the drafts are this page's state
//! (in the panel's view); where the files are, reading them and writing them go through the shell ([`ShellReads::settings_rule_files`],
//! [`ShellReads::settings_rule_read`], [`ShellActions::settings_rule_save`]).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use gpui::component::button::Button;
use gpui::component::input::{Textarea, TextareaState};
use gpui::component::setting::{SettingField, SettingGroup, SettingItem, SettingPage};
use gpui::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _};
use gpui::{div, prelude::*, px, Entity, SharedString, Window};
use moe_core::ph;

use super::view::SettingsView;
use super::Saved;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;

/// Editor text and opened content for `path`: a draft keeps the content it was opened from
/// (so a change made on disk meanwhile is still a conflict on Save); otherwise the disk is read now.
pub fn open_file(path: &Path, draft: Option<(String, Option<String>)>, read: &dyn Fn(&Path) -> io::Result<Option<String>>) -> io::Result<(String, Option<String>)> {
    match draft {
        Some(d) => Ok(d),
        None => read(path).map(|disk| (disk.clone().unwrap_or_default(), disk)),
    }
}

#[derive(Default)]
pub struct Rules {
    pub(crate) selected: Option<PathBuf>,
    /// Path currently loaded into the editor, with the disk content it was opened from.
    loaded: Option<(PathBuf, Option<String>)>,
    editor: Option<Entity<TextareaState>>,
    /// Unsaved edits of files switched away from: (edited text, disk content it was opened from).
    drafts: HashMap<PathBuf, (String, Option<String>)>,
    conflict: bool,
    error: Option<String>,
}

impl Rules {
    /// Loads the selected file into the editor when it changed; stashes edits of the previous one.
    pub(crate) fn sync<V: ShellReads + 'static>(&mut self, main: &Entity<V>, window: &mut Window, cx: &mut gpui::App) {
        let Some(sel) = self.selected.clone() else { return };
        if self.loaded.as_ref().is_some_and(|(p, _)| *p == sel) {
            return;
        }
        let editor = self.editor.get_or_insert_with(|| cx.new(|cx| TextareaState::new(window, cx).auto_grow(8, 28))).clone();
        if let Some((prev, disk)) = self.loaded.take() {
            let text = editor.read(cx).value().to_string();
            if Some(text.as_str()) != disk.as_deref().or(Some("")) {
                self.drafts.insert(prev, (text, disk));
            }
        }
        self.error = None;
        let read = |path: &Path| main.read(cx).settings_rule_read(path);
        let (text, opened) = open_file(&sel, self.drafts.remove(&sel), &read).unwrap_or_else(|e| {
            tracing::warn!(path = %sel.display(), error = %e, "rules file unreadable");
            self.error = Some(e.to_string());
            (String::new(), None)
        });
        editor.update(cx, |s, cx| s.set_value(text, window, cx));
        self.loaded = Some((sel, opened));
        self.conflict = false;
    }

    fn text(&self, cx: &gpui::App) -> String {
        self.editor.as_ref().map_or_default(|e| e.read(cx).value().to_string())
    }

    fn dirty(&self, cx: &gpui::App) -> bool {
        self.loaded.as_ref().is_some_and(|(_, disk)| self.text(cx) != disk.as_deref().unwrap_or(""))
    }

    fn reload<V: ShellReads + 'static>(&mut self, main: &Entity<V>, window: &mut Window, cx: &mut gpui::App) {
        if let Some((path, _)) = self.loaded.take() {
            self.drafts.remove(&path);
            self.selected = Some(path);
        }
        self.error = None;
        self.sync(main, window, cx);
    }

    fn write<V: ShellActions + 'static>(&mut self, force: bool, main: &Entity<V>, cx: &mut gpui::App) {
        let Some((path, disk)) = self.loaded.clone() else { return };
        let text = self.text(cx);
        match main.update(cx, |m, _| m.settings_rule_save(&path, &text, disk.as_deref(), force)) {
            Ok(Saved::Done) => {
                tracing::info!(path = %path.display(), "rules file saved");
                self.loaded = Some((path, Some(text)));
                self.conflict = false;
                self.error = None;
            }
            Ok(Saved::Conflict) => self.conflict = true,
            Err(e) => {
                tracing::warn!(path = %path.display(), error = %e, "rules file not saved");
                self.error = Some(e.to_string());
            }
        }
    }

    fn discard(&mut self, window: &mut Window, cx: &mut gpui::App) {
        if let (Some((_, disk)), Some(ed)) = (&self.loaded, &self.editor) {
            let text = disk.clone().unwrap_or_default();
            ed.update(cx, |s, cx| s.set_value(text, window, cx));
        }
        self.conflict = false;
        self.error = None;
    }
}

pub fn rules_page<V: ShellReads + ShellActions>(w: &mut SettingsView<V>, p: Pal, window: &mut Window, cx: &mut gpui::Context<SettingsView<V>>) -> SettingPage {
    let main = w.main().clone();
    let files = main.read(cx).settings_rule_files();
    if w.rules.selected.is_none() {
        w.rules.selected = files.first().map(|f| f.path.clone());
    }
    w.rules.sync(&main, window, cx);
    let this = cx.entity();
    let m = main.read(cx);
    let i = m.i18n();
    let options: Vec<(SharedString, SharedString)> = files.iter().map(|f| (SharedString::from(f.path.display().to_string()), SharedString::from(f.label.clone()))).collect();
    let r = &w.rules;
    let sel = r.selected.clone().unwrap_or_default();
    let exists = r.loaded.as_ref().is_some_and(|(_, d)| d.is_some());
    let (dirty, conflict, error) = (r.dirty(cx), r.conflict, r.error.clone());
    let editor = r.editor.clone();
    let t = |k: &str| SharedString::from(i.t(k));
    let (pick_this, pick_get) = (this.clone(), this.clone());
    let status = t(if exists { "set-rules-exists" } else { "set-rules-new" });
    let (save_t, discard_t, reload_t, over_t, conflict_t) = (t("set-rules-save"), t("set-rules-discard"), t("set-rules-reload"), t("set-rules-overwrite"), t("set-rules-conflict"));

    let picker = SettingItem::new(
        i.t("set-rules-file"),
        SettingField::dropdown(
            options,
            move |cx| SharedString::from(pick_get.read(cx).rules.selected.as_ref().map_or_default(|p| p.display().to_string())),
            move |v, cx| {
                pick_this.update(cx, |s, cx| {
                    s.rules.selected = Some(PathBuf::from(v.as_ref()));
                    cx.notify();
                });
            },
        ),
    )
    .description(i.t("set-rules-hint"));

    let body = SettingItem::render(move |_, _, _| {
        let this = this.clone();
        let mut col = v_flex().debug_selector(|| "rules-body".into()).w_full().gap(px(10.));
        col = col.child(
            h_flex()
                .w_full()
                .min_w_0()
                .gap(px(8.))
                .child(div().min_w_0().flex_1().truncate().text_size(px(12.)).text_color(p.muted).child(sel.display().to_string()))
                .child(div().flex_none().text_size(px(12.)).text_color(p.subtle).child(status.clone())),
        );
        if let Some(ed) = editor.clone() {
            col = col.child(div().w_full().p(px(8.)).rounded(px(8.)).border_1().border_color(p.line).bg(p.card).text_size(px(13.)).child(Textarea::new(&ed).appearance(false)));
        }
        if conflict {
            let (t1, t2) = (this.clone(), this.clone());
            col = col.child(
                h_flex()
                    .gap(px(8.))
                    .items_center()
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.red.opacity(0.3))
                    .bg(p.red.opacity(0.08))
                    .text_size(px(12.))
                    .text_color(p.red)
                    .child(div().flex_1().child(conflict_t.clone()))
                    .child(Button::new("rules-reload").small().outline().label(reload_t.clone()).on_click(move |_, window, cx| t1.update(cx, |s, cx| s.rules_reload(window, cx))))
                    .child(Button::new("rules-overwrite").small().outline().label(over_t.clone()).on_click(move |_, _, cx| t2.update(cx, |s, cx| s.rules_write(true, cx)))),
            );
        }
        if let Some(e) = error.clone() {
            col = col.child(div().text_size(px(12.)).text_color(p.red).child(e));
        }
        let (t1, t2) = (this.clone(), this);
        col.child(
            h_flex()
                .gap(px(8.))
                .child(Button::new("rules-save").small().icon(Icon::empty().path(ph!("floppy-disk"))).label(save_t.clone()).disabled(!dirty && exists).on_click(move |_, _, cx| t1.update(cx, |s, cx| s.rules_write(false, cx))))
                .child(Button::new("rules-discard").small().outline().label(discard_t.clone()).disabled(!dirty).on_click(move |_, window, cx| t2.update(cx, |s, cx| s.rules_discard(window, cx)))),
        )
    });
    SettingPage::new(i.t("set-rules")).icon(Icon::empty().path(ph!("file-text"))).group(SettingGroup::new().item(picker).item(body))
}

impl<V: ShellReads + ShellActions> SettingsView<V> {
    pub(crate) fn rules_reload(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let main = self.main().clone();
        self.rules.reload(&main, window, cx);
        cx.notify();
    }

    pub(crate) fn rules_write(&mut self, force: bool, cx: &mut gpui::Context<Self>) {
        let main = self.main().clone();
        self.rules.write(force, &main, cx);
        cx.notify();
    }

    pub(crate) fn rules_discard(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        self.rules.discard(window, cx);
        cx.notify();
    }
}
