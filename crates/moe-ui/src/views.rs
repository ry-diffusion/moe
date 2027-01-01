//! The views of the Host (ADR 0197): pages of its own engine, seen as pictures on a `view` stream and touched from here. One is looked
//! at, at a time. In the window of the computer that draws the page, the engine's own surface is shown and no picture travels.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use moe_core::tiles::Pane;
use moe_engine::wire::{Input, PICTURE_HEADER, PICTURE_MOST, Size, VIEW_KIND, Viewer, WHO, Who};
use moe_proto::client::{Client, Link};
use moe_proto::mux::{ClientMux, Out};
use moe_proto::{
    Command, Envelope, Event, ProtoError, Reply, RequestId, SavedStep, SavedView, ViewAct,
    ViewDriver, ViewInfo, ViewMode, ViewShape,
};
use rune::{Image, ImageCache, Ime, Key, KeyEvent, NativeSurface, TextEdit, Tx, Waker};

use crate::app::{State, Surface};
use crate::browser::{self, EngineHas, OWN};
use crate::files::Shelf;
use crate::model::{Event as Act, Read};
use crate::panel;
use crate::tabs;
use crate::talk::Picture as Shown;
use crate::tree::{self, ViewId};

/// Credit for a few pictures, so that one never waits for the answer of each piece of it.
const WINDOW: u32 = 1 << 20;

/// Of the saved ones in the list: a picture is a whole screen, and a phone may be far.
const THUMBS: usize = 12;

/// The engine's surface of a view, for a window that draws it itself.
pub type Surfaces = Rc<dyn Fn(u16, Waker) -> Option<NativeSurface>>;

/// A picture and the page's size in points, which is what a touch is told in.
pub struct Picture {
    pub view: u16,
    pub image: Image,
    pub page: (u16, u16),
}

#[derive(Default)]
pub struct Views {
    pub list: Vec<ViewInfo>,
    /// The page "Views" is on the screen.
    pub page: bool,
    /// The one looked at there.
    pub open: Option<u16>,
    /// The page is of the results that were kept, and not of the tabs; and the one that is looked at.
    pub results: bool,
    pub saved: Option<SavedView>,
    /// The step of it that is looked at. `None`: it was not chosen yet, and is the one that says most.
    pub step: Option<usize>,
    /// A new tab waits for its address.
    pub fresh: bool,
    /// Where the person was when one of them came over it. `None`: it was chosen in the list of them, which is what is under it.
    under: Option<Under>,
    /// It opens as a phone: what was chosen last.
    pub phone: bool,
    /// The size every page the person looks at is given, whatever the room of the window: what was chosen last (card MOE-1413).
    pub size: Option<(u16, u16)>,
    /// The view that was told of it.
    sized: Option<u16>,
    /// Who comes by a link does not reach the computer with nothing between: what was chosen last (cards MOE-1406 and MOE-1414).
    pub relayed: bool,
    /// The answer that opens it, and the tabs there were before.
    opens: Option<(RequestId, Vec<u16>)>,
    /// The Host could not open it, and what it said.
    pub trouble: Option<String>,
    /// The last picture of each view that was looked at, for the list.
    pub thumbs: HashMap<u16, Image>,
    pub shown: Option<Picture>,
    pub surfaces: Option<Surfaces>,
    pub surface: Option<(u16, NativeSurface)>,
    /// The words for the address, and what a phone's keyboard writes into.
    pub address: TextEdit,
    /// What was written there is no address of the Host's computer.
    pub refused: bool,
    pub keys: TextEdit,
    listed: bool,
    /// The list came once: what was in it was there before, and is no news.
    known: bool,
    /// The last one a program made since then, and its name.
    pub made: Option<(u16, String)>,
    /// The view the stream is of, and the answer that opens it.
    of: Option<u16>,
    asked: Option<RequestId>,
    stream: Option<u32>,
    mux: Option<ClientMux>,
    got: Vec<u8>,
    /// Being decoded, and the newest that came meanwhile: no more wait than these.
    coming: Option<Picture>,
    next: Option<(Vec<u8>, (u16, u16))>,
    /// The others who are in it and where they point, in a page of this size.
    pub others: Vec<Who>,
    pub others_in: (u16, u16),
    /// The Host was asked to say it. One from before does not know the word, and has no view that is shared.
    asked_who: bool,
    /// The link is on its way, and why there is none.
    pub(crate) shares: Option<RequestId>,
    pub(crate) no_link: Option<ProtoError>,
    /// The room the picture has, and what was said of it.
    pub(crate) room: Option<Size>,
    said: Option<Size>,
    /// The page has the keyboard.
    pub(crate) focused: bool,
    /// The finger on the picture went far enough to be scrolling.
    pub(crate) scrolling: bool,
}

/// What the page "Views" of one tab is at ([`tabs`](crate::tabs)): what [`Views`] has under the same names while that tab is the active one.
#[derive(Default)]
pub(crate) struct At {
    pub(crate) page: bool,
    pub(crate) open: Option<u16>,
    pub(crate) results: bool,
    pub(crate) saved: Option<SavedView>,
    step: Option<usize>,
    fresh: bool,
    under: Option<Under>,
    opens: Option<(RequestId, Vec<u16>)>,
    trouble: Option<String>,
    pub(crate) address: TextEdit,
    refused: bool,
    /// The room its page has.
    pub(crate) room: Option<Size>,
}

/// What was on screen, to go back to.
struct Under {
    focus: Option<String>,
    inbox: bool,
    home: bool,
    list: bool,
    shelf: Option<Shelf>,
}

impl At {
    /// The same, for the page of a tab: the new one it waits for, and the one it is at, which may have closed.
    pub(crate) fn heard(&mut self, env: &Envelope) {
        let views = match &env.event {
            Event::ViewsChanged { views } => views,
            Event::Reply {
                id,
                reply: Reply::Views(all),
            } => {
                // The tab that was asked for is the one that was not there.
                if let Some((_, had)) = self.opens.take_if(|o| o.0 == *id)
                    && let Some(new) = all.views.iter().find(|v| !had.contains(&v.view))
                {
                    (self.open, self.fresh) = (Some(new.view), false);
                    self.address.text.clear();
                }
                &all.views
            }
            Event::Error {
                id: Some(id),
                error,
            } if self.opens.as_ref().is_some_and(|o| o.0 == *id) => {
                (self.opens, self.trouble) = (None, Some(error.message.clone()));
                return;
            }
            _ => return,
        };
        let gone = |open: &mut u16| *open < OWN && !views.iter().any(|v| v.view == *open);
        self.open.take_if(gone);
    }
}

#[derive(Debug, PartialEq)]
enum Packet {
    Picture(Vec<u8>),
    Who(Vec<Who>),
}

/// A packet of the stream, when it is whole, and the size of the page. `Err`: it is not one.
fn packet(got: &mut Vec<u8>) -> Result<Option<(Packet, (u16, u16))>, ()> {
    let Some(head) = got.get(..PICTURE_HEADER) else {
        return Ok(None);
    };
    let len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
    let (who, len) = (len & WHO != 0, (len & !WHO) as usize);
    let page = (
        u16::from_le_bytes([head[4], head[5]]),
        u16::from_le_bytes([head[6], head[7]]),
    );
    if len > PICTURE_MOST {
        return Err(());
    }
    if got.len() < PICTURE_HEADER + len {
        return Ok(None);
    }
    let body = got[PICTURE_HEADER..PICTURE_HEADER + len].to_vec();
    got.drain(..PICTURE_HEADER + len);
    let is = if who {
        Packet::Who(serde_json::from_slice(&body).map_err(|_| ())?)
    } else {
        Packet::Picture(body)
    };
    Ok(Some((is, page)))
}

impl Views {
    /// Another Host, or the connection fell: nothing of it holds.
    pub(crate) fn forget(&mut self) {
        let (page, surfaces) = (self.page, self.surfaces.take());
        // The ones of this window are no Host's.
        let open = self.open.filter(|no| *no >= OWN);
        *self = Self {
            page,
            surfaces,
            open,
            ..Self::default()
        };
    }

    /// Changes places with what another tab is at. The page that had the keyboard has it no more.
    pub(crate) fn trade(&mut self, at: &mut At) {
        use std::mem::swap;
        swap(&mut self.page, &mut at.page);
        swap(&mut self.open, &mut at.open);
        swap(&mut self.results, &mut at.results);
        swap(&mut self.saved, &mut at.saved);
        swap(&mut self.step, &mut at.step);
        swap(&mut self.fresh, &mut at.fresh);
        swap(&mut self.under, &mut at.under);
        swap(&mut self.opens, &mut at.opens);
        swap(&mut self.trouble, &mut at.trouble);
        swap(&mut self.address, &mut at.address);
        swap(&mut self.refused, &mut at.refused);
        swap(&mut self.room, &mut at.room);
    }

    /// Another view than this one comes live now: one does at a time, and this has its last picture.
    pub(crate) fn rests(&self, view: u16) -> bool {
        self.of.is_some_and(|of| of != view)
    }

    /// Another machine is in use: the page of it is not sent any more.
    pub(crate) fn look_away(&mut self, client: &mut dyn Client) {
        if self.of.is_some() {
            self.look_at(client, None, None);
        }
    }

    /// Takes what is of the window, and not of a machine, from the ones of the machine that was in use.
    pub(crate) fn as_in(&mut self, was: &mut Self) {
        (self.page, self.relayed, self.size, self.phone) =
            (false, was.relayed, was.size, was.phone);
        self.surfaces = was.surfaces.take().or(self.surfaces.take());
        (was.page, was.under) = (false, None);
    }

    /// What of the connection is about the views.
    pub fn heard(&mut self, env: &Envelope) {
        let mut at = At::default();
        // The blocked one is looked for while it is still the one that is open.
        self.hears(env);
        self.trade(&mut at);
        at.heard(env);
        self.trade(&mut at);
    }

    fn hears(&mut self, env: &Envelope) {
        if let Event::Reply { id, .. } = &env.event {
            self.shares.take_if(|asked| asked == id);
        }
        match &env.event {
            Event::ViewsChanged { views } => self.lists(views.clone()),
            Event::Reply { id, reply } => match reply {
                Reply::Views(all) => self.lists(all.views.clone()),
                Reply::StreamOpened(o) if Some(*id) == self.asked => {
                    self.asked = None;
                    self.stream = Some(o.stream);
                    self.mux().opened(o.stream, o.window);
                }
                _ => {}
            },
            Event::Error {
                id: Some(id),
                error,
            } if self.shares == Some(*id) => {
                (self.shares, self.no_link) = (None, Some(error.clone()));
            }
            // Refused: it is not asked again until another view is looked at.
            Event::Error { id: Some(id), .. } if Some(*id) == self.asked => self.asked = None,
            Event::StreamClosed { stream, .. } if Some(*stream) == self.stream => {
                self.stream = None
            }
            event @ Event::StreamCredit { .. } => self.mux().on_event(event),
            _ => {}
        }
    }

    fn lists(&mut self, views: Vec<ViewInfo>) {
        self.thumbs
            .retain(|no, _| views.iter().any(|v| v.view == *no));
        // The engine is there now: the page opens for who waits for it, once its room is said again.
        let waits = |all: &[ViewInfo]| all.iter().any(|v| Some(v.view) == self.open && v.blocked);
        if waits(&self.list) && !waits(&views) {
            self.said = None;
        }
        // The last is enough: all of them are in the list.
        let had = |v: &ViewInfo| self.list.iter().any(|old| old.view == v.view);
        let new = views.iter().rfind(|v| v.served && !had(v));
        if std::mem::replace(&mut self.known, true)
            && let Some(new) = new
        {
            self.made = Some((new.view, new.title.clone()));
        }
        self.list = views;
    }

    fn mux(&mut self) -> &mut ClientMux {
        self.mux.get_or_insert_with(|| ClientMux::new(WINDOW))
    }

    /// Before each frame: the stream of the view on screen and no other, what it sent, and what is said to it.
    pub(crate) fn follow(
        &mut self,
        client: &mut dyn Client,
        decoder: Option<&ImageCache>,
        waker: Option<Waker>,
        wanted: Option<u16>,
        // The one its page has.
        room: Option<Size>,
    ) -> bool {
        let up = matches!(client.link(), None | Some(Link::Connected { .. }));
        if !up {
            if self.listed {
                self.forget();
            }
            return false;
        }
        if !std::mem::replace(&mut self.listed, true) {
            client.send(Command::ListViews);
        }
        if self.of != wanted {
            self.look_at(client, waker, wanted);
        }
        self.gives_size(client);
        for frame in client.frames() {
            if let Err(e) = self.mux().on_frame(frame) {
                tracing::debug!(error = %e, "a frame of a view was not taken");
            }
        }
        let mut moved = false;
        if let Some(stream) = self.stream {
            let shared = |v: &ViewInfo| Some(v.view) == self.of && v.shared.is_some();
            // Over the engine's surface no picture says how large the page is, and this does.
            let blind = self.surface.is_some();
            if !self.asked_who && (blind || self.list.iter().any(shared)) {
                self.asked_who = true;
                self.say(&Viewer::Others);
            }
            let all = self.mux().read(stream, usize::MAX);
            self.got.extend(all);
            loop {
                match packet(&mut self.got) {
                    Ok(Some((Packet::Picture(jpeg), page))) => self.next = Some((jpeg, page)),
                    Ok(Some((Packet::Who(who), page))) => {
                        (self.others, self.others_in) = (who, page);
                        moved = true;
                    }
                    Ok(None) => break,
                    Err(()) => {
                        tracing::warn!("a view sent what is not a picture");
                        self.mux().close(stream);
                        (self.stream, self.got) = (None, Vec::new());
                        break;
                    }
                }
            }
            if let Some(room) = room.filter(|r| Some(*r) != self.said) {
                let drawn_here = self.surface.is_some();
                let said = if drawn_here {
                    Viewer::Surface(room)
                } else {
                    Viewer::Room(room)
                };
                self.say(&said);
                self.said = Some(room);
            }
        }
        self.send_out(client);
        self.decode(decoder) | moved
    }

    /// Once for each view that is looked at: another device may give it another size after. Not under an agent that is at work in it.
    fn gives_size(&mut self, client: &mut dyn Client) {
        let view = self.list.iter().find(|v| Some(v.view) == self.of);
        let Some(view) = view.filter(|_| self.sized != self.of) else {
            return;
        };
        let its = view.kind.is_page() && view.shape == ViewShape::Computer;
        // Nothing chosen here takes no size away: another device may have given it.
        let new = self.size.is_some() && view.size != self.size;
        if its && new && view.driver != ViewDriver::Agent {
            let act = ViewAct::Size(self.size);
            client.send(Command::ActOnView {
                view: view.view,
                act,
            });
        }
        self.sized = self.of;
    }

    fn look_at(&mut self, client: &mut dyn Client, waker: Option<Waker>, wanted: Option<u16>) {
        if let Some(stream) = self.stream.take() {
            self.mux().close(stream);
        }
        self.send_out(client);
        // Its last picture stays for the list.
        if let Some(last) = self.shown.take()
            && let Some(old) = self.thumbs.insert(last.view, last.image)
        {
            drop(old);
        }
        (self.coming, self.next, self.got, self.said) = (None, None, Vec::new(), None);
        (self.others, self.others_in, self.asked_who) = (Vec::new(), (0, 0), false);
        self.of = wanted;
        self.surface = None;
        self.asked = None;
        let Some(view) = wanted else { return };
        let drawn = self.surfaces.as_ref().zip(waker);
        self.surface = drawn
            .and_then(|(of, waker)| of(view, waker))
            .map(|s| (view, s));
        let open = Command::OpenStream {
            port: view,
            kind: Some(VIEW_KIND.into()),
        };
        self.asked = Some(client.send(open));
    }

    fn send_out(&mut self, client: &mut dyn Client) {
        let Some(mux) = &mut self.mux else { return };
        for out in mux.take_out() {
            match out {
                Out::Frame(frame) => client.send_frame(frame),
                Out::Command(command) => {
                    client.send(command);
                }
            }
        }
    }

    /// For the made-up Host: this picture of a view is on screen. It waits for it, so that what is drawn at a given second does not depend on
    /// how busy the computer is.
    pub(crate) fn came(
        &mut self,
        decoder: &ImageCache,
        view: u16,
        picture: Vec<u8>,
        page: (u16, u16),
    ) {
        let image = decoder.load(Arc::<[u8]>::from(picture));
        while !image.is_ready() && image.error().is_none() {
            std::thread::yield_now();
        }
        (self.of, self.shown) = (Some(view), Some(Picture { view, image, page }));
    }

    /// One picture is decoded at a time, and the one before it is let go of when the next is ready, so that memory does not grow.
    fn decode(&mut self, decoder: Option<&ImageCache>) -> bool {
        let Some(decoder) = decoder else { return false };
        let mut changed = false;
        if let Some(coming) = &self.coming
            && (coming.image.is_ready() || coming.image.error().is_some())
            && let Some(done) = self.coming.take()
        {
            if done.image.error().is_none() {
                if let Some(before) = self.shown.replace(done) {
                    decoder.evict(before.image.id());
                }
                changed = true;
            } else {
                decoder.evict(done.image.id());
            }
        }
        if self.coming.is_none()
            && let (Some((jpeg, page)), Some(view)) = (self.next.take(), self.of)
        {
            let image = decoder.load(Arc::<[u8]>::from(jpeg));
            self.coming = Some(Picture { view, image, page });
        }
        changed
    }

    fn say(&mut self, said: &Viewer) {
        let Some(stream) = self.stream else { return };
        let Ok(mut line) = serde_json::to_vec(said) else {
            return;
        };
        line.push(b'\n');
        // A full window means the Host is not taking any: what a person did long ago is not wanted later.
        if let Err(e) = self.mux().write(stream, &line) {
            tracing::debug!(error = %e, "a view was not told");
        }
    }

    /// The person does this in the page.
    pub(crate) fn input(&mut self, input: Input) {
        self.say(&Viewer::Input(input));
    }

    /// A point of the room, in points of the page: the picture fills the room as far as its shape goes.
    pub(crate) fn point(&self, x: f32, y: f32) -> (f32, f32) {
        let page = match (&self.surface, &self.shown) {
            (Some(_), _) => Some(self.others_in).filter(|page| page.0 > 0),
            (None, shown) => shown.as_ref().map(|s| s.page),
        };
        let (Some(room), Some(page)) = (self.room, page) else {
            return (x, y);
        };
        moe_kit::beside::fitted((room.width, room.height), page, (x, y))
    }

    pub(crate) fn act(&self, s: &mut dyn Client, act: ViewAct) {
        if let Some(view) = self.open {
            s.send(Command::ActOnView { view, act });
        }
    }

    /// One of them is looked at, and not the list.
    pub(crate) fn inside(&self) -> bool {
        self.open.is_some() || self.saved.is_some() || self.fresh
    }
}

pub(crate) fn shape_of(phone: bool) -> ViewShape {
    if phone {
        ViewShape::Phone
    } else {
        ViewShape::Computer
    }
}

/// Shows the tab that is looked at as a phone or as a computer, and the next one opens like it.
pub(crate) fn shape(s: &mut State, phone: bool) {
    s.views.phone = phone;
    if s.views.open.is_some() {
        act(s, ViewAct::Shape(shape_of(phone)));
        // The page of a computer is drawn for this room, which has to be said again.
        s.views.said = None;
    }
}

/// The sizes a page may be given: of how wide for how high, and how high.
pub(crate) const RATIOS: [(u16, u16); 3] = [(16, 9), (16, 10), (4, 3)];
pub(crate) const HEIGHTS: [u16; 3] = [720, 900, 1080];

pub(crate) fn sized((w, h): (u16, u16), high: u16) -> (u16, u16) {
    (high / h * w, high)
}

/// Gives the page that is looked at this size, and the next ones too. `None`: as large as the window lets it.
pub(crate) fn resize(s: &mut State, size: Option<(u16, u16)>) {
    (s.views.size, s.views.phone) = (size, false);
    act(s, ViewAct::Size(size));
    (s.views.said, s.views.sized) = (None, s.views.of);
}

/// Opens what there is to know of sharing the view that is looked at. Nothing is shared by it.
pub(crate) fn ask_to_share(s: &mut State) {
    s.views.no_link = None;
    s.surface = Some(Surface::Share);
}

/// The person said yes to a link and how the others are in it, or ends the one there is.
pub(crate) fn share(s: &mut State, on: Option<ViewMode>) {
    let Some(view) = s.views.open else { return };
    let is = looked_at(s).is_some_and(|v| v.shared.is_some());
    // One that is shared stays as it is in that: it may have been said from another device.
    let direct = (on.is_some() && !is).then_some(!s.views.relayed);
    let (on, mode) = (on.is_some(), on.unwrap_or_default());
    tell_share(
        s,
        Command::ShareView {
            view,
            on,
            mode,
            direct,
        },
    );
}

/// Whether who comes by the link may reach the computer with nothing between. The next link is like it.
pub(crate) fn go_direct(s: &mut State, on: bool) {
    s.views.relayed = !on;
    let Some(view) = looked_at(s) else { return };
    let Some(mode) = view.shared.as_ref().map(|v| v.mode) else {
        return;
    };
    let view = view.view;
    let direct = Some(on);
    tell_share(
        s,
        Command::ShareView {
            view,
            on: true,
            mode,
            direct,
        },
    );
}

/// Who touches the view that is presented: this one, or the next in line.
pub(crate) fn pass_turn(s: &mut State, to: Option<u8>) {
    let Some(view) = s.views.open else { return };
    tell_share(s, Command::PassTurn { view, to });
}

fn tell_share(s: &mut State, command: Command) {
    s.views.no_link = None;
    if let Some(client) = s.client.0.as_mut() {
        s.views.shares = Some(client.send(command));
    }
}

/// Whether it is a program of the Host's computer, which each one can open in their own browser (`moe_daemon::views::shares::program`).
pub(crate) fn runs_there(view: &ViewInfo) -> bool {
    let at = view.url.strip_prefix("http://").unwrap_or_default();
    let at = at.split(['/', '?', '#']).next().unwrap_or_default();
    let port = |n: &str| n.parse::<u16>().is_ok();
    let host = at.rsplit_once(':').filter(|(_, n)| port(n));
    let host = host.map_or(at, |(host, _)| host);
    let known = ["localhost", "127.0.0.1", "[::1]"].contains(&host);
    view.kind.is_page() && (known || host.ends_with(".localhost"))
}

/// This view cannot be opened on the Host's computer as it is.
pub(crate) fn blocked(s: &State, view: u16) -> bool {
    s.views.list.iter().any(|v| v.view == view && v.blocked)
}

/// The engine is missing here, and may be got from here.
pub(crate) fn may_get(s: &State) -> bool {
    let engine = s.browser.engine.as_ref().filter(|_| s.model.local);
    engine.is_some_and(|e| matches!(e.has(), EngineHas::Absent { .. } | EngineHas::Failed { .. }))
}

/// Gets it: the person pressed.
pub(crate) fn get_engine(s: &State) {
    let waker = s.waker.clone().unwrap_or_else(|| Arc::new(|| {}));
    if let Some(engine) = &s.browser.engine {
        engine.set_on(true);
        engine.install(waker);
    }
}

/// Shows the tabs that are open.
pub(crate) fn list(s: &mut State) {
    let v = &mut s.views;
    v.under = None;
    (v.page, v.results, v.open, v.saved, v.fresh) = (true, false, None, None, false);
}

/// Shows all the results, from anywhere: over whatever is on screen.
pub(crate) fn results(s: &mut State, now: f64) {
    open(s, now, None, None);
    s.views.results = true;
}

/// A new tab, which waits for its address.
pub(crate) fn new(s: &mut State, tx: &mut Tx) {
    open(s, tx.clock(), None, None);
    let v = &mut s.views;
    (v.fresh, v.refused, v.trouble) = (true, false, None);
    v.address.text.clear();
    tabs::focus_when_shown(s, tx, "view-new-address", false);
}

/// The one that is looked at, of the Host or of this window.
pub(crate) fn looked_at(s: &State) -> Option<&ViewInfo> {
    let all = s.model.live_views.iter();
    all.into_iter().find(|v| Some(v.view) == s.views.open)
}

/// The design that the agent of this conversation, or a helper of it, draws in: the last one.
pub(crate) fn drawn_in<'a>(s: &'a State, key: &str) -> Option<&'a ViewInfo> {
    let helps = |of: &str| {
        let info = s.model.session(of);
        info.is_some_and(|i| i.parent.as_deref() == Some(key))
    };
    let mut all = s.views.list.iter().rev();
    all.find(|v| v.design.is_some() && v.drawn.as_deref().is_some_and(|of| of == key || helps(of)))
}

/// The same, while it is on screen beside the open conversation.
pub(crate) fn beside(s: &State) -> Option<u16> {
    let key = s.model.open.as_deref()?;
    let there = panel::is_visible(s, Pane::Design) && s.inside.design.large.is_none();
    drawn_in(s, key).filter(|_| there).map(|v| v.view)
}

/// A design comes beside the conversation by itself when its agent draws in it, once: one that was closed stays closed. It takes the place of no
/// plan that waits, and with no room beside the conversation it does not cover it.
fn brings(s: &mut State) -> bool {
    let Some(key) = s.model.open.clone() else {
        return false;
    };
    let Some(no) = drawn_in(s, &key).map(|v| v.view) else {
        return false;
    };
    let of = (key.clone(), no);
    if s.inside.designs.contains(&of)
        || !s.beside_fits.borrow().contains(&key)
        || s.term.focused
        || panel::covered(s)
        || panel::page(s).is_some()
        || panel::is_visible(s, Pane::Artifact) && crate::artifacts::plan_waits(s, &key)
    {
        return false;
    }
    s.inside.designs.insert(of);
    panel::show(s, Pane::Design);
    true
}

/// The lists have the views of the Host and the ones of this window. Whether something in them moved.
pub(crate) fn tells(s: &mut State, now: f64) -> bool {
    let all = || s.views.list.iter().cloned().chain(browser::listed(s));
    if all().eq(s.model.live_views.iter().cloned()) {
        return false;
    }
    let all = all().collect();
    s.send(now, Act::LiveViews(all))
}

/// Opens the new tab at what was written. An address of this computer is a view of the Host, for the conversation of the project that is on
/// screen, or for its orchestrator; any other, and a search, is a tab of the person's, where there may be one.
pub fn go_new(s: &mut State, now: f64) {
    let Ok(url) = moe_core::web::agent_address(&s.views.address.text) else {
        let words = s.views.address.text.trim().to_string();
        if words.is_empty() || !browser::may_open(s) {
            s.views.refused = true;
            return;
        }
        s.views.address.text.clear();
        return browser::open(s, now, &words);
    };
    let of = s.model.focused().map(String::from);
    let session_id = of.and_then(|of| {
        let open = s.model.open.as_deref().and_then(|id| s.model.session(id));
        let open = open.filter(|i| tree::project_of(i, s.model.grouped()) == of);
        let one = open.or_else(|| crate::project::orchestrator(s, &of));
        one.map(|i| i.session_id.clone())
    });
    s.views.trouble = None;
    if let Some(client) = s.client.0.as_mut() {
        let id = client.send(Command::OpenView {
            url,
            session_id,
            shape: shape_of(s.views.phone),
        });
        let had = s.views.list.iter().map(|v| v.view).collect();
        s.views.opens = Some((id, had));
    }
}

/// The pictures of what is on screen: of each step of the one that is open, or one of each at the top of the list.
fn pictures(s: &mut State, now: f64) -> bool {
    if !s.views.page || !s.views.results {
        return false;
    }
    let all: Vec<String> = match &s.views.saved {
        Some(v) => {
            let steps = s.model.saved_steps(v.id).and_then(|l| l.shown());
            let steps = steps.into_iter().flatten();
            steps.filter_map(|p| p.picture.clone()).collect()
        }
        None => {
            let top = s.model.saved_views().iter().take(THUMBS);
            top.filter_map(|v| v.picture.clone()).collect()
        }
    };
    let all = all.into_iter().map(Shown::Content);
    let new: Vec<_> = all.filter(|p| !s.model.pictures.contains_key(p)).collect();
    new.into_iter()
        .fold(false, |changed, p| changed | s.send(now, Act::Show(p)))
}

/// The step that is looked at: the first that failed, until another is chosen, or else the last that has a picture.
pub(crate) fn step(s: &State, steps: &[SavedStep]) -> usize {
    let last = steps.len().saturating_sub(1);
    let says = steps.iter().position(|s| s.ok == Some(false));
    let says = says.or_else(|| steps.iter().rposition(|s| s.picture.is_some()));
    s.views.step.or(says).unwrap_or(last).min(last)
}

pub(crate) fn go_to_step(s: &mut State, tx: &mut Tx, n: usize) {
    s.views.step = Some(n);
    // Only where the list has a place of its own: in a small window it is under the picture, which would leave.
    let list = tabs::part(s, "result-steps");
    tx.scroll_into_view_in(list, format!("step-{}", n + 1));
}

/// The arrows on the list of steps. The keyboard goes with the step.
pub(crate) fn walk_steps(s: &mut State, tx: &mut Tx, ev: &KeyEvent) -> bool {
    let Some(steps) = steps(s) else { return false };
    let (at, last) = (step(s, steps), steps.len().saturating_sub(1));
    let to = match ev.key {
        Key::Up => at.saturating_sub(1),
        Key::Down => (at + 1).min(last),
        Key::Home => 0,
        Key::End => last,
        _ => return false,
    };
    go_to_step(s, tx, to);
    tabs::focus(s, tx, format!("step-{}", to + 1), true);
    true
}

/// The steps of the result that is open, once they are here.
fn steps(s: &State) -> Option<&Vec<SavedStep>> {
    let saved = s.views.saved.as_ref().filter(|_| s.views.page)?;
    s.model.saved_steps(saved.id)?.shown()
}

/// Before each frame: when the steps come, the list goes to the one that says most.
pub(crate) fn settle(s: &mut State, tx: &mut Tx) {
    if s.views.step.is_none()
        && let Some(steps) = steps(s)
    {
        let at = step(s, steps);
        go_to_step(s, tx, at);
    }
}

/// The project a view is of: its own, or the one of the conversation that opened it.
pub(crate) fn project_of(s: &State, view: &ViewInfo) -> Option<String> {
    let m = &s.model;
    let talk = || view.session_id.as_ref().and_then(|id| m.session(id));
    let theirs = || talk().map(|t| tree::project_of(t, m.grouped()));
    view.project.clone().or_else(theirs)
}

/// Shows one, over whatever is on screen, in the project it is of. Leaving it goes back to what was there.
pub fn show(s: &mut State, now: f64, id: ViewId) {
    let saved = s.model.saved_views().iter();
    let (open, saved) = match id {
        ViewId::Live(no) => (Some(no), None),
        ViewId::Saved(id) => (None, saved.into_iter().find(|v| v.id == id).cloned()),
    };
    let under = (!s.views.page).then(|| Under {
        focus: s.model.focus.clone(),
        inbox: s.inbox,
        home: s.home,
        list: s.list,
        shelf: s.files.shelf,
    });
    let view = s.model.live_views.iter().find(|v| Some(v.view) == open);
    let of = view.and_then(|v| project_of(s, v));
    s.model.follow(of);
    self::open(s, now, open, saved);
    if under.is_some() {
        s.views.under = under;
    }
}

pub(crate) fn open(s: &mut State, now: f64, open: Option<u16>, saved: Option<SavedView>) {
    let read = saved.as_ref().zip(s.model.focused());
    let read = read.map(|(v, of)| Read::SavedView(of.into(), v.id));
    crate::board::leave(s);
    crate::settings::form::close(s);
    // From the list of them, what that one is over stays under it.
    if !s.views.page {
        (s.inbox, s.home, s.list, s.files.shelf) = (false, false, false, None);
    }
    let v = &mut s.views;
    if !v.page {
        v.under = None;
    }
    v.results = saved.is_some();
    v.step = None;
    (v.page, v.open, v.saved, v.fresh) = (true, open, saved, false);
    if let Some(read) = read {
        s.send(now, Act::Again(read));
    }
}

/// From one back to what it came over, or to the list of them when it was chosen there; and from the list away. Whether there was anything to
/// leave.
pub(crate) fn leave(s: &mut State) -> bool {
    let v = &mut s.views;
    let fresh = std::mem::take(&mut v.fresh);
    let one = v.page && (v.open.take().is_some() | v.saved.take().is_some() | fresh);
    let Some(under) = v.under.take().filter(|_| one) else {
        return one || std::mem::take(&mut v.page);
    };
    v.page = false;
    s.model.focus = under.focus;
    (s.inbox, s.home, s.list) = (under.inbox, under.home, under.list);
    s.files.shelf = under.shelf;
    true
}

/// Words an input method finished, for the page that has the keyboard: accents and the like.
pub(crate) fn composed(s: &mut State, ime: &Ime) -> bool {
    let here = (s.views.page || beside(s).is_some()) && s.views.focused;
    if let (Ime::Commit(words), true) = (ime, here) {
        s.views.input(Input::Text(words.to_string()));
    }
    here
}

/// Before each frame.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    let came = pictures(s, now) | brings(s);
    let whole = s.views.open.filter(|no| s.views.page && *no < OWN);
    let here = whole.or_else(|| beside(s)).map(|no| (no, s.views.room));
    // The Host sends one at a time: the one of the active tab, or else the first that is on the screen.
    let wanted = here.or_else(|| {
        s.tabs
            .view_beside(&tabs::pages_beside(s), &s.model.columns.all)
    });
    let (wanted, room) = wanted.unzip();
    // The engine's surface is of this computer's pages only.
    let waker = s.waker.clone().filter(|_| s.model.local);
    let Some(client) = s.client.0.as_mut() else {
        return came;
    };
    let decoder = s.decoder.as_ref();
    came | s
        .views
        .follow(client.as_mut(), decoder, waker, wanted, room.flatten())
}

/// Sends a command about the views, or an act on the one that is open.
pub(crate) fn send(s: &mut State, command: Command) {
    if let Some(client) = s.client.0.as_mut() {
        client.send(command);
    }
}

pub(crate) fn act(s: &mut State, act: ViewAct) {
    if let Some(client) = s.client.0.as_mut() {
        s.views.act(client.as_mut(), act);
    }
}

#[cfg(test)]
#[path = "views_tests.rs"]
mod tests;
