//! The Design panel (`moe-ui`, `design.rs`): the document, the page and the frame a person looks at, the layer they picked and what they say of
//! it. The arithmetic is `moe_core::design`.

use moe_core::design::{
    Layer, Zoom, drawn_scale, hit, large_scale, thumb_scale, to_page, zoom_step,
};
use moe_core::tiles::Pane;
use moe_kit::{FRAME_FIRST_H, FRAME_H, FRAME_STEP};
use moe_proto::{Command, Design, DesignComment, DesignOpened, DesignPageFrame};
use rune::{TextEdit, Tx};

use crate::app::{State, Surface};
use crate::attach::{self, Source};
use crate::beside::{Ask, Of};
use crate::inside::Words;
use crate::model::Event;
use crate::panel::{self, is_visible};
use crate::tree::project_of;
use crate::view::composer::focus_box;

/// As the current interface: a page may have hundreds.
pub(crate) const FRAMES: usize = 40;

pub struct Form {
    project: String,
    /// `None`: the one in front in the program of designs.
    pub doc: Option<String>,
    pub page: Option<i64>,
    /// How tall the frames of the grid are.
    pub high: f32,
    /// The frame shown large.
    pub large: Option<Large>,
    /// The comment that is open.
    pub thread: Option<i64>,
    pub(crate) reply: Words,
    pub(crate) new: Words,
    /// A design was asked to open and this window has no address for its page.
    pub no_door: bool,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            project: String::new(),
            doc: None,
            page: None,
            high: FRAME_FIRST_H,
            large: None,
            thread: None,
            reply: Words::default(),
            new: Words::default(),
            no_door: false,
        }
    }
}

pub struct Large {
    pub frame: i64,
    pub zoom: Zoom,
    /// The room it is drawn in, as the last view had it.
    pub(crate) room: (f32, f32),
    /// Where the pointer is on it, in the page.
    over: Option<(f64, f64)>,
    pub picked: Option<i64>,
    pub commenting: bool,
    /// Where the new comment goes, in the page.
    pub spot: Option<(f64, f64)>,
    pub resolved: bool,
}

/// What the panel is about: the project of the open conversation, or the one something was opened of.
pub fn project(s: &State) -> Option<String> {
    if s.inside.design.large.is_some() {
        return Some(s.inside.design.project.clone());
    }
    let info = s.model.session(s.model.open.as_deref()?)?;
    Some(project_of(info, s.model.grouped()))
}

pub fn design(s: &State) -> Option<&Design> {
    let (form, model) = (&s.inside.design, &s.model);
    model.beside.design(&project(s)?, form.doc.as_deref())
}

/// The page on screen: the one that was chosen, the one in use there, or the first.
pub fn page<'a>(form: &Form, d: &'a Design) -> Option<&'a moe_proto::DesignPage> {
    let find = |id: i64| d.pages.iter().find(|p| p.id == id);
    let chosen = form.page.and_then(find);
    chosen.or_else(|| find(d.current_page?)).or(d.pages.first())
}

/// This frame, on whatever page it is.
pub fn frame(d: &Design, id: i64) -> Option<(i64, &DesignPageFrame)> {
    let all = d.pages.iter();
    let mut all = all.flat_map(|p| p.frames.iter().map(|f| (p.id, f)));
    all.find(|(_, f)| f.id == id)
}

pub fn of(s: &State, d: &Design, frame: i64) -> Of {
    Of {
        project: project(s).unwrap_or_default(),
        doc: d.doc.clone(),
        frame,
        revision: d.revision,
    }
}

/// How sharp the frame is drawn in the grid, and large.
pub fn grid_scale(form: &Form, f: &DesignPageFrame) -> f32 {
    thumb_scale(f.width, f.height, form.high)
}

pub fn scale(large: &Large, f: &DesignPageFrame) -> f32 {
    let frame = (f.width, f.height);
    if large.room.0 <= 0.0 {
        return large_scale(f.width, f.height);
    }
    let wide = moe_core::design::drawn(frame, large.room, large.zoom).0;
    drawn_scale(frame, large.room, wide)
}

/// The comments of the frame, in the order of their numbers.
pub fn threads(d: &Design, frame: i64) -> Vec<&DesignComment> {
    let all = d.comments.iter();
    all.filter(|c| c.frame == Some(frame)).collect()
}

/// The open comments with no place on a frame.
pub fn loose(d: &Design) -> Vec<&DesignComment> {
    let placed = |c: &&DesignComment| {
        c.at.is_some() && c.frame.is_some_and(|f| frame(d, f).is_some()) && d.live
    };
    let all = d.comments.iter().filter(|c| !c.resolved);
    all.filter(|c| !placed(c)).collect()
}

/// What is read while it is on screen.
pub fn follow(s: &mut State, asks: &mut Vec<Ask>) -> bool {
    let shown = is_visible(s, Pane::Design);
    if s.surface != Some(Surface::Frame) {
        s.inside.design.large = None;
    }
    let form = &mut s.inside.design;
    let mut changed = form.reply.settle(&s.model);
    if form.new.settle(&s.model) {
        changed = true;
        // Refused, it stays where it was, to be sent again.
        if form.new.is_empty()
            && let Some(large) = &mut form.large
        {
            large.spot = None;
        }
    }
    let Some(project) = project(s).filter(|_| shown || s.inside.design.large.is_some()) else {
        return changed;
    };
    if s.inside.design.project != project {
        let high = s.inside.design.high;
        s.inside.design = Form {
            project: project.clone(),
            high,
            ..Form::default()
        };
        changed = true;
    }
    let form = &s.inside.design;
    asks.push(Ask::DesignFiles(project.clone()));
    asks.push(Ask::Design(project, form.doc.clone()));
    let Some(d) = design(s) else { return changed };
    if let Some(large) = &form.large
        && let Some((_, f)) = frame(d, large.frame)
    {
        let of = of(s, d, f.id);
        asks.push(Ask::shot(of.clone(), scale(large, f)));
        if d.live {
            asks.push(Ask::Layers(of.clone()));
            asks.extend(large.picked.map(|layer| Ask::Facts(of, layer)));
        }
    }
    if shown && let Some(p) = page(form, d) {
        for f in p.frames.iter().take(FRAMES) {
            let shot = Ask::shot(of(s, d, f.id), grid_scale(form, f));
            if !asks.contains(&shot) {
                asks.push(shot);
            }
        }
    }
    changed
}

pub fn choose_doc(s: &mut State, doc: String) {
    let form = &mut s.inside.design;
    (form.doc, form.page, form.thread) = (Some(doc), None, None);
}

/// The frames of the grid, one step larger or smaller.
pub fn grow(s: &mut State, larger: bool) {
    let high = &mut s.inside.design.high;
    let next = if larger {
        *high * FRAME_STEP
    } else {
        *high / FRAME_STEP
    };
    *high = next.clamp(FRAME_H.0, FRAME_H.1);
}

/// Asks for everything again, also for what was refused.
pub fn refresh(s: &mut State, now: f64) {
    let design = |a: &Ask| matches!(a, Ask::Design(..) | Ask::Shot(..) | Ask::Layers(_));
    s.model.beside.again(now, design);
}

#[derive(Clone, Copy)]
pub enum Size {
    Larger,
    Smaller,
    Fit,
    Real,
}

/// The large frame in this room.
pub fn resize(s: &mut State, room: (f32, f32), to: Size) {
    let on = s.inside.design.large.as_ref().map(|l| l.frame);
    let Some(size) = on.and_then(|id| {
        let (_, f) = frame(design(s)?, id)?;
        Some((f.width, f.height))
    }) else {
        return;
    };
    if let Some(large) = &mut s.inside.design.large {
        large.room = room;
        large.zoom = match to {
            Size::Larger => zoom_step(size, room, large.zoom, true),
            Size::Smaller => zoom_step(size, room, large.zoom, false),
            Size::Fit => Zoom::Fit(0),
            Size::Real => Zoom::Real,
        };
    }
}

pub fn open(s: &mut State, frame: i64) {
    s.inside.design.large = Some(Large {
        frame,
        zoom: Zoom::Fit(0),
        room: (0.0, 0.0),
        over: None,
        picked: None,
        commenting: false,
        spot: None,
        resolved: false,
    });
    s.inside.design.thread = None;
    s.surface = Some(Surface::Frame);
}

/// Opens a frame that something else names: a card of the conversation, or a card of the board to be compared with what was made.
pub fn open_ref(s: &mut State, project: String, doc: String, frame: i64, layer: Option<i64>) {
    let form = &mut s.inside.design;
    if form.project != project {
        *form = Form {
            high: form.high,
            project,
            ..Form::default()
        };
    }
    (form.doc, form.page) = (Some(doc), None);
    panel::show(s, Pane::Design);
    open(s, frame);
    if let Some(large) = &mut s.inside.design.large {
        large.picked = layer;
    }
}

/// The same for one of the open conversation.
pub fn open_here(s: &mut State, m: &moe_core::DesignMeta) {
    if let Some(project) = project(s) {
        let layer = m.layer.as_ref().map(|l| l.0);
        open_ref(s, project, m.doc.clone(), m.frame, layer);
    }
}

fn layers(s: &State) -> Option<&[moe_proto::DesignLayer]> {
    let large = s.inside.design.large.as_ref()?;
    let all = s.model.beside.layers(&of(s, design(s)?, large.frame))?;
    // The frame itself is the first: without it nothing has a place.
    let first = all.layers.first()?;
    (first.id == large.frame).then_some(&all.layers)
}

fn boxed(l: &moe_proto::DesignLayer) -> Layer {
    Layer {
        id: l.id,
        name: l.name.clone(),
        kind: l.kind.clone(),
        x: l.x,
        y: l.y,
        w: l.w,
        h: l.h,
    }
}

pub fn boxes(s: &State) -> Vec<Layer> {
    layers(s).unwrap_or_default().iter().map(boxed).collect()
}

/// The layer under the pointer.
pub fn under(s: &State, boxes: &[Layer]) -> Option<usize> {
    let large = s.inside.design.large.as_ref()?;
    let (x, y) = large.over.filter(|_| !large.commenting)?;
    hit(boxes, x, y)
}

/// The pointer is there on the drawn frame, which is this large.
pub fn over(s: &mut State, (x, y): (f32, f32), (w, h): (f32, f32)) {
    let Some(at) = layers(s).and_then(|l| l.first()).map(|root| {
        let (local, shown) = ((x.into(), y.into()), (w.into(), h.into()));
        to_page((root.x, root.y), (root.w, root.h), shown, local)
    }) else {
        return;
    };
    if let Some(large) = &mut s.inside.design.large {
        large.over = Some(at);
    }
}

/// A press where the pointer is: picks the layer, or puts the new comment there.
pub fn press(s: &mut State) {
    let all = boxes(s);
    let form = &mut s.inside.design;
    let Some(large) = &mut form.large else { return };
    let Some((x, y)) = large.over else { return };
    form.thread = None;
    if large.commenting {
        large.spot = Some((x, y));
    } else {
        large.picked = hit(&all, x, y).map(|n| all[n].id);
    }
}

pub fn turn_commenting(s: &mut State) {
    if let Some(large) = &mut s.inside.design.large {
        large.commenting = !large.commenting;
        large.spot = None;
    }
}

pub fn turn_thread(s: &mut State, id: i64) {
    let form = &mut s.inside.design;
    form.thread = (form.thread != Some(id)).then_some(id);
    form.reply = Words::default();
    if let Some(large) = &mut form.large {
        large.spot = None;
    }
}

/// The project and the document a change is about.
fn target(s: &State) -> Option<(String, String)> {
    Some((project(s)?, design(s)?.doc.clone()))
}

fn sent(words: &Words) -> Option<String> {
    words.ready().then(|| words.edit.text.trim().to_string())
}

pub fn comment(s: &mut State, now: f64) {
    let Some(large) = &s.inside.design.large else {
        return;
    };
    let on = design(s).and_then(|d| frame(d, large.frame));
    let ready = on.map(|o| o.0).zip(large.spot).zip(target(s));
    let (Some(((page, (x, y)), (project, doc))), Some(text)) = (ready, sent(&s.inside.design.new))
    else {
        return;
    };
    let command = Command::AddDesignComment {
        project,
        doc,
        page,
        frame: large.frame,
        x,
        y,
        text,
    };
    s.send(now, Event::Write(command));
    s.inside.design.new.went(s.model.last_write);
}

pub fn reply(s: &mut State, now: f64) {
    let form = &s.inside.design;
    let (Some(comment), Some(text), Some((project, doc))) =
        (form.thread, sent(&form.reply), target(s))
    else {
        return;
    };
    let command = Command::ReplyDesignComment {
        project,
        doc,
        comment,
        text,
    };
    s.send(now, Event::Write(command));
    s.inside.design.reply.went(s.model.last_write);
}

pub fn resolve(s: &mut State, now: f64, comment: i64, resolved: bool) {
    if let Some((project, doc)) = target(s) {
        let command = Command::ResolveDesignComment {
            project,
            doc,
            comment,
            resolved,
        };
        s.send(now, Event::Write(command));
    }
}

/// On the screen of the Host's computer, so only a window there may.
pub fn preview(s: &mut State, now: f64) {
    if let Some((project, doc)) = target(s) {
        s.send(now, Event::Write(Command::PreviewDesign { project, doc }));
    }
}

/// Takes the frame that is large, or the layer that was picked on it, to the message being written: its picture, and where it is.
pub fn take(s: &mut State, tx: &mut Tx) {
    let Some((words, picture)) = reference(s) else {
        return;
    };
    if !s.model.add_words(&words) {
        return;
    }
    if let Some(picture) = picture {
        attach::attach(s, tx.clock(), vec![Source::Image(picture)]);
    }
    s.surface = None;
    focus_box(s, tx);
}

fn reference(s: &State) -> Option<(String, Option<moe_core::Img>)> {
    let (d, large) = (design(s)?, s.inside.design.large.as_ref()?);
    let (_, f) = frame(d, large.frame)?;
    let name = d.docs.iter().find(|x| x.id == d.doc);
    let name = name.map_or("", |x| x.name.as_str());
    let of = of(s, d, f.id);
    let picture = s.model.beside.shot(&of, scale(large, f)).cloned();
    let id = f.id.to_string();
    let layer = large
        .picked
        .and_then(|id| layers(s)?.iter().find(|l| l.id == id));
    let Some(l) = layer else {
        let words = &[
            ("doc", name.into()),
            ("frame", f.name.as_str().into()),
            ("id", id.into()),
        ];
        return Some((s.i18n.ta("design-ref", words), picture));
    };
    let facts = s.model.beside.facts(&of, l.id).unwrap_or_default();
    let facts = if facts.is_empty() {
        String::new()
    } else {
        format!(", {facts}")
    };
    let words = &[
        ("doc", name.into()),
        ("frame", f.name.as_str().into()),
        ("fid", id.into()),
        ("layer", l.name.as_str().into()),
        ("id", l.id.to_string().into()),
        ("facts", facts.into()),
    ];
    Some((s.i18n.ta("design-ref-layer", words), picture))
}

pub fn new_edit(s: &mut State) -> &mut TextEdit {
    &mut s.inside.design.new.edit
}

pub fn reply_edit(s: &mut State) -> &mut TextEdit {
    &mut s.inside.design.reply.edit
}

/// The address of a design's page, as a browser at `origin` opens it: the socket goes in the fragment, which no server sees.
pub fn page_address(origin: &str, o: &DesignOpened) -> String {
    let socket = format!("{}{}", origin.replacen("http", "ws", 1), o.socket);
    let mut join = String::new();
    for b in socket.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            join.push(char::from(b));
        } else {
            join.push_str(&format!("%{b:02X}"));
        }
    }
    format!("{origin}{}#join={join}", o.page)
}

/// Takes the person to the page: this very tab in a browser, the system's browser from a window on this computer.
pub(crate) fn show_page(s: &mut State, tx: &mut Tx, o: &DesignOpened) {
    s.inside.design.no_door = false;
    if let Some((origin, go)) = &s.web {
        return go(&page_address(origin, o));
    }
    let Some(local) = &o.local else {
        s.inside.design.no_door = true;
        return;
    };
    let address = page_address(&format!("http://{local}"), o);
    if let Err(error) = tx.open_url(&address) {
        tracing::warn!(%error, "the design's page did not open");
        s.inside.design.no_door = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_address_carries_the_socket_escaped_in_its_fragment() {
        let o = DesignOpened {
            page: "/view/design/embed".into(),
            socket: "/view/s/t1/?file=f&token=k".into(),
            local: None,
            edit: false,
        };
        assert_eq!(
            page_address("https://moe.example", &o),
            "https://moe.example/view/design/embed#join=wss%3A%2F%2Fmoe.example%2Fview%2Fs%2Ft1%2F%3Ffile%3Df%26token%3Dk"
        );
    }
}
