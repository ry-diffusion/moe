//! The gallery without a window: every part is there in every state, in both themes, and moves as the plan says.

use std::path::Path;
use std::process::Command;

use moe_kit::gallery::{Gallery, Overlay, Page, STATES, app};
use moe_kit::motion::{Feel, Moves};
use moe_kit::values::{IC_MD, LINE, RAD_SM, ROW_LIST, SP_3};
use rune::{ElementInfo, Env, Runtime};

const FRAME: f64 = 1.0 / 60.0;
const THEMES: [&str; 2] = ["light", "dark"];
/// Tall enough for nothing to be left out by scrolling.
const WHOLE: (f32, f32) = (1600.0, 3500.0);

fn window(g: Gallery) -> Runtime<Gallery> {
    let mut rt = app(g).headless_runtime(WHOLE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt
}

fn run(rt: &mut Runtime<Gallery>, secs: f64) {
    for _ in 0..(secs / FRAME).ceil() as usize {
        rt.frame(FRAME);
    }
}

fn find(rt: &Runtime<Gallery>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .iter()
        .find(|e| e.key.as_deref() == Some(key))
        .cloned()
}

fn get(rt: &Runtime<Gallery>, key: &str) -> ElementInfo {
    find(rt, key).unwrap_or_else(|| {
        let keys: Vec<_> = rt.elements().iter().filter_map(|e| e.key.clone()).collect();
        panic!("no {key} in {keys:?}")
    })
}

#[test]
fn every_part_is_there_in_every_state_in_both_themes() {
    let mut rt = window(Gallery::default());
    run(&mut rt, 1.0);
    for theme in THEMES {
        for part in [
            "button",
            "primary",
            "danger",
            "ghost",
            "icon-button",
            "switch-off",
            "switch-on",
            "tabs",
            "field",
            "row",
        ] {
            for (state, _) in STATES {
                get(&rt, &format!("{theme}-{part}-{state}"));
            }
        }
        for part in [
            "tabs",
            "field-placeholder",
            "field-error",
            "tag-neutral",
            "tag-accent",
            "tag-success",
            "tag-warning",
            "tag-danger",
            "icons",
            "floating",
            "card",
            "header",
            "empty",
            "failure",
            "tree",
            "tree-7",
            "icon-tabs",
            "progress-done",
        ] {
            get(&rt, &format!("{theme}-{part}"));
        }
        // The last part is whole in the window, so the image of this size has them all.
        let last = get(&rt, &format!("{theme}-progress-done"));
        assert!(last.rect[1] + last.rect[3] <= WHOLE.1, "{:?}", last.rect);
        assert_eq!(last.visible, last.rect, "{theme}");
    }
    assert!(rt.duplicate_keys().is_empty(), "{:?}", rt.duplicate_keys());
    let rt = window(Gallery {
        page: Page::Moving,
        ..Gallery::default()
    });
    for theme in THEMES {
        for part in ["loader", "skeleton", "progress", "progress-unknown"] {
            get(&rt, &format!("{theme}-{part}"));
        }
    }
    assert!(rt.duplicate_keys().is_empty(), "{:?}", rt.duplicate_keys());
}

#[test]
fn a_tab_looks_different_in_each_state() {
    let mut rt = window(Gallery::default());
    run(&mut rt, 1.0);
    for theme in THEMES {
        // The tab that is not picked: the picked one already has the mark under it.
        let tab = |state: &str| {
            let place = format!("{theme}-tabs-{state}/");
            rt.elements()
                .iter()
                .find(|e| {
                    e.key.as_deref() == Some("segment1") && e.path.to_string().contains(&place)
                })
                .cloned()
                .unwrap_or_else(|| panic!("no tab in {place}"))
        };
        let (rest, hover, pressed) = (tab("rest"), tab("hover"), tab("pressed"));
        assert_ne!(rest.fill, hover.fill, "{theme}");
        assert_ne!(hover.fill, pressed.fill, "{theme}");
        assert!(tab("disabled").disabled && !rest.disabled, "{theme}");
    }
}

#[test]
fn a_still_gallery_asks_for_no_frame() {
    let overlays = [
        Overlay::Menu,
        Overlay::Dialog,
        Overlay::Tooltip,
        Overlay::Notice,
    ];
    for open in overlays.map(|o| Some((o, false))).into_iter().chain([None]) {
        let mut rt = window(Gallery {
            open,
            ..Gallery::default()
        });
        run(&mut rt, 3.0);
        let asked = (0..600)
            .filter(|_| {
                let asked = rt.animating() || rt.wake_deadline().is_some();
                rt.frame(FRAME) || asked
            })
            .count();
        assert_eq!(asked, 0, "{open:?}");
    }
}

/// The program itself, in a window of the usual size: what a scene opens is in its image. `parts-whole` is the page of parts from top to bottom.
#[test]
#[cfg_attr(
    not(debug_assertions),
    ignore = "a release build has the headless flags only with the feature `rune/tooling`"
)]
fn every_scene_shows_something_of_its_own() {
    let mut seen: Vec<(&str, Vec<u8>)> = Vec::new();
    let whole = format!("{}x{}", WHOLE.0, WHOLE.1);
    for scene in [
        "parts-whole",
        "parts",
        "moving",
        "moving-reduced",
        "menu",
        "menu-dark",
        "dialog",
        "dialog-dark",
        "tooltip",
        "tooltip-dark",
        "notice",
        "notice-dark",
    ] {
        let png = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("kit-{scene}.png"));
        let (name, size) = match scene.strip_suffix("-whole") {
            Some(name) => (name, &["--size", &whole][..]),
            None => (scene, &[][..]),
        };
        let done = Command::new(env!("CARGO_BIN_EXE_moe-kit-gallery"))
            .args(["--scene", name, "--at", "3"])
            .args(size)
            .arg("--snap")
            .arg(&png)
            .output()
            .unwrap();
        assert!(
            done.status.success(),
            "{scene}: {}",
            String::from_utf8_lossy(&done.stderr)
        );
        let image = std::fs::read(&png).unwrap();
        for (other, before) in &seen {
            assert_ne!(&image, before, "{scene} looks like {other}");
        }
        seen.push((scene, image));
    }
}

#[test]
fn what_waits_moves_and_with_reduce_motion_is_still() {
    let moving = |reduced| {
        let mut rt = window(Gallery {
            page: Page::Moving,
            moves: Moves {
                reduced,
                ..Moves::default()
            },
            ..Gallery::default()
        });
        run(&mut rt, 3.0);
        rt.animating() || rt.wake_deadline().is_some()
    };
    assert!(moving(false), "nothing moves");
    assert!(!moving(true), "something still moves");
}

#[test]
fn every_overlay_opens_grows_and_closes_in_both_themes() {
    for (dark, theme) in THEMES.into_iter().enumerate() {
        for (what, part, surface) in [
            (Overlay::Menu, "menu", "menu-menu"),
            (Overlay::Dialog, "dialog", "dialog"),
            (Overlay::Tooltip, "tooltip", "tooltip"),
            (Overlay::Notice, "notice", "notice"),
        ] {
            let mut rt = window(Gallery::default());
            run(&mut rt, 1.0);
            let before = rt.elements().len();
            let opener = format!("{theme}-{part}-open");
            rt.click(&opener);
            assert_eq!(rt.state.open, Some((what, dark == 1)), "{opener}");
            // The surface is keyed after the part, with whatever `rune-kit` adds to it.
            let wanted = format!("{theme}-{surface}");
            let mut seen = Vec::new();
            for _ in 0..60 {
                rt.frame(FRAME);
                if let Some(e) = rt.elements().iter().find(|e| {
                    e.key.as_deref().is_some_and(|k| {
                        k.starts_with(&wanted)
                            && !k.ends_with("-open")
                            && !k.contains("trigger")
                            && !k.contains("scrim")
                            && !k.contains("layer")
                    })
                }) {
                    seen.push((e.scale, e.opacity));
                }
            }
            assert!(rt.elements().len() > before, "{theme} {part} did not open");
            assert!(
                seen.first().is_some_and(|s| s.1 < 0.999)
                    && seen.last().is_some_and(|s| (s.1 - 1.0).abs() < 0.01),
                "{theme} {part} has no entrance: {seen:?}"
            );
            if what != Overlay::Notice {
                assert!(seen[0].0 < 0.999, "{theme} {part} does not grow: {seen:?}");
            }
            rt.state.open = None;
            rt.click(&format!("{theme}-switch"));
            run(&mut rt, 1.0);
            assert_eq!(rt.elements().len(), before, "{theme} {part} stayed");
        }
    }
}

#[test]
fn the_dialog_goes_back_to_the_point_it_came_from_and_its_x_ends_with_the_footers_button() {
    let mut rt = window(Gallery::default());
    run(&mut rt, 1.0);
    let press = |rt: &mut Runtime<Gallery>, key: &str| {
        let [x, y, w, h] = get(rt, key).rect;
        let at = [x + w / 2.0, y + h / 2.0];
        rt.pointer_move(at[0], at[1]);
        rt.frame(FRAME);
        rt.pointer_down(at[0], at[1]);
        rt.pointer_up(at[0], at[1]);
        at
    };
    // Where a panel that is still growing or shrinking grows from: the point its scale leaves in place.
    let origin = |rt: &Runtime<Gallery>, rest: [f32; 4]| {
        let e = rt
            .elements()
            .iter()
            .find(|e| e.key.as_deref() == Some("light-dialog-dialog"))
            .cloned()?;
        (e.scale < 0.95).then(|| [0, 1].map(|i| (e.rect[i] - e.scale * rest[i]) / (1.0 - e.scale)))
    };
    let from = press(&mut rt, "light-dialog-open");
    run(&mut rt, 2.0);
    let rest = get(&rt, "light-dialog-dialog").rect;
    let end = |e: ElementInfo| e.rect[0] + e.rect[2];
    let inside = |key: &str| {
        rt.elements()
            .iter()
            .filter(|e| e.path.to_string().contains("light-dialog-dialog/"))
            .find(|e| e.key.as_deref() == Some(key))
            .cloned()
            .unwrap_or_else(|| panic!("no {key} in the dialog"))
    };
    let close = inside("close");
    let glyph = end(close.clone()) - (close.rect[2] - IC_MD) / 2.0;
    assert!((glyph - end(get(&rt, "light-dialog-done"))).abs() < 0.6);

    press(&mut rt, "light-dialog-done");
    let mut seen = Vec::new();
    for _ in 0..60 {
        rt.frame(FRAME);
        seen.extend(origin(&rt, rest));
    }
    assert!(!seen.is_empty(), "it left without moving");
    for [x, y] in seen {
        assert!(
            (x - from[0]).abs() < 3.0 && (y - from[1]).abs() < 3.0,
            "to {x} {y}, not {from:?}"
        );
    }
    assert!(find(&rt, "light-dialog-dialog").is_none(), "it stayed");
}

/// The left edge and the width of the mark under the picked tab, frame by frame, after picking the last one.
fn sliding(moves: Moves) -> Vec<[f32; 4]> {
    let mut rt = window(Gallery {
        moves,
        ..Gallery::default()
    });
    run(&mut rt, 1.0);
    let mark = |rt: &Runtime<Gallery>| {
        rt.elements()
            .iter()
            .find(|e| {
                e.key.as_deref() == Some("indicator") && e.path.to_string().contains("light-tabs/")
            })
            .expect("no mark")
            .rect
    };
    let mut seen = vec![mark(&rt)];
    let [x, y, w, h] = get(&rt, "light-tabs").rect;
    rt.pointer_move(x + w - 20.0, y + h / 2.0);
    rt.pointer_down(x + w - 20.0, y + h / 2.0);
    rt.pointer_up(x + w - 20.0, y + h / 2.0);
    for _ in 0..90 {
        rt.frame(FRAME);
        seen.push(mark(&rt));
    }
    assert_eq!(rt.state.tab, 2);
    seen
}

#[test]
fn the_tabs_mark_slides_past_and_back_and_discreet_does_not_pass() {
    let lively = sliding(Moves::default());
    let (from, to) = (lively[0], lively[90]);
    assert!(
        to[0] > from[0] + 20.0 && to[2] > from[2] + 5.0,
        "{lively:?}"
    );
    assert!(
        lively
            .iter()
            .any(|r| r[0] > from[0] + 5.0 && r[0] < to[0] - 5.0),
        "it jumped: {lively:?}"
    );
    assert!(
        lively.iter().any(|r| r[0] > to[0] + 1.0),
        "no bounce: {lively:?}"
    );
    let discreet = sliding(Moves {
        feel: Feel::Discreet,
        reduced: false,
    });
    assert!(
        discreet.iter().all(|r| r[0] <= to[0] + 0.6),
        "it bounced: {discreet:?}"
    );
}

#[test]
fn a_press_leaves_a_ripple_where_it_was_and_none_with_reduce_motion() {
    for reduced in [false, true] {
        let mut rt = window(Gallery {
            moves: Moves {
                reduced,
                ..Moves::default()
            },
            ..Gallery::default()
        });
        run(&mut rt, 1.0);
        let [x, y, _, h] = get(&rt, "light-button-rest").rect;
        let at = (x + 10.0, y + h / 2.0);
        rt.pointer_move(at.0, at.1);
        rt.frame(FRAME);
        rt.pointer_down(at.0, at.1);
        rt.frame(FRAME);
        let wave = rt
            .elements()
            .iter()
            .find(|e| e.key.as_deref().is_some_and(|k| k.starts_with("wave-")))
            .cloned();
        rt.pointer_up(at.0, at.1);
        assert_eq!(
            wave.is_some(),
            !reduced,
            "reduced {reduced}: {:?}",
            get(&rt, "light-button-rest")
        );
        if let Some(wave) = wave {
            let [wx, _, ww, _] = wave.rect;
            assert!((wx + ww / 2.0 - at.0).abs() < 2.0, "{:?} {at:?}", wave.rect);
        }
        run(&mut rt, 2.0);
        assert!(!rt.animating(), "the ripple never ends");
        assert!((get(&rt, "light-button-rest").radius - ROW_LIST / 2.0).abs() < 0.1);
    }
}

#[test]
fn the_wave_is_cut_by_the_round_corners_of_its_track() {
    let mut rt = window(Gallery {
        page: Page::Moving,
        ..Gallery::default()
    });
    run(&mut rt, 1.0);
    let [x, y, w, h] = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("window"))
        .unwrap()
        .rect;
    // What is painted inside the bar, with the radius of the clip that cuts it (`Instance::fade`, the last word).
    let radii: Vec<f32> = rt
        .instances
        .iter()
        .filter(|i| {
            let [x0, y0, x1, y1] = i.clip;
            (x0 - x).abs() < 1.0
                && (y0 - y).abs() < 1.0
                && (x1 - x - w).abs() < 1.0
                && (y1 - y - h).abs() < 1.0
        })
        .map(|i| f32::from_bits(i.fade[3]).abs())
        .collect();
    assert!(!radii.is_empty(), "no wave");
    assert!(
        radii.iter().all(|r| (r - SP_3 / 2.0).abs() < 0.5),
        "{radii:?}"
    );
}

#[test]
fn an_error_shakes_once_and_a_finished_bar_is_straight() {
    let mut rt = window(Gallery {
        page: Page::Moving,
        value: 0.8,
        ..Gallery::default()
    });
    run(&mut rt, 0.5);
    let waves = |rt: &Runtime<Gallery>| {
        rt.elements()
            .iter()
            .filter(|e| e.key.as_deref() == Some("wave"))
            .count()
    };
    assert_eq!(waves(&rt), 4);
    rt.click("light-more");
    run(&mut rt, 1.0);
    assert_eq!(waves(&rt), 2, "the known bars still wave");

    let mut rt = window(Gallery::default());
    run(&mut rt, 1.0);
    rt.click("light-failure-retry");
    rt.frame(FRAME);
    assert!(rt.state.wrong && rt.animating(), "no shake");
    run(&mut rt, 2.0);
    assert!(!rt.animating(), "it never stops shaking");
}

/// A filled button as it is drawn, frame by frame: (width, corner radius) in points. It is held for half a second and let go.
/// `ElementInfo::scale` leaves the press out, so this reads the shapes sent to the painter; and it does so at 8 pixels a point, because at 1 the
/// bounce is smaller than the rounding to whole pixels.
fn pressing(reduced: bool) -> Vec<(f32, f32)> {
    const PIXELS: f32 = 8.0;
    let g = Gallery {
        moves: Moves {
            reduced,
            ..Moves::default()
        },
        ..Gallery::default()
    };
    let mut rt = app(g).headless_runtime(WHOLE, Env::new(false, PIXELS));
    run(&mut rt, 1.0);
    let [x, y, w, h] = rt
        .elements()
        .iter()
        .find(|e| e.key.as_deref() == Some("light-primary-rest"))
        .unwrap()
        .rect;
    let (cx, cy) = (x + w / 2.0, y + h / 2.0);
    let drawn = |rt: &Runtime<Gallery>| {
        let here = |r: [f32; 4]| {
            (r[0] + r[2] / 2.0 - cx).abs() < 1.5
                && (r[1] + r[3] / 2.0 - cy).abs() < 1.5
                && (r[2] / w - 1.0).abs() < 0.1
        };
        let shape = rt
            .instances
            .iter()
            .find(|i| here(i.rect.map(|v| v / PIXELS)))
            .expect("the button is not drawn");
        (shape.rect[2] / PIXELS, shape.radii[0] / PIXELS)
    };
    rt.pointer_move(cx, cy);
    rt.pointer_down(cx, cy);
    let mut seen = Vec::new();
    for i in 0..90 {
        if i == 45 {
            rt.pointer_up(cx, cy);
        }
        rt.frame(FRAME);
        seen.push(drawn(&rt));
    }
    seen
}

#[test]
fn the_button_shrinks_and_springs_back_and_with_reduce_motion_does_not_travel() {
    let seen = pressing(false);
    let (held, released) = seen.split_at(45);
    let (small, rest) = (held[44], released[44]);
    assert!(
        (small.0 / rest.0 - 0.96).abs() < 0.005
            && (small.1 - RAD_SM).abs() < 0.5
            && (rest.1 - ROW_LIST / 2.0).abs() < 0.5,
        "it did not follow the press: {seen:?}"
    );
    // Past the value and back, on the way in and on the way out.
    assert!(
        held.iter().any(|s| s.0 < small.0 * 0.999) && released.iter().any(|s| s.0 > rest.0 * 1.001),
        "the size has no spring: {seen:?}"
    );
    assert!(
        held.iter().any(|s| s.1 < small.1 - 0.3) && released.iter().any(|s| s.1 > rest.1 + 0.3),
        "the corners have no spring: {seen:?}"
    );
    let seen = pressing(true);
    assert!(
        seen.iter().all(|s| (s.0 / seen[0].0 - 1.0).abs() < 0.001),
        "it changed size: {seen:?}"
    );
    assert!(
        !seen
            .iter()
            .any(|s| s.1 > RAD_SM + 2.0 * LINE && s.1 < ROW_LIST / 2.0),
        "the corners travelled: {seen:?}"
    );
}
