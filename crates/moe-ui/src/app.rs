//! The window: its state, the turn that moves messages between the Host and the [`model`](crate::model), and the Rune app around them.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use moe_core::Img;
use moe_core::tiles::{Pane, Placement};
use moe_i18n::{I18n, Lang};
use moe_kit::check::watch;
use moe_kit::floating::Glass;
use moe_kit::lens::LensCompositor;
use moe_kit::motion::Feel;
use moe_kit::talk::outgrows;
use moe_kit::tree::Drop as DropAt;
use moe_kit::{
    AMBIENT_RATE, CHROME, FACE_LG, PICTURE_MOST, PICTURE_SHARP, PROJECT_ICON, UNFOCUSED_RATE,
    WINDOW, WINDOW_MIN, icons,
};
use moe_proto::Event as Wire;
use moe_proto::client::Client;
use moe_proto::{Command, Lane};
use rune::{
    App, AppSpec, GpuBudget, Image, ImageCache, ImageLimits, SurfaceFit, TextEdit, Tx, WakeKey,
    Waker,
};
use rune_kit::ImageZoom;

use crate::acts::{self, Disk, Job, Thing, To};
use crate::attach::{self, Brought};
use crate::board;
use crate::browser::Browser;
use crate::changes;
use crate::columns::Columns;
use crate::commands::on_key;
use crate::design;
use crate::fixture::moves::{self, Show};
use crate::fixture::overview::{Goes, Shows};
use crate::fixture::{self, Scenario};
use crate::held::{self, Held};
use crate::inside::Inside;
use crate::machines;
use crate::model::{Effect, Event, Model, Read, step};
use crate::panel;
use crate::parts::part;
use crate::plugins;
use crate::project::{self, Asked};
use crate::reading::{self, Reading};
use crate::settings::{self, Page};
use crate::sheets;
use crate::swipe;
use crate::tabs;
use crate::talk::Picture;
use crate::tasks;
use crate::term;
use crate::view::{github::Form, meet, talk_key, view};
use crate::watch::{Place, Seen, Watch};
use crate::writes::{self, OPEN_FILE};
use crate::{create, group};

/// Makes a client. It is called on the interface's thread, so it must return at once: a connector starts its own thread and calls the waker when
/// something arrived or the link changed. It is called again each time the person comes back to the connection.
pub type Connect = Box<dyn Fn(Waker) -> Box<dyn Client + Send>>;
/// Makes what reaches the Moe of this id through the first connection (ADR 0192).
pub type Through = Box<dyn Fn(&str) -> Connect>;

/// A Host this window can show. How to reach it (address, pairing, token) is known only to `connect` (ADR 0138 item 4).
pub struct Connection {
    pub name: String,
    pub connect: Connect,
    /// Starts the Host when it is not running, for a connection to this computer. It must return at once.
    pub open_host: Option<Box<dyn Fn()>>,
    /// What the first connection said of it, for one reached through that one.
    pub peer: Option<moe_proto::Peer>,
}

/// The client of a machine. Closing one may wait for its thread, 10 s in the middle of a connect, so it is closed on a thread of its own.
#[derive(Default)]
pub(crate) struct InUse(pub(crate) Option<Box<dyn Client + Send>>);

impl Drop for InUse {
    fn drop(&mut self) {
        if let Some(client) = self.0.take() {
            let closing = crate::away::spawn("moe-ui-close", move || drop(client));
            if let Err(error) = closing {
                tracing::warn!(%error, "no thread to close the connection on; closed here");
            }
        }
    }
}

/// What is open over the window. One at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Filter,
    /// The menu of the actions that have no button.
    More,
    /// How large the page of a View is.
    ViewSize,
    /// The menu of the open conversation.
    Talk,
    /// The menus under the box: where the conversation runs, its model and its mode.
    Machine,
    Model,
    Mode,
    /// The menu of what can be started.
    New,
    /// The dialog that starts a conversation by calling a bot.
    Bot,
    /// The conversations about no project from before the Hub.
    OldChats,
    /// The menu of the row that was right-clicked, or of the selected ones.
    Row,
    /// Where the folder of the open conversation can be opened.
    OpenIn,
    /// Who works on the project and what they have, in a window with no room for their column.
    Aside,
    /// The question before sessions are deleted, and before an orchestrator takes the place of another.
    Delete,
    Replace,
    /// The question before what the agent left in the background stops with a change of its tools.
    Stops,
    /// The menu of a project, and the one of a group.
    Project,
    Group,
    /// Where a project can be put, and the branches of its folder.
    Move,
    Branch,
    /// On which machine the new conversations of a project start, and what waits for the one that is off.
    RunsOn,
    Waits,
    /// Where a conversation goes: another computer with the same project.
    MoveTo,
    EditProject,
    /// The question before a project leaves the list.
    RemoveProject,
    /// The name of a new group, or of the one that is there.
    NameGroup,
    /// The files the agent of the open conversation may change.
    Contract,
    /// The question before a file closes with what was not saved in it.
    CodeShut,
    /// What the Host told the person lately.
    Notices,
    /// The slowest operations, under their warning.
    SlowIo,
    Search,
    Help,
    /// A card with all it has: one of the board, or the one whose code was clicked in the words.
    Card(i64),
    /// The menu of a card, its form, and the questions before its consequences are accepted, its worker stops and it is integrated.
    CardMenu,
    /// Where what was pressed opens: in a new tab, or in this one.
    Place,
    /// There is no room for one more tab: whether the oldest closes for it.
    TabsFull,
    CardEdit,
    /// The frames that can be linked to it.
    CardDesign,
    CardAccept,
    CardStop,
    CardIntegrate,
    /// Whether an issue is accepted over its reviewer, and why one is refused.
    CardApprove,
    CardRefuse,
    /// Where all the sessions of a project go.
    Migrate,
    /// The step at this place of the open conversation, with all that went in and came out.
    Step(usize),
    /// The board of the project of the open conversation on GitHub.
    Github,
    /// The symbols of the folder of the open conversation.
    Map,
    /// The question before the open conversation goes back to this message.
    Rewind(usize),
    /// The menus of the pane of the artifacts: the others, and the versions of the one it shows.
    ArtifactSwitch,
    ArtifactVersion,
    /// The plan and the chapters of the open conversation.
    Plan,
    /// How much of the open conversation is drawn open.
    Detail,
    /// The list of what is in progress, under its chip in the title bar.
    Progress,
    /// A picture over the whole window.
    Picture,
    /// The panes of the open conversation, and where one of them goes.
    Panels,
    PanelPlace(Pane),
    /// What is done to the conversations side by side.
    Columns,
    /// The questions before a commit goes to a base branch, before a task that asks for a yes runs, and before a live terminal is closed.
    CommitBase,
    RunTask,
    CloseTab,
    /// The question before a process, a session or a worktree of the manager ends.
    Doubt,
    /// What the plugins can be asked for.
    Plugins,
    /// A frame of a design, large.
    Frame,
    /// The link of the view that is looked at, for others.
    Share,
    /// The menu of a field of the settings, and the question before one of them is sent.
    Choose,
    Sure,
}

impl Surface {
    /// It goes with the conversation it was opened over.
    pub(crate) fn is_of_talk(self) -> bool {
        matches!(
            self,
            Surface::Step(_)
                | Surface::Rewind(_)
                | Surface::Stops
                | Surface::CommitBase
                | Surface::RunTask
                | Surface::CloseTab
                | Surface::ArtifactSwitch
                | Surface::ArtifactVersion
                | Surface::Plan
                | Surface::Picture
                | Surface::Machine
                | Surface::Bot
                | Surface::Model
                | Surface::Mode
                | Surface::Map
                | Surface::Panels
                | Surface::Columns
                | Surface::PanelPlace(_)
                | Surface::Doubt
                | Surface::Frame
                | Surface::Plugins
        )
    }
}

pub struct State {
    /// The machine in use. What is of one machine (ADR 0233) changes places with the one in [`Held`].
    pub model: Model,
    /// The other machines this window is on.
    pub held: Held,
    /// The projects that more than one of them has.
    pub(crate) twins: crate::twins::Twins,
    /// The conversations that go from one of them to another.
    pub moving: crate::moving::Moving,
    pub i18n: I18n,
    pub surface: Option<Surface>,
    /// What is typed in the search of commands.
    pub query: TextEdit,
    pub github: Form,
    pub settings: settings::form::Form,
    /// The person's account, where the page this runs in is of its server.
    pub account: crate::account::Account,
    /// The search was opened to open a session, so it starts with all of them.
    pub(crate) only_sessions: bool,
    /// What the keyboard or the pointer is on there, by its key.
    pub(crate) pointed: Option<String>,
    pub sidebar_hidden: bool,
    /// The list is beside the Hub too. It hides there by itself: what it has is of the projects (card MOE-1343).
    pub side_in_hub: bool,
    /// The row of the sidebar the keyboard was on last, by its key: what the menu moves and closes.
    pub at_row: Option<String>,
    /// The sessions that were selected, and the one the next Shift+click goes from.
    pub picked: Vec<String>,
    pub(crate) anchor: Option<String>,
    /// The sessions the menu of a row or the question that is open is about, and where the menu is.
    pub(crate) about: Vec<String>,
    /// What the Host did not do before a yes, and what would stop with it.
    pub(crate) stops: Option<(Command, String)>,
    pub(crate) menu_at: (f32, f32),
    /// What the menu that asks where to open is about, where it is, and the part it is of.
    pub(crate) place: Option<(crate::columns::Place, (f32, f32), String)>,
    /// The active tab has nothing in it and asks what to open.
    pub(crate) asks: bool,
    /// What waits for the person to close one of too many tabs, with the key of that one. With no place it is a tab that asks.
    pub(crate) full: Option<(String, Option<crate::columns::Place>)>,
    /// What was in the tabs that were closed, and where each was, the last one at the end.
    pub(crate) closed: Vec<(crate::columns::Place, usize)>,
    /// The project or the group that what is open is about, and what was typed there.
    pub(crate) asked: Asked,
    pub board: board::Form,
    /// What is remembered of the pages of issues in parts.
    pub pr: crate::pr::Form,
    /// The panes beside each conversation.
    pub panels: panel::Panels,
    pub term: term::Term,
    pub changes: changes::Form,
    pub tasks: tasks::Form,
    /// What the person has in hand inside them.
    pub inside: Inside,
    pub bot: group::Form,
    pub create: create::Form,
    pub sheets: sheets::Form,
    /// The project under the pointer or the keyboard, which shows its branch.
    pub(crate) over: Option<String>,
    /// The keyboard is there, not the pointer.
    pub(crate) over_by_keys: bool,
    /// The session whose title is being changed, and the new one so far.
    pub(crate) renaming: Option<(String, TextEdit)>,
    /// The form that was given the keyboard: its session and its place there.
    pub(crate) form_seen: Option<(String, usize)>,
    /// What goes to the clipboard on the next turn.
    pub(crate) copying: Option<String>,
    /// How many columns the window has room for, as it was last drawn.
    pub(crate) columns_fit: std::cell::Cell<usize>,
    /// A row of the list is carried over the edge of a column: its key, and whether it is the edge at the right.
    pub(crate) lands: Option<(String, bool)>,
    /// A file is carried over the box of this conversation.
    pub(crate) over_box: Option<String>,
    /// What was read from the disk to be attached.
    pub(crate) brought: (Sender<Brought>, Receiver<Brought>),
    /// The session whose summary is shown, and the part it is beside.
    pub(crate) peek: Option<(String, String)>,
    /// The pointer or the keyboard is on the ring under the box: its panel shows.
    pub(crate) on_ring: bool,
    /// The row under what is dragged, and where it would go.
    pub(crate) drop: Option<(String, DropAt)>,
    /// What is open was asked for by a shortcut or the search, not by a button.
    pub(crate) from_keys: bool,
    /// What a button of the open conversation is about, while it is pressed.
    pub(crate) on: Option<Thing>,
    /// The session whose conversation is being searched, and the words so far.
    pub(crate) finding: Option<(String, TextEdit)>,
    /// The row that comes to the middle on the next turn, by its first item.
    reach: Option<usize>,
    /// The large picture, and how near it is.
    pub(crate) viewing: Option<Picture>,
    pub(crate) zoom: ImageZoom,
    /// What this computer can do with files. Without one it refuses.
    pub disk: Disk,
    pub browser: Browser,
    /// What the disk did, from its thread.
    told: (Sender<Told>, Receiver<Told>),
    /// The files on their way from another computer, and where they go.
    pub(crate) saving: Vec<(Picture, To)>,
    /// The open conversation shows its end, so there is nowhere to jump to.
    pub at_end: bool,
    /// The Appearance setting "Animado" or "Discreto". The settings screen (a later stage) saves it.
    pub feel: Feel,
    /// Forces Reduce Motion (the fixture and the tests); otherwise the system decides.
    pub reduce_motion: bool,
    /// The surface of what floats over the conversation (ADR 0176). `Solid` here takes the glass out of the whole app.
    pub glass: Glass,
    pub(crate) connections: Vec<Connection>,
    pub(crate) through: Option<Through>,
    /// The origin of the page this runs in, and how to leave for another of its pages; `None` in a window.
    pub(crate) web: Option<(String, Box<dyn Fn(&str)>)>,
    /// Who paints what is around the canvas.
    pub(crate) around: Option<Box<dyn Fn(bool, bool)>>,
    /// Told whether the window's own buttons stand in the column of the projects, which only a Mac has.
    pub lights: Option<Box<dyn Fn(bool)>>,
    /// The menu bar of the system.
    pub bar: crate::menu_bar::Bar,
    pub(crate) open_first: Option<String>,
    /// The column of who works on the project was turned away.
    pub team_hidden: bool,
    /// What waits for the person is in the place of what was on the screen.
    pub inbox: bool,
    /// The start of the app is in the place of what was on the screen.
    pub home: bool,
    /// The pages of the Host's engine, and the one looked at (ADR 0197).
    pub views: crate::views::Views,
    /// The fingers that go back, or forward.
    pub swipe: crate::swipe::Swipe,
    /// Whether the system gives its panel to choose files, asked before each time. `None`: nobody has to ask.
    pub picker: Option<fn() -> bool>,
    /// What is picked or dropped comes as handles, with no path: a browser.
    pub handles: bool,
    /// When the last run ended by itself, until it is said.
    pub fell: Option<String>,
    /// The list came, once in this run.
    pub(crate) listed: bool,
    /// Where the list is not beside the page, it is in its place.
    pub list: bool,
    /// On a phone the list is of the projects, and this is the one that is open in it (card MOE-1342).
    pub within: Option<String>,
    /// The window is as narrow as a phone, as it was last drawn.
    pub phone: std::cell::Cell<bool>,
    /// The conversations on screen beside which a pane has room, as they were last drawn.
    pub beside_fits: std::cell::RefCell<HashSet<String>>,
    /// How much of what is said to be keyboard is nothing: only of some phones ([`moe_kit::KEYBOARD_AIR`]).
    pub keyboard_air: f32,
    /// The page each project was left on, by its path.
    pub pages: std::collections::BTreeMap<String, crate::kept::Page>,
    pub files: crate::files::Files,
    /// The overview of each project: whether there is one, and where it was opened.
    pub overview: crate::overview::Overview,
    pub code: crate::code::Code,
    /// What the window keeps of the tabs that are not the active one.
    pub(crate) tabs: tabs::Tabs,
    /// What was written in files and not saved, and how it is kept for the next run.
    pub unsaved: crate::code::AllUnsaved,
    /// How to begin, on a Moe nobody used yet.
    pub welcome: crate::welcome::Welcome,
    pub(crate) unsaved_kept: Option<Arc<str>>,
    /// How the last run left the machines that are not here yet, by the id of each.
    pub(crate) left: std::collections::BTreeMap<String, crate::held::Left>,
    /// The contract of the agent on the screen is open.
    pub contract_open: bool,
    /// What the last run left on the screen.
    pub back_to: Option<Place>,
    /// Until when a machine that is late is waited for to go there.
    pub(crate) back_until: Option<f64>,
    /// The press that is going down is on the X of a column that is not the active one.
    pub(crate) on_close: bool,
    /// The columns it left, until the list is there.
    pub(crate) split_left: Option<Columns>,
    /// What the ones of them that are no conversation showed, by the key each has until then.
    pub(crate) pages_left: HashMap<String, crate::kept::Kept>,
    /// Where the open conversation is being read, this run and the last.
    pub reading: Reading,
    /// While the store is slow: the slowest of it, each with its worst time in ms and how often it ran. The owner of the store tells it.
    pub(crate) slowest: Option<Vec<(String, u64, usize)>>,
    /// Who is told of [`Seen`].
    pub watch: Option<Watch>,
    pub(crate) told_last: Seen,
    /// What a scene does as soon as the lists are there.
    pub(crate) once_listed: Option<fn(&mut State, f64)>,
    /// The pictures of the open conversation, ready to be drawn or on their way there: they are decoded away from the interface's thread.
    /// They are kept at the size they are drawn at: whole, the ones of one delivery do not fit together on the graphics card, and each one drawn
    /// leaves the frame of another empty.
    pub(crate) images: HashMap<Picture, Image>,
    /// The original of the large picture, only while it is large.
    pub(crate) large: Option<Large>,
    /// The original of a picture to be copied, once it is decoded.
    pub(crate) copying_picture: Option<Image>,
    pub(crate) decoder: Option<ImageCache>,
    /// The ones still being decoded: the end of it changes the screen, and no event of the Host tells it.
    pub(crate) decoding: Vec<Picture>,
    pub(crate) client: InUse,
    pub(crate) waker: Option<Waker>,
    started: bool,
}

/// The picture that is over the window, whole.
pub(crate) struct Large {
    of: Picture,
    image: Image,
    shown: bool,
}

/// The frames of an animation are all kept up to this, and beyond it decoded as they play.
const FRAMES_KEPT: u64 = 16 * 1024 * 1024;

fn is_drawing(img: &Img) -> bool {
    img.mime == "image/svg+xml"
}

/// No larger than this many points, in its own shape. A photo is never made larger than it is.
fn fit(decoder: &ImageCache, img: &Img, most: [f32; 2]) -> Image {
    // With no limit for its frames a scaled animation would stand still.
    let limits = ImageLimits::new().with_stream_animations_over(FRAMES_KEPT);
    decoder.load_resized_with_limits(
        img.bytes.clone(),
        most,
        PICTURE_SHARP,
        SurfaceFit::Fit,
        limits,
    )
}

/// The words of the interface in this language, and the ones Rune has of its own, which are English until it is told: the menu over a text that was
/// picked, and over a field, and the system's own items of the menu bar.
pub(crate) fn speaks(lang: Lang) -> I18n {
    use rune::Label;
    let i = I18n::new(lang);
    let own = [
        (Label::Cut, "edit-cut"),
        (Label::Copy, "u-copy"),
        (Label::Paste, "edit-paste"),
        (Label::SelectAll, "edit-select-all"),
        (Label::Undo, "edit-undo"),
        (Label::Redo, "edit-redo"),
        (Label::OpenLink, "edit-open-link"),
        (Label::CopyLink, "edit-copy-link"),
        (Label::Services, "bar-services"),
        (Label::HideOthers, "bar-hide-others"),
        (Label::ShowAll, "bar-show-all"),
        (Label::Minimize, "bar-minimize"),
        (Label::Zoom, "bar-zoom"),
        (Label::Close, "bar-close"),
        (Label::BringAllToFront, "bar-to-front"),
        (Label::StartDictation, "bar-dictation"),
        (Label::EmojiAndSymbols, "bar-emoji"),
    ];
    let own = own.map(|(label, id)| (label, i.t(id)));
    let [open, shut] = ["code-fold-open", "code-fold-shut"].map(|id| i.t(id));
    let [about, hide, quit] = ["bar-about", "bar-hide", "bar-quit"].map(|id| i.t(id));
    let menus = I18n::new(lang);
    rune::set_labels(move |label| match label {
        Label::ExpandFold(line) => Some(format!("{open} {line}")),
        Label::CollapseFold(line) => Some(format!("{shut} {line}")),
        Label::About(app) => Some(format!("{about} {app}")),
        Label::Hide(app) => Some(format!("{hide} {app}")),
        Label::Quit(app) => Some(format!("{quit} {app}")),
        Label::Menu(menu) => crate::menu_bar::name_of(menu).map(|id| menus.t(id)),
        _ => {
            let mut own = own.iter();
            own.find(|(of, _)| *of == label)
                .map(|(_, word)| word.clone())
        }
    });
    i
}

/// What was done, and why not.
type Told = (&'static str, Result<(), String>);

impl State {
    /// The other Moes that are on the line of the first connection are connections too.
    pub fn goes_through(&mut self, through: Through) {
        self.model.goes_through = true;
        self.through = Some(through);
    }

    /// `tell` hears before each frame whether the theme is dark and whether there is a frame around the page, for what is around the canvas.
    pub fn tells_theme(&mut self, tell: Box<dyn Fn(bool, bool)>) {
        self.around = Some(tell);
    }

    /// This runs in a page of `origin`, which `go` leaves for another of its addresses.
    pub fn opens_pages(&mut self, origin: String, go: Box<dyn Fn(&str)>) {
        self.web = Some((origin, go));
    }

    /// The window starts on the first connection.
    pub fn new(lang: Lang, connections: Vec<Connection>) -> Self {
        Self {
            model: Model::default(),
            held: Held::default(),
            twins: crate::twins::Twins::default(),
            moving: crate::moving::Moving::default(),
            i18n: speaks(lang),
            surface: None,
            query: TextEdit::default(),
            github: Form::default(),
            settings: settings::form::Form::default(),
            account: Default::default(),
            only_sessions: false,
            pointed: None,
            sidebar_hidden: false,
            side_in_hub: false,
            at_row: None,
            picked: Vec::new(),
            anchor: None,
            about: Vec::new(),
            stops: None,
            menu_at: (0.0, 0.0),
            place: None,
            asks: false,
            full: None,
            closed: Vec::new(),
            asked: Asked::default(),
            board: board::Form::default(),
            pr: crate::pr::Form::default(),
            panels: panel::Panels::default(),
            term: term::Term::default(),
            changes: changes::Form::default(),
            tasks: tasks::Form::default(),
            inside: Inside::default(),
            bot: group::Form::default(),
            create: create::Form::default(),
            sheets: sheets::Form::default(),
            over: None,
            over_by_keys: false,
            renaming: None,
            form_seen: None,
            copying: None,
            columns_fit: std::cell::Cell::new(1),
            lands: None,
            over_box: None,
            brought: channel(),
            peek: None,
            on_ring: false,
            drop: None,
            from_keys: false,
            on: None,
            finding: None,
            reach: None,
            viewing: None,
            zoom: ImageZoom::new(),
            disk: Disk::default(),
            browser: Browser::default(),
            told: channel(),
            saving: Vec::new(),
            at_end: true,
            feel: Feel::default(),
            reduce_motion: false,
            glass: Glass::Frosted,
            connections,
            through: None,
            web: None,
            around: None,
            lights: None,
            bar: Default::default(),
            open_first: None,
            team_hidden: false,
            overview: crate::overview::Overview::default(),
            inbox: false,
            home: false,
            views: crate::views::Views::default(),
            swipe: crate::swipe::Swipe::default(),
            picker: None,
            handles: cfg!(target_family = "wasm"),
            fell: None,
            listed: false,
            list: false,
            within: None,
            phone: std::cell::Cell::default(),
            beside_fits: Default::default(),
            keyboard_air: 0.0,
            pages: Default::default(),
            files: Default::default(),
            code: Default::default(),
            tabs: Default::default(),
            unsaved: Default::default(),
            welcome: Default::default(),
            unsaved_kept: None,
            left: Default::default(),
            contract_open: false,
            back_to: None,
            back_until: None,
            on_close: false,
            split_left: None,
            pages_left: HashMap::new(),
            reading: Reading::default(),
            slowest: None,
            watch: None,
            told_last: Seen::default(),
            once_listed: None,
            images: HashMap::new(),
            large: None,
            copying_picture: None,
            decoder: None,
            decoding: Vec::new(),
            client: InUse(None),
            waker: None,
            started: false,
        }
    }

    /// Puts this in the clipboard, on the next turn.
    pub fn copy(&mut self, words: String) {
        self.copying = Some(words);
    }

    pub(crate) fn toggle(&mut self, surface: Surface) {
        self.surface = (self.surface != Some(surface)).then_some(surface);
    }

    /// Shows the summary of this session beside the part keyed `anchor`.
    pub(crate) fn look_at(&mut self, now: f64, id: &str, anchor: String) {
        self.peek = Some((id.to_string(), anchor));
        self.send(now, Event::Peek(id.to_string()));
    }

    /// Shows how this project's board goes to GitHub.
    pub(crate) fn open_github(&mut self, now: f64, project: String) {
        self.github = Form {
            project: project.clone(),
            ..Form::default()
        };
        self.surface = Some(Surface::Github);
        self.send(now, Event::Github(project));
    }

    /// Steps the model and carries out what it asks for. True when the screen changed.
    pub(crate) fn send(&mut self, now: f64, event: Event) -> bool {
        match &event {
            // One that is held is there already: it is put in use, and nothing of it is read again.
            Event::Connect(n) if self.held.all.contains_key(n) => return self.take_up(now, *n),
            // These are of the window: what is looked for, and which conversations are listed.
            Event::Filter(filter) => {
                let filter = *filter;
                self.tell_held(now, || Event::Filter(filter));
            }
            Event::Find(words) => self.tell_held(now, || Event::Find(words.clone())),
            Event::Open(_) | Event::Board(_) | Event::Create => self.went(),
            _ => {}
        }
        let open = self.model.open.clone();
        let board = self.model.board.clone();
        let create = matches!(event, Event::Create);
        let mut leaves = false;
        if create || matches!(event, Event::Open(_) | Event::Board(_) | Event::PutAt(..)) {
            leaves = true;
        }
        let clears = leaves || matches!(event, Event::Focus(_));
        if clears || matches!(event, Event::Column(_) | Event::PageAt(..)) {
            (self.inbox, self.home, self.list) = (false, false, false);
        }
        let by_itself = matches!(event, Event::Tick | Event::Arrived(_) | Event::Did(_));
        let tab = self.model.columns.now;
        // Its items have other places now.
        let reset = matches!(&event, Event::Arrived(env) if matches!(&env.event,
            Wire::TranscriptReset { session_id, .. } if Some(session_id) == open.as_ref()));
        let effects = step(&mut self.model, now, event);
        tabs::follow(self);
        // The page of the tab that is the active one by now: what was opened may be in another.
        if leaves {
            panel::leave_page(self);
        }
        if clears {
            board::leave(self);
            self.views.page = false;
            self.files.shelf = None;
        }
        if reset || self.model.open != open {
            self.surface.take_if(|s| s.is_of_talk());
            self.at_end = self.model.at_end;
        }
        // Somebody asked for something else than the settings, from the search or a notice.
        let other = |now: &Option<String>, was: &Option<String>| now.is_some() && now != was;
        // That a tab left by itself and the next one is active now is nobody's wish.
        let left = by_itself && self.model.columns.now != tab;
        if !left && other(&self.model.open, &open) || other(&self.model.board, &board) || create {
            settings::form::close(self);
        }
        let open = &self.model.open;
        self.finding.take_if(|(of, _)| Some(&*of) != open.as_ref());
        if !self.github.filled
            && let Some(st) = self.model.github.load.shown()
        {
            self.github.fill(&st.board);
        }
        let redraw = self.run(now, effects);
        // Another conversation, or another Host: its pictures go with it. While a tab is in the place of the active one that is not known.
        if self.model.parked {
            return redraw;
        }
        let others = self.held.all.values().map(|m| &m.model);
        let all: Vec<&Model> = others.chain([&self.model]).collect();
        self.images.retain(|p, _| all.iter().any(|m| m.keeps(p)));
        redraw
    }

    /// Has the disk do this, on a thread of its own. `what` is the name of its messages.
    pub(crate) fn job(&mut self, now: f64, what: &'static str, job: Job) {
        let (does, tell) = (self.disk.does.clone(), self.told.0.clone());
        let waker = self.waker.clone();
        let started = crate::away::spawn("moe-ui-disk", move || {
            // The window may be gone: nobody is left to tell.
            let _ = tell.send((what, does(job)));
            if let Some(wake) = waker {
                wake();
            }
        });
        if let Err(error) = started {
            tracing::warn!(%error, what, "no thread for the disk");
            self.send(now, Event::Failed(what, error.to_string()));
        }
    }

    /// True when a picture was decoded, or turned out not to be one, since the last call.
    fn decoded(&mut self) -> bool {
        let before = self.decoding.len();
        for picture in std::mem::take(&mut self.decoding) {
            let Some(image) = self.images.get(&picture) else {
                continue;
            };
            if !image.is_ready() && image.error().is_none() {
                self.decoding.push(picture);
            } else if let Some(smaller) = self.fitted(&picture, image) {
                self.images.insert(picture.clone(), smaller);
                self.decoding.push(picture);
            }
        }
        self.decoding.len() != before
    }

    /// At the size it is drawn at.
    fn decode(&self, picture: &Picture, img: &Img) -> Option<Image> {
        let decoder = self.decoder.as_ref()?;
        let logo = matches!(picture, Picture::Content(sha) if self.model.logos.contains_key(sha));
        // The logo of a project may also be a picture of the conversation.
        if logo && !self.model.pictures.contains_key(picture) {
            let account = self.model.grouped().and_then(|p| p.account.as_ref());
            let photo = account.and_then(|a| a.photo.as_deref());
            let face = matches!(picture, Picture::Content(sha) if Some(sha.as_str()) == photo);
            let side = if face { FACE_LG } else { PROJECT_ICON };
            return Some(fit(decoder, img, [side; 2]));
        }
        // The Host drew a frame of a design at the size it was asked for. A drawing would be made as large as the room it is given, so its own
        // size is needed first (`fitted`).
        if self.model.beside.has_picture(picture) || is_drawing(img) {
            return Some(decoder.load(img.bytes.clone()));
        }
        Some(fit(decoder, img, PICTURE_MOST))
    }

    /// A drawing that came out larger than it is ever drawn, again at that size.
    fn fitted(&self, picture: &Picture, image: &Image) -> Option<Image> {
        let mut all = self.machines().into_iter();
        let (m, img) = all.find_map(|(_, m)| Some((m, m.picture(picture)?.shown()?)))?;
        if !outgrows(image.size()?) || !is_drawing(img) || m.beside.has_picture(picture) {
            return None;
        }
        // Rounding may leave it a pixel over: once is enough.
        let smaller = fit(self.decoder.as_ref()?, img, PICTURE_MOST);
        (smaller.id() != image.id()).then_some(smaller)
    }

    /// The whole picture, as it was sent; on its way when it was not asked for before.
    pub(crate) fn original(&self, picture: &Picture) -> Option<Image> {
        let img = self.model.picture(picture)?.shown()?;
        Some(self.decoder.as_ref()?.load(img.bytes.clone()))
    }

    /// Keeps the original of the picture that is large, and of no other. True when it is there to be drawn.
    fn look_large(&mut self) -> bool {
        let open = self.surface == Some(Surface::Picture);
        let of = self.viewing.clone().filter(|_| open);
        self.large.take_if(|l| Some(&l.of) != of.as_ref());
        if let (None, Some(of)) = (&self.large, of) {
            self.large = self.original(&of).map(|image| Large {
                of,
                image,
                shown: false,
            });
        }
        let came = self.large.as_mut().filter(|l| l.image.is_ready());
        came.is_some_and(|l| !std::mem::replace(&mut l.shown, true))
    }

    /// What is drawn over the window: the original, and until it is decoded the one of the conversation, in the same place.
    pub(crate) fn shown_large(&self, picture: &Picture) -> Option<&Image> {
        let whole = self.large.as_ref().filter(|l| l.of == *picture);
        let whole = whole.map(|l| &l.image).filter(|i| i.is_ready());
        whole.or_else(|| self.images.get(picture))
    }

    pub(crate) fn run(&mut self, now: f64, effects: impl IntoIterator<Item = Effect>) -> bool {
        let mut redraw = false;
        for effect in effects {
            match effect {
                Effect::Redraw => redraw = true,
                Effect::Connect(to) => {
                    self.client = InUse(None);
                    self.moving.cut(self.model.connection);
                    self.views.forget();
                    if !self.model.aside {
                        self.leave_screen();
                        self.saving.clear();
                        board::leave(self);
                    }
                    self.board = self.board.of_another();
                    self.panels = panel::Panels::default();
                    self.changes = changes::Form::default();
                    self.tasks = tasks::Form::default();
                    self.inside = Inside::default();
                    self.sheets = sheets::Form::default();
                    // Only a connection to this computer can open its Host.
                    let here = self.connections.get(to);
                    self.model.local = here.is_some_and(|c| c.open_host.is_some());
                    if let (Some(to), Some(waker)) = (self.connections.get(to), &self.waker) {
                        self.client = InUse(Some((to.connect)(waker.clone())));
                    } else {
                        tracing::error!(to, "there is no such connection");
                    }
                }
                // They join between two turns: this may be of a machine that is held.
                Effect::Peers => self.held.news = true,
                Effect::Decode(picture, img) => {
                    if let Some(image) = self.decode(&picture, &img) {
                        self.images.insert(picture.clone(), image);
                        self.decoding.push(picture);
                    }
                }
                Effect::Copy(words) => self.copying = Some(words),
                Effect::Plugin(effect) => plugins::does(self, now, effect),
                Effect::Stops(command, what) => {
                    crate::session::would_stop(self, now, command, what);
                    redraw = true;
                }
                Effect::Saved(file) => {
                    crate::code::saved(self, now, file);
                    redraw = true;
                }
                Effect::SaveAgain => self.code.again = true,
                Effect::Reach(row) => self.reach = Some(row),
                Effect::Keep(file, bytes) => acts::came(self, now, &file, bytes),
                Effect::OpenHost => {
                    let host = self.connections.get(self.model.connection);
                    if let Some(open) = host.and_then(|c| c.open_host.as_ref()) {
                        open();
                    }
                }
                Effect::Ask { read, attempt } => {
                    let Some(client) = self.client.0.as_mut() else {
                        continue;
                    };
                    let id = client.send(read.command(self.model.page));
                    step(&mut self.model, now, Event::Sent { id, read, attempt });
                }
                Effect::Upload { write, command } => {
                    let Some(client) = self.client.0.as_mut() else {
                        continue;
                    };
                    let id = client.send(command);
                    step(&mut self.model, now, Event::Uploads { id, write });
                }
                Effect::Write { write, command } => {
                    let Some(client) = self.client.0.as_mut() else {
                        continue;
                    };
                    let id = client.send(command);
                    step(&mut self.model, now, Event::Wrote { id, write });
                }
            }
        }
        redraw
    }
}

const PATIENCE: WakeKey = WakeKey::new(1);

/// Before each frame: what arrived goes in, then the clock, then the next time the clock matters is asked for. It never waits.
fn poll(s: &mut State, now: f64, tx: &mut Tx) -> bool {
    // The link is read before the envelopes and told after them: what it says is never newer than the failures already taken in.
    let link = s.client.0.as_ref().and_then(|c| c.link());
    let arrived = s.client.0.as_mut().map(|c| c.poll()).unwrap_or_default();
    let mut changed = s.decoded() | attach::arrived(s, now);
    let n = s.in_use();
    for env in arrived {
        let Some(env) = s.moving.heard(n, env) else {
            continue;
        };
        s.views.heard(&env);
        s.tabs.heard(&env);
        changed |= crate::views::tells(s, now);
        if let Some((view, title)) = s.views.made.take() {
            changed |= s.send(now, Event::ViewServed { view, title });
        }
        changed |= s.send(now, Event::Arrived(env));
    }
    changed |= crate::views::follow(s, now) | crate::views::tells(s, now);
    if !std::mem::replace(&mut s.started, true) {
        changed |= s.send(now, Event::Connect(0));
        held::start(s, now);
        if let Some(key) = s.open_first.take() {
            changed |= s.send(now, Event::Open(key));
        }
    }
    if let Some(link) = link {
        changed |= s.send(now, Event::Link(link));
    }
    changed |= held::follow(s, now);
    changed |= crate::twins::follow(s, now);
    changed |= crate::moving::follow(s, now);
    changed |= s.come_back(now);
    changed |= reading::follow(s, now, tx);
    changed |= crate::moving::settle(s, now);
    crate::views::settle(s, tx);
    if !s.model.rows.is_empty()
        && let Some(act) = s.once_listed.take()
    {
        act(s, now);
        changed = true;
    }
    if s.listed
        && let Some(at) = s.fell.take()
    {
        s.model.fell(at);
        changed = true;
    }
    while let Ok((what, done)) = s.told.1.try_recv() {
        changed |= match done {
            // It is there to be seen.
            Ok(()) if what == OPEN_FILE => false,
            Ok(()) => s.send(now, Event::Did(what)),
            Err(why) => {
                tracing::warn!(what, %why, "the disk did not do it");
                s.send(now, Event::Failed(what, why))
            }
        };
    }
    changed |= tabs::settle(s, now, tx);
    s.model.columns.keep_in_sight(s.columns_fit.get());
    changed |= board::follow(s, now);
    changed |= crate::pr::follow(s, now, tx);
    changed |= crate::overview::follow(s, now, tx);
    changed |= panel::follow(s, now, tx);
    changed |= crate::account::follow(s, now);
    changed |= settings::form::follow(s, now);
    changed |= machines::follow(s, tx);
    changed |= sheets::follow(s);
    changed |= crate::files::follow_map(s, now);
    changed |= s.send(now, Event::Tick);
    changed |= crate::code::follow(s, now, tx);
    crate::code::keep(s, now, tx);
    changed |= crate::welcome::follow(s, now, tx);
    if let (Some(row), Some(key)) = (s.reach.take(), &s.model.open) {
        tx.scroll_center_in(talk_key(key), format!("item-{row}"));
    }
    if s.zoom.gliding() {
        changed |= s.zoom.poll(now, tx);
    }
    if let Some(words) = s.copying.take() {
        tx.copy(words);
    }
    changed |= s.look_large();
    let decoded = |i: &mut Image| i.is_ready() || i.error().is_some();
    if let Some(image) = s.copying_picture.take_if(decoded) {
        acts::copy_decoded(tx, &image);
    }
    if changed {
        meet(s, tx);
    }
    changed |= swipe::lands(s, now, tx);
    changed |= crate::view::tab::draw(s, now, tx, changed);
    s.tell();
    crate::menu_bar::follow(s);
    swipe::follow(s, tx);
    held::wake(s, tx, PATIENCE);
    changed
}

/// What an input method finished goes to who has the keyboard: the page of a view, or the terminal.
fn composed(s: &mut State, ime: &rune::Ime, tx: &mut Tx) -> bool {
    crate::views::composed(s, ime) || crate::browser::composed(s, ime) || term::composed(s, ime, tx)
}

/// In a page the diagrams are drawn and the code is coloured by two modules of their own, which are at these addresses.
pub fn drawn_by(diagrams: &str, colours: &str) {
    rune_kit::mermaid::set_web_mermaid_url(diagrams);
    rune_kit::syntax::set_web_highlights_url(colours);
}

fn setup(s: &mut State, waker: Waker) {
    let came = waker.clone();
    rune_kit::mermaid::set_web_waker(move || came());
    let came = waker.clone();
    rune_kit::syntax::set_web_waker(move || came());
    s.decoder = Some(ImageCache::new(waker.clone()));
    s.waker = Some(waker);
}

/// The app around `state`. The scenes replace it with made-up data, for the headless flags (`--scene`).
pub fn app(state: State) -> App<State> {
    let spec = AppSpec {
        min_size: Some(WINDOW_MIN),
        fonts: icons::FONTS,
        families: icons::FAMILIES,
        scenes: &[
            ("ready", |s| fixture::scene(s, Scenario::Ready, false)),
            ("computers", fixture::computers),
            ("computers-fell", fixture::computer_fell),
            ("computers-settings", |s| {
                fixture::computers(s);
                s.once_listed = Some(|s, now| settings::form::open(s, now, Some(Page::General)));
            }),
            ("twins", |s| fixture::twins(s, false)),
            ("twins-there", |s| fixture::twins(s, true)),
            ("twins-where", |s| {
                fixture::twins(s, false);
                s.once_listed = Some(|s, _| crate::twins::ask(s, "/exemplo/proj-a".into()));
            }),
            ("twins-off", |s| fixture::twin_off(s, true)),
            ("twins-waits", |s| fixture::twin_off(s, false)),
            ("move-ask", |s| moves::scene(s, Show::Ask)),
            ("move-names", |s| moves::scene(s, Show::Names)),
            ("move-waits", |s| moves::scene(s, Show::Waits)),
            ("move-account", |s| moves::scene(s, Show::Account)),
            ("move-gone", |s| moves::scene(s, Show::Gone)),
            ("move-lacks", |s| moves::scene(s, Show::Lacks)),
            ("move-no-engine", |s| moves::scene(s, Show::NoEngine)),
            ("move-refused", |s| moves::scene(s, Show::Refused)),
            ("move-no-project", |s| moves::scene(s, Show::NoProject)),
            ("move-goes", |s| moves::scene(s, Show::Goes)),
            ("move-went", |s| moves::scene(s, Show::Went)),
            ("move-away", |s| moves::scene(s, Show::Away)),
            ("move-left", |s| moves::scene(s, Show::Left)),
            ("move-closed", |s| moves::scene(s, Show::Closed)),
            ("move-came", |s| moves::scene(s, Show::Came)),
            ("move-menu", |s| moves::scene(s, Show::Menu)),
            ("conversation", |s| fixture::scene(s, Scenario::Ready, true)),
            ("view", |s| fixture::scene(s, Scenario::Views, true)),
            ("card", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| {
                    s.surface = Some(Surface::Card(12));
                });
            }),
            ("issue-talk", |s| {
                fixture::review(s, "waiting", crate::pr::Part::Talk)
            }),
            ("issue-code", |s| {
                fixture::review(s, "waiting", crate::pr::Part::Code)
            }),
            ("issue-review", |s| {
                fixture::review(s, "waiting", crate::pr::Part::Review)
            }),
            ("issue-reviewing", |s| {
                fixture::review(s, "reviewing", crate::pr::Part::Review)
            }),
            ("issue-ready", |s| {
                fixture::review(s, "ready", crate::pr::Part::Review)
            }),
            ("issue-conflict", |s| {
                fixture::review(s, "conflict", crate::pr::Part::Review)
            }),
            ("issue-merging", |s| {
                fixture::review(s, "merging", crate::pr::Part::Review)
            }),
            ("issue-merge-failed", |s| {
                fixture::review(s, "merge-failed", crate::pr::Part::Review)
            }),
            ("issue-landed", |s| {
                fixture::review(s, "landed", crate::pr::Part::Review)
            }),
            ("issue-no-tests", |s| {
                fixture::review(s, "no-tests", crate::pr::Part::Review)
            }),
            ("issue-disagreement", |s| {
                fixture::review(s, "disagreement", crate::pr::Part::Review)
            }),
            ("issue-refused", |s| {
                fixture::review(s, "refused", crate::pr::Part::Talk)
            }),
            ("issue-no-code", |s| {
                fixture::review(s, "no-code", crate::pr::Part::Code)
            }),
            ("issue-large", |s| {
                fixture::review(s, "large", crate::pr::Part::Code)
            }),
            ("issue-remote", |s| {
                fixture::review(s, "remote", crate::pr::Part::Review)
            }),
            ("issue-beside", |s| fixture::review_beside(s)),
            ("issue-beside-code", |s| fixture::review_beside_talking(s)),
            ("issue-line", |s| fixture::review_writing(s, "line")),
            ("issue-ask-change", |s| fixture::review_writing(s, "change")),
            ("issue-refuse", |s| fixture::review_writing(s, "refuse")),
            ("card-talk-empty", |s| fixture::comments(s, "none")),
            ("card-talk-thinking", |s| fixture::comments(s, "thinking")),
            ("card-talk-answered", |s| fixture::comments(s, "answered")),
            ("card-talk-failed", |s| fixture::comments(s, "failed")),
            ("card-talk-many", |s| fixture::comments(s, "many")),
            ("card-talk-offline", |s| fixture::comments(s, "offline")),
            ("github", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.once_listed = Some(|s, now| s.open_github(now, "/exemplo/proj-a".into()));
            }),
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
            ("empty", |s| fixture::scene(s, Scenario::Empty, false)),
            ("welcome", |s| fixture::scene(s, Scenario::New, false)),
            ("welcome-install", |s| {
                fixture::scene(s, Scenario::New, false);
                s.welcome.engine = Some("agy".into());
            }),
            ("welcome-sign-in", |s| {
                fixture::scene(s, Scenario::New, false);
                s.welcome.engine = Some("codex".into());
            }),
            ("conversation-empty", |s| {
                fixture::scene(s, Scenario::ConversationEmpty, true)
            }),
            ("offline", fixture::offline),
            ("lost-link", |s| {
                fixture::scene(s, Scenario::LosesLink, true)
            }),
            ("search", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.surface = Some(Surface::Search);
            }),
            ("search-none", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.surface = Some(Surface::Search);
                s.query = TextEdit::new("xyz");
            }),
            ("help", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.surface = Some(Surface::Help);
            }),
            ("many", |s| fixture::scene(s, Scenario::Many, false)),
            ("projects-failed", |s| {
                fixture::scene(s, Scenario::ProjectsFail, false)
            }),
            ("hidden", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.sidebar_hidden = true;
            }),
            ("search-found", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.surface = Some(Surface::Search);
                s.query = TextEdit::new("rolagem");
                s.once_listed = Some(|s, now| {
                    s.send(now, Event::Find("rolagem".into()));
                });
            }),
            ("summary", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.once_listed = Some(|s, now| s.look_at(now, "s2", "session-s2".into()));
            }),
            ("search-talks", |s| fixture::searches(s, Scenario::Ready)),
            ("search-waits", |s| {
                fixture::searches(s, Scenario::SearchNoAnswer)
            }),
            ("search-failed", |s| {
                fixture::searches(s, Scenario::SearchFails)
            }),
            ("slow", |s| fixture::moves(s, Scenario::HoldsWrites)),
            ("refused", |s| fixture::moves(s, Scenario::Refuses)),
            ("moved", |s| fixture::moves(s, Scenario::Ready)),
            ("long-names", fixture::long_names),
            ("one-project", fixture::one_project),
            ("tasks-full", fixture::tasks_full),
            ("progress", fixture::progress),
            ("columns", |s| {
                fixture::columns(s, |s, now| fixture::beside_first(s, now, 3));
            }),
            ("tabs", fixture::tabs),
            ("tab-new", fixture::tab_new),
            ("columns-two", |s| {
                fixture::columns(s, |s, now| fixture::beside_first(s, now, 2));
            }),
            ("columns-terminal", |s| {
                fixture::columns(s, |s, now| {
                    fixture::beside_first(s, now, 2);
                    crate::panel::place(s, Pane::Terminal, moe_core::tiles::Placement::Tile);
                });
            }),
            // A plan came in the one that is not active.
            ("columns-plan", |s| {
                fixture::columns(s, |s, now| {
                    s.send(now, Event::Beside(fixture::session_key(1)));
                    s.send(now, Event::Column(fixture::session_key(0)));
                });
            }),
            // What is active is the last one, and the others wait for the room.
            ("columns-narrow", |s| {
                fixture::columns(s, |s, now| {
                    fixture::beside_first(s, now, 3);
                    s.send(now, Event::Column(fixture::session_key(9)));
                });
            }),
            ("antigravity", fixture::antigravity),
            ("antigravity-asks", fixture::antigravity_asks),
            ("moe-style", |s| fixture::in_sight(s, Scenario::InSight)),
            ("moe-style-ended", |s| {
                fixture::in_sight(s, Scenario::InSightEnded);
            }),
            ("moe-style-failed", |s| {
                fixture::in_sight(s, Scenario::InSightFailed);
            }),
            ("moe-style-lost", |s| {
                fixture::in_sight(s, Scenario::InSightLost);
            }),
            ("moe-style-asks", |s| {
                fixture::in_sight(s, Scenario::Permission);
            }),
            ("moe-style-steps", |s| fixture::in_sight(s, Scenario::Steps)),
            ("moe-style-cards", |s| fixture::in_sight(s, Scenario::Cards)),
            ("moe-style-typed", |s| {
                fixture::in_sight(s, Scenario::InSightTyped);
            }),
            ("more", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.surface = Some(Surface::More);
            }),
            ("more-account", |s| {
                fixture::scene(s, Scenario::Ready, true);
                fixture::in_account(s);
                s.surface = Some(Surface::More);
            }),
            ("new-menu", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.surface = Some(Surface::New);
            }),
            ("session-menu", |s| {
                fixture::act(s, true, |s, _| s.surface = Some(Surface::Talk));
            }),
            ("session-menu-remote", |s| {
                fixture::act(s, false, |s, _| s.surface = Some(Surface::Talk));
            }),
            ("row-menu", |s| {
                fixture::act(s, true, |s, _| fixture::asks(s, Surface::Row, &[2]));
            }),
            ("open-in", |s| {
                fixture::act(s, true, |s, _| s.surface = Some(Surface::OpenIn));
            }),
            ("delete", |s| {
                fixture::act(s, true, |s, _| fixture::asks(s, Surface::Delete, &[2]));
            }),
            ("delete-many", |s| {
                fixture::act(s, true, |s, _| fixture::asks(s, Surface::Delete, &[2, 5]));
            }),
            ("replace", |s| {
                fixture::act(s, true, |s, _| fixture::asks(s, Surface::Replace, &[2]));
            }),
            ("stops", |s| {
                fixture::act(s, true, |s, _| fixture::stops(s));
            }),
            ("selection", |s| {
                fixture::act(s, true, |s, _| {
                    s.picked = ["s0", "s2"].map(String::from).into()
                });
            }),
            ("renaming", |s| {
                fixture::act(s, true, |s, _| {
                    s.renaming = Some(("s0".into(), TextEdit::new("Revisar a navegação 1")));
                });
            }),
            ("archived", |s| {
                fixture::act(s, true, |s, now| {
                    if let Some(archive) = crate::writes::archive(vec!["s2".into()]) {
                        s.send(now, Event::Write(archive));
                    }
                });
            }),
            ("steps", |s| {
                fixture::talk(s, Scenario::Steps, |_, _| ());
            }),
            ("helpers", |s| {
                fixture::talk(s, Scenario::Helpers, |_, _| ());
            }),
            ("helper-contract", |s| {
                fixture::talk(s, Scenario::Helpers, |s, now| {
                    s.send(now, Event::Open("h0".into()));
                    s.contract_open = true;
                });
            }),
            ("helper-contract-change", |s| {
                fixture::talk(s, Scenario::Helpers, |s, now| {
                    s.send(now, Event::Open("h0".into()));
                    s.contract_open = true;
                    crate::contract::ask(s);
                });
            }),
            ("steps-open", |s| {
                fixture::talk(s, Scenario::Steps, fixture::open_all);
            }),
            ("scripts", |s| {
                fixture::talk(s, Scenario::Steps, |s, now| {
                    s.send(
                        now,
                        crate::model::Event::View(moe_core::say::TranscriptView::Scripts),
                    );
                });
            }),
            ("cards", |s| {
                fixture::talk(s, Scenario::Cards, |_, _| ());
            }),
            ("cards-open", |s| {
                fixture::talk(s, Scenario::Cards, fixture::open_all);
            }),
            ("things", |s| {
                fixture::talk(s, Scenario::Things, |_, _| ());
            }),
            ("things-open", |s| {
                fixture::talk(s, Scenario::Things, fixture::open_all);
            }),
            ("finding", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::finds(s, now, "pedido 499")
                });
            }),
            ("find-failed", |s| {
                fixture::talk(s, Scenario::SearchFails, |s, now| {
                    fixture::finds(s, now, "pedido")
                });
            }),
            ("rewind", |s| {
                fixture::talk(s, Scenario::Queue, |s, _| {
                    s.surface = Some(Surface::Rewind(3));
                });
            }),
            ("rewind-chat", |s| {
                fixture::talk(s, Scenario::Queue, |s, _| {
                    s.surface = Some(Surface::Rewind(0));
                });
            }),
            ("rewind-old-host", |s| {
                fixture::talk(s, Scenario::OldQueue, |s, _| {
                    s.surface = Some(Surface::Rewind(0));
                });
            }),
            ("things-old-host", |s| {
                fixture::talk(s, Scenario::OldThings, |_, _| ());
            }),
            ("working", |s| {
                fixture::talk(s, Scenario::Working, |_, _| ());
            }),
            ("thinking-long", |s| {
                fixture::talk(s, Scenario::ThinkingLong, |_, _| ());
            }),
            ("broken", |s| {
                fixture::talk(s, Scenario::Broken, |_, _| ());
            }),
            ("pictures-wait", |s| {
                fixture::talk(s, Scenario::PicturesNoAnswer, |_, _| ());
            }),
            ("artifacts", |s| {
                fixture::talk(s, Scenario::Artifacts, |_, _| ());
            }),
            ("artifact-page", |s| {
                fixture::talk(s, Scenario::Artifacts, |s, _| {
                    fixture::artifact(s, 1);
                });
            }),
            ("artifact-text", |s| {
                fixture::talk(s, Scenario::Artifacts, |s, _| {
                    fixture::artifact(s, 2);
                });
            }),
            ("plan-review", |s| {
                fixture::talk(s, Scenario::Plan, |_, _| ());
            }),
            ("plan-approved", |s| {
                fixture::talk(s, Scenario::Plan, |s, _| fixture::artifact(s, 1));
            }),
            ("artifact-drawing", |s| {
                fixture::talk(s, Scenario::Artifacts, |s, _| {
                    fixture::artifact(s, 3);
                });
            }),
            ("artifact-chart", |s| {
                fixture::talk(s, Scenario::Artifacts, |s, _| {
                    fixture::artifact(s, 4);
                });
            }),
            ("artifact-bad-chart", |s| {
                fixture::talk(s, Scenario::Artifacts, |s, _| {
                    fixture::artifact(s, 5);
                });
            }),
            ("artifact-diff", |s| {
                fixture::talk(s, Scenario::Artifacts, |s, _| {
                    fixture::artifact(s, 6);
                });
            }),
            ("run-output", |s| {
                fixture::talk(s, Scenario::Cards, |s, now| {
                    panel::show(s, Pane::Tasks);
                    crate::tasks::toggle(s, now, "r1".into());
                });
            }),
            ("plan", |s| {
                fixture::talk(s, Scenario::Things, |s, _| s.surface = Some(Surface::Plan));
            }),
            ("detail-menu", |s| {
                fixture::act(s, true, |s, _| s.surface = Some(Surface::Detail));
            }),
            ("picture", |s| {
                fixture::talk(s, Scenario::Things, fixture::shows_picture);
            }),
            ("thinking", |s| {
                fixture::talk(s, Scenario::Thinking, |_, _| ());
            }),
            ("starting", |s| {
                fixture::talk(s, Scenario::Starting, |_, _| ());
            }),
            ("queue", |s| {
                fixture::talk(s, Scenario::Queue, |_, _| ());
            }),
            ("group", |s| {
                fixture::talk(s, Scenario::Group, |_, _| ());
            }),
            ("group-turned", |s| {
                fixture::talk(s, Scenario::Group, |s, _| s.bot.turned = true);
            }),
            ("group-waits", |s| {
                fixture::talk(s, Scenario::GroupNoAnswer, |_, _| ());
            }),
            ("group-failed", |s| {
                fixture::talk(s, Scenario::GroupFails, |_, _| ());
            }),
            ("group-alone", |s| {
                fixture::talk(s, Scenario::GroupAlone, |_, _| ());
            }),
            ("hub-empty", |s| {
                fixture::talk(s, Scenario::HubEmpty, |_, _| ());
            }),
            ("hub", |s| {
                fixture::talk(s, Scenario::Hub, |_, _| ());
            }),
            ("hub-waits", |s| {
                fixture::talk(s, Scenario::HubWaits, |_, _| ());
            }),
            ("hub-talk", |s| {
                fixture::talk(s, Scenario::HubTalk, |_, _| ());
            }),
            ("hub-old", |s| {
                fixture::talk(s, Scenario::Hub, |s, _| s.surface = Some(Surface::OldChats));
            }),
            ("group-offline", |s| {
                fixture::talk(s, Scenario::Group, fixture::drops);
            }),
            ("bot", |s| fixture::bot(s, Scenario::Group)),
            ("bot-waits", |s| fixture::bot(s, Scenario::GroupNoAnswer)),
            ("bot-failed", |s| fixture::bot(s, Scenario::GroupFails)),
            ("bot-empty", |s| fixture::bot(s, Scenario::NoBots)),
            ("bot-offline", |s| {
                fixture::talk(s, Scenario::Group, |s, now| {
                    fixture::drops(s, now);
                    s.surface = Some(Surface::Bot);
                });
            }),
            ("new-menu-remote", |s| {
                fixture::act(s, false, |s, _| s.surface = Some(Surface::New));
            }),
            ("idea", |s| {
                fixture::new_app(s, Scenario::Ready, |s, now| {
                    s.send(now, Event::Create);
                });
            }),
            ("idea-plan", |s| {
                fixture::new_app(s, Scenario::Ready, fixture::planned);
            }),
            ("idea-waits", |s| {
                fixture::new_app(s, Scenario::PlanNoAnswer, fixture::planned);
            }),
            ("idea-failed", |s| {
                fixture::new_app(s, Scenario::PlanFails, fixture::planned);
            }),
            ("idea-again-failed", |s| {
                fixture::new_app(s, Scenario::Ready, fixture::plan_again_failed);
            }),
            ("idea-offline", |s| {
                fixture::new_app(s, Scenario::Ready, |s, now| {
                    fixture::drops(s, now);
                    fixture::planned(s, now);
                });
            }),
            ("idea-making", |s| {
                fixture::new_app(s, Scenario::HoldsWrites, fixture::confirmed);
            }),
            ("idea-refused", |s| {
                fixture::new_app(s, Scenario::Refuses, fixture::confirmed);
            }),
            ("setup", |s| {
                fixture::new_app(s, Scenario::Ready, fixture::made);
            }),
            ("setup-waits", |s| {
                fixture::new_app(s, Scenario::SetupNoAnswer, fixture::made);
            }),
            ("setup-failed", |s| {
                fixture::new_app(s, Scenario::SetupFails, fixture::made);
            }),
            ("setup-offline", |s| {
                fixture::new_app(s, Scenario::SetupNoAnswer, |s, now| {
                    fixture::made(s, now);
                    fixture::drops(s, now);
                });
            }),
            ("permission", |s| {
                fixture::talk(s, Scenario::Permission, |_, _| ());
            }),
            ("question", |s| {
                fixture::talk(s, Scenario::Form, |_, _| ());
            }),
            ("model-menu", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| s.surface = Some(Surface::Model));
            }),
            ("mode-menu", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| s.surface = Some(Surface::Mode));
            }),
            ("machine-menu", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| {
                    s.surface = Some(Surface::Machine)
                });
            }),
            ("machine-menu-two", |s| {
                fixture::two_computers(s);
            }),
            ("context", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| s.on_ring = true);
            }),
            ("asleep", |s| {
                fixture::talk(s, Scenario::Asleep, |_, _| ());
            }),
            ("commands", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| fixture::types(s, "/"));
            }),
            ("attached", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| fixture::attaches(s));
            }),
            ("reply", |s| {
                fixture::talk(s, Scenario::Group, |s, _| fixture::replies(s));
            }),
            ("mentions", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| fixture::types(s, "veja @ma"));
            }),
            ("mentions-failed", |s| {
                fixture::talk(s, Scenario::NamesFail, |s, _| fixture::types(s, "@ma"));
            }),
            ("mentions-group", |s| {
                fixture::talk(s, Scenario::Group, |s, _| fixture::types(s, "@"));
            }),
            ("map", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::types(s, "/map");
                    s.surface = Some(Surface::Map);
                    s.send(now, Event::Submit(false));
                });
            }),
            ("step-whole", |s| {
                fixture::talk(s, Scenario::Steps, |s, _| {
                    s.surface = Some(Surface::Step(11));
                });
            }),
            ("older", |s| {
                fixture::from_the_middle(s, Scenario::OlderNoAnswer);
            }),
            ("older-failed", |s| {
                fixture::from_the_middle(s, Scenario::OlderFails);
            }),
            ("project-menu", |s| {
                fixture::act(s, true, |s, _| {
                    fixture::menu_of(s, "project-/exemplo/proj-a")
                });
            }),
            ("project-menu-remote", |s| {
                fixture::act(s, false, |s, _| {
                    fixture::menu_of(s, "project-/exemplo/proj-a")
                });
            }),
            ("group-menu", |s| {
                fixture::act(s, true, |s, now| {
                    // Closed, so the group is on screen.
                    s.send(now, Event::Fold("project-/exemplo/proj-a".into()));
                    fixture::menu_of(s, "section-0");
                });
            }),
            ("project-move", |s| {
                fixture::act(s, true, |s, now| fixture::shows(s, now, Surface::Move));
            }),
            ("project-branch", |s| {
                fixture::act(s, true, |s, now| fixture::shows(s, now, Surface::Branch));
            }),
            ("project-edit", |s| {
                fixture::act(s, true, |s, now| {
                    fixture::shows(s, now, Surface::EditProject)
                });
            }),
            ("project-code-taken", |s| {
                fixture::act(s, true, |s, now| {
                    fixture::shows(s, now, Surface::EditProject);
                    s.asked.code = TextEdit::new("PRB");
                });
            }),
            ("project-remove", |s| {
                fixture::act(s, true, |s, now| {
                    fixture::shows(s, now, Surface::RemoveProject)
                });
            }),
            ("group-name", |s| {
                fixture::act(s, true, |s, _| project::name_group(s, true));
            }),
            ("notices", |s| {
                fixture::act(s, true, |s, now| fixture::shows(s, now, Surface::Notices));
            }),
            ("board", |s| {
                fixture::talk(s, Scenario::Board, fixture::board::opens);
            }),
            ("list", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| s.list = true);
            }),
            // Only a phone has it: where there is more room the list is beside the page.
            ("project", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    (s.home, s.list) = (false, true);
                    s.within = Some("/exemplo/proj-a".into());
                });
            }),
            ("settings-inside", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::General);
                    s.settings.inside = true;
                });
            }),
            ("docs", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Decisions);
                    crate::files::read(s, now, "docs/adr/0002-precos.md".into());
                });
            }),
            ("diagram", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Machines);
                    crate::files::read(s, now, "docs/state-machines/pedido.md".into());
                });
            }),
            ("source", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    crate::files::read(s, now, "src/loja.rs".into());
                });
            }),
            ("source-find", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    crate::files::read(s, now, "src/loja.rs".into());
                    s.code.find = Some(crate::code::Find {
                        words: TextEdit::new("ITENS"),
                        ..Default::default()
                    });
                });
            }),
            ("source-edit", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    let was = "itens.iter().map(|i| i.preco).sum()";
                    unsaved(s, was, "itens.iter().map(Item::preco).sum()");
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    crate::files::read(s, now, "src/loja.rs".into());
                });
            }),
            ("source-clash", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    let was = "itens.iter().map(|i| i.valor).sum()";
                    unsaved(s, was, "itens.iter().map(Item::preco).sum()");
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    crate::files::read(s, now, "src/loja.rs".into());
                });
            }),
            ("source-shut", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    let was = "itens.iter().map(|i| i.preco).sum()";
                    unsaved(s, was, "itens.iter().map(Item::preco).sum()");
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    crate::files::read(s, now, "src/loja.rs".into());
                    crate::code::leave(s, now, "src/loja.rs");
                });
            }),
            ("source-symbols", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                });
            }),
            ("source-symbol", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                    crate::files::read(s, now, "total".into());
                });
            }),
            ("source-symbol-many", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                    crate::files::read(s, now, "Item".into());
                });
            }),
            ("source-map-off", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-b".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                });
            }),
            ("source-map-getting", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-b".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                    let project = "/exemplo/proj-b".into();
                    let made = moe_proto::Command::SetCodeMap { project, on: true };
                    s.send(now, Event::Write(made));
                });
            }),
            ("source-map-reading", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-c".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                    let project = "/exemplo/proj-c".into();
                    let made = moe_proto::Command::SetCodeMap { project, on: true };
                    s.send(now, Event::Write(made));
                });
            }),
            ("source-map-failed", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-c".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                });
            }),
            ("source-map-none", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-d".into())));
                    crate::files::open(s, now, crate::files::Shelf::Symbols);
                });
            }),
            ("source-nothing", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Source);
                });
            }),
            ("source-copies", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    s.code.picks = true;
                });
            }),
            ("source-copy", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    crate::files::read(s, now, "docs/specs/carrinho.md".into());
                    crate::files::read(s, now, "src/loja.rs".into());
                    crate::code::choose(s, now, Some("card-12".into()));
                    crate::code::talk(s, now);
                });
            }),
            ("source-compare", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Source);
                    crate::files::read(s, now, "src/loja.rs".into());
                    crate::code::choose(s, now, Some("card-12".into()));
                    s.code.compare = true;
                });
            }),
            ("servers", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Servers);
                });
            }),
            ("overview", |s| {
                fixture::overview::scene(s, Goes::Busy, Shows::Page);
            }),
            ("overview-many", |s| {
                fixture::overview::scene(s, Goes::Many, Shows::Page);
            }),
            ("overview-quiet", |s| {
                fixture::overview::scene(s, Goes::Quiet, Shows::Page);
            }),
            ("overview-empty", |s| {
                fixture::overview::scene(s, Goes::Empty, Shows::Page);
            }),
            ("overview-asleep", |s| {
                fixture::overview::scene(s, Goes::Asleep, Shows::Page);
            }),
            ("overview-lost", |s| {
                fixture::overview::scene(s, Goes::Busy, Shows::Lost);
            }),
            ("overview-line", |s| {
                fixture::overview::scene(s, Goes::Busy, Shows::Talk);
            }),
            ("overview-line-lost", |s| {
                fixture::overview::scene(s, Goes::Busy, Shows::LostTalk);
            }),
            ("overview-line-quiet", |s| {
                fixture::overview::scene(s, Goes::Quiet, Shows::Talk);
            }),
            ("docs-diary", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Logbook);
                });
            }),
            ("docs-empty", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::files::open(s, now, crate::files::Shelf::Machines);
                });
            }),
            ("inbox", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    s.inbox = true;
                });
            }),
            ("board-columns", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::opens(s, now);
                    s.board.columns = true;
                });
            }),
            ("board-long", |s| {
                fixture::talk(s, Scenario::BoardLong, fixture::board::opens);
            }),
            ("board-empty", |s| {
                fixture::talk(s, Scenario::BoardEmpty, fixture::board::opens);
            }),
            ("board-no-answer", |s| {
                fixture::talk(s, Scenario::BoardNoAnswer, fixture::board::opens);
            }),
            ("board-failed", |s| {
                fixture::talk(s, Scenario::BoardFails, fixture::board::opens);
            }),
            ("board-card", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::opens(s, now);
                    s.surface = Some(Surface::Card(13));
                });
            }),
            ("board-consequences", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::opens(s, now);
                    s.surface = Some(Surface::Card(14));
                    s.board.report = true;
                });
            }),
            ("board-edit", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::asks(s, now, 41, Surface::CardEdit);
                });
            }),
            ("board-accept", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::asks(s, now, 14, Surface::CardAccept);
                });
            }),
            ("board-refused", |s| {
                fixture::talk(s, Scenario::Refuses, |s, now| {
                    fixture::board::opens(s, now);
                    s.send(now, Event::Write(writes::move_card(12, Lane::Ready)));
                });
            }),
            ("board-design", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::asks(s, now, 12, Surface::CardDesign);
                    let read = Read::Frames("/exemplo/proj-a".into());
                    s.send(now, Event::Again(read));
                });
            }),
            ("board-drag", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::opens(s, now);
                    s.board.picked = [41, 42].into();
                    s.board.over = Some(board::Over::Before(40));
                });
            }),
            ("board-menu", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::opens(s, now);
                    board::ask(s, 12, None);
                });
            }),
            ("panels", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| {
                    panel::show(s, Pane::Side);
                    panel::show(s, Pane::Activity);
                });
            }),
            ("panels-apart", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| {
                    panel::show(s, Pane::Resources);
                    panel::show(s, Pane::Side);
                    panel::place(s, Pane::Activity, Placement::Popup);
                    if let Some(l) = panel::layout_mut(s) {
                        l.toggle_side_split();
                    }
                });
            }),
            ("panels-menu", |s| {
                fixture::talk(s, Scenario::Ready, |s, _| {
                    panel::show(s, Pane::Side);
                    s.surface = Some(Surface::PanelPlace(Pane::Side));
                });
            }),
            ("terminal", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Terminal]);
                });
            }),
            ("changes-open", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Changes]);
                    fixture::reads_change(s);
                });
            }),
            ("changes-long", |s| {
                fixture::talk(s, Scenario::PanelsLong, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Changes]);
                    fixture::reads_change(s);
                });
            }),
            ("changes-blast", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Changes]);
                    s.model.panes.blast_open = true;
                });
            }),
            ("changes-impact", |s| {
                fixture::talk(s, Scenario::PanelsLong, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Changes]);
                    s.model.panes.blast_open = true;
                });
            }),
            ("changes-base", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Changes]);
                    s.surface = Some(Surface::CommitBase);
                });
            }),
            ("tasks", |s| {
                fixture::talk(s, Scenario::Cards, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Tasks]);
                });
            }),
            ("tasks-ask", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Tasks]);
                    s.tasks.picked = Some("publicar".into());
                    s.surface = Some(Surface::RunTask);
                });
            }),
            ("tasks-file", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Tasks]);
                    fixture::writes_tasks(s);
                });
            }),
            ("activity", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Activity]);
                });
            }),
            ("terminal-close", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::shows_panes(s, now, &[Pane::Terminal]);
                    s.term.closing = Some("t1".into());
                    s.surface = Some(Surface::CloseTab);
                });
            }),
            ("terminal-wait", |s| {
                fixture::pane(s, Scenario::PanelsNoAnswer, Pane::Terminal)
            }),
            ("terminal-failed", |s| {
                fixture::pane(s, Scenario::PanelsFail, Pane::Terminal)
            }),
            ("terminal-empty", |s| {
                fixture::pane(s, Scenario::PanelsEmpty, Pane::Terminal)
            }),
            ("terminal-offline", |s| {
                fixture::pane(s, Scenario::PanelsLoseLink, Pane::Terminal)
            }),
            ("terminal-never", |s| {
                fixture::pane(s, Scenario::PanelsNeverUp, Pane::Terminal)
            }),
            ("changes-wait", |s| {
                fixture::pane(s, Scenario::PanelsNoAnswer, Pane::Changes)
            }),
            ("changes-failed", |s| {
                fixture::pane(s, Scenario::PanelsFail, Pane::Changes)
            }),
            ("changes-empty", |s| {
                fixture::pane(s, Scenario::PanelsEmpty, Pane::Changes)
            }),
            ("changes-offline", |s| {
                fixture::pane(s, Scenario::PanelsLoseLink, Pane::Changes)
            }),
            ("changes-never", |s| {
                fixture::pane(s, Scenario::PanelsNeverUp, Pane::Changes)
            }),
            ("tasks-wait", |s| {
                fixture::pane(s, Scenario::PanelsNoAnswer, Pane::Tasks)
            }),
            ("tasks-failed", |s| {
                fixture::pane(s, Scenario::PanelsFail, Pane::Tasks)
            }),
            ("tasks-empty", |s| {
                fixture::pane(s, Scenario::PanelsEmpty, Pane::Tasks)
            }),
            ("tasks-offline", |s| {
                fixture::pane(s, Scenario::PanelsLoseLink, Pane::Tasks)
            }),
            ("tasks-never", |s| {
                fixture::pane(s, Scenario::PanelsNeverUp, Pane::Tasks)
            }),
            ("activity-wait", |s| {
                fixture::pane(s, Scenario::PanelsNoAnswer, Pane::Activity)
            }),
            ("activity-failed", |s| {
                fixture::pane(s, Scenario::PanelsFail, Pane::Activity)
            }),
            ("activity-empty", |s| {
                fixture::pane(s, Scenario::PanelsEmpty, Pane::Activity)
            }),
            ("activity-offline", |s| {
                fixture::pane(s, Scenario::PanelsLoseLink, Pane::Activity)
            }),
            ("activity-never", |s| {
                fixture::pane(s, Scenario::PanelsNeverUp, Pane::Activity)
            }),
            ("side", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    panel::show(s, Pane::Side);
                });
            }),
            ("manager", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    panel::show(s, Pane::Resources);
                });
            }),
            ("manager-asks", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    panel::show(s, Pane::Resources);
                    fixture::beside::doubts(s);
                });
            }),
            ("design", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    panel::show(s, Pane::Design);
                });
            }),
            ("design-large", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    panel::show(s, Pane::Design);
                    design::open(s, 11);
                    design::turn_thread(s, 1);
                });
            }),
            ("design-wide", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    panel::show(s, Pane::Design);
                    design::open(s, 12);
                });
            }),
            ("views", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| fixture::beside::looks(s, None));
            }),
            ("project-views", |s| {
                fixture::talk(s, Scenario::Beside, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::views::list(s);
                });
            }),
            ("view-new", |s| {
                fixture::talk(s, Scenario::Beside, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::views::list(s);
                    s.views.fresh = true;
                    s.model.ports = vec![(5173, "vite".into())];
                });
            }),
            ("results", |s| {
                fixture::talk(s, Scenario::Beside, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::views::results(s, now);
                });
            }),
            ("view-saved", |s| {
                fixture::talk(s, Scenario::Beside, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    let one = fixture::board::saved_views().remove(0);
                    crate::views::open(s, now, None, Some(one));
                });
            }),
            ("view-live", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    fixture::beside::looks(s, Some(2))
                });
            }),
            ("view-share", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    fixture::beside::looks(s, Some(2));
                    s.surface = Some(Surface::Share);
                });
            }),
            ("view-share-out", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    fixture::beside::looks(s, Some(2));
                    s.surface = Some(Surface::Share);
                    let reason = moe_proto::Reason::NoAccount;
                    let code = moe_proto::ErrorCode::NotAvailable;
                    s.views.no_link = Some(moe_proto::ProtoError::because(code, reason, ""));
                });
            }),
            ("view-size", |s| {
                fixture::beside::shares(s, |s, _| {
                    fixture::beside::points(s);
                    s.views
                        .list
                        .iter_mut()
                        .for_each(|v| v.size = Some((1600, 900)));
                    s.surface = Some(Surface::ViewSize);
                });
            }),
            ("view-shared", |s| {
                fixture::beside::shares(s, |s, _| fixture::beside::points(s));
            }),
            ("view-shared-link", |s| {
                fixture::beside::shares(s, |s, _| {
                    fixture::beside::points(s);
                    s.surface = Some(Surface::Share);
                });
            }),
            ("view-shared-turns", |s| {
                fixture::beside::presents(s, |s, _| {
                    fixture::beside::points(s);
                    s.surface = Some(Surface::Share);
                });
            }),
            ("view-needs", |s| {
                fixture::beside::serves(s, |s, _| {
                    (s.views.page, s.views.open) = (true, Some(6));
                });
            }),
            ("view-design", fixture::beside::designs),
            ("design-drawn", fixture::beside::draws),
            ("view-served", |s| {
                fixture::beside::serves(s, |s, now| {
                    let title = "vitest".into();
                    s.send(now, Event::ViewServed { view: 6, title });
                });
            }),
            ("plugin", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    panel::show(s, Pane::Plugin);
                });
            }),
            ("plugin-menu", |s| {
                fixture::talk(s, Scenario::Beside, |s, _| {
                    s.inside.plugins.open = true;
                    s.inside.plugins.which = fixture::beside::PLUGIN.into();
                    s.surface = Some(Surface::Plugins);
                });
            }),
            ("view-own", |s| {
                fixture::talk(s, Scenario::Beside, |s, now| {
                    s.send(now, Event::Focus(Some("/exemplo/proj-a".into())));
                    crate::browser::open(s, now, "https://exemplo.com/pedidos");
                });
            }),
            ("artifact-switch", |s| {
                fixture::talk(s, Scenario::Artifacts, |s, _| {
                    fixture::artifact(s, 1);
                    s.surface = Some(Surface::ArtifactSwitch);
                });
            }),
            ("settings-general", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::General);
                });
            }),
            ("settings-work", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Work);
                });
            }),
            ("settings-engines", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Engines);
                });
            }),
            ("settings-bots", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Bots);
                });
            }),
            ("settings-rules", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Rules);
                });
            }),
            ("settings-plugins", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Plugins);
                });
            }),
            ("settings-devices", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    let machine = Some("oficina".into());
                    settings::form::write(s, now, Command::OfferThrough { machine });
                });
            }),
            ("settings-own", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::account(s);
                    fixture::settings::opens(s, now, Page::Account);
                    s.settings.inside = true;
                });
            }),
            ("settings-account", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    let machine = Some("https://moe.example.com".into());
                    settings::form::write(s, now, Command::OfferThrough { machine });
                });
            }),
            ("settings-connections", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Connections);
                });
            }),
            ("settings-devices-open", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    fixture::settings::unfolds(s);
                });
            }),
            ("settings-permissions", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Permissions);
                });
            }),
            ("settings-advanced", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Advanced);
                });
            }),
            ("settings-empty-rules", |s| {
                fixture::talk(s, Scenario::SettingsEmpty, |s, now| {
                    fixture::settings::opens(s, now, Page::Rules);
                });
            }),
            ("settings-empty-plugins", |s| {
                fixture::talk(s, Scenario::SettingsEmpty, |s, now| {
                    fixture::settings::opens(s, now, Page::Plugins);
                });
            }),
            ("settings-empty-devices", |s| {
                fixture::talk(s, Scenario::SettingsEmpty, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                });
            }),
            ("settings-empty-permissions", |s| {
                fixture::talk(s, Scenario::SettingsEmpty, |s, now| {
                    fixture::settings::opens(s, now, Page::Permissions);
                });
            }),
            ("settings-no-answer", |s| {
                fixture::talk(s, Scenario::SettingsNoAnswer, |s, now| {
                    fixture::settings::opens(s, now, Page::General);
                });
            }),
            ("settings-failed", |s| {
                fixture::talk(s, Scenario::SettingsFail, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                });
            }),
            ("settings-refused", |s| {
                fixture::talk(s, Scenario::Refuses, |s, now| {
                    fixture::settings::opens(s, now, Page::General);
                    let on = false;
                    let preference = moe_proto::Preference::Notifications(on);
                    settings::form::write(s, now, Command::SetPreference { preference });
                });
            }),
            ("settings-pairing", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    let scope = "control".into();
                    settings::form::write(
                        s,
                        now,
                        Command::PairDevice {
                            scope,
                            machine: None,
                        },
                    );
                });
            }),
            ("settings-revoke", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    let device_id = "d1".into();
                    settings::form::doubt(s, Command::RevokeDevice { device_id });
                });
            }),
            ("settings-machine-ready", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    fixture::settings::unfolds(s);
                    let machine = || "oficina".to_string();
                    let test = Command::TestMachine { machine: machine() };
                    settings::form::write(s, now, test);
                    let setup = Command::GetMachineSetup { machine: machine() };
                    settings::form::write(s, now, setup);
                });
            }),
            ("settings-machine-new", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    s.settings.open = Some(settings::form::machine(None));
                });
            }),
            ("settings-rule-edit", |s| {
                fixture::talk(s, Scenario::Ready, |s, now| {
                    fixture::settings::opens(s, now, Page::Permissions);
                    s.settings.open = Some("rule-0/".into());
                });
            }),
            ("settings-remote-host", |s| {
                fixture::act(s, false, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                });
            }),
            ("machines-free", |s| {
                fixture::talk(s, Scenario::MachinesFree, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    fixture::settings::unfolds(s);
                });
            }),
            ("machines-full", |s| {
                fixture::talk(s, Scenario::MachinesFull, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    fixture::settings::unfolds(s);
                });
            }),
            ("machines-full-open", |s| {
                fixture::talk(s, Scenario::MachinesFull, fixture::settings::machines_open);
            }),
            ("machines-unused-limit", |s| {
                fixture::talk(s, Scenario::MachinesFull, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    fixture::settings::unfolds(s);
                    s.settings.put(&machines::of_machine(machines::HERE), "8");
                });
            }),
            ("machines-project-full", |s| {
                fixture::talk(s, Scenario::MachinesProjectFull, |s, now| {
                    fixture::settings::opens(s, now, Page::Devices);
                    fixture::settings::unfolds(s);
                });
            }),
            ("machines-move", |s| {
                fixture::talk(s, Scenario::MachinesFull, |s, now| {
                    fixture::settings::moves_home(s, now, 0);
                });
            }),
            ("machines-offline", |s| {
                fixture::settings::offline(s);
                s.settings.page = Some(Page::Devices);
            }),
            ("board-drafts", |s| {
                fixture::talk(s, Scenario::Drafts, fixture::board::opens);
            }),
            ("card-draft", |s| {
                fixture::talk(s, Scenario::Drafts, |s, now| {
                    fixture::board::issue(s, now, 81);
                });
            }),
            ("card-draft-later", |s| {
                fixture::talk(s, Scenario::Drafts, |s, now| {
                    fixture::board::issue(s, now, 80);
                });
            }),
            ("card-draft-approved", |s| {
                fixture::talk(s, Scenario::Drafts, |s, now| {
                    fixture::board::issue(s, now, 79);
                });
            }),
            ("board-held", |s| {
                fixture::talk(s, Scenario::MachinesFull, fixture::board::opens);
            }),
            ("settings-offline", |s| {
                fixture::settings::offline(s);
            }),
            ("sheet-queue", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::settings(s, now);
                });
            }),
            ("sheet-queue-remote", |s| {
                fixture::act(s, false, |s, now| {
                    fixture::board::settings(s, now);
                });
            }),
            ("sheet-no-answer", |s| {
                fixture::talk(s, Scenario::SheetsNoAnswer, |s, now| {
                    fixture::board::settings(s, now);
                });
            }),
            ("sheet-failed", |s| {
                fixture::talk(s, Scenario::SheetsFail, |s, now| {
                    fixture::board::settings(s, now);
                });
            }),
            ("sheet-offline", |s| {
                fixture::talk(s, Scenario::LosesLink, |s, now| {
                    fixture::board::settings(s, now);
                });
            }),
            ("sheet-team", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::section(s, now, board::Section::Team);
                    s.send(
                        now,
                        Event::Write(moe_proto::Command::SetTeamPick {
                            project: "/exemplo/proj-a".into(),
                            role: "worker".into(),
                            agent: Some("agy".into()),
                            model: None,
                            grade: None,
                        }),
                    );
                });
            }),
            ("sheet-team-remote", |s| {
                fixture::act(s, false, |s, now| {
                    fixture::board::section(s, now, board::Section::Team);
                });
            }),
            ("sheet-team-failed", |s| {
                fixture::talk(s, Scenario::SheetsFail, |s, now| {
                    fixture::board::section(s, now, board::Section::Team);
                });
            }),
            ("sheet-rules", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::section(s, now, board::Section::Rules);
                });
            }),
            ("sheet-rules-empty", |s| {
                fixture::talk(s, Scenario::SheetsEmpty, |s, now| {
                    fixture::board::section(s, now, board::Section::Rules);
                });
            }),
            ("sheet-rules-refused", |s| {
                fixture::talk(s, Scenario::Refuses, fixture::board::rules_sent);
            }),
            ("sheet-rules-remote", |s| {
                fixture::act(s, false, |s, now| {
                    fixture::board::section(s, now, board::Section::Rules);
                });
            }),
            ("sheet-base", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::section(s, now, board::Section::Base);
                });
            }),
            ("sheet-base-empty", |s| {
                fixture::talk(s, Scenario::SheetsEmpty, |s, now| {
                    fixture::board::section(s, now, board::Section::Base);
                });
            }),
            ("sheet-watch", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::board::section(s, now, board::Section::Watch);
                });
            }),
            ("sheet-watch-empty", |s| {
                fixture::talk(s, Scenario::SheetsEmpty, |s, now| {
                    fixture::board::section(s, now, board::Section::Watch);
                });
            }),
            ("sheet-watch-no-answer", |s| {
                fixture::talk(s, Scenario::SheetsNoAnswer, |s, now| {
                    fixture::board::section(s, now, board::Section::Watch);
                });
            }),
            ("decisions", |s| {
                fixture::talk(s, Scenario::Board, fixture::board::decisions);
            }),
            ("decisions-empty", |s| {
                fixture::talk(s, Scenario::SheetsEmpty, fixture::board::decisions);
            }),
            ("decisions-no-answer", |s| {
                fixture::talk(s, Scenario::SheetsNoAnswer, fixture::board::decisions);
            }),
            ("decisions-failed", |s| {
                fixture::talk(s, Scenario::SheetsFail, fixture::board::decisions);
            }),
            ("migrate", |s| {
                fixture::talk(s, Scenario::Board, |s, now| {
                    fixture::shows(s, now, Surface::Migrate);
                    sheets::ask_migrate(s, now);
                    s.sheets.migrate.agent = Some("claude".into());
                });
            }),
            ("reduced", |s| {
                fixture::scene(s, Scenario::Ready, true);
                s.reduce_motion = true;
            }),
        ],
        setup: Some(setup),
        poll: Some(poll),
        on_key: Some(on_key),
        ..AppSpec::without_init("Moe", WINDOW, view)
    };
    // Only when it is used: with a compositor installed Rune needs a graphics card even to draw one image without a window.
    let lens = state.glass == Glass::Lens;
    let app = spec.with_state(state).chrome(CHROME);
    // For the view to change it. Anywhere else it would take the system's frame away.
    #[cfg(target_os = "macos")]
    let app = app.titlebar(moe_kit::values::TITLEBAR);
    let app = app
        .on_url_change(swipe::moved)
        .on_ime(composed)
        .on_frame_drawn(watch(part));
    let app = paced(app, std::env::var(RATE_OVERRIDE).ok().as_deref());
    if lens {
        app.effect_compositor(LensCompositor::default())
    } else {
        app
    }
}

/// Another number of frames a second in the place of [`AMBIENT_RATE`], to measure with; `0` draws everything at the screen's rate again.
const RATE_OVERRIDE: &str = "MOE_AMBIENT_FPS";

/// A shop with a line of it written again and not saved, by somebody who opened it when that line was `was`.
fn unsaved(s: &mut State, was: &str, is: &str) {
    let all = |line: &str| {
        format!("/// A loja.\npub fn total(itens: &[Item]) -> u64 {{\n    {line}\n}}\n")
    };
    let of = ("/exemplo/proj-a".into(), None, "src/loja.rs".into());
    let (base, text) = (all(was), all(is));
    s.unsaved.insert(of, crate::code::Unsaved { base, text });
}

/// Caps what moves with nobody touching it. What the person moves stays at the screen's rate, and a covered or minimized window draws
/// nothing at all: Rune does both by itself.
pub fn paced(app: App<State>, rate: Option<&str>) -> App<State> {
    let rate = rate.and_then(|r| r.parse().ok()).unwrap_or(AMBIENT_RATE);
    // To Rune a rate of zero is no cap.
    app.ambient_fps(rate)
        .unfocused_fps(UNFOCUSED_RATE.min(rate))
}

/// Lets the frame around the sheet show what is behind the window (`moe_kit::containers::shell`). Only macOS has a glass of its own for it.
pub fn see_through(app: App<State>) -> App<State> {
    app.transparent(cfg!(target_os = "macos"))
}

/// Limits what the pictures take on the graphics card, for the person's window. Rune then never takes away one that is on screen, and one that
/// comes back after others took its place is drawn small until it is whole, not as an empty frame.
pub fn limit_pictures(app: App<State>) -> App<State> {
    // Together they are what Rune keeps when nobody sets a limit.
    let limit = GpuBudget {
        resident: 64 * 1024 * 1024,
        volatile: 32 * 1024 * 1024,
    };
    // With a limit and no graphics card no picture is ever ready, and only a Mac is sure to have one.
    app.image_gpu_budget(cfg!(target_os = "macos").then_some(limit))
}
