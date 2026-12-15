//! The Alterações pane (card #687): the branch bar, the commit box, the changed files and the open file's diff with review comments.
//! `changes_panel` is `impl Ui` (it takes the shell, like `Ui::chat`): what git said comes through [`ShellReads::changes_view`], and what needs
//! git or the agent (a refresh, a push, a commit, sending the review) is a [`ShellActions`] call. No process, file or clock here: the shell keeps
//! them, so this compiles and runs on wasm32.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::Textarea;
use gpui::component::text::{TextView, TextViewStyle};
use gpui::component::{h_flex, v_flex, ActiveTheme as _, Disableable as _, Icon, Sizable as _};
use gpui::{div, prelude::*, AnyElement, ClipboardItem, Context, SharedString};
use moe_core::ph;

use crate::diff;
use crate::iobox::fence;
use crate::kit::icon;
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_MD, RAD_MD, RAD_SM, ROW_LIST, SP_1, SP_2, SP_3, SP_4, SP_5, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// What the pane remembers between frames (the git data itself lives in the shell: it reads it).
#[derive(Default)]
pub struct ChangesState {
    /// The file whose diff is open.
    pub open: Option<String>,
    /// Pending review comments per session.
    pub comments: HashMap<u64, Vec<diff::Comment>>,
    /// The line being commented or edited (its text is in the shell's comment input).
    pub comment_edit: Option<diff::Comment>,
    /// The diff shows as selectable text, not as commentable lines.
    pub select_mode: bool,
    /// The last git action's answer: (is an error, text).
    pub git_action_msg: Option<(bool, String)>,
    /// The branch a pending base-branch commit warning was shown for (the flag and the branch can't drift).
    pub confirm_base: Option<String>,
}

/// What the shell read of git for the session on screen (a clone, taken once a frame).
#[derive(Clone, Debug, Default)]
pub struct ChangesView {
    /// The first read has landed.
    pub loaded: bool,
    /// (file, added, removed).
    pub files: Vec<(String, u64, u64)>,
    pub info: GitStatusInfo,
    /// A git action runs.
    pub busy: bool,
    /// The blast radius is being worked out.
    pub blast_busy: bool,
    /// `git diff HEAD` of a file: (file, text).
    pub diff: Option<(String, String)>,
    /// The session's folder.
    pub cwd: PathBuf,
    /// The project's configured base branch.
    pub base_branch: Option<String>,
    /// The blast radius button is on.
    pub blast_enabled: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitStatusInfo {
    pub branch: String,
    pub has_upstream: bool,
    pub ahead: u64,
    pub behind: u64,
    pub remote_url: Option<String>,
    pub staged: HashSet<String>,
    pub untracked: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrCli {
    GitHub,
    GitLab,
}

pub fn is_base_branch(branch: &str, configured_base: Option<&str>) -> bool {
    if configured_base.is_some_and(|b| b == branch) {
        return true;
    }
    matches!(branch, "main" | "master" | "develop")
}

pub fn pr_cli_for_remote(remote_url: &str) -> Option<PrCli> {
    let lower = remote_url.to_ascii_lowercase();
    if lower.contains("gitlab") {
        Some(PrCli::GitLab)
    } else if lower.contains("github") {
        Some(PrCli::GitHub)
    } else {
        None
    }
}

pub fn commit_args(message: &str) -> Vec<String> {
    vec!["commit".into(), "-m".into(), message.to_string()]
}

/// Never force-pushes.
pub fn push_args(branch: &str, has_upstream: bool) -> Vec<String> {
    if has_upstream {
        vec!["push".into()]
    } else {
        vec!["push".into(), "-u".into(), "origin".into(), branch.to_string()]
    }
}

pub fn pr_command(remote_url: &str) -> Option<(&'static str, Vec<String>)> {
    match pr_cli_for_remote(remote_url)? {
        PrCli::GitHub => Some(("gh", vec!["pr".into(), "create".into(), "--fill".into(), "--web".into()])),
        PrCli::GitLab => Some(("glab", vec!["mr".into(), "create".into(), "--fill".into(), "--web".into()])),
    }
}

/// Why a commit click is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deny {
    NoStaged,
    NoMessage,
    /// On a base branch without a confirmation for *this* branch yet.
    ConfirmBase,
}

/// The commit rules, in order: staged files, a message, then a second click on a base branch.
/// `confirmed_branch` is the branch the pending warning was shown for; it only counts when it is
/// the branch we are on now.
pub fn commit_gate(has_staged: bool, msg: &str, on_base: bool, confirmed_branch: Option<&str>, branch: &str) -> Result<(), Deny> {
    if !has_staged {
        return Err(Deny::NoStaged);
    }
    if msg.trim().is_empty() {
        return Err(Deny::NoMessage);
    }
    if on_base && confirmed_branch != Some(branch) {
        return Err(Deny::ConfirmBase);
    }
    Ok(())
}

impl Ui {
    // ---- Alterações ----------------------------------------------------------------------

    pub fn changes_panel<V: ShellActions + ShellReads>(shell: &mut V, sid: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        // The panel moved to another session or folder: what the pane remembers of the old one goes (the shell drops its git data).
        if shell.changes_scope(sid) {
            let c = &mut shell.ui_mut().changes;
            c.open = None;
            c.comment_edit = None;
            c.git_action_msg = None;
            c.confirm_base = None;
        }
        let open = shell.ui().changes.open.clone();
        // git runs in the shell, in the background (never in render): when the data is stale, and when the open file changes.
        shell.changes_refresh(sid, open.clone(), cx);
        let v = shell.changes_view(sid);
        let cwd = v.cwd.clone();
        let (loaded, files, info, busy) = (v.loaded, v.files.clone(), v.info.clone(), v.busy);
        let on_base = !info.branch.is_empty() && is_base_branch(&info.branch, v.base_branch.as_deref());

        // ---- Branch + Push + PR/MR header -----------------------------------------
        let pr_cli = info.remote_url.as_deref().and_then(pr_cli_for_remote);
        let pr_label = match pr_cli {
            Some(PrCli::GitLab) => shell.i18n().t("changes-open-mr"),
            _ => shell.i18n().t("changes-open-pr"),
        };
        let push_label = shell.i18n().t("changes-push");
        let pushed_msg = shell.i18n().t("changes-pushed");
        let pr_opened_msg = shell.i18n().t("changes-pr-opened");
        let (cwd_push, cwd_pr) = (cwd.clone(), cwd.clone());
        let (br_push, up_push) = (info.branch.clone(), info.has_upstream);
        let remote_for_pr = info.remote_url.clone();

        let has_changes = !files.is_empty();
        let blast_busy = v.blast_busy;
        let cwd_blast = cwd.clone();
        let files_blast = files.clone();
        let blast_label = shell.i18n().t("br-btn");
        let header = h_flex()
            .debug_selector(|| "chg-header".into())
            .w_full()
            .px(z(SP_2))
            .pt(z(SP_2))
            .pb(z(SP_1))
            .gap(z(SP_2))
            .items_center()
            .flex_wrap()
            .when(!info.branch.is_empty(), |d| {
                d.child(
                    h_flex()
                        .gap(z(SP_1))
                        .px(z(SP_2))
                        .py(z(SP_1))
                        .rounded(z(RAD_SM))
                        .bg(p.fill)
                        .items_center()
                        .text_size(z(TXT_SM))
                        .text_color(p.text)
                        .child(icon(ph!("git-branch"), 12., p.subtle))
                        .child(info.branch.clone())
                        .when(info.ahead > 0, |d| d.child(div().text_color(p.green).child(format!("↑{}", info.ahead))))
                        .when(info.behind > 0, |d| d.child(div().text_color(p.amber).child(format!("↓{}", info.behind)))),
                )
            })
            .child(div().flex_1())
            .when(v.blast_enabled && has_changes, |d| {
                d.child(
                    Button::new("chg-blast")
                        .outline()
                        .xsmall()
                        .icon(gpui::component::Icon::empty().path(ph!("tree-structure")))
                        .label(blast_label)
                        .disabled(blast_busy)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_blast_radius(cwd_blast.clone(), files_blast.clone(), window, cx);
                        })),
                )
            })
            .child(
                Button::new("chg-push")
                    .outline()
                    .xsmall()
                    .label(push_label)
                    .disabled(busy || info.branch.is_empty())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let args = push_args(&br_push, up_push);
                        this.run_git_action(cwd_push.clone(), "git", args, pushed_msg.clone(), false, window, cx);
                    })),
            )
            .when(pr_cli.is_some(), |d| {
                d.child(
                    Button::new("chg-pr")
                        .outline()
                        .xsmall()
                        .label(pr_label.clone())
                        .disabled(busy || info.branch.is_empty())
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(url) = &remote_for_pr
                                && let Some((bin, args)) = pr_command(url)
                            {
                                this.run_git_action(cwd_pr.clone(), bin, args, pr_opened_msg.clone(), false, window, cx);
                            }
                        })),
                )
            });

        // ---- Commit box (message + Suggest + Commit + base-branch warning) --------
        let commit_box = (!files.is_empty()).then(|| {
            let (commit_l, suggest_l, stage_all_l, unstage_all_l) = (
                shell.i18n().t("changes-commit"),
                shell.i18n().t("changes-commit-suggest"),
                shell.i18n().t("changes-stage-all"),
                shell.i18n().t("changes-unstage-all"),
            );
            let (stage_needed, msg_needed, committed_msg) = (
                shell.i18n().t("changes-stage-needed"),
                shell.i18n().t("changes-msg-needed"),
                shell.i18n().t("changes-committed"),
            );
            let base_warn = shell.i18n().ta("changes-base-warn", &[("branch", info.branch.clone().into())]);
            let all_staged = !files.is_empty() && files.iter().all(|(f, _, _)| info.staged.contains(f));
            let has_staged = !info.staged.is_empty();
            let (cwd_commit, cwd_stage) = (cwd.clone(), cwd.clone());
            let branch_now = info.branch.clone();
            let mut box_el = v_flex()
                .debug_selector(|| "chg-commit-box".into())
                .px(z(SP_2))
                .py(z(SP_1))
                .gap(z(SP_2))
                .child(
                    div()
                        .rounded(z(RAD_MD))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.card)
                        .px(z(SP_2))
                        .py(z(SP_1))
                        .text_size(z(TXT_MD))
                        .child(Textarea::new(shell.commit_input()).appearance(false)),
                )
                .child(
                    h_flex()
                        .gap(z(SP_2))
                        .items_center()
                        .child(
                            Button::new("chg-commit")
                                .primary()
                                .xsmall()
                                .label(commit_l)
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let msg = this.commit_input().read(cx).value().trim().to_string();
                                    let confirmed = this.ui_mut().changes.confirm_base.clone();
                                    match commit_gate(has_staged, &msg, on_base, confirmed.as_deref(), &branch_now) {
                                        Ok(()) => {}
                                        Err(Deny::NoStaged) => {
                                            this.ui_mut().changes.git_action_msg = Some((true, stage_needed.clone()));
                                            cx.notify();
                                            return;
                                        }
                                        Err(Deny::NoMessage) => {
                                            this.ui_mut().changes.git_action_msg = Some((true, msg_needed.clone()));
                                            cx.notify();
                                            return;
                                        }
                                        Err(Deny::ConfirmBase) => {
                                            this.ui_mut().changes.confirm_base = Some(branch_now.clone());
                                            this.ui_mut().changes.git_action_msg = Some((true, base_warn.clone()));
                                            cx.notify();
                                            return;
                                        }
                                    }
                                    this.run_git_action(cwd_commit.clone(), "git", commit_args(&msg), committed_msg.clone(), true, window, cx);
                                })),
                        )
                        .child(
                            Button::new("chg-suggest")
                                .ghost()
                                .xsmall()
                                .label(suggest_l)
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_review(
                                        sid,
                                        "Suggest a concise, clear git commit message (one subject line, optional short body) for the current changes in this repository. Reply with only the commit message.".into(),
                                        cx,
                                    );
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            Button::new("chg-stage-toggle")
                                .ghost()
                                .xsmall()
                                .label(if all_staged { unstage_all_l } else { stage_all_l })
                                .disabled(busy)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    let args: Vec<String> = if all_staged {
                                        vec!["reset".into(), "HEAD".into()]
                                    } else {
                                        vec!["add".into(), "-A".into()]
                                    };
                                    this.run_git_action(cwd_stage.clone(), "git", args, String::new(), false, window, cx);
                                })),
                        ),
                );
            if let Some((is_err, msg)) = &shell.ui().changes.git_action_msg {
                box_el = box_el.child(
                    div()
                        .px(z(SP_2))
                        .py(z(SP_1))
                        .rounded(z(RAD_SM))
                        .bg(if *is_err { p.red.opacity(0.1) } else { p.green.opacity(0.1) })
                        .text_size(z(TXT_SM))
                        .text_color(if *is_err { p.red } else { p.green })
                        .child(msg.clone()),
                );
            }
            box_el
        });

        let status_banner = (files.is_empty())
            .then(|| shell.ui().changes.git_action_msg.clone())
            .flatten()
            .map(|(is_err, msg)| {
                div()
                    .mx(z(SP_2))
                    .px(z(SP_2))
                    .py(z(SP_1))
                    .rounded(z(RAD_SM))
                    .bg(if is_err { p.red.opacity(0.1) } else { p.green.opacity(0.1) })
                    .text_size(z(TXT_SM))
                    .text_color(if is_err { p.red } else { p.green })
                    .child(msg)
            });

        // ---- File list with stage checkboxes --------------------------------------
        let mut list = v_flex().gap(z(SP_1)).p(z(SP_2));
        if loaded && files.is_empty() {
            list = list.child(div().p(z(SP_3)).text_size(z(TXT_MD)).text_color(p.subtle).child(shell.i18n().t("changes-none")));
        }
        for (f, a, r) in &files {
            let fp = f.clone();
            let fp_stage = f.clone();
            let cwd_file = cwd.clone();
            let on = open.as_deref() == Some(f.as_str());
            let is_staged = info.staged.contains(f);
            let is_untracked = info.untracked.contains(f);
            list = list.child(
                h_flex()
                    .id(SharedString::from(format!("chg-{f}")))
                    .debug_selector({
                        let f = f.clone();
                        move || format!("chg-row-{f}")
                    })
                    .h(z(ROW_LIST))
                    .px(z(SP_2))
                    .gap(z(SP_2))
                    .rounded(z(RAD_SM))
                    .cursor_pointer()
                    .when(on, |d| d.bg(p.sel))
                    .hover(move |st| st.bg(p.hover))
                    .text_size(z(TXT_MD))
                    .child(
                        div()
                            .id(SharedString::from(format!("chg-stg-{f}")))
                            .debug_selector({
                                let f = f.clone();
                                move || format!("chg-stage-{f}")
                            })
                            .size(z(SP_4))
                            .flex_none()
                            .rounded(z(RAD_SM))
                            .border_1()
                            .border_color(if is_staged { p.acc } else { p.border })
                            .when(is_staged, |d| d.bg(p.acc))
                            .flex()
                            .items_center()
                            .justify_center()
                            .when(is_staged, |d| d.child(icon(ph!("check"), 10., gpui::white())))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                let args: Vec<String> = if is_staged {
                                    vec!["restore".into(), "--staged".into(), "--".into(), fp_stage.clone()]
                                } else {
                                    vec!["add".into(), "--".into(), fp_stage.clone()]
                                };
                                this.run_git_action(cwd_file.clone(), "git", args, String::new(), false, window, cx);
                            })),
                    )
                    .child(div().flex_1().min_w_0().truncate().child(f.clone()))
                    .when(is_untracked, |d| d.child(div().text_size(z(TXT_SM)).text_color(p.amber).child("U")))
                    .when(!is_untracked, |d| {
                        d.child(div().text_color(p.green).child(format!("+{a}")))
                            .child(div().text_color(p.red).child(format!("−{r}")))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.ui_mut().changes.open = if this.ui_mut().changes.open.as_deref() == Some(fp.as_str()) { None } else { Some(fp.clone()) };
                        cx.notify();
                    })),
            );
        }

        let diff_el = open.and_then(|f| {
            let (_, out) = v.diff.as_ref().filter(|(d, _)| *d == f)?;
            let raw = out.clone();
            let select_mode = shell.ui().changes.select_mode;
            let copy_l = shell.i18n().t("changes-copy-diff");
            let mode_l = shell.i18n().t(if select_mode { "changes-comment-mode" } else { "changes-select-text" });
            let raw_copy = raw.clone();
            let toolbar = h_flex()
                .px(z(SP_3))
                .pb(z(SP_1))
                .gap(z(SP_2))
                .items_center()
                .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_SM)).text_color(p.subtle).child(f.clone()))
                .child(
                    Button::new("chg-diff-mode")
                        .ghost()
                        .xsmall()
                        .label(mode_l)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.ui_mut().changes.select_mode = !this.ui_mut().changes.select_mode;
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("chg-diff-copy")
                        .ghost()
                        .xsmall()
                        .icon(Icon::empty().path(ph!("copy-simple")))
                        .label(copy_l)
                        .on_click(move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(raw_copy.clone()))),
                );
            let body = if select_mode {
                let block = gpui::StyleRefinement::default().rounded(z(RAD_MD));
                div()
                    .px(z(SP_2))
                    .pb(z(SP_3))
                    .child(
                        TextView::markdown(SharedString::from(format!("chg-sel-{sid}-{f}")), fence(&raw, "diff"))
                            .style(TextViewStyle::default().code_block(block))
                            .selectable(true),
                    )
                    .into_any_element()
            } else {
                Self::diff_lines(shell, sid, &f, diff::parse(&raw), &p, cx)
            };
            Some(v_flex().debug_selector(|| "chg-diff".into()).w_full().child(toolbar).child(body).into_any_element())
        });

        let pending = shell.ui().changes.comments.get(&sid).map_or(0, Vec::len);
        let send = (pending > 0).then(|| {
            let label = shell.i18n().ta("changes-send-review", &[("n", pending.into())]);
            div().debug_selector(|| "chg-send".into()).px(z(SP_2)).pt(z(SP_2)).child(Button::new("chg-send-review").small().primary().label(label).on_click(cx.listener(move |this, _, _, cx| {
                let comments = this.ui_mut().changes.comments.remove(&sid).unwrap_or_default();
                this.ui_mut().changes.comment_edit = None;
                if !comments.is_empty() {
                    tracing::info!(sid, n = comments.len(), "send review comments");
                    this.send_review(sid, diff::review_prompt(&comments), cx);
                }
                cx.notify();
            })))
        });
        div()
            .id("changes")
            .size_full()
            .overflow_y_scroll()
            .child(header)
            .children(commit_box)
            .children(status_banner)
            .children(send)
            .child(list)
            .when_some(diff_el, gpui::ParentElement::child)
            .into_any_element()
    }

    /// The open file's diff, one row per line: "+" on hover, pending comments under their lines.
    fn diff_lines<V: ShellActions + ShellReads>(shell: &V, sid: u64, file: &str, lines: Vec<diff::DLine>, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let mono = cx.theme().mono_font_family.clone();
        let mut col = v_flex().px(z(SP_3)).pb(z(SP_3)).text_size(z(TXT_SM)).font_family(mono).bg(p.code_bg).rounded(z(RAD_MD)).py(z(SP_2));
        for (i, l) in lines.into_iter().enumerate() {
            let color = match l.kind {
                diff::Kind::Add => p.green,
                diff::Kind::Del => p.red,
                diff::Kind::Hunk => p.subtle,
                _ => p.muted,
            };
            let gid = SharedString::from(format!("chg-line-{i}"));
            let mut row = h_flex().id(gid.clone()).debug_selector({
                let gid = gid.clone();
                move || gid.to_string()
            }).group(gid.clone()).items_start().gap(z(SP_1)).child(
                div().w(z(GLYPH_MD)).flex_none().when(l.commentable(), |d| {
                    let (file, l, tip) = (file.to_string(), l.clone(), shell.i18n().t("changes-comment"));
                    let existing = shell.ui().changes.comments.get(&sid).and_then(|v| v.iter().find(|c| c.at(&file, &l)).cloned());
                    d.child(
                        div().id(SharedString::from(format!("chg-add-{i}"))).invisible().group_hover(gid.clone(), gpui::Styled::visible).cursor_pointer().text_color(p.acc).tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)).child("+").on_click(cx.listener(move |this, _, window, cx| {
                            let c = existing.clone().unwrap_or_else(|| diff::Comment { file: file.clone(), kind: l.kind, no: l.no, line: l.text.clone(), body: String::new() });
                            let ph = this.i18n().t("changes-comment-placeholder");
                            this.comment_input().update(cx, |s, cx| {
                                s.set_placeholder(ph, window, cx);
                                s.set_value(c.body.clone(), window, cx);
                                s.focus(window, cx);
                            });
                            this.ui_mut().changes.comment_edit = Some(c);
                            cx.notify();
                        })),
                    )
                }),
            );
            row = row.child(div().flex_1().min_w_0().text_color(color).child(if l.text.is_empty() { " ".to_string() } else { l.text.clone() }));
            col = col.child(row);
            if !l.commentable() {
                continue;
            }
            let mine = |c: &diff::Comment| c.at(file, &l);
            if shell.ui().changes.comment_edit.as_ref().is_some_and(mine) {
                col = col.child(Self::comment_editor(shell, sid, &p, cx));
            } else if let Some(c) = shell.ui().changes.comments.get(&sid).and_then(|v| v.iter().find(|c| mine(c))).cloned() {
                col = col.child(Self::comment_marker(shell, sid, i, c, &p, cx));
            }
        }
        col.into_any_element()
    }

    fn comment_editor<V: ShellActions + ShellReads>(shell: &V, sid: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let (save_t, cancel_t) = (shell.i18n().t("changes-comment-save"), shell.i18n().t("changes-comment-cancel"));
        v_flex()
            .debug_selector(|| "chg-comment-editor".into())
            .ml(z(SP_5))
            .my(z(SP_1))
            .gap(z(SP_2))
            .child(div().rounded(z(RAD_MD)).border_1().border_color(p.border).bg(p.card).px(z(SP_2)).py(z(SP_1)).child(Textarea::new(shell.comment_input()).appearance(false)))
            .child(
                h_flex()
                    .gap(z(SP_2))
                    .child(Button::new("chg-comment-save").small().primary().label(save_t).on_click(cx.listener(move |this, _, _, cx| {
                        let body = this.comment_input().read(cx).value().trim().to_string();
                        if let Some(mut c) = this.ui_mut().changes.comment_edit.take() {
                            let v = this.ui_mut().changes.comments.entry(sid).or_default();
                            v.retain(|o| !(o.file == c.file && o.kind == c.kind && o.no == c.no));
                            if !body.is_empty() {
                                c.body = body;
                                v.push(c);
                                v.sort_by(|a, b| (&a.file, a.no, a.kind as u8).cmp(&(&b.file, b.no, b.kind as u8)));
                            }
                        }
                        cx.notify();
                    })))
                    .child(Button::new("chg-comment-cancel").small().outline().label(cancel_t).on_click(cx.listener(|this, _, _, cx| {
                        this.ui_mut().changes.comment_edit = None;
                        cx.notify();
                    }))),
            )
            .into_any_element()
    }

    fn comment_marker<V: ShellActions + ShellReads>(shell: &V, sid: u64, i: usize, c: diff::Comment, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let (edit, key) = (c.clone(), c.clone());
        h_flex()
            .debug_selector(|| "chg-comment-marker".into())
            .ml(z(SP_5))
            .my(z(SP_1))
            .px(z(SP_2))
            .py(z(SP_1))
            .gap(z(SP_2))
            .rounded(z(RAD_SM))
            .border_l_2()
            .border_color(p.acc)
            .bg(p.hover)
            .font_family(cx.theme().font_family.clone())
            .child(
                div()
                    .id(SharedString::from(format!("chg-cm-{i}")))
                    .flex_1()
                    .min_w_0()
                    .cursor_pointer()
                    .child(c.body)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.comment_input().update(cx, |s, cx| {
                            s.set_value(edit.body.clone(), window, cx);
                            s.focus(window, cx);
                        });
                        this.ui_mut().changes.comment_edit = Some(edit.clone());
                        cx.notify();
                    })),
            )
            .child(
                Button::new(SharedString::from(format!("chg-rm-{i}"))).ghost().xsmall().label("×").tooltip(shell.i18n().t("changes-comment-remove")).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(v) = this.ui_mut().changes.comments.get_mut(&sid) {
                        v.retain(|o| !(o.file == key.file && o.kind == key.kind && o.no == key.no));
                    }
                    cx.notify();
                })),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn git_and_pr_commands_never_force_push_and_match_remote() {
        assert_eq!(commit_args("feat: x"), vec!["commit", "-m", "feat: x"]);
        let p1 = push_args("feat/x", true);
        let p2 = push_args("feat/x", false);
        assert_eq!(p1, vec!["push"]);
        assert_eq!(p2, vec!["push", "-u", "origin", "feat/x"]);
        assert!(!p1.iter().any(|a| a.contains("force") || a == "-f"));
        assert!(!p2.iter().any(|a| a.contains("force") || a == "-f"));

        assert_eq!(pr_command("git@github.com:org/repo.git").map(|(b, _)| b), Some("gh"));
        assert_eq!(pr_command("https://gitlab.example.com/org/repo.git").map(|(b, _)| b), Some("glab"));
        assert_eq!(pr_command("https://git.internal.local/repo.git"), None);

        assert!(is_base_branch("main", None));
        assert!(is_base_branch("develop", None));
        assert!(is_base_branch("trunk", Some("trunk")));
        assert!(!is_base_branch("feat/abc", Some("develop")));
    }

    #[test]
    fn commit_gate_needs_staged_then_message() {
        assert_eq!(commit_gate(false, "m", false, None, "feat/x"), Err(Deny::NoStaged));
        assert_eq!(commit_gate(true, "  ", false, None, "feat/x"), Err(Deny::NoMessage));
        assert_eq!(commit_gate(true, "m", false, None, "feat/x"), Ok(()));
    }

    #[test]
    fn commit_gate_base_branch_needs_a_second_click() {
        assert_eq!(commit_gate(true, "m", true, None, "main"), Err(Deny::ConfirmBase));
        assert_eq!(commit_gate(true, "m", true, Some("main"), "main"), Ok(()));
    }

    #[test]
    fn commit_gate_confirmation_is_for_one_branch() {
        // Warned on main, then a terminal switched to develop: the old confirmation must not count.
        assert_eq!(commit_gate(true, "m", true, Some("main"), "develop"), Err(Deny::ConfirmBase));
    }

    #[test]
    fn commit_gate_checks_staged_before_message_before_confirm() {
        assert_eq!(commit_gate(false, "", true, None, "main"), Err(Deny::NoStaged));
        assert_eq!(commit_gate(true, "", true, None, "main"), Err(Deny::NoMessage));
    }

}
