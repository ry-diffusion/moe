//! What the person does in the settings: the page that is open, what is typed and not saved yet, the menu and the question that are open.
//!
//! A field has a text of its own only from the first change on; until then it shows what the Host has. It goes when it was saved, and stays
//! when it was refused or when more was typed while it was on its way, so nothing typed is lost.

use std::collections::HashMap;

use moe_core::say::TranscriptView;
use moe_i18n::Lang;
use moe_proto::{
    AccountEdit, BotEdit, Command, ConnectionEdit, MachineAddress, MachineEdit, Reason, SecretText,
};
use rune::{TextEdit, Tx};

use crate::app::{State, Surface};
use crate::model::{Event, Read};
use crate::settings::{Ask, Page};
use crate::writes::End;

/// The fields that hold a secret. They are emptied the moment it leaves.
pub const TOKEN: &str = "connection/token";
pub const PUSH: &str = "push/address";

#[derive(Default)]
pub struct Form {
    /// `None` while the settings are closed.
    pub page: Option<Page>,
    last: Page,
    /// On a phone: the page is on screen, and not the menu it is picked from.
    pub(crate) inside: bool,
    pub find: TextEdit,
    /// The field whose menu is open, by its key.
    pub(crate) picking: Option<String>,
    /// The rule, the bot or the machine that is being changed: the start of the names of its fields.
    pub open: Option<String>,
    texts: HashMap<String, TextEdit>,
    /// Files of rules that were changed: the text each one had when that began.
    opened: HashMap<String, Option<String>>,
    /// The file somebody else changed meanwhile.
    pub(crate) conflict: Option<String>,
    /// The saves on their way.
    sent: Vec<Sent>,
    /// Whether the thoughts stay open by the setting, as it was followed last: what the person picks in a conversation is not undone.
    thinking: bool,
    /// What the question that is open is about to send.
    pub(crate) doubt: Option<Command>,
    pub machines: crate::machines::Lists,
    /// The next device that is paired only follows.
    pub pairs_to_read: bool,
}

/// A save on its way: the write, the start of the names of its fields, and what they had then.
struct Sent {
    write: u64,
    start: String,
    had: HashMap<String, String>,
}

impl Form {
    /// The text of a field: what was typed, or `saved`.
    pub fn text(&self, field: &str, saved: &str) -> TextEdit {
        let typed = self.texts.get(field).cloned();
        typed.unwrap_or_else(|| TextEdit::new(saved))
    }

    /// What was typed in it, when that is something else than `saved`.
    pub fn typed(&self, field: &str, saved: &str) -> Option<&str> {
        let typed = self.texts.get(field).map(|t| t.text.as_str());
        typed.filter(|t| *t != saved)
    }

    /// The same whole: what is there now, changed or not.
    pub fn now(&self, field: &str, saved: &str) -> String {
        self.typed(field, saved).unwrap_or(saved).to_string()
    }

    pub fn edit(&mut self, field: &str, saved: &str) -> &mut TextEdit {
        let new = || TextEdit::new(saved);
        self.texts.entry(field.into()).or_insert_with(new)
    }

    pub fn put(&mut self, field: &str, words: &str) {
        self.texts.insert(field.into(), TextEdit::new(words));
    }

    /// The box of a file of rules. Its first change notes what the file had.
    pub fn edit_file(&mut self, path: &str, had: Option<&str>) -> &mut TextEdit {
        let note = || had.map(str::to_string);
        self.opened.entry(path.into()).or_insert_with(note);
        self.edit(&file(path), had.unwrap_or_default())
    }

    /// Whether this file was changed here and not saved.
    pub fn is_changed(&self, path: &str, had: &str) -> bool {
        self.typed(&file(path), had).is_some()
    }

    fn texts_under(&self, start: &str) -> HashMap<String, String> {
        let all = self.texts.iter();
        let under = all.filter(|(field, _)| field.starts_with(start));
        under.map(|(f, t)| (f.clone(), t.text.clone())).collect()
    }

    /// The Host took them. What was typed meanwhile stays, and a file of rules now starts from what was saved.
    fn saved(&mut self, start: &str, mut had: HashMap<String, String>) {
        if self.texts_under(start) == had {
            self.give_up(start);
        } else if let Some(path) = start.strip_prefix(FILE)
            && let Some(sent) = had.remove(start)
        {
            self.opened.insert(path.to_string(), Some(sent));
        }
    }

    fn drop_texts(&mut self, start: &str) {
        self.texts.retain(|field, _| !field.starts_with(start));
    }

    /// Gives up what was typed under this name.
    pub(crate) fn give_up(&mut self, start: &str) {
        self.drop_texts(start);
        self.open.take_if(|open| open == start);
        if let Some(path) = start.strip_prefix(FILE) {
            self.opened.remove(path);
            self.conflict.take_if(|of| of == path);
        }
    }
}

const FILE: &str = "file/";

pub(crate) fn file(path: &str) -> String {
    format!("{FILE}{path}")
}

/// Opens the settings where they were last, or at this page.
pub fn open(s: &mut State, now: f64, page: Option<Page>) {
    let page = page.unwrap_or(s.settings.last);
    (s.settings.page, s.settings.last) = (Some(page), page);
    s.settings.picking = None;
    s.surface = None;
    s.peek = None;
    for ask in page.asks() {
        s.send(now, Event::Again(Read::Settings(ask.clone())));
    }
    if page == Page::Account {
        s.account.given = None;
        crate::account::look(s);
    }
    if page == Page::Engines {
        s.send(now, Event::Again(Read::Engines));
    }
    if page == Page::Rules {
        let open = s.model.set.rule_of.clone();
        if let Some(path) = open.or_else(|| first_file(s)) {
            s.send(now, Event::Again(Read::Settings(Ask::Rule(path))));
        }
    }
}

fn first_file(s: &State) -> Option<String> {
    let all = &s.model.set.rules.shown()?.files;
    all.first().map(|f| f.path.clone())
}

pub fn close(s: &mut State) {
    s.settings.page = None;
    s.settings.picking = None;
    s.settings.doubt = None;
    // A secret that was not sent is not kept behind a closed page.
    s.settings.drop_texts(TOKEN);
    s.settings.drop_texts(PUSH);
    s.surface.take_if(|open| is_about(*open));
}

/// Open over the settings and about them.
pub(crate) fn is_about(surface: Surface) -> bool {
    matches!(surface, Surface::Choose | Surface::Sure)
}

/// Before each frame: what became of what was sent, and what must not outlive its page.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    let mut changed = false;
    s.model.set.watches = s.settings.page == Some(Page::Devices);
    s.model.set.watches_line = s.settings.page == Some(Page::Devices);
    let ended = |id: u64, s: &State| !s.model.pending.iter().any(|p| p.id == id);
    let (over, sent) = std::mem::take(&mut s.settings.sent)
        .into_iter()
        .partition(|sent: &Sent| ended(sent.write, s));
    s.settings.sent = sent;
    let over: Vec<Sent> = over;
    for Sent {
        write: id,
        start,
        had,
    } in over
    {
        changed = true;
        let mut told = s.model.notices.iter().filter(|n| n.write == id);
        let failed = told.find(|n| !matches!(n.end, End::Done { .. }));
        let reason = failed.map(|n| match &n.end {
            End::Refused(error) => error.reason,
            _ => None,
        });
        match (reason, start.strip_prefix(FILE)) {
            (None, _) => s.settings.saved(&start, had),
            (Some(Some(Reason::FileChanged)), Some(path)) => {
                s.settings.conflict = Some(path.to_string());
            }
            _ => {}
        }
    }
    // How this window looks and speaks is one of the settings of this computer, so they are read once even while the page is closed.
    if s.model.local && !s.model.rows.is_empty() && !s.model.set.has_prefs() {
        s.send(now, Event::Again(Read::Settings(Ask::Preferences)));
    }
    if s.model.local
        && let Some(lang) = s
            .model
            .preferences()
            .and_then(|p| Lang::from_code(&p.language))
        && lang != s.i18n.lang
    {
        s.i18n = crate::app::speaks(lang);
        changed = true;
    }
    let thinking = s.model.preferences().is_some_and(|p| p.thinking);
    // Who chose to see the scripts goes on seeing them.
    if s.model.local
        && std::mem::replace(&mut s.settings.thinking, thinking) != thinking
        && s.model.view != TranscriptView::Scripts
    {
        let view = if thinking {
            TranscriptView::Thinking
        } else {
            TranscriptView::Normal
        };
        s.send(now, Event::View(view));
        changed = true;
    }
    // Another Host: its page is read like the first one.
    if let Some(page) = s.settings.page
        && page.asks().iter().any(|ask| s.model.set.is_unread(ask))
    {
        open(s, now, Some(page));
        changed = true;
    }
    // The first file is open when the list comes.
    if s.settings.page == Some(Page::Rules)
        && s.model.set.rule_of.is_none()
        && let Some(path) = first_file(s)
    {
        s.send(now, Event::Again(Read::Settings(Ask::Rule(path))));
        changed = true;
    }
    // A code is worth something only while the person looks at it.
    let looked_at = s.settings.page == Some(Page::Devices);
    // It goes from here before the write, which leaves nothing changed with no connection: this runs on every frame.
    if !looked_at && s.model.set.code.take().is_some() {
        write(s, now, Command::StopPairing);
        changed = true;
    }
    changed
}

/// Sends what a switch, a menu or a button of the settings changes.
pub fn write(s: &mut State, now: f64, command: Command) {
    s.send(now, Event::Write(command));
}

/// Sends what was typed in the fields whose names start with `start`.
pub fn save(s: &mut State, now: f64, start: &str, command: Command) {
    let had = s.settings.texts_under(start);
    write(s, now, command);
    s.settings.sent.push(Sent {
        write: s.model.last_write,
        start: start.into(),
        had,
    });
}

/// Saves the address the notices of the phone go to; `None` turns them off.
pub fn save_push(s: &mut State, now: f64) {
    let typed = s.settings.now(PUSH, "");
    if let Ok(address) = crate::settings::push_address(&typed) {
        s.settings.drop_texts(PUSH);
        let preference = moe_proto::Preference::PushAddress(Some(address));
        write(s, now, Command::SetPreference { preference });
    }
}

/// Saves the token of another Moe. It leaves the field at once, whatever the answer.
pub fn save_connection(s: &mut State, now: f64) {
    let address = s.settings.now("connection/address", "").trim().to_string();
    let token = s.settings.now(TOKEN, "").trim().to_string();
    if address.is_empty() || token.is_empty() {
        return;
    }
    s.settings.drop_texts(TOKEN);
    let token = SecretText(token);
    let edit = ConnectionEdit::Save { address, token };
    save(s, now, "connection/", Command::EditConnections { edit });
}

/// Asks for this computer to be of the person's account: the Host opens their browser, where they say yes.
pub fn join_account(s: &mut State, now: f64) {
    let machine = Some(moe_proto::ACCOUNT_SERVER.into());
    write(s, now, Command::OfferThrough { machine });
}

/// Opens a page in the person's browser.
pub fn browse(tx: &mut Tx, page: &str) {
    if let Err(error) = tx.open_url(page) {
        tracing::warn!(?error, "the page of the account did not open");
    }
}

/// Saves the machine whose fields are open: a new one, or `from` with what was changed.
pub fn save_machine(s: &mut State, now: f64, from: Option<MachineAddress>) {
    let start = machine(from.as_ref().map(|m| m.name.as_str()));
    let had = |of: fn(&MachineAddress) -> &str| from.as_ref().map_or("", of);
    let field = |name: &str, had: &str| {
        let now = s.settings.now(&format!("{start}{name}"), had);
        now.trim().to_string()
    };
    let name = from.as_ref();
    let name = name.map_or_else(String::new, |m| crate::machines::called(s, &m.name));
    let to = MachineAddress {
        name: field("name", &name),
        address: field("address", had(|m| &m.address)),
    };
    // What comes next is there: whether it answers, and what it lacks. What it is known by does not change with its name.
    let place = from.as_ref().map(|m| m.name.clone());
    let place = place.unwrap_or_else(|| moe_core::machines::place_of(&to.name));
    let part = format!("set-limits-{place}");
    s.settings.machines.open.insert(part);
    let edit = match from {
        Some(from) => MachineEdit::Edit { from, to },
        None => MachineEdit::Add { machine: to },
    };
    save(s, now, &start, Command::EditMachines { edit });
}

/// The start of the names of the fields of a machine.
pub(crate) fn machine(name: Option<&str>) -> String {
    format!("machine-{}/", name.unwrap_or_default())
}

/// Saves the file of rules that is open. `force` writes over what somebody else put there.
pub fn save_file(s: &mut State, now: f64, force: bool) {
    let Some(shown) = s.model.set.rule.shown() else {
        return;
    };
    let (path, had) = (shown.path.clone(), shown.text.clone());
    let text = s
        .settings
        .now(&file(&path), had.as_deref().unwrap_or_default());
    let opened = s.settings.opened.get(&path).cloned().unwrap_or(had);
    let command = Command::SetRuleFile {
        path: path.clone(),
        text,
        opened,
        force,
    };
    s.settings.conflict = None;
    save(s, now, &file(&path), command);
}

/// Leaves what was typed and shows what the file has now.
pub fn reload_file(s: &mut State, now: f64) {
    if let Some(path) = s.model.set.rule_of.clone() {
        s.settings.give_up(&file(&path));
        s.send(now, Event::Again(Read::Settings(Ask::Rule(path))));
    }
}

/// Asks the person before this is sent.
pub fn doubt(s: &mut State, command: Command) {
    s.settings.doubt = Some(command);
    s.surface = Some(Surface::Sure);
}

/// The person is sure.
pub fn sure(s: &mut State, tx: &mut Tx) {
    s.surface = None;
    let Some(command) = s.settings.doubt.take() else {
        return;
    };
    if let Command::EditBots {
        edit: BotEdit::Delete { id },
    } = &command
    {
        let start = bot(id);
        save(s, tx.clock(), &start, command);
        return;
    }
    write(s, tx.clock(), command);
}

/// The start of the names of the fields of a bot.
pub(crate) fn bot(id: &str) -> String {
    format!("bot-{id}/")
}

/// The messages of the question about this command: its title, what is lost and the button, and the name it says.
pub(crate) fn asks(command: &Command) -> Option<([&'static str; 3], &str)> {
    Some(match command {
        Command::SetRemoteAccess { on: false } => (
            [
                "set-ask-remote-off",
                "set-ask-remote-off-lost",
                "gh-set-turn-off",
            ],
            "",
        ),
        Command::RevokeDevice { device_id } => (
            ["set-ask-revoke", "set-ask-revoke-lost", "set-remote-revoke"],
            device_id,
        ),
        Command::RevokeAllDevices => (
            [
                "set-ask-revoke-all",
                "set-ask-revoke-all-lost",
                "set-revoke-all",
            ],
            "",
        ),
        Command::EditAccounts {
            edit: AccountEdit::Remove { id },
        } => (
            [
                "set-ask-account",
                "set-ask-account-lost",
                "set-account-remove",
            ],
            id,
        ),
        Command::EditMachines {
            edit: MachineEdit::Remove { machine },
        } => (
            [
                "set-ask-machine",
                "set-ask-machine-lost",
                "set-machines-remove",
            ],
            &machine.name,
        ),
        Command::SetTaskPlace { project, .. } => (
            ["set-ask-place", "set-ask-place-lost", "set-ask-place-yes"],
            project,
        ),
        Command::EditConnections {
            edit: ConnectionEdit::Remove { address },
        } => (
            [
                "set-ask-connection",
                "set-ask-connection-lost",
                "set-account-remove",
            ],
            address,
        ),
        Command::EditBots {
            edit: BotEdit::Delete { id },
        } => (["set-ask-bot", "set-ask-bot-lost", "set-bot-delete"], id),
        _ => return None,
    })
}
