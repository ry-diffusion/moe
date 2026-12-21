//! The scenes drawn (card #816): the real moe-ui frame over the web client's shell ([`moe_web_app::WebShell`]), fed by the fictitious
//! daemon ([`crate::fake`]), in an offscreen gpui window ([`moe_ui::snapshot`]). Settings is the desktop's panel (`SettingsView`) in a
//! dialog-sized box over the frame, as ⌘, opens it; the image viewer is the real lightbox over a conversation with pictures.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::component::Root;
use gpui::component::setting::SelectIndex;
use gpui::prelude::*;
use gpui::{AnyView, App, Context, Entity, IntoElement, Render, Window, div, hsla};
use moe_ui::shell::{ShellActions as _, ShellReads as _};
use moe_ui::snapshot::{Frame, Shot, SnapshotError};
use moe_web_app::WebShell;

use crate::fake::{self, FakeDaemon};
use crate::scene::{Screen, Spec, Tab, Theme};

#[derive(Debug, thiserror::Error)]
pub enum RenderError {
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
    #[error("the scene did not come together: {0}")]
    Scene(String),
    #[error("writing {path}: {source}")]
    Write { path: PathBuf, source: std::io::Error },
}

/// The window's root: the frame and, for Settings, the panel over it.
struct Stage {
    shell: Entity<WebShell>,
    panel: Option<AnyView>,
}

impl Render for Stage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = moe_ui::theme::Pal::of(cx);
        let panel = self.panel.clone().map(|v| {
            // The dialog ⌘, opens (crates/moe/src/app/settings.rs): 940x600, rounded, over a dimmed frame.
            div().absolute().top_0().left_0().size_full().flex().items_center().justify_center().bg(hsla(0., 0., 0., 0.35)).child(
                div()
                    .w(moe_ui::theme::z(940.))
                    .h(moe_ui::theme::z(600.) + gpui::px(moe_ui::settings::view::TITLE_H))
                    .rounded(moe_ui::theme::z(moe_ui::scale::RAD_LG))
                    .overflow_hidden()
                    .bg(p.content)
                    .border_1()
                    .border_color(p.line)
                    .child(v),
            )
        });
        div().relative().size_full().child(self.shell.clone()).children(panel)
    }
}

fn frame_of(spec: &Spec) -> Frame {
    Frame {
        width: spec.width,
        height: spec.height,
        scale: spec.scale,
        theme: match spec.theme {
            Theme::Light => moe_ui::snapshot::Theme::Light,
            Theme::Dark => moe_ui::snapshot::Theme::Dark,
        },
    }
}

/// The `tasks` scene: the composer's item with its list, and the run cards of the chat in a column of their own.
struct TasksScene {
    item: Entity<moe_ui::tasks_chip::demo::Demo>,
    cards: Entity<moe_ui::task_card::demo::Demo>,
}

impl Render for TasksScene {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().flex().child(div().flex_none().w(gpui::px(500.)).h_full().child(self.item.clone())).child(div().flex_1().min_w_0().h_full().child(self.cards.clone()))
    }
}

/// The id the shell gave the session with `key`.
fn session_id(shell: &Entity<WebShell>, key: &str, cx: &App) -> Option<u64> {
    shell.read(cx).sessions().by_key(key).map(moe_proto::SessionRead::id)
}

/// Draws `spec` offscreen and returns the picture.
pub fn render(spec: &Spec) -> Result<Shot, RenderError> {
    if spec.screen == Screen::Tasks {
        // The item on its own (the browser shell of the other scenes has no tasks: they are the desktop's), with its fictitious runs.
        // Beside it, the cards of the runs in the chat (card #856).
        return Ok(moe_ui::snapshot::snapshot(frame_of(spec), |_, cx| {
            let item = cx.new(|_| moe_ui::tasks_chip::demo::Demo { lang: moe_i18n::Lang::En });
            let cards = cx.new(|_| moe_ui::task_card::demo::Demo { lang: moe_i18n::Lang::En });
            cx.new(|_| TasksScene { item, cards })
        })?);
    }
    let mut cx = moe_ui::snapshot::context()?;
    let slot: std::rc::Rc<std::cell::RefCell<Option<Entity<WebShell>>>> = std::rc::Rc::default();
    let into = slot.clone();
    let settings_page = match spec.screen {
        Screen::Settings(p) => Some(p),
        _ => None,
    };
    let handle = moe_ui::snapshot::open(&mut cx, frame_of(spec), move |window, cx| {
        let shell = cx.new(|cx| WebShell::new(Box::new(FakeDaemon::default()), window, cx));
        *into.borrow_mut() = Some(shell.clone());
        let panel = settings_page.map(|page| {
            let main = shell.clone();
            let handle = window.window_handle();
            let view = cx.new(|cx| moe_ui::settings::SettingsView::new(main, handle, window, cx));
            let state = view.read(cx).state.clone();
            state.update(cx, |s, cx| s.set_selected_index(SelectIndex { page_ix: page.index(), group_ix: None }, cx));
            AnyView::from(view)
        });
        let stage = cx.new(|_| Stage { shell, panel });
        cx.new(|cx| Root::new(stage, window, cx))
    })?;
    let any = handle.into();
    let shell = slot.borrow().clone().ok_or_else(|| RenderError::Scene("the shell was not built".into()))?;
    // The desktop opens on the Code tab unless the window was on Chat: the sidebar lists the projects (proj-a, Loja, Pessoal) and their sessions.
    cx.update(|cx| shell.update(cx, |s, cx| s.set_main_tab(if spec.tab == Tab::Chat { moe_ui::tab::MainTab::Chat } else { moe_ui::tab::MainTab::Code }, cx)));
    moe_ui::snapshot::settle(&mut cx, any);

    match spec.screen {
        Screen::Chat | Screen::Image => {
            let key = if spec.screen == Screen::Chat { fake::CHAT_KEY } else { fake::IMAGE_KEY };
            let id = cx.update(|cx| session_id(&shell, key, cx)).ok_or_else(|| RenderError::Scene(format!("session {key} not listed")))?;
            cx.update(|cx| shell.update(cx, |s, cx| s.select_session(id, cx)));
            moe_ui::snapshot::settle(&mut cx, any);
            if spec.screen == Screen::Image {
                open_viewer(&mut cx, any, &shell)?;
                moe_ui::snapshot::settle(&mut cx, any);
            }
        }
        Screen::Board => {
            cx.update(|cx| shell.update(cx, |s, cx| s.open_board(PathBuf::from(fake::PROJ_A), cx)));
            moe_ui::snapshot::settle(&mut cx, any);
        }
        Screen::Sidebar | Screen::Settings(_) | Screen::Tasks => {}
    }
    Ok(moe_ui::snapshot::capture(&mut cx, any)?)
}

/// Opens the lightbox on the first picture of the image session, the way a click on its thumbnail does.
fn open_viewer(cx: &mut gpui::HeadlessAppContext, window: gpui::AnyWindowHandle, shell: &Entity<WebShell>) -> Result<(), RenderError> {
    let items = fake::transcript(fake::IMAGE_KEY);
    let i18n = moe_i18n::I18n::new(moe_i18n::Lang::En);
    let pics = std::rc::Rc::new(moe_ui::lightbox::collect(&items, &std::collections::HashMap::<String, moe_ui::present::Presented>::new(), "Image"));
    let first = pics.first().cloned().ok_or_else(|| RenderError::Scene("no picture in the image session".into()))?;
    let tex = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, first.img.bytes.to_vec()));
    let req = moe_ui::lightbox::Request { pics: pics.clone(), img: first.img.clone(), tex, name: first.name.clone(), trigger: "snapshot".into(), labels: moe_ui::lightbox::labels(&i18n) };
    let _ = shell;
    cx.update_window(window, |_, window, cx| moe_ui::lightbox::open(window, cx, req)).map_err(|e| RenderError::Scene(e.to_string()))
}

/// Draws `spec` and writes the PNG to `out` (a file), or to `moe_ui::snapshot::out_dir()` under the spec's name. Returns the path.
pub fn write(spec: &Spec, out: Option<&Path>) -> Result<PathBuf, RenderError> {
    let shot = render(spec)?;
    let png = shot.png()?;
    let path = match out {
        Some(p) => p.to_path_buf(),
        None => moe_ui::snapshot::out_dir().join(format!("{}-{}.png", spec.file_stem(), std::process::id())),
    };
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|source| RenderError::Write { path: dir.to_path_buf(), source })?;
    }
    std::fs::write(&path, png).map_err(|source| RenderError::Write { path: path.clone(), source })?;
    tracing::info!(path = %path.display(), screen = %spec.screen, w = shot.width, h = shot.height, "snapshot written");
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::SettingsPage;

    fn check(spec: Spec) -> Shot {
        let shot = render(&spec).unwrap_or_else(|e| panic!("{}: {e}", spec.screen));
        assert_eq!((shot.width, shot.height), (spec.width * spec.scale, spec.height * spec.scale), "{}", spec.screen);
        assert!(shot.distinct_colors(256) > 32, "{}: text, icons and fills, not a blank frame", spec.screen);
        assert!(shot.drawn_share() > 0.02, "{}: something drawn over the background", spec.screen);
        shot
    }

    /// Done when (card #816): the Settings scene and the chat scene come out as PNGs of the asked size, with pixels on them.
    #[test]
    fn settings_and_chat_scenes_render_to_png_with_fictitious_data() {
        for theme in [Theme::Light, Theme::Dark] {
            for screen in [Screen::Settings(SettingsPage::General), Screen::Chat] {
                let shot = check(Spec { screen, theme, ..Spec::default() });
                let png = shot.png().expect("png");
                assert_eq!(&png[1..4], b"PNG");
            }
        }
    }

    /// The pages differ from each other and from the chat (the page index reaches the panel).
    #[test]
    fn settings_pages_and_screens_are_different_pictures() {
        let small = |screen| Spec { screen, width: 1000, height: 700, ..Spec::default() };
        let a = check(small(Screen::Settings(SettingsPage::General)));
        let b = check(small(Screen::Settings(SettingsPage::Advanced)));
        let c = check(small(Screen::Chat));
        assert_ne!(a.rgba, b.rgba, "two settings pages");
        assert_ne!(a.rgba, c.rgba, "settings over the frame vs the chat");
    }

    #[test]
    fn sidebar_board_and_image_scenes_render() {
        for screen in [Screen::Sidebar, Screen::Board, Screen::Image, Screen::Tasks] {
            check(Spec { screen, width: 1000, height: 700, ..Spec::default() });
        }
    }

    #[test]
    fn write_puts_the_png_in_the_temp_dir_outside_the_repo() {
        let path = write(&Spec { screen: Screen::Sidebar, width: 640, height: 400, ..Spec::default() }, None).expect("written");
        assert!(path.starts_with(std::env::temp_dir()), "{}", path.display());
        assert!(!path.starts_with(env!("CARGO_MANIFEST_DIR")));
        let bytes = std::fs::read(&path).unwrap();
        assert_eq!(&bytes[1..4], b"PNG");
        let _ = std::fs::remove_file(path);
    }
}
