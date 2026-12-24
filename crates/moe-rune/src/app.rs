//! The window: its state, the turn that moves messages between the Host and the [`model`](crate::model), and the Rune app around them.

use moe_i18n::{I18n, Lang};
use moe_kit::floating::Glass;
use moe_kit::lens::LensCompositor;
use moe_kit::motion::Feel;
use moe_kit::{WINDOW, WINDOW_MIN, icons};
use moe_proto::client::Client;
use rune::machine::Effects;
use rune::{App, AppSpec, Tx, WakeKey, Waker};

use crate::fixture::{self, Scenario};
use crate::model::{Effect, Event, Model, step};
use crate::view::view;

/// Makes the connection. Called once, while the window is being made, so it must return at once: a connector starts its own thread and calls the
/// waker when something arrived.
pub type Connect = Box<dyn FnOnce(Waker) -> Box<dyn Client>>;

pub struct State {
    pub model: Model,
    pub i18n: I18n,
    pub filter_open: bool,
    /// The open conversation shows its end, so there is nowhere to jump to.
    pub at_end: bool,
    /// The Appearance setting "Animado" or "Discreto". The settings screen (a later stage) saves it.
    pub feel: Feel,
    /// Forces Reduce Motion (the fixture and the tests); otherwise the system decides.
    pub reduce_motion: bool,
    /// Draws the floating surface as glass. Off: it is solid until the user decides about glass, and the lens is here only to be measured.
    pub lens: bool,
    pub(crate) connect: Option<Connect>,
    pub(crate) open_first: Option<String>,
    client: Option<Box<dyn Client>>,
    started: bool,
}

impl State {
    pub fn new(lang: Lang, connect: Connect) -> Self {
        Self {
            model: Model::default(),
            i18n: I18n::new(lang),
            filter_open: false,
            at_end: true,
            feel: Feel::default(),
            reduce_motion: false,
            lens: false,
            connect: Some(connect),
            open_first: None,
            client: None,
            started: false,
        }
    }

    /// Steps the model and carries out what it asks for. True when the screen changed.
    pub(crate) fn send(&mut self, now: f64, event: Event) -> bool {
        let effects = step(&mut self.model, now, event);
        self.run(now, effects)
    }

    fn run(&mut self, now: f64, effects: Effects<Effect>) -> bool {
        let mut redraw = false;
        for effect in effects {
            match effect {
                Effect::Redraw => redraw = true,
                Effect::Ask { read, attempt } => {
                    let Some(client) = self.client.as_mut() else {
                        continue;
                    };
                    let id = client.send(read.command(self.model.page));
                    step(&mut self.model, now, Event::Sent { id, read, attempt });
                }
            }
        }
        redraw
    }
}

const PATIENCE: WakeKey = WakeKey::new(1);

/// Before each frame: what arrived goes in, then the clock, then the next time the clock matters is asked for. It never waits.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    let arrived = s.client.as_mut().map(|c| c.poll()).unwrap_or_default();
    let mut changed = false;
    for env in arrived {
        changed |= s.send(now, Event::Arrived(env));
    }
    if !std::mem::replace(&mut s.started, true) {
        changed |= s.send(now, Event::Start);
        if let Some(key) = s.open_first.take() {
            changed |= s.send(now, Event::Open(key));
        }
    }
    changed |= s.send(now, Event::Tick);
    // Keyed, so an answer also cancels the wake its wait had asked for: "never" is infinity.
    tx.wake_at_key(PATIENCE, s.model.due().unwrap_or(f64::INFINITY));
    changed
}

fn setup(s: &mut State, waker: Waker) {
    if let Some(connect) = s.connect.take() {
        s.client = Some(connect(waker));
    }
}

/// The app around `state`. The scenes replace it with made-up data, for the headless flags (`--scene`).
pub fn app(state: State) -> App<State> {
    let spec = AppSpec {
        min_size: Some(WINDOW_MIN),
        fonts: icons::FONTS,
        families: icons::FAMILIES,
        scenes: &[
            ("ready", |s| fixture::scene(s, Scenario::Ready, false)),
            ("conversation", |s| fixture::scene(s, Scenario::Ready, true)),
            ("no-answer", |s| {
                fixture::scene(s, Scenario::NoAnswer, false)
            }),
            ("failed", |s| fixture::scene(s, Scenario::Fails, false)),
            ("conversation-no-answer", |s| {
                fixture::scene(s, Scenario::ConversationNoAnswer, true)
            }),
            ("conversation-failed", |s| {
                fixture::scene(s, Scenario::ConversationFails, true)
            }),
            ("reduced", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.reduce_motion = true;
            }),
        ],
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::without_init("Moe", WINDOW, view)
    };
    // Only when it is used: with a compositor installed Rune needs a graphics card even to draw one image without a window.
    let lens = Glass::pick(false, state.lens, cfg!(target_os = "macos")) == Glass::Lens;
    let app = spec.with_state(state);
    if lens {
        app.effect_compositor(LensCompositor::default())
    } else {
        app
    }
}
