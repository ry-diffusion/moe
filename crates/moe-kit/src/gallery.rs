//! The gallery: every part in every state, light beside dark. It is a tool for who builds the interface, so its words are not translated.
//! A key is `<theme>-<part>-<state>`, which is how `tests/it/gallery.rs` knows nothing is missing.

use rune::{App, AppSpec, Cx, El, ScrollSpec, TextEdit, Tx, col, row, text};
use rune_kit::{
    Button, ButtonVariant, IconButton, Kit, State, Switch, TextInput, Toast, ToastRegion, Tooltip,
    root,
};

use crate::button::{button, icon_button};
use crate::containers::{ListRow, card, empty, failure, header, list_row};
use crate::controls::{Tone, field, icon_tabs, switch, tabs, tabs_in, tag, tooltip};
use crate::dialog::{Notice, dialog, notice, notice_action, notice_body, notice_close};
use crate::feedback::{loader, progress, skeleton};
use crate::floating::{Glass, floating};
use crate::menu::{Anchor, Choice, pick_one};
use crate::motion::{Feel, Moves};
use crate::tree::{Drop, Of, Sign, TreeRow, tree_note, tree_row};
use crate::values::{
    LINE, MENU_NEW_W, ROW_GAP, ROW_LIST, SP_2, SP_3, SP_4, SP_5, SP_6, WINDOW, WINDOW_MIN,
    kit as values,
};
use crate::{icons, values::BUBBLE_W};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    /// Everything that is still when nobody touches it.
    #[default]
    Parts,
    /// What moves while something goes on.
    Moving,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    Menu,
    Dialog,
    Tooltip,
    Notice,
}

pub struct Gallery {
    pub page: Page,
    /// The overlay open now, and whether it is the dark one's.
    pub open: Option<(Overlay, bool)>,
    pub moves: Moves,
    /// Runs every animation at a fifth of its speed, to look at it.
    pub slow: bool,
    pub on: bool,
    pub tab: usize,
    pub picked: usize,
    pub value: f32,
    pub wrong: bool,
    pub edit: TextEdit,
}

impl Default for Gallery {
    fn default() -> Self {
        Self {
            page: Page::Parts,
            open: None,
            moves: Moves::default(),
            slow: false,
            on: true,
            tab: 0,
            picked: 0,
            value: 0.4,
            wrong: false,
            edit: TextEdit::new("Words"),
        }
    }
}

pub const STATES: [(&str, State); 5] = [
    ("rest", State::Rest),
    ("hover", State::Hover),
    ("pressed", State::Pressed),
    ("focus", State::Focus),
    ("disabled", State::Disabled),
];

pub fn app(state: Gallery) -> App<Gallery> {
    AppSpec {
        min_size: Some(WINDOW_MIN),
        fonts: icons::FONTS,
        families: icons::FAMILIES,
        scenes: &[
            ("parts", |_: &mut Gallery| {}),
            ("moving", |s: &mut Gallery| s.page = Page::Moving),
            ("moving-reduced", |s| {
                s.page = Page::Moving;
                s.moves.reduced = true;
            }),
            ("menu", |s| s.open = Some((Overlay::Menu, false))),
            ("menu-dark", |s| s.open = Some((Overlay::Menu, true))),
            ("dialog", |s| s.open = Some((Overlay::Dialog, false))),
            ("dialog-dark", |s| s.open = Some((Overlay::Dialog, true))),
            ("tooltip", |s| s.open = Some((Overlay::Tooltip, false))),
            ("tooltip-dark", |s| s.open = Some((Overlay::Tooltip, true))),
            ("notice", |s| s.open = Some((Overlay::Notice, false))),
            ("notice-dark", |s| s.open = Some((Overlay::Notice, true))),
        ],
        ..AppSpec::without_init("Moe Kit", WINDOW, view)
    }
    .with_state(state)
}

fn view(s: &Gallery, cx: &mut Cx<Gallery>) -> El {
    if s.moves.reduced {
        cx.reduced_motion(true);
    }
    if s.slow {
        cx.time_scale(0.2);
    }
    let moves = Moves {
        reduced: s.moves.reduced || cx.is_reduced_motion(),
        ..s.moves
    };
    let window = cx.window_size();
    let mut layer = Vec::new();
    let sides = [false, true].map(|dark| {
        let side = Side {
            s,
            k: values(dark, moves),
            dark,
        };
        let page = match s.page {
            Page::Parts => side.parts(&mut layer, window),
            Page::Moving => side.moving(),
        };
        col()
            .key(side.key("side"))
            .grow(1.0)
            .shrink()
            .h_full()
            .padding(SP_5)
            .gap(SP_5)
            .fill(side.k.c.bg_base)
            .scroll(ScrollSpec::default())
            .children(page)
    });
    let base = col()
        .w_full()
        .h_full()
        .child(bar(s, &values(cx.system_dark(), moves)))
        .child(row().w_full().grow(1.0).min_h(0.0).children(sides));
    root(base, layer)
}

/// The gallery's own controls.
fn bar(s: &Gallery, k: &Kit) -> El {
    let toggle = |key: &str, label: &str, on: bool, f: fn(&mut Gallery)| {
        switch(k, key, Switch::new(on).label(label).on_toggle(f))
    };
    row()
        .w_full()
        .padding(SP_3)
        .gap(SP_5)
        .items_center()
        .fill(k.c.bg_deep)
        .child(tabs(
            k,
            "pages",
            &["Parts".into(), "Moving".into()],
            usize::from(s.page == Page::Moving),
            |s: &mut Gallery, i, _| s.page = if i == 0 { Page::Parts } else { Page::Moving },
        ))
        .child(toggle(
            "discreet",
            "Discreet",
            s.moves.feel == Feel::Discreet,
            |s| {
                s.moves.feel = match s.moves.feel {
                    Feel::Lively => Feel::Discreet,
                    Feel::Discreet => Feel::Lively,
                }
            },
        ))
        .child(toggle("reduce", "Reduce motion", s.moves.reduced, |s| {
            s.moves.reduced = !s.moves.reduced;
        }))
        .child(toggle("slow", "Slow", s.slow, |s| s.slow = !s.slow))
}

struct Side<'a> {
    s: &'a Gallery,
    k: Kit,
    dark: bool,
}

impl Side<'_> {
    fn key(&self, part: &str) -> String {
        format!("{}-{part}", if self.dark { "dark" } else { "light" })
    }

    fn title(&self, name: &str, body: impl IntoIterator<Item = El>) -> El {
        col()
            .w_full()
            .gap(SP_2)
            .child(
                text(name.to_string())
                    .font(self.k.ty.small_medium)
                    .color(self.k.c.text_muted),
            )
            .child(
                row()
                    .w_full()
                    .gap(SP_3)
                    .items_center()
                    .flex_wrap()
                    .children(body),
            )
    }

    fn is_open(&self, what: Overlay) -> bool {
        self.s.open == Some((what, self.dark))
    }

    /// A button that opens (or closes) `what` on this side.
    fn opener(&self, what: Overlay, key: &str, label: &str) -> El {
        let dark = self.dark;
        let b = Button::new(label).on_press(move |s: &mut Gallery| {
            s.open = if s.open == Some((what, dark)) {
                None
            } else {
                Some((what, dark))
            };
        });
        button(&self.k, &self.key(key), b)
    }

    fn parts(&self, layer: &mut Vec<El>, window: (f32, f32)) -> Vec<El> {
        let k = &self.k;
        let variants = [
            ("button", ButtonVariant::Neutral),
            ("primary", ButtonVariant::Submit),
            ("danger", ButtonVariant::Danger),
            ("ghost", ButtonVariant::Ghost),
        ];
        // First, so that what opens has room in a window of the usual size.
        let mut out = vec![self.title("overlays", self.overlays(layer, window))];
        out.extend(variants.into_iter().map(|(name, v)| {
            self.title(
                name,
                STATES.map(|(state, st)| {
                    let b = Button::new(state)
                        .variant(v)
                        .state(st)
                        .on_press(|_: &mut Gallery| {});
                    button(k, &self.key(&format!("{name}-{state}")), b)
                }),
            )
        }));
        out.push(self.title(
            "icon button",
            STATES.map(|(state, st)| {
                let b = IconButton::new(&icons::ARROW_CLOCKWISE)
                    .label(state)
                    .state(st)
                    .on_press(|_: &mut Gallery| {});
                icon_button(k, &self.key(&format!("icon-button-{state}")), b)
            }),
        ));
        for on in [false, true] {
            let name = if on { "switch-on" } else { "switch-off" };
            out.push(self.title(
                name,
                STATES.map(|(state, st)| {
                    let sw = Switch::new(on)
                        .label(state)
                        .state(st)
                        .on_toggle(|_: &mut Gallery| {});
                    switch(k, &self.key(&format!("{name}-{state}")), sw)
                }),
            ));
        }
        out.push(self.title(
            "tabs",
            STATES.map(|(state, st)| {
                let labels = [state, "other"].map(String::from);
                let key = self.key(&format!("tabs-{state}"));
                tabs_in(k, &key, &labels, 0, st, |_: &mut Gallery, _, _| {})
            }),
        ));
        out.push(self.title(
            "live",
            [self.live_switch(), self.live_tabs(), self.live_icons()],
        ));
        out.push(self.fields());
        out.push(
            self.title(
                "tag",
                [
                    ("neutral", Tone::Neutral),
                    ("accent", Tone::Accent),
                    ("success", Tone::Success),
                    ("warning", Tone::Warning),
                    ("danger", Tone::Danger),
                ]
                .map(|(name, tone)| tag(k, name, tone).key(self.key(&format!("tag-{name}")))),
            ),
        );
        out.push(self.rows());
        out.push(self.title("icons", [self.icons()]));
        out.push(
            row().child(
                floating(
                    k,
                    Glass::Solid,
                    button(
                        k,
                        &self.key("floating-button"),
                        Button::new("Floating").on_press(|_: &mut Gallery| {}),
                    ),
                )
                .key(self.key("floating")),
            ),
        );
        let words = text("A card and what is in it.")
            .font(k.ty.ui)
            .color(k.c.text_base);
        out.push(card(k, words).key(self.key("card")));
        out.push(
            header(
                k,
                "Header",
                [icon_button(
                    k,
                    &self.key("header-action"),
                    IconButton::new(&icons::PLUS)
                        .label("Add")
                        .on_press(|_: &mut Gallery| {}),
                )],
            )
            .key(self.key("header")),
        );
        out.push(empty(
            k,
            &self.key("empty"),
            &icons::CHAT_CIRCLE,
            "Nothing here yet.".into(),
            None,
        ));
        out.push(failure(
            k,
            &self.key("failure"),
            "It did not work.".into(),
            "The reason goes here.".into(),
            button(
                k,
                &self.key("failure-retry"),
                Button::new("Try again").on_press(|s: &mut Gallery| s.wrong = !s.wrong),
            ),
        ));
        out.push(self.tree());
        out.push(
            col()
                .key(self.key("progress-done"))
                .w_full()
                .child(progress(k, "Done", Some(1.0))),
        );
        out
    }

    fn live_switch(&self) -> El {
        let sw = Switch::new(self.s.on)
            .label("Live")
            .on_toggle(|s: &mut Gallery| s.on = !s.on);
        switch(&self.k, &self.key("switch"), sw)
    }

    fn live_tabs(&self) -> El {
        let labels = ["One", "Second", "The third one"].map(String::from);
        tabs(
            &self.k,
            &self.key("tabs"),
            &labels,
            self.s.tab,
            |s: &mut Gallery, i, _| s.tab = i,
        )
    }

    fn live_icons(&self) -> El {
        let all = [
            ("Chat".to_string(), &icons::CHAT_CIRCLE, false),
            ("Code".to_string(), &icons::CODE, true),
        ];
        let on = self.s.tab.min(1);
        icon_tabs(
            &self.k,
            &self.key("icon-tabs"),
            &all,
            on,
            |s: &mut Gallery, i, _| s.tab = i,
        )
    }

    fn fields(&self) -> El {
        let k = &self.k;
        let input = || TextInput::new(&self.s.edit).on_edit(|s: &mut Gallery| &mut s.edit);
        let forced = STATES.map(|(state, st)| (state, input().state(st), None));
        let more = [
            (
                "placeholder",
                TextInput::new(&TextEdit::new("")).placeholder("Placeholder"),
                None,
            ),
            ("error", input(), Some("This is wrong.".to_string())),
            (
                "live",
                input(),
                self.s.wrong.then(|| "Now it is wrong.".to_string()),
            ),
        ];
        let all = forced.into_iter().chain(more).map(|(name, i, error)| {
            field(k, name, i, error).key(self.key(&format!("field-{name}")))
        });
        col().w_full().max_w(BUBBLE_W).gap(SP_3).children(all)
    }

    fn rows(&self) -> El {
        let k = &self.k;
        let list = self.key("rows");
        let forced = STATES.map(|(state, st)| {
            let r = ListRow {
                title: state.into(),
                detail: Some("with a detail".into()),
                dot: Some(k.c.icon_muted),
                state: st,
                ..ListRow::default()
            };
            list_row(k, "none", &self.key(&format!("row-{state}")), r)
        });
        let live = (0..3).map(|i| {
            let r = ListRow {
                title: format!("Pick {i}"),
                selected: self.s.picked == i,
                ..ListRow::default()
            };
            list_row(k, &list, &self.key(&format!("row-{i}")), r)
                .on_press(move |s: &mut Gallery| s.picked = i)
        });
        col()
            .w_full()
            .max_w(BUBBLE_W)
            .gap(LINE)
            .children(forced)
            .children(live)
    }

    fn tree(&self) -> El {
        let k = &self.k;
        let row = |i: usize, r: TreeRow| {
            let (list, key) = (self.key("tree"), self.key(&format!("tree-{i}")));
            tree_row(k, &list, &key, &r, None, None, vec![]).on_press(|_: &mut Gallery| {})
        };
        let named = |of: Of, title: &str| TreeRow::new(of, title.into());
        let on = || "claude".to_string();
        let rows = [
            TreeRow {
                folded: Some(false),
                ..named(Of::Section, "A part")
            },
            TreeRow {
                folded: Some(true),
                sign: Some(Sign::Dot(Tone::Warning)),
                ..named(Of::Project("closed".into()), "Closed")
            },
            TreeRow {
                sign: Some(Sign::Dot(Tone::Accent)),
                note: Some("at work".into()),
                ..named(Of::Agent(on()), "Works on a card")
            },
            TreeRow {
                selected: true,
                sign: Some(Sign::Dot(Tone::Success)),
                ..named(Of::Session(on()), "Open now")
            },
            TreeRow {
                sign: Some(Sign::Check),
                saving: true,
                ..named(Of::Session("codex".into()), "Done, being saved")
            },
            TreeRow {
                sign: Some(Sign::Dot(Tone::Warning)),
                calls: Some("needs you".into()),
                drop: Some(Drop::After),
                ..named(Of::Session("agy".into()), "Waits")
            },
            TreeRow {
                picked: true,
                ..named(Of::Session(on()), "Selected with others")
            },
            named(Of::More, "More"),
            named(Of::Chat, "A chat"),
        ];
        col()
            .key(self.key("tree"))
            .role("tree")
            .w_full()
            .max_w(BUBBLE_W)
            .gap(ROW_GAP)
            .children(rows.into_iter().enumerate().map(|(i, r)| row(i, r)))
            .child(tree_note(k, "Nothing under it".into()))
    }

    fn icons(&self) -> El {
        row().key(self.key("icons")).gap(SP_2).children(
            icons::ALL
                .iter()
                .map(|(name, i)| rune::icon(i, SP_4).color(self.k.c.icon_base).label(*name)),
        )
    }

    fn overlays(&self, layer: &mut Vec<El>, window: (f32, f32)) -> [El; 4] {
        let k = &self.k;
        let menu = pick_one(
            k,
            layer,
            &self.key("menu"),
            Anchor::Trigger(self.opener(Overlay::Menu, "menu-open", "Menu")),
            MENU_NEW_W,
            self.is_open(Overlay::Menu),
            vec![
                Choice {
                    key: "first".into(),
                    label: "First".into(),
                    on: Some(self.s.picked == 0),
                    ..Choice::default()
                },
                Choice {
                    key: "second".into(),
                    label: "Second".into(),
                    on: Some(self.s.picked == 1),
                    keys: vec!["Ctrl".into(), "K".into()],
                    part: 1,
                    ..Choice::default()
                },
            ],
            |s: &mut Gallery, i, _: &mut Tx| {
                s.picked = i;
                s.open = None;
            },
            |s: &mut Gallery| s.open = None,
        );
        let tip = tooltip(
            k,
            layer,
            Tooltip::new(self.key("tooltip"))
                .trigger(self.opener(Overlay::Tooltip, "tooltip-open", "Tooltip"))
                .text(k, "What it does")
                .open(self.is_open(Overlay::Tooltip)),
        );
        dialog(
            k,
            layer,
            window,
            &self.key("dialog"),
            "Dialog",
            self.is_open(Overlay::Dialog),
            |d| {
                let close = Button::new("Close").on_press(|s: &mut Gallery| s.open = None);
                d.description("It came from the button.")
                    .footer(button(k, &self.key("dialog-done"), close))
                    .on_close(|s: &mut Gallery| s.open = None)
            },
        );
        if self.is_open(Overlay::Notice) {
            let said = Notice {
                title: "Done".into(),
                detail: Some("It worked.".into()),
                tone: Tone::Success,
            };
            let undo = self.key("undo");
            let close = self.key("close");
            let ends = [
                notice_action(k, &undo, "Undo".into(), Tone::Success)
                    .on_press(|s: &mut Gallery| s.open = None),
                notice_close(k, &close, "Close".into()).on_press(|s: &mut Gallery| s.open = None),
            ];
            let t = Toast::custom(self.key("notice"), notice_body(k, said, ends));
            layer.push(ToastRegion::new().toast(notice(k, t)).build(k));
        }
        [
            menu,
            tip,
            self.opener(Overlay::Dialog, "dialog-open", "Dialog"),
            self.opener(Overlay::Notice, "notice-open", "Notice"),
        ]
    }

    fn moving(&self) -> Vec<El> {
        let k = &self.k;
        let more = Button::new("More").on_press(|s: &mut Gallery, _: &mut Tx| {
            s.value = if s.value >= 1.0 { 0.0 } else { s.value + 0.3 };
        });
        vec![
            row()
                .key(self.key("loader"))
                .h(ROW_LIST)
                .child(loader(k, "Loading")),
            col()
                .key(self.key("skeleton"))
                .w_full()
                .max_w(BUBBLE_W)
                .gap(SP_6)
                .children([skeleton(k, 1), skeleton(k, 3)]),
            col().key(self.key("progress")).w_full().child(progress(
                k,
                "Known",
                Some(self.s.value),
            )),
            col()
                .key(self.key("progress-unknown"))
                .w_full()
                .child(progress(k, "Unknown", None)),
            row().child(button(k, &self.key("more"), more)),
        ]
    }
}
