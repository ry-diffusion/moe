//! What a person does in the terminal: the keys and what is pasted go to the shell as bytes, and what is selected is copied. The screen itself is
//! read by [`panes`](crate::panes).

use std::cell::RefCell;
use std::rc::Rc;

use moe_core::term_keys::key_bytes_mode;
use moe_core::tiles::Pane;
use moe_kit::terminal::{Run, line, room as kit_room};
use moe_proto::{Command, TermRun, TermScreen};
use rune::{GridRow, Ime, Key, KeyEvent, KeyPlatform, Tx};

use crate::app::{State, Surface};
use crate::model::Event;
use crate::panel;
use crate::panes::open_tab;

/// The part that has the keyboard.
pub(crate) const SCREEN: &str = "term-screen";

/// The one of this conversation. With columns two of them may be on screen, and the keyboard goes to one.
pub(crate) fn screen_of(s: &State, key: &str) -> String {
    if s.model.columns.has(key) {
        format!("{SCREEN}-{key}")
    } else {
        SCREEN.into()
    }
}

pub(crate) fn screen_here(s: &State) -> String {
    screen_of(s, s.model.open.as_deref().unwrap_or_default())
}

/// A column and a row.
type Cell = (u16, u16);

/// A row as it was drawn, and from what.
struct Drawn {
    runs: Vec<TermRun>,
    picked: Option<Cell>,
    row: Rc<GridRow>,
}

#[derive(Default)]
pub struct Term {
    /// How wide a cell is, once it was measured, and the room of the screen.
    pub(crate) cell: f32,
    pub(crate) room: [f32; 4],
    /// The shell has the keyboard.
    pub(crate) focused: bool,
    /// Where the selection starts and where it ends, and the tab it is in.
    picked: Option<(String, Cell, Cell)>,
    /// The tab the question is about.
    pub(crate) closing: Option<String>,
    drawn: RefCell<Vec<Drawn>>,
}

impl Term {
    /// The first cell of the selection and the last one.
    fn picked_in(&self, tab: &str) -> Option<(Cell, Cell)> {
        let (of, a, b) = self.picked.as_ref()?;
        let back = (a.1, a.0) > (b.1, b.0);
        (of == tab).then_some(if back { (*b, *a) } else { (*a, *b) })
    }

    /// The columns of the selection in this row.
    fn picked_of(&self, tab: &str, row: u16, cols: u16) -> Option<Cell> {
        let (from, to) = self.picked_in(tab)?;
        if row < from.1 || row > to.1 {
            return None;
        }
        let start = if row == from.1 { from.0 } else { 0 };
        let end = if row == to.1 { to.0 + 1 } else { cols };
        (start < end).then_some((start, end))
    }

    /// The rows to draw. One that is as it was is the same one, which costs nothing to draw again.
    pub(crate) fn rows(&self, screen: &TermScreen, cols: u16) -> Vec<Rc<GridRow>> {
        let mut drawn = self.drawn.borrow_mut();
        let rows = screen.rows.as_deref().unwrap_or_default();
        drawn.truncate(rows.len());
        for (n, runs) in (0_u16..).zip(rows) {
            let picked = self.picked_of(&screen.tab, n, cols);
            let at = usize::from(n);
            let same = |d: &Drawn| d.runs == *runs && d.picked == picked;
            if drawn.get(at).is_some_and(same) {
                continue;
            }
            let row = line(runs.iter().map(look), picked);
            let new = Drawn {
                runs: runs.clone(),
                picked,
                row,
            };
            if at < drawn.len() {
                drawn[at] = new;
            } else {
                drawn.push(new);
            }
        }
        drawn.iter().map(|d| Rc::clone(&d.row)).collect()
    }
}

/// The shell is told how many columns and rows there is room for.
pub(crate) fn fit(s: &mut State) {
    if let Some(key) = s.model.open.clone() {
        fit_in(s, &key, s.term.room);
    }
}

/// The same for the screen of this conversation, which has this room.
pub(crate) fn fit_in(s: &mut State, key: &str, room: [f32; 4]) {
    let cell = s.term.cell;
    if cell > 0.0 && room[2] > 0.0 {
        s.model.panes_in(key).fits(kit_room(room, cell));
    }
}

fn look(r: &TermRun) -> Run<'_> {
    Run {
        text: &r.text,
        fg: r.fg,
        bg: r.bg,
        bold: r.bold,
        italic: r.italic,
        underline: r.underline,
        inverse: r.inverse,
    }
}

/// A row as text, one character for each cell.
fn words(runs: &[TermRun]) -> Vec<char> {
    runs.iter().flat_map(|r| r.text.chars()).collect()
}

/// The last rows of a screen that have something, as text.
pub(crate) fn last_rows(screen: &TermScreen, most: usize) -> Vec<String> {
    let rows = screen.rows.as_deref().unwrap_or_default();
    let said = |runs: &Vec<TermRun>| {
        let all: String = words(runs).into_iter().collect();
        all.trim_end().to_string()
    };
    let mut rows: Vec<String> = rows.iter().map(said).collect();
    let end = rows.iter().rposition(|r| !r.is_empty());
    rows.truncate(end.map_or(0, |end| end + 1));
    rows.split_off(rows.len().saturating_sub(most))
}

/// What is selected, or all there is on screen. Blanks at the end of a line are not of the text.
pub(crate) fn text(s: &State) -> Option<String> {
    let screen = s.model.panes.screen()?;
    let rows = screen.rows.as_deref()?;
    let picked = s.term.picked_in(&screen.tab);
    let line = |(n, runs): (u16, &Vec<TermRun>)| {
        let all = words(runs);
        let some = match picked {
            None => &all[..],
            Some(_) => {
                let (from, to) = s.term.picked_of(&screen.tab, n, u16::MAX)?;
                let end = all.len().min(usize::from(to));
                all.get(usize::from(from)..end).unwrap_or_default()
            }
        };
        let said: String = some.iter().collect();
        Some(said.trim_end().to_string())
    };
    let all: Vec<String> = (0_u16..).zip(rows).filter_map(line).collect();
    let all = all.join("\n").trim_end().to_string();
    (!all.is_empty()).then_some(all)
}

pub(crate) fn copy(s: &mut State, tx: &mut Tx) {
    if let Some(words) = text(s) {
        tx.copy(words);
    }
}

/// A selection starts, or goes as far as here.
pub(crate) fn pick(s: &mut State, starts: bool, at: Cell) {
    let Some(tab) = s.model.panes.screen().map(|t| t.tab.clone()) else {
        return;
    };
    match &mut s.term.picked {
        Some((_, _, to)) if !starts => *to = at,
        picked => *picked = Some((tab, at, at)),
    }
}

/// A press that went nowhere selects nothing.
pub(crate) fn picked(s: &mut State) {
    s.term.picked.take_if(|(_, from, to)| from == to);
}

/// These bytes go to the shell on screen. One that ended gives its place to a new one. With no connection they go nowhere: kept, a command would run
/// later, unseen.
fn send(s: &mut State, tx: &mut Tx, bytes: &[u8]) {
    if s.model.cut_off() {
        return;
    }
    let Some(tab) = s.model.panes.tab().filter(|_| !bytes.is_empty()) else {
        return;
    };
    s.term.picked = None;
    if tab.running {
        s.model.panes.type_in(bytes);
        return;
    }
    let tab = tab.tab.clone();
    let (Some(open), false) = (s.model.open.clone(), opening(s)) else {
        return;
    };
    s.send(tx.clock(), Event::Write(Command::TermClose { tab }));
    s.send(tx.clock(), Event::Write(open_tab(&open)));
}

/// A shell was asked for and did not come yet.
pub(crate) fn opening(s: &State) -> bool {
    let opens = |c: &Command| {
        matches!(
            c,
            Command::TermOpen { .. } | Command::OpenTaskTerminal { .. }
        )
    };
    s.model.pending.iter().any(|p| opens(&p.command))
}

/// What the terminals call this key.
fn name(key: &Key) -> Option<String> {
    Some(match key {
        Key::Text(t) if t == " " => "space".into(),
        Key::Text(t) => t.clone(),
        Key::Command(c) => c.to_string(),
        Key::Enter => "enter".into(),
        Key::Backspace => "backspace".into(),
        Key::Tab => "tab".into(),
        Key::Escape => "escape".into(),
        Key::Up => "up".into(),
        Key::Down => "down".into(),
        Key::Left => "left".into(),
        Key::Right => "right".into(),
        Key::Home => "home".into(),
        Key::End => "end".into(),
        Key::PageUp => "pageup".into(),
        Key::PageDown => "pagedown".into(),
        Key::Insert => "insert".into(),
        Key::Delete => "delete".into(),
        Key::Function(n) => format!("f{n}"),
        _ => return None,
    })
}

/// A key while the shell has the keyboard. The ones with ⌘, or with Ctrl and Shift where there is no ⌘, stay with the window.
pub(crate) fn typed(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let m = ev.mods;
    let ours = if KeyPlatform::current().mac() {
        m.cmd
    } else {
        m.logo || (m.ctrl && m.shift)
    };
    if ours {
        let copies = ev.is_command('c') && s.term.picked.is_some();
        if copies {
            copy(s, tx);
        }
        return copies;
    }
    let Some(name) = name(&ev.key) else {
        return false;
    };
    let app = s.model.panes.screen().is_some_and(|t| t.app_cursor);
    let mut bytes = key_bytes_mode(&name, m.ctrl, m.alt, m.shift, app);
    // More than one character at once: they came composed.
    if let (Key::Text(t), true) = (&ev.key, bytes.is_empty()) {
        bytes = t.clone().into_bytes();
    }
    send(s, tx, &bytes);
    !bytes.is_empty()
}

/// Letters made of several keys: an accent, Chinese, the emoji picker.
pub(crate) fn composed(s: &mut State, ime: &Ime, tx: &mut Tx) -> bool {
    if let (Ime::Commit(words), true) = (ime, s.term.focused) {
        send(s, tx, words.as_bytes());
    }
    s.term.focused
}

/// A shell reads the end of a line as Return.
pub(crate) fn paste(s: &mut State, words: &str, tx: &mut Tx) {
    let words = words.replace("\r\n", "\r").replace('\n', "\r");
    send(s, tx, words.as_bytes());
}

pub(crate) fn new(s: &mut State, tx: &mut Tx) {
    if let Some(open) = s.model.open.clone() {
        panel::show(s, Pane::Terminal);
        s.send(tx.clock(), Event::Write(open_tab(&open)));
        tx.focus_when_shown(screen_here(s), false);
    }
}

/// Closes the tab on show. While its shell lives, what runs there would end with it, so it asks first.
pub(crate) fn close(s: &mut State, tx: &mut Tx) {
    let Some(on) = s.model.panes.tab() else {
        return;
    };
    let (tab, running) = (on.tab.clone(), on.running);
    if running {
        s.term.closing = Some(tab);
        s.surface = Some(Surface::CloseTab);
    } else {
        s.send(tx.clock(), Event::Write(Command::TermClose { tab }));
    }
}

/// The tab that was asked about, whichever is on show by now.
pub(crate) fn close_running(s: &mut State, tx: &mut Tx) {
    s.surface = None;
    if let Some(tab) = s.term.closing.take() {
        s.send(tx.clock(), Event::Write(Command::TermClose { tab }));
    }
}

/// Shows this tab.
pub(crate) fn go(s: &mut State, tx: &mut Tx, tab: String) {
    if let Some(open) = s.model.open.clone() {
        s.model.panes.pick(open, tab);
        tx.focus_when_shown(screen_here(s), false);
    }
}

/// The task of this conversation in a tab of the terminal: the one it has, or a new one.
pub(crate) fn follow_task(s: &mut State, tx: &mut Tx, task: String) {
    if let Some(session_id) = s.model.open.clone() {
        panel::show(s, Pane::Terminal);
        let open = Command::OpenTaskTerminal { session_id, task };
        s.send(tx.clock(), Event::Write(open));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(words: &[&str]) -> TermScreen {
        let run = |w: &&str| {
            vec![TermRun {
                text: (*w).into(),
                fg: None,
                bg: None,
                bold: false,
                italic: false,
                underline: false,
                inverse: false,
            }]
        };
        TermScreen {
            tab: "1".into(),
            title: String::new(),
            running: true,
            revision: 1,
            rows: Some(words.iter().map(run).collect()),
            cursor: (0, 0),
            cursor_visible: true,
            app_cursor: false,
        }
    }

    #[test]
    fn a_row_that_did_not_change_is_not_made_again() {
        let term = Term::default();
        let first = term.rows(&says(&["um", "dois", "três"]), 10);
        let then = term.rows(&says(&["um", "outro", "três"]), 10);
        let same = |n: usize| Rc::ptr_eq(&first[n], &then[n]);
        assert_eq!([same(0), same(1), same(2)], [true, false, true]);
        assert_eq!(term.rows(&says(&["um"]), 10).len(), 1);
    }
}
