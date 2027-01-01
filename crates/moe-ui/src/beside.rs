//! What the panels beside the conversation read (card MOE-1221, ADR 0166): the manager, Design, the plugins and the side chat. One slot for each
//! thing asked, whatever panel it is for. A panel says every turn what it shows ([`Beside::show`]); that is asked for, and asked again while it
//! is on screen, because no event tells of any of it.

use std::collections::HashMap;

use moe_core::Img;
use moe_core::design::{cache_key, keyed_scale};
use moe_proto::{
    Command, Design, DesignComments, DesignFiles, DesignImage, DesignLayers, DiskSizes, MachineUse,
    MessageReply, PluginActed, PluginUi, PluginView, Reply, SideChat, TermScreen,
};
use rune::machine::{Attempt, Effects};

use crate::load::{Load, LoadError};
use crate::manager::streaks;
use crate::model::{DESIGN_AFTER, Effect, Fetch, Model, Patience, Read, USE_AFTER, decode};
use crate::talk::Picture;

/// Pictures of a design asked for at once: the program of designs draws them one by one.
const SHOTS: usize = 3;

/// A frame of a design as it was at `revision`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Of {
    pub project: String,
    pub doc: String,
    pub frame: i64,
    pub revision: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Ask {
    /// What every process costs, and the worktrees.
    Use,
    /// How large the worktrees and the build folders are. It may take minutes, so only the person asks for it.
    Disk,
    /// The documents, the pages and the comments of the design of this project, on this document or on the one in use.
    Design(String, Option<String>),
    /// The `.figcraft` files of this project, for the editor that runs in a page.
    DesignFiles(String),
    /// A frame drawn at this scale, in hundredths.
    Shot(Of, u32),
    Layers(Of),
    /// The style of this layer. The Host also selects it in the program of designs.
    Facts(Of, i64),
    /// What the plugins draw around this session, and one of their screens.
    Plugins(String),
    Screen(String, String),
    /// The session that talks beside this one.
    Side(String),
    /// What is on the screen of this tab of the Terminal, for the step that typed in it.
    Tab(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Answer {
    Use(MachineUse),
    Disk(DiskSizes),
    Design(Design),
    DesignFiles(DesignFiles),
    Shot(Img),
    Layers(DesignLayers),
    Facts(String),
    Plugins(PluginUi),
    Screen(PluginView),
    Side(SideChat),
    Tab(TermScreen),
}

impl Ask {
    pub fn shot(of: Of, scale: f32) -> Self {
        let (.., hundredths) = cache_key(&of.doc, of.frame, of.revision, scale);
        Ask::Shot(of, hundredths)
    }

    pub fn command(&self) -> Command {
        match self.clone() {
            Ask::Use => Command::GetMachineUse,
            Ask::Disk => Command::MeasureDisk,
            Ask::Design(project, doc) => Command::GetDesign { project, doc },
            Ask::DesignFiles(project) => Command::ListDesignFiles { project },
            Ask::Shot(of, scale) => Command::RenderDesign {
                project: of.project,
                doc: of.doc,
                frame: of.frame,
                scale: keyed_scale(scale),
            },
            Ask::Layers(of) => Command::GetDesignLayers {
                project: of.project,
                doc: of.doc,
                frame: of.frame,
            },
            Ask::Facts(of, layer) => Command::PickDesignLayer {
                project: of.project,
                doc: of.doc,
                layer,
            },
            Ask::Plugins(session) => Command::GetPluginUi {
                session_id: Some(session),
            },
            Ask::Screen(plugin, id) => Command::GetPluginView { plugin, id },
            Ask::Side(session_id) => Command::GetSideChat { session_id },
            Ask::Tab(tab) => Command::ReadTerm {
                tab,
                since: None,
                wait_ms: None,
            },
        }
    }

    fn read(&self, reply: Reply) -> Result<Answer, LoadError> {
        Ok(match self {
            Ask::Use => Answer::Use(decode(reply)?),
            Ask::Disk => Answer::Disk(decode(reply)?),
            Ask::Design(..) => Answer::Design(decode(reply)?),
            Ask::DesignFiles(_) => Answer::DesignFiles(decode(reply)?),
            Ask::Shot(..) => {
                let image: DesignImage = decode(reply)?;
                let img = Img::from_b64("image/png", &image.data);
                Answer::Shot(img.ok_or_else(|| LoadError::Unreadable("a bad picture".into()))?)
            }
            Ask::Layers(_) => Answer::Layers(decode(reply)?),
            Ask::Facts(..) => Answer::Facts(decode::<MessageReply>(reply)?.message),
            Ask::Plugins(_) => Answer::Plugins(decode(reply)?),
            Ask::Screen(..) => Answer::Screen(decode(reply)?),
            Ask::Side(_) => Answer::Side(decode(reply)?),
            Ask::Tab(_) => Answer::Tab(decode(reply)?),
        })
    }

    /// How long after an answer it is asked again, while it is on screen.
    fn every(&self) -> Option<f64> {
        match self {
            Ask::Use | Ask::Plugins(_) | Ask::Screen(..) | Ask::Tab(_) => Some(USE_AFTER),
            Ask::Design(..) => Some(DESIGN_AFTER),
            _ => None,
        }
    }

    /// It is of one revision of a design, and useless after it.
    fn is_drawn(&self) -> bool {
        matches!(self, Ask::Shot(..) | Ask::Layers(_) | Ask::Facts(..))
    }
}

/// No plugin draws anything, as in most conversations.
fn is_bare(ui: &PluginUi) -> bool {
    ui.bands.is_empty() && ui.views.is_empty() && ui.busy.is_empty() && ui.agent_band.is_none()
}

#[derive(Debug, Default)]
struct Slot {
    fetch: Fetch<Answer>,
    /// When it is asked for, or asked again. `None` while it is on its way, and after a refusal: then the person asks.
    at: Option<f64>,
}

#[derive(Debug, Default)]
pub struct Beside {
    slots: HashMap<Ask, Slot>,
    shown: Vec<Ask>,
    /// How long each owner of the manager has kept the processor busy, in samples.
    streaks: HashMap<String, u32>,
}

impl Beside {
    /// What the panels show from now on. What just came to the screen is asked for at once, whatever was known of it.
    pub fn show(&mut self, now: f64, asks: Vec<Ask>) {
        if self.shown == asks {
            return;
        }
        for ask in &asks {
            let new = !self.shown.contains(ask);
            let slot = self.slots.entry(ask.clone()).or_default();
            let known = ask.is_drawn() && slot.fetch.load.shown().is_some();
            if new && !known && slot.fetch.load.waiting_for().is_none() {
                slot.at = Some(now);
            }
        }
        self.shown = asks;
        self.let_go();
    }

    /// What was drawn of a design leaves with the screen, but not before what takes its place is here.
    fn let_go(&mut self) {
        let awaited = |a: &Ask| {
            let load = self.slots.get(a).map(|s| &s.fetch.load);
            a.is_drawn() && load.is_some_and(|l| l.shown().is_none() && l.error().is_none())
        };
        if self.shown.iter().any(awaited) {
            return;
        }
        let shown = &self.shown;
        self.slots.retain(|a, _| !a.is_drawn() || shown.contains(a));
    }

    pub fn get(&self, ask: &Ask) -> Option<&Fetch<Answer>> {
        self.slots.get(ask).map(|s| &s.fetch)
    }

    pub fn streak(&self, owner: &str) -> u32 {
        self.streaks.get(owner).copied().unwrap_or(0)
    }

    /// The last answer to `ask`, also while a newer one is on its way.
    pub fn answer(&self, ask: &Ask) -> Option<&Answer> {
        self.get(ask)?.shown()
    }

    pub fn used(&self) -> Option<&MachineUse> {
        match self.answer(&Ask::Use)? {
            Answer::Use(u) => Some(u),
            _ => None,
        }
    }

    pub fn disk(&self) -> Option<&DiskSizes> {
        match self.answer(&Ask::Disk)? {
            Answer::Disk(d) => Some(d),
            _ => None,
        }
    }

    pub fn design(&self, project: &str, doc: Option<&str>) -> Option<&Design> {
        let ask = Ask::Design(project.into(), doc.map(Into::into));
        match self.answer(&ask)? {
            Answer::Design(d) => Some(d),
            _ => None,
        }
    }

    /// The frame at this scale, or the sharpest there is of it meanwhile.
    pub fn shot(&self, of: &Of, scale: f32) -> Option<&Img> {
        let all = self.slots.iter().filter_map(|(a, slot)| match a {
            Ask::Shot(o, at) if o == of => match slot.fetch.shown() {
                Some(Answer::Shot(img)) => Some((*at, img)),
                _ => None,
            },
            _ => None,
        });
        let exact = Ask::shot(of.clone(), scale);
        let is = |at: u32| matches!(exact, Ask::Shot(_, scale) if scale == at);
        all.max_by_key(|(at, _)| (is(*at), *at)).map(|(_, img)| img)
    }

    pub fn layers(&self, of: &Of) -> Option<&DesignLayers> {
        match self.answer(&Ask::Layers(of.clone()))? {
            Answer::Layers(l) => Some(l),
            _ => None,
        }
    }

    pub fn facts(&self, of: &Of, layer: i64) -> Option<&str> {
        match self.answer(&Ask::Facts(of.clone(), layer))? {
            Answer::Facts(f) => Some(f),
            _ => None,
        }
    }

    pub fn plugins(&self, session: &str) -> Option<&PluginUi> {
        match self.answer(&Ask::Plugins(session.into()))? {
            Answer::Plugins(u) => Some(u),
            _ => None,
        }
    }

    pub fn screen(&self, plugin: &str, id: &str) -> Option<&PluginView> {
        match self.answer(&Ask::Screen(plugin.into(), id.into()))? {
            Answer::Screen(v) => Some(v),
            _ => None,
        }
    }

    /// The session beside this one, once there is one.
    pub fn side(&self, session: &str) -> Option<&str> {
        match self.answer(&Ask::Side(session.into()))? {
            Answer::Side(s) => s.session_id.as_deref(),
            _ => None,
        }
    }

    pub fn tab(&self, tab: &str) -> Option<&TermScreen> {
        match self.answer(&Ask::Tab(tab.into()))? {
            Answer::Tab(screen) => Some(screen),
            _ => None,
        }
    }

    /// How many tabs are here: a step is higher once its own is.
    pub fn tabs(&self) -> usize {
        let all = self.slots.values().filter_map(|s| s.fetch.shown());
        all.filter(|a| matches!(a, Answer::Tab(_))).count()
    }

    /// This picture is of a frame that is held here.
    pub fn has_picture(&self, picture: &Picture) -> bool {
        let mut all = self.slots.values();
        all.any(|s| matches!(s.fetch.shown(), Some(Answer::Shot(i)) if Picture::of(i) == *picture))
    }

    /// The Host said something newer without being asked: the answer to a write.
    pub fn put(&mut self, ask: Ask, answer: Answer) {
        self.slots.entry(ask).or_default().fetch.load = Load::Ready(answer);
    }

    /// The comments of a document, after one of them changed.
    pub fn comments(&mut self, project: &str, doc: &str, new: &DesignComments) {
        for (ask, slot) in &mut self.slots {
            if matches!(ask, Ask::Design(p, _) if p == project)
                && let Some(Answer::Design(d)) = slot.fetch.load.shown_mut()
                && d.doc == doc
            {
                d.comments.clone_from(&new.comments);
            }
        }
    }

    /// Something changed what this says: it is asked again at once if it is on screen.
    pub fn again(&mut self, now: f64, is: impl Fn(&Ask) -> bool) {
        for (_, slot) in self.slots.iter_mut().filter(|(a, _)| is(a)) {
            slot.at = Some(now);
        }
    }

    /// Whether the screen changes with it: asking again for what is shown does not.
    pub(crate) fn begin(&mut self, now: f64, ask: &Ask, attempt: Attempt) -> bool {
        let slot = self.slots.entry(ask.clone()).or_default();
        slot.at = None;
        let anew = slot.fetch.shown().is_none() || slot.fetch.load.error().is_some();
        slot.fetch.begin(attempt, now, Patience::Quiet);
        anew
    }

    /// The picture to be made ready, and whether the screen changes. `None` for a late answer.
    pub(crate) fn finish(
        &mut self,
        now: f64,
        ask: &Ask,
        attempt: Attempt,
        answer: Result<Reply, LoadError>,
    ) -> Option<(Option<Img>, bool)> {
        let slot = self.slots.get_mut(ask)?;
        let before = slot.fetch.shown().cloned();
        let slow = slot.fetch.patience == Patience::Slow;
        let answer = answer.and_then(|r| ask.read(r));
        let came = answer.is_ok();
        if !slot.fetch.load.finish(attempt, answer) {
            return None;
        }
        if came {
            // What asked for it while it was on its way still counts.
            let none = match slot.fetch.shown() {
                Some(Answer::Plugins(ui)) => is_bare(ui),
                // Its shell ended: nothing more comes.
                Some(Answer::Tab(screen)) => !screen.running,
                _ => false,
            };
            slot.at = slot.at.or(ask.every().filter(|_| !none).map(|e| now + e));
        }
        let changed = slow || !came || slot.fetch.shown() != before.as_ref();
        if let Some(Answer::Use(u)) = slot.fetch.shown().filter(|_| came) {
            self.streaks = streaks(&self.streaks, u);
        }
        let img = match slot.fetch.shown() {
            Some(Answer::Shot(img)) if came => Some(img.clone()),
            _ => None,
        };
        self.let_go();
        Some((img, changed))
    }

    /// What is to be asked now. Nothing the person does not see is.
    pub(crate) fn wanted(&self, now: f64) -> Vec<Ask> {
        let is_shot = |a: &&Ask| matches!(a, Ask::Shot(..));
        let out = self
            .slots
            .iter()
            .filter(|(a, s)| is_shot(a) && s.fetch.load.waiting_for().is_some());
        let mut room = SHOTS.saturating_sub(out.count());
        let due = self.shown.iter().filter(|a| {
            let slot = self.slots.get(a);
            slot.is_some_and(|s| {
                s.at.is_some_and(|at| now >= at) && s.fetch.load.waiting_for().is_none()
            })
        });
        let fits = due.filter(|a| {
            if !is_shot(a) {
                return true;
            }
            let fits = room > 0;
            room = room.saturating_sub(1);
            fits
        });
        fits.cloned().collect()
    }

    pub(crate) fn tick(&mut self, now: f64) -> bool {
        let mut changed = false;
        for slot in self.slots.values_mut() {
            changed |= slot.fetch.tick(now);
        }
        changed
    }

    /// `up`: the connection is there, so what is due can be asked for.
    pub(crate) fn due(&self, up: bool) -> Option<f64> {
        let waits = self.slots.values().filter_map(|s| s.fetch.due());
        let shown = self.shown.iter().filter_map(|a| self.slots.get(a));
        // A picture that waits for its turn is asked for when another one arrives, which wakes the window by itself.
        let next = shown.filter(|s| up && s.fetch.load.waiting_for().is_none());
        let next = next.filter_map(|s| s.at);
        waits.chain(next).min_by(f64::total_cmp)
    }

    /// There is no connection to ask through: what would have been asked for the first time says so. True when the screen changes.
    fn unreachable(&mut self, now: f64) -> bool {
        let mut changed = false;
        for ask in &self.shown {
            let Some(slot) = self.slots.get_mut(ask) else {
                continue;
            };
            if slot.fetch.load.is_idle() && slot.at.is_some_and(|at| now >= at) {
                slot.at = None;
                slot.fetch.load = Load::Failed {
                    error: LoadError::Offline,
                    shown: None,
                };
                changed = true;
            }
        }
        changed
    }

    /// The connection is back: what was lost with it is asked again, when it is still on screen.
    pub(crate) fn linked(&mut self, now: f64) {
        for slot in self.slots.values_mut() {
            if slot.fetch.load.is_offline() {
                slot.at = Some(now);
            }
        }
    }

    /// The sessions that talk beside another one on screen.
    fn sides(&self) -> Vec<String> {
        let all = self.shown.iter().filter_map(|a| match a {
            Ask::Side(session) => self.side(session),
            _ => None,
        });
        all.map(Into::into).collect()
    }

    /// The Host did this: what the panels say is made to follow it.
    fn did(&mut self, now: f64, command: &Command) {
        match command {
            Command::EndProcess { .. } | Command::Stop { .. } => {
                self.again(now, |a| *a == Ask::Use);
            }
            Command::RemoveWorktree { card } => {
                if let Some(slot) = self.slots.get_mut(&Ask::Disk)
                    && let Some(Answer::Disk(d)) = slot.fetch.load.shown_mut()
                {
                    d.worktrees.retain(|w| w.card != *card);
                    d.builds.retain(|b| b.card != Some(*card));
                }
                self.again(now, |a| *a == Ask::Use);
            }
            // A download that brought it, and a copy that is a new file.
            Command::InstallDesignEditor | Command::SaveDesignFile { .. } => {
                self.again(now, |a| matches!(a, Ask::DesignFiles(_)));
            }
            Command::PressAgentBand { .. } | Command::RunPluginAction { .. } => {
                self.again(now, |a| matches!(a, Ask::Plugins(_) | Ask::Screen(..)));
            }
            _ => {}
        }
    }
}

impl Model {
    pub(crate) fn beside_came(
        &mut self,
        now: f64,
        ask: &Ask,
        attempt: Attempt,
        answer: Result<Reply, LoadError>,
    ) -> Effects<Effect> {
        if let Err(error) = &answer {
            tracing::info!(?ask, ?error, "what a panel asked for did not come");
        }
        let Some((img, changed)) = self.beside.finish(now, ask, attempt, answer) else {
            return Effects::none();
        };
        let mut effects = Effects::none();
        if let Some(img) = img {
            effects.push(Effect::Decode(Picture::of(&img), img));
        }
        if changed {
            effects.push(Effect::Redraw);
        }
        effects
    }

    /// What the panels need that nobody asked for yet.
    pub(crate) fn look_beside(&mut self, now: f64) -> Effects<Effect> {
        let mut effects = Effects::none();
        if self.cut_off() {
            if self.beside.unreachable(now) {
                effects.push(Effect::Redraw);
            }
            return effects;
        }
        for ask in self.beside.wanted(now) {
            effects.extend(self.ask(now, Read::Beside(ask)));
        }
        for side in self.beside.sides() {
            let held = self.conversations.get(&side);
            if held.is_none_or(|f| f.load.is_idle() || f.load.is_offline()) {
                effects.extend(self.ask(now, Read::Conversation(side)));
            }
        }
        effects
    }

    /// The conversations beside another one, whose wait shows as well.
    pub(crate) fn tick_beside(&mut self, now: f64) -> bool {
        let mut changed = self.beside.tick(now);
        for side in self.beside.sides() {
            let fetch = self.conversations.get_mut(&side);
            changed |= fetch.is_some_and(|f| f.tick(now));
        }
        changed
    }

    pub(crate) fn beside_due(&self) -> Option<f64> {
        let sides = self.beside.sides().into_iter();
        let sides = sides.filter_map(|s| self.conversations.get(&s)?.due());
        let own = self.beside.due(!self.cut_off());
        own.into_iter().chain(sides).min_by(f64::total_cmp)
    }

    /// What the answer to a write of a panel says.
    pub(crate) fn beside_did(
        &mut self,
        now: f64,
        command: &Command,
        reply: Reply,
    ) -> Effects<Effect> {
        self.beside.did(now, command);
        let unread = |error: LoadError| {
            tracing::warn!(
                ?error,
                kind = command.kind(),
                "an answer came back unreadable"
            );
        };
        match command {
            Command::SendSideChat { session_id, .. } => match decode::<SideChat>(reply) {
                Ok(side) => {
                    let ask = Ask::Side(session_id.clone());
                    self.beside.put(ask, Answer::Side(side));
                }
                Err(error) => unread(error),
            },
            Command::AddDesignComment { project, doc, .. }
            | Command::ReplyDesignComment { project, doc, .. }
            | Command::ResolveDesignComment { project, doc, .. } => {
                match decode::<DesignComments>(reply) {
                    Ok(new) => self.beside.comments(project, doc, &new),
                    Err(error) => unread(error),
                }
            }
            Command::RunPluginAction { .. } => match decode::<PluginActed>(reply) {
                Ok(acted) => {
                    let mut effects = Effects::none();
                    for effect in acted.effects {
                        effects.push(Effect::Plugin(effect));
                    }
                    return effects;
                }
                Err(error) => unread(error),
            },
            _ => {}
        }
        Effects::none()
    }
}

#[cfg(test)]
#[path = "beside_tests.rs"]
mod tests;
