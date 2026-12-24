//! "Board on GitHub" on the Connections page (card MOE-1160, ADR 0146): per project, the repository, the Project and the people who may change
//! the board from there. It is switched on only over a dry run of the same choices. The answers come later, so the form is this page's state.

use std::path::{Path, PathBuf};

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::{Input, InputState};
use gpui::component::setting::SettingItem;
use gpui::component::{h_flex, v_flex, Disableable as _, Sizable as _};
use gpui::{div, prelude::*, px, Entity, SharedString, Window};
use moe_i18n::I18n;
use moe_proto::{Command, GithubBoard, GithubPreview, GithubStatus, ProtoError, Reason, Reply};

use super::permissions::scope_name;
use super::view::SettingsView;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::Pal;

/// The project being set up.
pub struct Form {
    project: PathBuf,
    repo: Entity<InputState>,
    number: Entity<InputState>,
    people: Entity<InputState>,
    /// As the Host has it; `None` until it answered.
    saved: Option<GithubStatus>,
    /// The dry run, and the choices it was made of.
    preview: Option<(GithubBoard, GithubPreview)>,
    error: Option<String>,
    busy: bool,
}

/// What the fields say; `None` when the number is not one.
pub fn board_of(on: bool, repo: &str, number: &str, people: &str) -> Option<GithubBoard> {
    let number = match number.trim().trim_start_matches('#') {
        "" => None,
        n => Some(n.parse().ok()?),
    };
    let people = people.split([',', ' ']).map(str::trim).filter(|p| !p.is_empty()).map(str::to_string).collect();
    Some(GithubBoard { on, repo: repo.trim().to_string(), number, people })
}

/// A refusal in the user's words where the reason is one they can do something about; otherwise as it came.
pub fn why(i: &I18n, e: &ProtoError) -> String {
    match e.reason {
        Some(Reason::RepositoryInvalid) => i.t("why-repository"),
        Some(Reason::PersonInvalid) => i.t("why-person"),
        Some(Reason::PrivateListMissing) => i.t("why-private-list"),
        _ => e.message.clone(),
    }
}

impl<V: ShellReads + ShellActions> SettingsView<V> {
    fn github_open(&mut self, project: PathBuf, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let mut input = || cx.new(|cx| InputState::new(window, cx));
        let (repo, number, people) = (input(), input(), input());
        self.github = Some(Form { project, repo, number, people, saved: None, preview: None, error: None, busy: false });
        self.github_read(true, window, cx);
    }

    /// Sends a command about the open project; the answer goes to `then` while the same project is still open.
    fn github_ask(&mut self, cmd: Command, window: &mut Window, cx: &mut gpui::Context<Self>, then: impl FnOnce(&mut Self, Reply, &mut Window, &mut gpui::Context<Self>) + 'static) {
        let Some(form) = self.github.as_mut() else { return };
        (form.busy, form.error) = (true, None);
        let project = form.project.clone();
        let answer = self.main().clone().update(cx, |m, cx| m.host_request(cmd, cx));
        cx.spawn_in(window, async move |this, cx| {
            let r = answer.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let error = r.as_ref().err().map(|e| why(this.main().read(cx).i18n(), e));
                let Some(form) = this.github.as_mut().filter(|f| f.project == project) else { return };
                (form.busy, form.error) = (false, error);
                if let Ok(reply) = r {
                    then(this, reply, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn github_project(&self) -> String {
        self.github.as_ref().map(|f| f.project.display().to_string()).unwrap_or_default()
    }

    fn github_read(&mut self, fill: bool, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let project = self.github_project();
        self.github_ask(Command::GetGithubBoard { project }, window, cx, move |this, reply, window, cx| {
            let (Reply::GithubStatus(st), Some(form)) = (reply, this.github.as_mut()) else { return };
            if fill {
                let b = &st.board;
                for (field, text) in [(&form.repo, b.repo.clone()), (&form.number, b.number.map(|n| n.to_string()).unwrap_or_default()), (&form.people, b.people.join(", "))] {
                    field.update(cx, |s, cx| s.set_value(text, window, cx));
                }
            }
            form.saved = Some(st);
        });
    }

    fn github_fields(&mut self, on: bool, cx: &mut gpui::Context<Self>) -> Option<GithubBoard> {
        let bad = self.main().read(cx).i18n().t("gh-set-number-bad");
        let form = self.github.as_mut()?;
        let text = |f: &Entity<InputState>| f.read(cx).value().to_string();
        let board = board_of(on, &text(&form.repo), &text(&form.number), &text(&form.people));
        if board.is_none() {
            form.error = Some(bad);
            cx.notify();
        }
        board
    }

    /// Saves the choices with the board off, then asks what would go and come.
    fn github_preview(&mut self, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let Some(board) = self.github_fields(false, cx) else { return };
        let project = self.github_project();
        self.github_ask(Command::SetGithubBoard { project: project.clone(), board: board.clone() }, window, cx, move |this, _, window, cx| {
            this.github_ask(Command::PreviewGithubBoard { project }, window, cx, move |this, reply, _, _| {
                if let (Reply::GithubPreview(p), Some(form)) = (reply, this.github.as_mut()) {
                    form.preview = Some((board, p));
                }
            });
        });
    }

    fn github_set(&mut self, on: bool, window: &mut Window, cx: &mut gpui::Context<Self>) {
        let Some(board) = self.github_fields(on, cx) else { return };
        let was_on = self.github.as_ref().and_then(|f| f.saved.as_ref()).is_some_and(|s| s.board.on);
        // The dry run was of other choices: show these first.
        let shown = self.github.as_ref().and_then(|f| f.preview.as_ref()).is_some_and(|(b, _)| *b == GithubBoard { on: false, ..board.clone() });
        if on && !was_on && !shown {
            return self.github_preview(window, cx);
        }
        let project = self.github_project();
        self.github_ask(Command::SetGithubBoard { project, board }, window, cx, |this, _, window, cx| {
            if let Some(form) = this.github.as_mut() {
                form.preview = None;
            }
            this.github_read(false, window, cx);
        });
    }
}

fn state_line(i: &I18n, st: &GithubStatus) -> String {
    match (&st.problem, st.synced_at) {
        _ if !st.board.on => i.t("gh-set-off"),
        (Some(p), _) => i.ta("gh-set-problem", &[("error", p.as_str().into())]),
        (None, Some(_)) => i.t("gh-set-synced"),
        (None, None) => i.t("gh-set-first"),
    }
}

pub fn github_group<V: ShellReads + ShellActions>(w: &SettingsView<V>, p: Pal, cx: &gpui::Context<SettingsView<V>>) -> super::Group {
    let m = w.main().read(cx);
    let i = m.i18n();
    let t = |k: &str| SharedString::from(i.t(k));
    let group = super::group().title(i.t("gh-set-title")).description(i.t("gh-set-hint"));
    if !m.settings_native() {
        return group.item(super::native_only_item(i.t("gh-set-title"), String::new(), i.t("set-native-only"), p));
    }
    let this = cx.entity();
    let form = w.github.as_ref();
    let mut group = group;
    for project in m.settings_projects() {
        let name = scope_name(&project.display().to_string());
        let open = form.filter(|f| f.project == project);
        let (setup_t, view) = (t("gh-set-setup"), this.clone());
        let id = SharedString::from(format!("gh-setup-{name}"));
        let toggle = std::rc::Rc::new(move |window: &mut Window, cx: &mut gpui::App, project: &Path| {
            view.update(cx, |s, cx| {
                if s.github.take_if(|f| f.project == project).is_none() {
                    s.github_open(project.to_path_buf(), window, cx);
                }
                cx.notify();
            });
        });
        group = group.item(SettingItem::new(
            name,
            gpui::component::setting::SettingField::<SharedString>::render(move |_, _, _| {
                let (toggle, project, sel) = (toggle.clone(), project.clone(), id.clone());
                div().debug_selector(move || sel.to_string()).child(Button::new(id.clone()).small().outline().label(setup_t.clone()).on_click(move |_, window, cx| toggle(window, cx, &project)))
            }),
        ));
        if let Some(f) = open {
            group = group.item(form_item(i, f, &this, p));
        }
    }
    group
}

fn form_item<V: ShellReads + ShellActions>(i: &I18n, f: &Form, view: &Entity<SettingsView<V>>, p: Pal) -> SettingItem {
    let t = |k: &str| SharedString::from(i.t(k));
    let on = f.saved.as_ref().is_some_and(|s| s.board.on);
    let state = f.saved.as_ref().map(|s| state_line(i, s));
    let fields = [(t("gh-set-repo"), f.repo.clone()), (t("gh-set-number"), f.number.clone()), (t("gh-set-people"), f.people.clone())];
    // `None` as the action: the dry run.
    let buttons: Vec<(&'static str, SharedString, Option<bool>)> = if on {
        vec![("gh-save", t("set-permissions-save"), Some(true)), ("gh-off", t("gh-set-turn-off"), Some(false))]
    } else {
        let mut v = vec![("gh-preview", t("gh-set-preview"), None)];
        v.extend(f.preview.is_some().then(|| ("gh-on", t("gh-set-turn-on"), Some(true))));
        v
    };
    let lists = f.preview.as_ref().map(|(_, pv)| [(t("gh-set-out"), pv.out.clone()), (t("gh-set-back"), pv.back.clone()), (t("gh-set-held"), pv.held.clone())]);
    let (nothing, wait) = (t("gh-set-nothing"), t("gh-set-wait"));
    let (error, busy, ready, view) = (f.error.clone(), f.busy, f.saved.is_some(), view.clone());
    SettingItem::render(move |_, _, _| {
        let line = |text: SharedString, color| div().w_full().text_size(px(12.)).text_color(color).child(text);
        v_flex()
            .debug_selector(|| "gh-form".into())
            .w_full()
            .gap(px(8.))
            .children(state.clone().map(|s| line(s.into(), p.muted).debug_selector(|| "gh-state".into())))
            .children(fields.iter().map(|(label, input)| v_flex().w_full().gap(px(4.)).child(line(label.clone(), p.muted)).child(Input::new(input).small())))
            .children(error.clone().map(|e| line(e.into(), p.red).debug_selector(|| "gh-error".into())))
            .when(busy, |d| d.child(line(wait.clone(), p.subtle)))
            .children(lists.iter().flatten().map(|(title, lines)| {
                v_flex()
                    .w_full()
                    .gap(px(2.))
                    .child(line(title.clone(), p.text))
                    .when(lines.is_empty(), |d| d.child(line(nothing.clone(), p.subtle)))
                    .children(lines.iter().map(|l| line(l.clone().into(), p.muted)))
            }))
            .child(h_flex().gap(px(8.)).children(buttons.iter().map(|(id, label, act)| {
                let (view, id, act) = (view.clone(), *id, *act);
                let button = Button::new(id).small().label(label.clone()).disabled(busy || !ready).on_click(move |_, window, cx| {
                    view.update(cx, |s, cx| match act {
                        Some(on) => s.github_set(on, window, cx),
                        None => s.github_preview(window, cx),
                    });
                });
                div().debug_selector(move || id.into()).child(if act == Some(true) { button.primary() } else { button.outline() })
            })))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_fields_become_the_choices_and_a_number_that_is_not_one_is_refused() {
        let b = board_of(true, " bia/demo ", "#4", "ana, bia  caio").unwrap();
        assert_eq!(b, GithubBoard { on: true, repo: "bia/demo".into(), number: Some(4), people: vec!["ana".into(), "bia".into(), "caio".into()] });
        assert_eq!(board_of(false, "", "", "").unwrap(), GithubBoard::default());
        assert!(board_of(true, "bia/demo", "four", "").is_none());
    }
}
