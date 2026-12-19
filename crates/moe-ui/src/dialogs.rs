//! The two dialogs the shell used to build itself (card #691): rewind the conversation to one of your messages, and edit a project's name and
//! icon. Each is a function over the shell traits that opens a dialog on the window; what the buttons do is the shell's action.

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::{Sizable as _, WindowExt as _, h_flex, input::Input, v_flex};
use gpui::{AppContext as _, Context, IntoElement as _, Window, div, prelude::*};

use crate::iobox::{dialog_body, open_dialog_with};
use crate::scale::{SP_2, SP_3, SP_4, SP_6};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};

/// What the rewind dialog asks about message `idx` of a session.
pub struct RewindInfo {
    /// The first line of the message, cut to 90 characters.
    pub excerpt: String,
    /// The message has a file checkpoint, so the files can go back too.
    pub has_checkpoint: bool,
}

/// Opens a confirmation dialog to rewind the conversation (and optionally files) to user message `idx` (ADR 0020).
pub fn open_rewind_dialog<V: ShellActions + ShellReads>(shell: &mut V, sid: u64, idx: usize, window: &mut Window, cx: &mut Context<V>) {
    let Some(RewindInfo { excerpt, has_checkpoint: has_ckpt }) = shell.rewind_info(sid, idx) else { return };
    let i = shell.i18n();
    let title = i.t("rewind-title");
    let body = if has_ckpt { i.t("rewind-body-files") } else { i.t("rewind-body-chat") };
    let lbl_both = i.t("rewind-both");
    let lbl_chat = i.t("rewind-chat-only");
    let lbl_cancel = i.t("rewind-cancel");
    let moe = cx.entity();

    open_dialog_with(window, cx, move |d, _, cx| {
        let (m1, m2) = (moe.clone(), moe.clone());
        let (b_txt, exc, l_both, l_chat, l_cancel) = (body.clone(), excerpt.clone(), lbl_both.clone(), lbl_chat.clone(), lbl_cancel.clone());
        d.title(title.clone()).w(gpui::px(440.)).child(dialog_body(
            v_flex()
                .gap(gpui::px(12.))
                .child(div().text_size(gpui::px(13.)).child(b_txt))
                .child(div().px(gpui::px(10.)).py(gpui::px(6.)).rounded(gpui::px(6.)).text_size(gpui::px(12.)).child(format!("“{exc}”")))
                .child(
                    h_flex()
                        .justify_end()
                        .gap(gpui::px(8.))
                        .child(Button::new("rewind-cancel").ghost().small().label(l_cancel).on_click(|_, window, cx| window.close_dialog(cx)))
                        .child(Button::new("rewind-chat").small().label(l_chat).on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            m1.update(cx, |this, cx| this.perform_rewind(sid, idx, false, window, cx));
                        }))
                        .when(has_ckpt, |row| {
                            row.child(Button::new("rewind-both").primary().small().label(l_both).on_click(move |_, window, cx| {
                                window.close_dialog(cx);
                                m2.update(cx, |this, cx| this.perform_rewind(sid, idx, true, window, cx));
                            }))
                        }),
                ),
            cx,
        ))
    });
}

/// Editar projeto: display name (saved on Salvar or Enter) and icon (applied at once).
pub fn edit_project<V: ShellActions + ShellReads>(shell: &mut V, project: std::path::PathBuf, window: &mut Window, cx: &mut Context<V>) {
    let name = shell.project_name(&project);
    let input = cx.new(|cx| {
        let mut s = gpui::component::input::InputState::new(window, cx);
        s.set_value(name, window, cx);
        s
    });
    let entity = cx.entity();
    let p = Pal::of(cx);
    let i = shell.i18n();
    let (t_title, t_name, t_icon, t_pick, t_auto, t_save, t_cancel) =
        (i.t("proj-edit"), i.t("proj-name"), i.t("proj-icon"), i.t("proj-icon-pick"), i.t("proj-icon-auto"), i.t("proj-save"), i.t("proj-cancel"));
    let save = {
        let (entity, input, project) = (entity.clone(), input.clone(), project.clone());
        move |window: &mut Window, cx: &mut gpui::App| {
            let v = input.read(cx).value().trim().to_string();
            let project = project.clone();
            entity.update(cx, |m, cx| m.rename_project(&project, &v, cx));
            window.close_dialog(cx);
        }
    };
    tracing::info!(project = %project.display(), "edit project");
    open_dialog_with(window, cx, move |d, _, cx| {
        let icon = entity.read(cx).project_icon_file(&project);
        let (e1, e2, p1, p2) = (entity.clone(), entity.clone(), project.clone(), project.clone());
        let (s1, s2) = (save.clone(), save.clone());
        d.bg(p.content)
            .title(t_title.clone())
            .w(z(460.))
            .child(dialog_body(
                v_flex()
                    .gap(z(SP_4))
                    .child(v_flex().gap(z(SP_2)).child(div().text_size(z(SP_3)).text_color(p.muted).child(t_name.clone())).child(Input::new(&input)))
                    .child(
                        v_flex().gap(z(SP_2)).child(div().text_size(z(SP_3)).text_color(p.muted).child(t_icon.clone())).child(
                            h_flex()
                                .gap(z(SP_3))
                                .child(match icon {
                                    Some(f) => gpui::img(f).size(z(SP_6)).rounded(z(SP_2)).into_any_element(),
                                    None => div().size(z(SP_6)).rounded(z(SP_2)).bg(p.fill).into_any_element(),
                                })
                                .child(Button::new("proj-icon-pick").small().label(t_pick.clone()).on_click(move |_, _, cx| e1.update(cx, |m, cx| m.pick_project_icon(p1.clone(), cx))))
                                .child(Button::new("proj-icon-auto").small().ghost().label(t_auto.clone()).on_click(move |_, _, cx| e2.update(cx, |m, cx| m.set_project_icon(&p2, None, cx)))),
                        ),
                    ),
                cx,
            ))
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(z(SP_2))
                    .child(Button::new("proj-cancel").ghost().label(t_cancel.clone()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("proj-save").primary().label(t_save.clone()).on_click(move |_, window, cx| s1(window, cx))),
            )
            .on_ok(move |_, window, cx| {
                s2(window, cx);
                true
            })
    });
}

/// Name a group (card #735): "New group" when `target` is `None`, else rename the group at that position. Saves on Save or Enter; a blank or
/// taken name changes nothing (the layout refuses it).
pub fn group_name<V: ShellActions + ShellReads>(shell: &mut V, target: Option<(usize, String)>, window: &mut Window, cx: &mut Context<V>) {
    use moe_core::sidebar_layout::LayoutOp;
    let input = cx.new(|cx| {
        let mut s = gpui::component::input::InputState::new(window, cx);
        s.set_value(target.as_ref().map_or_else(String::new, |t| t.1.clone()), window, cx);
        s
    });
    let entity = cx.entity();
    let p = Pal::of(cx);
    let i = shell.i18n();
    let title = i.t(if target.is_some() { "grp-rename-title" } else { "grp-new-title" });
    let (t_name, t_save, t_cancel) = (i.t("grp-name"), i.t("grp-save"), i.t("grp-cancel"));
    let save = {
        let input = input.clone();
        move |window: &mut Window, cx: &mut gpui::App| {
            let v = input.read(cx).value().trim().to_string();
            let op = match &target {
                Some((i, _)) => LayoutOp::RenameGroup(*i, v),
                None => LayoutOp::CreateGroup(v),
            };
            entity.update(cx, |m, cx| m.edit_layout(op, cx));
            window.close_dialog(cx);
        }
    };
    open_dialog_with(window, cx, move |d, _, cx| {
        let (s1, s2) = (save.clone(), save.clone());
        d.bg(p.content)
            .title(title.clone())
            .w(z(400.))
            .child(dialog_body(v_flex().gap(z(SP_2)).child(div().text_size(z(SP_3)).text_color(p.muted).child(t_name.clone())).child(Input::new(&input)), cx))
            .footer(
                h_flex()
                    .w_full()
                    .justify_end()
                    .gap(z(SP_2))
                    .child(Button::new("grp-cancel").ghost().label(t_cancel.clone()).on_click(|_, window, cx| window.close_dialog(cx)))
                    .child(Button::new("grp-save").primary().label(t_save.clone()).on_click(move |_, window, cx| s1(window, cx))),
            )
            .on_ok(move |_, window, cx| {
                s2(window, cx);
                true
            })
    });
}
