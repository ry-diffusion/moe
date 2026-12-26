//! The page "Views" (ADR 0197): the list with the last picture of each, and one of them live, to look at and to touch.

use moe_engine::wire::{Input, Size};
use moe_kit::beside as look;
use moe_kit::button::{quiet_icon, small};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::icons;
use moe_kit::{BAR_H, TOUCH_SLOP, Width, width};
use moe_proto::{Command, ViewAct, ViewDriver, ViewInfo};
use rune::{El, Icon, Key, Phase, PointerKind, SurfaceFit, Tx, col, el, row};
use rune_kit::{IconButton, Kit, TextInput};

use super::conversation::{bar_of, framed};
use crate::app::State;
use crate::views as act;

/// The part that has the keyboard.
const SCREEN: &str = "view-screen";

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let bar = (width(k) != Width::Compact).then(|| bar_of(s, k, layer, Vec::new(), Vec::new()));
    let inside = match s.views.info() {
        Some(view) => one(s, k, view),
        None => list(s, k),
    };
    let body = col()
        .key("views-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(if width(k) == Width::Compact {
            0.0
        } else {
            BAR_H
        })
        .child(inside);
    framed(s, k, "views", bar.unwrap_or_else(col), body)
}

fn name(s: &State, view: &ViewInfo) -> String {
    if view.title.is_empty() {
        s.i18n.t("view-untitled")
    } else {
        view.title.clone()
    }
}

/// Of which session it is, and who drives it.
fn about(s: &State, view: &ViewInfo) -> String {
    let session = view.session_id.as_ref();
    let session = session.and_then(|id| s.model.session(id));
    let driver = match view.driver {
        ViewDriver::Agent => Some(s.i18n.t("view-agent")),
        ViewDriver::Person => Some(s.i18n.t("view-person")),
        ViewDriver::Nobody => None,
    };
    let all = [
        session.map(|r| r.title.clone()),
        driver,
        Some(view.url.clone()),
    ];
    all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn list(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let title = look::part(k, i.t("view-title"), None);
    if s.views.list.is_empty() {
        let none = empty(k, "views-none", &icons::LAPTOP, i.t("view-none"), None);
        return col().w_full().child(title).child(none);
    }
    let rows = s.views.list.iter().map(|view| {
        let no = view.view;
        let row_of = ListRow {
            title: name(s, view),
            detail: Some(about(s, view)),
            ..ListRow::default()
        };
        let row_of = list_row(k, "views", &format!("view-{no}"), row_of)
            .on_press(move |s: &mut State| s.views.open = Some(no));
        look::small_view(k, s.views.thumbs.get(&no), row_of)
    });
    let rows = rows.collect();
    let all = col().w_full().child(title).child(look::lines(rows));
    look::scrolls("views-list", all)
}

fn one(s: &State, k: &Kit, view: &ViewInfo) -> El {
    let i = &s.i18n;
    let tool = |key: &str, icon: &'static Icon, name: &str, press: fn(&mut State, &mut Tx)| {
        let name = i.t(name);
        let button = IconButton::new(icon).label(name.clone()).on_press(press);
        quiet_icon(k, key, button).help(name)
    };
    let address = TextInput::new(&s.views.address)
        .label(i.t("web-address"))
        .placeholder(view.url.clone())
        .width(None)
        .plain()
        .on_edit(|s: &mut State| {
            s.views.refused = false;
            &mut s.views.address
        })
        .on_submit(|s: &mut State, _: &mut Tx| {
            match moe_core::web::agent_address(&s.views.address.text) {
                Ok(url) => {
                    s.views.address.text.clear();
                    act::act(s, ViewAct::Go(url));
                }
                // The words stay, to be put right.
                Err(_) => s.views.refused = true,
            }
        });
    let mut bar = vec![
        tool("view-list", &icons::COLUMNS, "view-all", |s, _| {
            s.views.open = None
        }),
        tool("view-back", &icons::CARET_LEFT, "web-back", |s, _| {
            act::act(s, ViewAct::Back)
        }),
        tool(
            "view-forward",
            &icons::CARET_RIGHT,
            "web-forward",
            |s, _| act::act(s, ViewAct::Forward),
        ),
        tool(
            "view-reload",
            &icons::ARROW_CLOCKWISE,
            "web-reload",
            |s, _| act::act(s, ViewAct::Reload),
        ),
        look::typed(k, "view-address".into(), address.build(k)),
    ];
    if view.driver == ViewDriver::Person {
        bar.push(small(k, "view-give", i.t("web-give"), |b| {
            b.on_press(|s: &mut State, _: &mut Tx| act::act(s, ViewAct::Give))
        }));
    }
    let no = view.view;
    bar.push(tool("view-close", &icons::X, "web-close-page", |s, _| {
        if let Some(view) = s.views.open {
            act::send(s, Command::CloseView { view });
        }
    }));
    let surface = s.views.surface.as_ref().filter(|(of, _)| *of == no);
    let picture = match surface {
        Some((_, surface)) => el()
            .w_full()
            .h_full()
            .native_surface(surface, SurfaceFit::Fit),
        None => look::live(
            s.views
                .shown
                .as_ref()
                .filter(|p| p.view == no)
                .map(|p| &p.image),
        ),
    };
    let page = look::framed_page(touched(picture.label(name(s, view))));
    let whole = col().w_full().h_full().min_h(0.0);
    let refused = s.views.refused.then(|| look::hint(k, i.t("view-refused")));
    let whole = whole
        .child(look::bar("view-bar", bar))
        .children(refused)
        .child(page);
    // A phone's keyboard comes up for a field, and for nothing else.
    whole.children((width(k) == Width::Compact).then(|| keyboard(s, k)))
}

/// What a finger or a pointer does over the picture, told in the page's own points.
fn touched(picture: El) -> El {
    fn say(s: &mut State, input: Input) {
        s.views.input(input);
    }
    picture
        .key(SCREEN)
        .focusable(true)
        .on_layout_tx(|s: &mut State, [_, _, width, height], tx| {
            let scale = tx.scale();
            s.views.room = Some(Size {
                width: width as u32,
                height: height as u32,
                scale,
            });
        })
        .on_key(|s: &mut State, e, _| {
            let input = match &e.key {
                _ if e.mods.cmd || e.mods.ctrl => return false,
                Key::Text(words) => Input::Text(words.to_string()),
                Key::Enter => Input::Key("Enter".into()),
                Key::Tab => Input::Key("Tab".into()),
                Key::Escape => Input::Key("Escape".into()),
                Key::Backspace => Input::Key("Backspace".into()),
                Key::Up => Input::Key("ArrowUp".into()),
                Key::Down => Input::Key("ArrowDown".into()),
                Key::Left => Input::Key("ArrowLeft".into()),
                Key::Right => Input::Key("ArrowRight".into()),
                _ => return false,
            };
            say(s, input);
            true
        })
        .on_focus_change(|s: &mut State, there, _: &mut Tx| s.views.focused = there)
        .on_wheel(|s: &mut State, w, _| {
            let (x, y) = s.views.point(w.x, w.y);
            // The wheel says where the content goes; the page, where the view goes.
            say(
                s,
                Input::Wheel {
                    x,
                    y,
                    dx: -w.dx,
                    dy: -w.dy,
                },
            );
            true
        })
        .on_pointer_move_local(|s: &mut State, p, _| {
            if p.pointer_kind() == PointerKind::Mouse {
                let (x, y) = s.views.point(p.x, p.y);
                say(s, Input::Move { x, y });
            }
        })
        .on_long_press(|s: &mut State, p, _| {
            if p.pointer_kind() != PointerKind::Mouse {
                let (x, y) = s.views.point(p.x, p.y);
                say(s, Input::Context { x, y });
            }
        })
        .on_secondary_press(|s: &mut State, p, _| {
            let (x, y) = s.views.point(p.x, p.y);
            say(s, Input::Context { x, y });
        })
        .on_drag(|s: &mut State, d, _| {
            let (x, y) = s.views.point(d.x, d.y);
            if d.pointer_kind() == PointerKind::Mouse {
                return match d.phase {
                    Phase::Down => say(s, Input::Down { x, y }),
                    Phase::Up => say(s, Input::Up { x, y }),
                    Phase::Move => say(s, Input::Move { x, y }),
                };
            }
            // A finger: it scrolls as it goes, and one that stayed is a press. `data_xy` is how far it was.
            match d.phase {
                Phase::Down => (s.views.scrolling, d.data_xy) = (false, [d.dx, d.dy]),
                Phase::Move => {
                    if !s.views.scrolling && d.dx.hypot(d.dy) <= TOUCH_SLOP {
                        return;
                    }
                    let (by_x, by_y) = s.views.point(d.data_xy[0] - d.dx, d.data_xy[1] - d.dy);
                    let (none_x, none_y) = s.views.point(0.0, 0.0);
                    (s.views.scrolling, d.data_xy) = (true, [d.dx, d.dy]);
                    say(
                        s,
                        Input::Wheel {
                            x,
                            y,
                            dx: by_x - none_x,
                            dy: by_y - none_y,
                        },
                    );
                }
                Phase::Up if !s.views.scrolling && !d.cancelled() => {
                    say(s, Input::Down { x, y });
                    say(s, Input::Up { x, y });
                }
                Phase::Up => {}
            }
        })
}

fn keyboard(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let field = TextInput::new(&s.views.keys)
        .label(i.t("view-type"))
        .placeholder(i.t("view-type"))
        .width(None)
        .on_edit(|s: &mut State| &mut s.views.keys)
        .on_submit(|s: &mut State, _: &mut Tx| {
            let words = std::mem::take(&mut s.views.keys.text);
            // With nothing written it is the Enter of the page.
            s.views.input(if words.is_empty() {
                Input::Key("Enter".into())
            } else {
                Input::Text(words)
            });
        });
    let erase = IconButton::new(&icons::CARET_LEFT)
        .label(i.t("view-erase"))
        .on_press(|s: &mut State| s.views.input(Input::Key("Backspace".into())));
    let field = field.build(k).key("view-type").grow(1.0);
    row()
        .w_full()
        .items_center()
        .child(field)
        .child(quiet_icon(k, "view-erase", erase))
}
