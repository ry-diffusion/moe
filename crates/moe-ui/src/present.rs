//! Files the agent presents (card #699, ADR 0098): pictures right under the text through the one `image_block`/`image_strip` (and the large
//! view they already open), every other file as a card with an icon, the name, the type and size, and Open and Download. "Download all"
//! shows from two files.
//!
//! The block only draws and reports a press as a [`PresentAct`]; the screen passes a handler that calls [`crate::shell::ShellActions`]
//! (`present_open`, `present_download`), so no file is opened, read or copied from here and the path rule stays in one place (the shell,
//! through `moe_core::present`). What the shell found out about each path is in [`Ui::presented`]. A client that does not hold the files
//! (a remote one: `local` false) draws no picture, because nothing may read a path on its side, and the buttons are disabled with a note unless it can fetch
//! the file by blob (`fetch`, card #727): then Open and Download work and a picture is a card.

use std::rc::Rc;

use gpui::component::button::Button;
use gpui::component::{h_flex, v_flex, Disableable as _, Icon, Sizable as _};
use gpui::{div, prelude::*, AnyElement, App, Window};
use moe_core::{ph, FileRef, Img};
use moe_i18n::I18n;

use crate::file_chip::file_icon;
use crate::kit::{eid, icon};
use crate::theme::{z, Pal};
use crate::theme::{RAD_MD, RAD_SM, SP_1, SP_2, SP_3, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// What the shell found out about a presented path (read once, off the UI thread).
#[derive(Clone, Debug)]
pub enum Presented {
    /// Being read.
    Loading,
    /// A picture the chat can draw, already read.
    Image(Img),
    /// There, and drawn as a card.
    File,
    /// Gone, or no longer inside the session's folder.
    Missing,
}

/// What a press on the block asks for. The screen turns it into a shell action.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PresentAct {
    /// Open this path with the system's default app.
    Open(String),
    /// Save a copy of these paths (one: asks where; several: into the Downloads folder).
    Download(Vec<String>),
}

/// The handler a block calls on a press.
pub type OnPresent = Rc<dyn Fn(&PresentAct, &mut Window, &mut App)>;

impl Ui {
    /// The paths of `files` the shell has not looked at yet (a picture or a card needs one read of the disk to know if it is still there).
    pub fn unprobed(&self, files: &[FileRef]) -> Vec<String> {
        files.iter().filter(|f| !self.presented.contains_key(&f.path)).map(|f| f.path.clone()).collect()
    }

    /// The conversation item for presented files. `col` is the column's width, `local` whether this client holds the files, `fetch` whether it can get them from the host by blob (card #727, ADR 0102).
    pub fn presented_files(&self, i: &I18n, key: u64, caption: &str, files: &[FileRef], col: f32, local: bool, fetch: bool, on: OnPresent, p: &Pal) -> AnyElement {
        // Pictures first (as one image or one strip), in the order the agent gave them; a picture that could not be read is a card like the rest.
        let mut pics: Vec<Img> = vec![];
        let mut loading = 0;
        let mut cards: Vec<(usize, &FileRef)> = vec![];
        for (n, f) in files.iter().enumerate() {
            match (moe_core::present::is_image(&f.name), self.presented.get(&f.path)) {
                (true, Some(Presented::Image(im))) if local => pics.push(im.clone()),
                (true, Some(Presented::Loading) | None) if local => loading += 1,
                _ => cards.push((n, f)),
            }
        }
        let mut col_el = v_flex().id(eid("present", key)).debug_selector(|| "present-files".to_string()).w_full().min_w_0().gap(z(SP_2));
        if !pics.is_empty() {
            col_el = col_el.child(self.image_strip(i, &pics, col, (!caption.is_empty() && cards.is_empty()).then_some(caption), p));
        } else if loading > 0 && cards.is_empty() {
            col_el = col_el.child(div().debug_selector(|| "present-loading".to_string()).text_size(z(TXT_SM)).text_color(p.muted).child(i.t("present-loading")));
        }
        if !cards.is_empty() {
            if !caption.is_empty() {
                col_el = col_el.child(div().debug_selector(|| "present-caption".to_string()).text_size(z(TXT_SM)).text_color(p.muted).child(caption.to_string()));
            }
            for (n, f) in &cards {
                col_el = col_el.child(self.file_card(i, key * 32 + *n as u64, f, local || fetch, on.clone(), p));
            }
        }
        let live: Vec<String> = files.iter().filter(|f| !matches!(self.presented.get(&f.path), Some(Presented::Missing))).map(|f| f.path.clone()).collect();
        if files.len() >= 2 {
            let on = on.clone();
            col_el = col_el.child(
                h_flex().child(
                    div().debug_selector(|| "download-all".to_string()).child(
                        Button::new(eid("present-all", key))
                            .outline()
                            .small()
                            .icon(Icon::empty().path(ph!("download-simple")))
                            .label(i.t("present-download-all"))
                            .disabled(!(local || fetch) || live.is_empty())
                            .on_click(move |_, window, cx| on(&PresentAct::Download(live.clone()), window, cx)),
                    ),
                ),
            );
        }
        if !local && !fetch {
            col_el = col_el.child(div().debug_selector(|| "present-remote".to_string()).text_size(z(TXT_SM)).text_color(p.muted).child(i.t("present-remote")));
        }
        col_el.into_any_element()
    }

    /// One file as a card: icon, name, type and size (or "not found"), Open and Download.
    fn file_card(&self, i: &I18n, id: u64, f: &FileRef, local: bool, on: OnPresent, p: &Pal) -> AnyElement {
        let missing = matches!(self.presented.get(&f.path), Some(Presented::Missing));
        let detail = if missing { i.t("present-missing") } else { format!("{} · {}", moe_core::present::type_label(&f.name), moe_core::text::fmt_bytes(f.size)) };
        let (open_path, dl_path, open_on, dl_on) = (f.path.clone(), f.path.clone(), on.clone(), on);
        h_flex()
            .id(eid("present-card", id))
            .debug_selector(|| "file-card".to_string())
            .w_full()
            .max_w(z(440.))
            .items_center()
            .gap(z(SP_3))
            .px(z(SP_3))
            .py(z(SP_2))
            .rounded(z(RAD_MD))
            .border_1()
            .border_color(if missing { p.amber.opacity(0.5) } else { p.line })
            .bg(p.card)
            .child(
                div()
                    .size(z(36.))
                    .flex_none()
                    .rounded(z(RAD_SM))
                    .bg(p.fill)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(if missing { ph!("warning-circle") } else { file_icon(f) }, 18., if missing { p.amber } else { p.subtle })),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap(z(SP_1 / 2.))
                    .child(div().text_size(z(TXT_MD)).text_color(if missing { p.muted } else { p.text }).truncate().child(f.name.clone()))
                    .child(div().debug_selector(|| "file-detail".to_string()).text_size(z(TXT_SM)).text_color(if missing { p.amber } else { p.subtle }).truncate().child(detail)),
            )
            .when(!missing, |d| {
                d.child(
                    h_flex()
                        .flex_none()
                        .gap(z(SP_2))
                        .child(
                            div().debug_selector(|| "file-open".to_string()).child(
                                Button::new(eid("present-open", id))
                                    .outline()
                                    .small()
                                    .label(i.t("present-open"))
                                    .disabled(!local)
                                    .on_click(move |_, window, cx| open_on(&PresentAct::Open(open_path.clone()), window, cx)),
                            ),
                        )
                        .child(
                            div().debug_selector(|| "file-download".to_string()).child(
                                Button::new(eid("present-dl", id))
                                    .small()
                                    .icon(Icon::empty().path(ph!("download-simple")))
                                    .label(i.t("present-download"))
                                    .disabled(!local)
                                    .on_click(move |_, window, cx| dl_on(&PresentAct::Download(vec![dl_path.clone()]), window, cx)),
                            ),
                        ),
                )
            })
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{px, size, Context, Render, TestAppContext};

    use super::*;

    /// A PNG header declaring `w`x`h` (enough for `imagesize`; the pixels never decode).
    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut b = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R'];
        b.extend(w.to_be_bytes());
        b.extend(h.to_be_bytes());
        b.extend([8, 6, 0, 0, 0, 0, 0, 0, 0]);
        b
    }

    fn file(name: &str, size: u64) -> FileRef {
        FileRef { path: format!("/work/out/{name}"), name: name.into(), size, kind: moe_core::FileKind::File, unreachable: false }
    }

    thread_local! {
        static PRESSED: RefCell<Vec<PresentAct>> = const { RefCell::new(vec![]) };
    }

    struct Host {
        ui: Ui,
        caption: String,
        files: Vec<FileRef>,
        local: bool,
        fetch: bool,
    }

    impl Render for Host {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let p = Pal::of(cx);
            let on: OnPresent = Rc::new(|act, _, _| PRESSED.with(|r| r.borrow_mut().push(act.clone())));
            div().w(z(700.)).child(self.ui.presented_files(&I18n::new(moe_i18n::Lang::En), 7, &self.caption, &self.files, 700., self.local, self.fetch, on, &p))
        }
    }

    /// Paints `files` (with what the shell found in `found`) in the light and the dark theme; calls `check` with each mode's context.
    fn paint(cx: &mut TestAppContext, caption: &str, files: Vec<FileRef>, found: Vec<(String, Presented)>, local: bool, check: impl Fn(&str, &mut gpui::VisualTestContext)) {
        cx.update(|cx| {
            gpui::component::init(cx);
            crate::motion::Motion::set_reduce(cx, true);
        });
        let caption = caption.to_string();
        let (_, vcx) = cx.add_window_view(move |_, _| {
            let mut ui = Ui::default();
            for (path, what) in found {
                if let Presented::Image(im) = &what {
                    ui.texture(im);
                }
                ui.presented.insert(path, what);
            }
            Host { ui, caption, files, local, fetch: false }
        });
        vcx.simulate_resize(size(px(1000.), px(800.)));
        for mode in ["light", "dark"] {
            vcx.update(|w, cx| crate::theme::apply_theme_with(Some(mode), Some(w), cx));
            vcx.run_until_parked();
            vcx.update(|w, cx| w.draw(cx).clear(cx));
            check(mode, vcx);
        }
    }

    fn has(vcx: &mut gpui::VisualTestContext, sel: &'static str) -> bool {
        vcx.debug_bounds(sel).is_some()
    }

    /// One picture: drawn under the text as the plain image block, no card, no "Download all".
    #[gpui::test]
    fn one_image_is_an_image_block_and_no_card(cx: &mut TestAppContext) {
        let f = file("preview.png", 900);
        let found = vec![(f.path.clone(), Presented::Image(Img::new("image/png", png(1200, 600))))];
        paint(cx, "", vec![f], found, true, |mode, vcx| {
            assert!(has(vcx, "image-block"), "{mode}: the picture is drawn");
            assert!(!has(vcx, "file-card") && !has(vcx, "download-all"), "{mode}: nothing else");
        });
    }

    /// A picture and a file, as in the reference: the picture, a card for the file with its type and size, and "Download all".
    #[gpui::test]
    fn an_image_and_a_file_are_a_picture_and_a_card(cx: &mut TestAppContext) {
        let (a, b) = (file("preview.png", 900), file("model.3mf", 4300));
        let found = vec![(a.path.clone(), Presented::Image(Img::new("image/png", png(1200, 600)))), (b.path.clone(), Presented::File)];
        paint(cx, "The result", vec![a, b], found, true, |mode, vcx| {
            assert!(has(vcx, "image-block"), "{mode}: picture");
            assert!(has(vcx, "file-card") && has(vcx, "file-open") && has(vcx, "file-download"), "{mode}: card with Open and Download");
            assert!(has(vcx, "download-all"), "{mode}: two files get Download all");
            assert!(has(vcx, "present-caption"), "{mode}: the caption sits over the cards");
        });
    }

    /// Three files: three cards and "Download all"; a single file has none.
    #[gpui::test]
    fn three_files_have_download_all_and_one_does_not(cx: &mut TestAppContext) {
        let fs: Vec<FileRef> = ["a.pdf", "b.xlsx", "c.3mf"].iter().map(|n| file(n, 2048)).collect();
        let found = fs.iter().map(|f| (f.path.clone(), Presented::File)).collect();
        paint(cx, "", fs, found, true, |mode, vcx| {
            assert!(has(vcx, "file-card") && has(vcx, "download-all"), "{mode}");
            assert!(!has(vcx, "image-block"), "{mode}: no picture");
        });
        let one = file("a.pdf", 10);
        paint(cx, "", vec![one.clone()], vec![(one.path, Presented::File)], true, |mode, vcx| {
            assert!(has(vcx, "file-card") && !has(vcx, "download-all"), "{mode}");
        });
    }

    /// A file that is gone is a card that says so, with no Open and no Download; a picture that is gone is the same card.
    #[gpui::test]
    fn a_missing_file_says_so_and_has_no_buttons(cx: &mut TestAppContext) {
        let (a, b) = (file("gone.3mf", 10), file("gone.png", 10));
        let found = vec![(a.path.clone(), Presented::Missing), (b.path.clone(), Presented::Missing)];
        paint(cx, "", vec![a, b], found, true, |mode, vcx| {
            assert!(has(vcx, "file-card") && has(vcx, "file-detail"), "{mode}");
            assert!(!has(vcx, "file-open") && !has(vcx, "file-download") && !has(vcx, "image-block"), "{mode}: nothing to press");
        });
    }

    /// A picture still being read shows a short "Loading…", not an empty gap.
    #[gpui::test]
    fn a_picture_being_read_says_loading(cx: &mut TestAppContext) {
        let f = file("preview.png", 900);
        paint(cx, "", vec![f.clone()], vec![(f.path, Presented::Loading)], true, |mode, vcx| {
            assert!(has(vcx, "present-loading") && !has(vcx, "file-card"), "{mode}");
        });
    }

    /// A remote client draws a picture as a card (it may not read the file), the buttons disabled, and says why.
    #[gpui::test]
    fn a_remote_client_has_disabled_buttons_and_a_note(cx: &mut TestAppContext) {
        PRESSED.with(|r| r.borrow_mut().clear());
        let (a, b) = (file("preview.png", 900), file("model.3mf", 4300));
        let found = vec![(a.path.clone(), Presented::File), (b.path.clone(), Presented::File)];
        paint(cx, "", vec![a, b], found, false, |mode, vcx| {
            assert!(has(vcx, "present-remote") && has(vcx, "file-card") && !has(vcx, "image-block"), "{mode}");
            for sel in ["file-open", "file-download", "download-all"] {
                let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{mode}: {sel}"));
                vcx.simulate_click(b.center(), gpui::Modifiers::default());
            }
        });
        assert!(PRESSED.with(|r| r.borrow().is_empty()), "a disabled button reports nothing");
    }

    /// Open and Download report the file's own path; Download all reports every file that is still there.
    #[gpui::test]
    fn the_buttons_report_the_right_paths(cx: &mut TestAppContext) {
        PRESSED.with(|r| r.borrow_mut().clear());
        let (a, b) = (file("model.3mf", 4300), file("gone.pdf", 10));
        let (pa, pb) = (a.path.clone(), b.path.clone());
        let found = vec![(pa.clone(), Presented::File), (pb.clone(), Presented::Missing)];
        paint(cx, "", vec![a, b], found, true, |mode, vcx| {
            if mode == "dark" {
                return;
            }
            for sel in ["file-open", "file-download", "download-all"] {
                let b = vcx.debug_bounds(sel).unwrap_or_else(|| panic!("{sel}"));
                vcx.simulate_click(b.center(), gpui::Modifiers::default());
            }
        });
        let got = PRESSED.with(|r| r.borrow().clone());
        assert_eq!(got, [PresentAct::Open(pa.clone()), PresentAct::Download(vec![pa.clone()]), PresentAct::Download(vec![pa])]);
    }

    #[test]
    fn unprobed_lists_only_the_paths_nobody_looked_at() {
        let mut ui = Ui::default();
        let (a, b) = (file("a.png", 1), file("b.pdf", 1));
        assert_eq!(ui.unprobed(&[a.clone(), b.clone()]), [a.path.clone(), b.path.clone()]);
        ui.presented.insert(a.path.clone(), Presented::Loading);
        assert_eq!(ui.unprobed(&[a, b.clone()]), [b.path]);
    }
}
