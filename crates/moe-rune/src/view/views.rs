//! The page "Views" (ADR 0197): the list with the last picture of each, and one of them live, to look at and to touch.

use moe_engine::wire::{Input, Size};
use moe_kit::beside as look;
use moe_kit::button::{quiet_icon, small};
use moe_kit::containers::{ListRow, empty, list_row};
use moe_kit::controls::tabs;
use moe_kit::icons;
use moe_kit::nav::tight;
use moe_kit::{BAR_PROJECT_W, TOUCH_SLOP, Width, bar_h, width};
use moe_proto::{Command, SavedView, ViewAct, ViewDriver, ViewInfo, ViewKind, ViewShape};
use rune::{El, Key, Phase, PointerKind, SurfaceFit, Tx, col, el, text};
use rune_kit::{IconButton, Kit, TextInput};

use super::browser::{list as list_of_all, tool};
use super::conversation::{bar_of, framed};
use super::panel::design;
use super::settings::general::engine_files;
use crate::app::State;
use crate::beside::{Answer, Ask};
use crate::browser::{EngineHas, OWN, may_open};
use crate::inside::Doubt;
use crate::model::Event;
use crate::project;
use crate::talk::Picture;
use crate::tree::{ViewId, live_in, project_of};
use crate::views as act;

/// The part that has the keyboard.
const SCREEN: &str = "view-screen";

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> El {
    let live = act::looked_at(s);
    let ends = match (live, &s.views.saved) {
        (Some(view), _) if !view.kind.is_page() && !narrow(k) => app_tools(s, k, view),
        (None, None) if !s.views.fresh && !s.views.results => vec![plus(s, k)],
        _ => Vec::new(),
    };
    let bar = bar_of(s, k, layer, said(s, k, live), ends);
    let inside = match (live, &s.views.saved) {
        (Some(view), _) if view.view >= OWN => super::browser::page(s, k, view),
        (Some(view), _) => one(s, k, view),
        (_, Some(view)) => saved(s, k, view),
        _ if s.views.fresh => fresh(s, k),
        _ if s.views.results => results(s, k),
        _ => list(s, k),
    };
    let body = col()
        .key("views-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(bar_h(k))
        .child(inside);
    framed(s, k, "views", bar, body)
}

fn name(s: &State, view: &ViewInfo) -> String {
    if view.title.is_empty() {
        s.i18n.t("view-untitled")
    } else {
        view.title.clone()
    }
}

/// The project and what is on screen, as over the other pages. What is no page of a site says what it is.
fn said(s: &State, k: &Kit, live: Option<&ViewInfo>) -> Vec<El> {
    let (i, m) = (&s.i18n, &s.model);
    let of = live.and_then(|v| {
        let talk = || v.session_id.as_ref().and_then(|id| m.session(id));
        let theirs = || talk().map(|t| project_of(t, m.grouped()));
        v.project.clone().or_else(theirs)
    });
    let of = of.or_else(|| m.focused().map(String::from));
    let here = match (live, &s.views.saved) {
        (Some(view), _) => {
            let kind = match view.kind {
                ViewKind::Device => Some("view-phone"),
                _ => view.design.is_some().then_some("view-design"),
            };
            let name = name(s, view);
            match kind {
                Some(kind) => i.ta(
                    "view-of-kind",
                    &[("name", name.into()), ("kind", i.t(kind).into())],
                ),
                None => name,
            }
        }
        (_, Some(saved)) => saved.title.clone(),
        _ if s.views.fresh => i.t("view-new"),
        _ if s.views.results => i.t("results-title"),
        _ => i.t("view-title"),
    };
    let words = |s: String, ink| text(s).font(k.ty.ui).color(ink).truncate();
    let of = of.map(|of| {
        [
            words(project::name(s, &of), k.c.text_muted).max_w(BAR_PROJECT_W),
            words("/".into(), k.c.text_faint),
        ]
    });
    let here = words(here, k.c.text_base).shrink();
    of.into_iter().flatten().chain([here]).collect()
}

/// The way to a new tab.
fn plus(s: &State, k: &Kit) -> El {
    let name = s.i18n.t("view-new");
    let look = IconButton::new(&icons::PLUS)
        .label(name.clone())
        .on_press(|s: &mut State, tx: &mut Tx| act::new(s, tx));
    quiet_icon(k, "view-new", look).help(name)
}

fn close(s: &State, k: &Kit) -> El {
    let what = ("view-close", &icons::X, "web-close-page");
    tool(s, k, what, false, |s, _| {
        if let Some(view) = s.views.open {
            act::send(s, Command::CloseView { view });
        }
    })
}

/// The page goes back to the agent it was taken from. One that is of no conversation was taken from nobody.
fn give(s: &State, k: &Kit, view: &ViewInfo) -> Option<El> {
    let taken = view.driver == ViewDriver::Person && view.session_id.is_some();
    taken.then(|| {
        small(k, "view-give", s.i18n.t("web-give"), |b| {
            b.on_press(|s: &mut State, _: &mut Tx| act::act(s, ViewAct::Give))
        })
    })
}

/// The window's bar has room for the name alone.
fn narrow(k: &Kit) -> bool {
    width(k) == Width::Compact || tight(k)
}

/// An app has no address and goes nowhere: what is done to it is at the end of the window's bar, or under it where that is narrow.
fn app_tools(s: &State, k: &Kit, view: &ViewInfo) -> Vec<El> {
    // The arrow of a phone goes to the list already.
    let all = (width(k) != Width::Compact).then(|| list_of_all(s, k));
    let design = view.project.as_deref().zip(view.design.as_deref());
    let saves = design.map(|(of, path)| design::saves(s, k, of, path));
    let saves = saves.into_iter().flatten();
    let ends = give(s, k, view).into_iter().chain(saves).chain(all);
    ends.chain([close(s, k)]).collect()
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
    let url = Some(view.url.clone()).filter(|_| view.kind.is_page());
    let url = url.or(view.design.clone());
    let all = [session.map(|r| r.title.clone()), driver, url];
    all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// One that was saved, with the way to the conversation it was saved in.
fn saved(s: &State, k: &Kit, view: &SavedView) -> El {
    let i = &s.i18n;
    let all = IconButton::new(&icons::COLUMNS)
        .label(i.t("results-all"))
        .on_press(|s: &mut State| s.views.saved = None);
    let all = quiet_icon(k, "view-list", all).help(i.t("results-all"));
    let of = view.session_id.clone();
    let talk = small(k, "view-talk", i.t("view-open-talk"), |b| {
        b.on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Open(of.clone()));
        })
    });
    // A run with no conversation has none to open.
    let talk = Some(talk).filter(|_| s.model.session(&view.session_id).is_some());
    let gone = s.model.focused().map(|of| Doubt::Forget {
        project: of.into(),
        id: view.id,
        title: view.title.clone(),
    });
    let gone = gone.map(|doubt| {
        small(k, "view-remove", i.t("view-remove"), |b| {
            b.on_press(move |s: &mut State| crate::inside::ask(s, doubt.clone()))
        })
    });
    let steps = s.model.saved_steps(view.id);
    let body = match steps.map(|l| (l.shown(), l.error())) {
        Some((Some(steps), _)) => super::talk::saved_view(s, k, view, steps),
        Some((None, Some(_))) => look::hint(k, i.t("view-lost")),
        _ => look::hint(k, i.t("view-reading")),
    };
    let bar = [Some(all), talk, gone].into_iter().flatten().collect();
    let inside = col()
        .w_full()
        .child(look::bar("view-saved-bar", bar))
        .child(look::lines(vec![body]));
    look::scrolls("view-saved-page", inside)
}

/// The tabs that are open now: of the project of the list, or of all of them when it is of all.
fn list(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let m = &s.model;
    let live: Vec<&ViewInfo> = match m.focused() {
        Some(of) => live_in(&m.live_views, m.listed(), m.grouped(), of).collect(),
        None => m.live_views.iter().collect(),
    };
    if live.is_empty() {
        return empty(k, "views-none", &icons::LAPTOP, i.t("view-none"), None);
    }
    let rows = live.into_iter().map(|view| {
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
    look::scrolls("views-list", look::lines(rows.collect()))
}

/// A new tab before it has an address.
fn fresh(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let all = IconButton::new(&icons::COLUMNS)
        .label(i.t("view-all"))
        .on_press(|s: &mut State| s.views.fresh = false);
    let all = quiet_icon(k, "view-list", all).help(i.t("view-all"));
    let hint = if may_open(s) {
        i.t("web-address")
    } else {
        "localhost:3000".into()
    };
    let address = TextInput::new(&s.views.address)
        .label(i.t("web-address"))
        .placeholder(hint)
        .width(None)
        .plain()
        .on_edit(|s: &mut State| {
            s.views.refused = false;
            &mut s.views.address
        })
        .on_submit(|s: &mut State, tx: &mut Tx| act::go_new(s, tx.clock()));
    let address = address.build(k).key("view-new-address");
    let address = look::typed(k, "view-new-box".into(), address);
    let needs = needs(s, k);
    let said = match &s.views.trouble {
        Some(_) if !s.model.local => i.t("view-no-engine"),
        Some(why) => why.clone(),
        None if s.views.refused => i.t("view-refused"),
        None if may_open(s) => i.t("view-new-any"),
        None => i.t("view-new-hint"),
    };
    let shapes = (width(k) != Width::Compact).then(|| shapes(s, k, s.views.phone));
    let bar = [Some(all), Some(address), shapes].into_iter().flatten();
    let bar = look::bar("view-new-bar", bar.collect());
    let under = needs.unwrap_or_else(|| look::hint(k, said));
    let of = s.model.focused().unwrap_or_default();
    let known = s.model.beside.answer(&Ask::DesignFiles(of.into()));
    let some = matches!(known, Some(Answer::DesignFiles(f)) if !f.files.is_empty());
    let designs = some.then(|| design::files(s, k, of));
    let ports = ports(s, k);
    let inside = col().w_full().child(bar).child(under);
    let inside = inside.children(ports).children(designs);
    look::scrolls("view-new-page", inside)
}

/// What the tests and the agents of the project left.
fn results(s: &State, k: &Kit) -> El {
    let (i, m) = (&s.i18n, &s.model);
    let rows = m.saved_views().iter().map(|view| {
        let id = ViewId::Saved(view.id);
        let talk = m.session(&view.session_id).map(|t| t.title.clone());
        let ran = view.ran.then(|| i.t("view-ran"));
        let steps = i.ta("view-steps", &[("n", view.steps.into())]);
        let failed = (view.failed > 0).then(|| i.ta("view-failed", &[("n", view.failed.into())]));
        let about = [failed, ran.or(talk), Some(steps)].into_iter().flatten();
        let row_of = ListRow {
            title: view.title.clone(),
            detail: Some(about.collect::<Vec<_>>().join(" · ")),
            ..ListRow::default()
        };
        let key = format!("view-saved-{}", view.id);
        let first = view.picture.clone();
        let first = first.and_then(|p| s.images.get(&Picture::Content(p)));
        let row_of = list_row(k, "views", &key, row_of)
            .on_press(move |s: &mut State, tx: &mut Tx| act::show(s, tx.clock(), id));
        look::small_view(k, first, row_of)
    });
    look::scrolls("results-list", look::lines(rows.collect()))
}

/// The servers that run on this computer: one press opens each.
fn ports(s: &State, k: &Kit) -> Option<El> {
    let all = &s.model.ports;
    let ports = all.iter().map(|(port, program)| {
        let at = format!("localhost:{port}");
        let name = crate::browser::name_of(*port, program);
        small(k, &format!("web-port-{port}"), name, |b| {
            b.on_press(move |s: &mut State, tx: &mut Tx| {
                s.views.address.replace_text(at.clone());
                act::go_new(s, tx.clock());
            })
        })
    });
    let title = look::part(k, s.i18n.t("web-ports"), None);
    let ports = look::parts(vec![look::buttons(ports.collect())]);
    (!all.is_empty()).then(|| col().w_full().child(title).child(ports))
}

/// What is missing on this computer to draw a page, and the way to get it, where the page would be. `None`: nothing is, or the computer is
/// another one.
fn needs(s: &State, k: &Kit) -> Option<El> {
    let engine = s.browser.engine.as_ref().filter(|_| s.model.local)?;
    let there = matches!(engine.has(), EngineHas::Installed { .. });
    let (said, does) = if !there {
        let (said, does) = engine_files(s, k)?;
        (format!("{} {said}", s.i18n.t("view-needs")), does)
    } else if !engine.on() {
        let on = small(k, "view-engine-on", s.i18n.t("view-engine-on"), |b| {
            b.on_press(|s: &mut State| {
                if let Some(engine) = &s.browser.engine {
                    engine.set_on(true);
                }
            })
        });
        (s.i18n.t("view-engine-off"), Some(on))
    } else {
        return None;
    };
    Some(empty(k, "view-needs", &icons::DOWNLOAD_SIMPLE, said, does))
}

/// As what device a tab is seen.
fn shapes(s: &State, k: &Kit, phone: bool) -> El {
    let labels = ["view-computer", "view-phone"].map(|key| s.i18n.t(key));
    tabs(k, "view-shape", &labels, usize::from(phone), |s, n, _| {
        act::shape(s, n == 1)
    })
}

fn one(s: &State, k: &Kit, view: &ViewInfo) -> El {
    let i = &s.i18n;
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
    let no = view.view;
    let (list, close) = (list_of_all(s, k), close(s, k));
    let back = ("view-back", &icons::CARET_LEFT, "web-back");
    let forward = ("view-forward", &icons::CARET_RIGHT, "web-forward");
    let reload = ("view-reload", &icons::ARROW_CLOCKWISE, "web-reload");
    let mut moves = vec![
        tool(s, k, back, false, |s, _| act::act(s, ViewAct::Back)),
        tool(s, k, forward, false, |s, _| act::act(s, ViewAct::Forward)),
        tool(s, k, reload, false, |s, _| act::act(s, ViewAct::Reload)),
    ];
    let address = look::typed(k, "view-address".into(), address.build(k));
    let give = give(s, k, view);
    let shapes = shapes(s, k, view.shape == ViewShape::Phone);
    let bars = if !view.kind.is_page() {
        let mut all = vec![look::space()];
        all.extend(app_tools(s, k, view));
        let under = narrow(k).then(|| look::bar("view-bar", all));
        under.into_iter().collect()
    // A phone has no room for all of it in one line.
    } else if width(k) == Width::Compact {
        // Its own room is the one of a phone already.
        moves.push(look::space());
        moves.extend(give);
        vec![
            look::bar("view-bar", vec![list, address, close]),
            look::bar("view-moves", moves),
        ]
    } else {
        let mut all = vec![list];
        all.extend(moves);
        all.push(address);
        all.push(shapes);
        all.extend(give);
        all.push(close);
        vec![look::bar("view-bar", all)]
    };
    let surface = s.views.surface.as_ref().filter(|(of, _)| *of == no);
    let picture = match surface {
        Some((_, surface)) => el()
            .w_full()
            .h_full()
            .native_surface(surface, SurfaceFit::Fit),
        None => {
            // Until the first picture of now comes, the last one there was.
            let now = s.views.shown.as_ref().filter(|p| p.view == no);
            let last = now.map(|p| &p.image).or(s.views.thumbs.get(&no));
            let said = match &view.trouble {
                _ if view.blocked => i.t("view-no-engine"),
                Some(why) => i.ta("view-trouble", &[("why", why.as_str().into())]),
                None => i.t("view-waiting"),
            };
            let waits = last.is_none() || view.trouble.is_some();
            look::live(last).children(waits.then(|| look::hint(k, said)))
        }
    };
    let needs = view.blocked.then(|| needs(s, k)).flatten();
    let types = width(k) == Width::Compact && needs.is_none();
    let page = match needs {
        Some(needs) => needs,
        None => look::framed_page(touched(picture.label(name(s, view)))),
    };
    let whole = col().w_full().h_full().min_h(0.0);
    let refused = s.views.refused.then(|| look::hint(k, i.t("view-refused")));
    let whole = whole.children(bars).children(refused).child(page);
    // A phone's keyboard comes up for a field, and for nothing else.
    whole.children(types.then(|| keyboard(s, k)))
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
    look::bar("view-keys", vec![field, quiet_icon(k, "view-erase", erase)])
}
