//! The pages of the person (ADR 0203), in an engine of its own: started with `--person=`, it has the open network, a profile
//! that is kept and what a person needs to use a page. An agents' engine is never started so, and nothing turns one into
//! the other: no message and no page can set this.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use cef::*;
use moe_engine::person::reserve;
use moe_engine::wire::{Edit, FromEngine, Hand, Held, Shape};
use serde_json::json;

use crate::pages::{cdp, tell};
use crate::platform;

pub struct Kept {
    pub profile: String,
    downloads: PathBuf,
    pub own_clipboard: bool,
}

static KEPT: OnceLock<Kept> = OnceLock::new();

/// From the command line, once, before CEF.
pub fn start(profile: String, downloads: String, own_clipboard: bool) -> &'static Kept {
    KEPT.get_or_init(|| Kept {
        profile,
        downloads: downloads.into(),
        own_clipboard,
    })
}

/// `None`: this is an engine for agents.
pub fn kept() -> Option<&'static Kept> {
    KEPT.get()
}

pub fn is() -> bool {
    KEPT.get().is_some()
}

/// `cef_event_flags_t` of the modifiers and the main button.
fn flags(held: Held, left: bool, right: bool) -> u32 {
    use cef::sys::cef_event_flags_t as F;
    [
        (held.shift, F::EVENTFLAG_SHIFT_DOWN),
        (held.ctrl, F::EVENTFLAG_CONTROL_DOWN),
        (held.alt, F::EVENTFLAG_ALT_DOWN),
        (held.meta, F::EVENTFLAG_COMMAND_DOWN),
        (left, F::EVENTFLAG_LEFT_MOUSE_BUTTON),
        (right, F::EVENTFLAG_RIGHT_MOUSE_BUTTON),
    ]
    .iter()
    .filter(|(on, _)| *on)
    .fold(0, |all, (_, flag)| all | flag.0 as u32)
}

fn mouse(x: f32, y: f32) -> MouseInputEvent {
    MouseInputEvent {
        x,
        y,
        screen_x: x,
        screen_y: y,
        pointer_type: PointerType::MOUSE,
        pointer_id: i32::MAX,
        pressure: f32::NAN,
        ..Default::default()
    }
}

/// The mouse goes in as CEF's own events, which reach a popup of the page (a `<select>`) too; keys and words as DevTools'.
pub fn hand(page: u64, browser: &Browser, hand: Hand) {
    let Some(host) = browser.host() else { return };
    match hand {
        Hand::Move { x, y, down, held } => {
            let event = MouseInputEvent {
                type_: MouseInputEventType::MOVE,
                button: if down { MouseButtonType::LEFT } else { MouseButtonType::NONE },
                modifiers: flags(held, down, false),
                ..mouse(x, y)
            };
            host.send_mouse_event(Some(&event));
        }
        Hand::Button {
            x,
            y,
            right,
            up,
            clicks,
            held,
        } => {
            if !up {
                // The windowless view has no native window to take focus on a click.
                host.set_focus(1);
            }
            let button = if right {
                MouseButtonType::RIGHT
            } else {
                MouseButtonType::LEFT
            };
            let event = MouseInputEvent {
                type_: if up { MouseInputEventType::UP } else { MouseInputEventType::DOWN },
                button,
                click_count: clicks.clamp(1, 3).into(),
                modifiers: flags(held, !up && !right, !up && right),
                ..mouse(x, y)
            };
            host.send_mouse_event(Some(&event));
        }
        Hand::Wheel {
            x,
            y,
            dx,
            dy,
            held,
        } => {
            // CEF says where the content goes.
            let event = MouseEvent { x: x as i32, y: y as i32, modifiers: flags(held, false, false) };
            host.send_mouse_wheel_event(Some(&event), -dx as i32, -dy as i32);
        }
        Hand::Key { key, held } => key_press(page, &key, held),
        Hand::Text(words) => cdp(page, "Input.insertText", &json!({ "text": words }), None),
        Hand::Edit(edit) => {
            let Some(frame) = browser.focused_frame().or_else(|| browser.main_frame()) else {
                return;
            };
            match edit {
                Edit::Copy => frame.copy(),
                Edit::Cut => frame.cut(),
                Edit::Paste => frame.paste(),
                Edit::SelectAll => frame.select_all(),
                Edit::Undo => frame.undo(),
                Edit::Redo => frame.redo(),
            }
        }
    }
}

fn key_press(page: u64, key: &str, held: Held) {
    let mut one = key.chars();
    let letter = one.next().filter(|_| one.next().is_none());
    let code = match key {
        "Backspace" => 8,
        "Tab" => 9,
        "Enter" => 13,
        "Escape" => 27,
        "PageUp" => 33,
        "PageDown" => 34,
        "End" => 35,
        "Home" => 36,
        "ArrowLeft" => 37,
        "ArrowUp" => 38,
        "ArrowRight" => 39,
        "ArrowDown" => 40,
        "Delete" => 46,
        " " => 32,
        _ => letter
            .filter(char::is_ascii_alphanumeric)
            .map_or(0, |c| c.to_ascii_uppercase() as i32),
    };
    let modifiers = [held.alt, held.ctrl, held.meta, held.shift]
        .iter()
        .enumerate()
        .fold(0, |all, (bit, on)| all | u32::from(*on) << bit);
    let text = match key {
        _ if held.ctrl || held.meta => None,
        "Enter" => Some("\r"),
        _ => letter.map(|_| key),
    };
    let mut down = json!({ "type": "rawKeyDown", "key": key, "windowsVirtualKeyCode": code, "modifiers": modifiers });
    if let Some(text) = text {
        down["type"] = json!("keyDown");
        down["text"] = json!(text);
    }
    if let Some(command) = command(key, held) {
        down["commands"] = json!([command]);
    }
    cdp(page, "Input.dispatchKeyEvent", &down, None);
    let up = json!({ "type": "keyUp", "key": key, "windowsVirtualKeyCode": code, "modifiers": modifiers });
    cdp(page, "Input.dispatchKeyEvent", &up, None);
}

/// What a Mac does with ⌘ or ⌥ and a key that moves or deletes, which a key event alone does not say.
fn command(key: &str, held: Held) -> Option<String> {
    let to = match (key, held.meta, held.alt) {
        ("ArrowLeft", true, _) => "moveToLeftEndOfLine",
        ("ArrowRight", true, _) => "moveToRightEndOfLine",
        ("ArrowUp", true, _) => "moveToBeginningOfDocument",
        ("ArrowDown", true, _) => "moveToEndOfDocument",
        ("ArrowLeft", _, true) => "moveWordLeft",
        ("ArrowRight", _, true) => "moveWordRight",
        ("Backspace", true, _) => return Some("deleteToBeginningOfLine".into()),
        ("Backspace", _, true) => return Some("deleteWordBackward".into()),
        ("Delete", _, true) => return Some("deleteWordForward".into()),
        _ => return None,
    };
    let selects = if held.shift {
        "AndModifySelection"
    } else {
        ""
    };
    Some(format!("{to}{selects}"))
}

fn shape(kind: CursorType) -> Shape {
    match kind {
        CursorType::HAND => Shape::Pointer,
        CursorType::IBEAM | CursorType::VERTICALTEXT => Shape::Text,
        CursorType::GRAB => Shape::Grab,
        CursorType::GRABBING => Shape::Grabbing,
        CursorType::NOTALLOWED | CursorType::NODROP => Shape::NotAllowed,
        CursorType::MOVE => Shape::Move,
        CursorType::EASTWESTRESIZE
        | CursorType::EASTRESIZE
        | CursorType::WESTRESIZE
        | CursorType::COLUMNRESIZE => Shape::ResizeEw,
        CursorType::NORTHSOUTHRESIZE
        | CursorType::NORTHRESIZE
        | CursorType::SOUTHRESIZE
        | CursorType::ROWRESIZE => Shape::ResizeNs,
        CursorType::NORTHWESTSOUTHEASTRESIZE => Shape::ResizeNwse,
        CursorType::NORTHEASTSOUTHWESTRESIZE => Shape::ResizeNesw,
        _ => Shape::Default,
    }
}

pub fn pointer(page: u64, kind: CursorType) {
    let shape = shape(kind);
    tell(&FromEngine::Cursor { page, shape });
}

thread_local! {
    /// The file question of each page that waits for the person.
    static ASKED: RefCell<HashMap<u64, (u64, FileDialogCallback)>> = RefCell::default();
    static ASKS: Cell<u64> = const { Cell::new(0) };
    /// The downloads under way: the page and the name that was taken for each.
    static GETTING: RefCell<HashMap<u32, (u64, PathBuf)>> = RefCell::default();
}

/// The person's answer. Only the question that is open is answered: paths nobody asked for go nowhere.
pub fn chose(page: u64, ask: u64, paths: &[String]) {
    let asked = ASKED.with_borrow_mut(|all| {
        let open = all.get(&page).is_some_and(|(n, _)| *n == ask);
        open.then(|| all.remove(&page)).flatten()
    });
    let Some((_, callback)) = asked else { return };
    if paths.is_empty() {
        return callback.cancel();
    }
    let mut list = CefStringList::new();
    for path in paths {
        list.append(path);
    }
    callback.cont(Some(&mut list));
}

/// What waited on a page that is closed or ended.
pub fn forget(page: u64) {
    if let Some((_, callback)) = ASKED.with_borrow_mut(|all| all.remove(&page)) {
        callback.cancel();
    }
}

wrap_dialog_handler! {
    pub struct Picks { id: u64 }
    impl DialogHandler {
        fn on_file_dialog(&self, _b: Option<&mut Browser>, mode: FileDialogMode, _title: Option<&CefString>, _path: Option<&CefString>, _filters: Option<&mut CefStringList>, _extensions: Option<&mut CefStringList>, _descriptions: Option<&mut CefStringList>, callback: Option<&mut FileDialogCallback>) -> std::os::raw::c_int {
            let Some(callback) = callback else { return 1 };
            // A folder and a place to save to are not offered: a page reads only files the person picks.
            let many = mode == FileDialogMode::OPEN_MULTIPLE;
            if !many && mode != FileDialogMode::OPEN {
                callback.cancel();
                return 1;
            }
            forget(self.id);
            let ask = ASKS.get() + 1;
            ASKS.set(ask);
            ASKED.with_borrow_mut(|all| all.insert(self.id, (ask, callback.clone())));
            tell(&FromEngine::Files { page: self.id, ask, many });
            1
        }
    }
}

wrap_download_handler! {
    pub struct Downloads { id: u64 }
    impl DownloadHandler {
        fn can_download(&self, _b: Option<&mut Browser>, _url: Option<&CefString>, _method: Option<&CefString>) -> std::os::raw::c_int {
            1
        }
        fn on_before_download(&self, _b: Option<&mut Browser>, item: Option<&mut DownloadItem>, suggested: Option<&CefString>, callback: Option<&mut BeforeDownloadCallback>) -> std::os::raw::c_int {
            let (Some(item), Some(callback), Some(kept)) = (item, callback, kept()) else { return 1 };
            let suggested = suggested.map(ToString::to_string).unwrap_or_default();
            match reserve(&kept.downloads, &suggested) {
                Ok(path) => {
                    let to = CefString::from(path.to_string_lossy().as_ref());
                    GETTING.with_borrow_mut(|all| all.insert(item.id(), (self.id, path)));
                    callback.cont(Some(&to), 0);
                }
                // Not answered, it does not happen.
                Err(_) => {
                    let name = moe_engine::person::safe_name(&suggested);
                    tell(&FromEngine::Downloaded { page: self.id, name, done: false });
                }
            }
            1
        }
        fn on_download_updated(&self, _b: Option<&mut Browser>, item: Option<&mut DownloadItem>, _callback: Option<&mut DownloadItemCallback>) {
            let Some(item) = item else { return };
            let done = item.is_complete() == 1;
            if !done && item.is_canceled() != 1 && item.is_interrupted() != 1 {
                return;
            }
            let Some((page, path)) = GETTING.with_borrow_mut(|all| all.remove(&item.id())) else { return };
            // The empty file that held the name.
            if !done && std::fs::metadata(&path).is_ok_and(|m| m.len() == 0) {
                let _ = std::fs::remove_file(&path);
            }
            if done {
                platform::from_the_web(&path);
            }
            let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            tell(&FromEngine::Downloaded { page, name, done });
        }
    }
}

// No menu of Chromium's opens: the page still hears of the press.
wrap_context_menu_handler! {
    pub struct NoMenu { unused: u8 }
    impl ContextMenuHandler {
        fn run_context_menu(&self, _b: Option<&mut Browser>, _f: Option<&mut Frame>, _params: Option<&mut ContextMenuParams>, _model: Option<&mut MenuModel>, callback: Option<&mut RunContextMenuCallback>) -> std::os::raw::c_int {
            if let Some(callback) = callback {
                callback.cancel();
            }
            1
        }
    }
}

wrap_completion_callback! {
    pub struct Flushed { unused: u8 }
    impl CompletionCallback {
        fn on_complete(&self) {
            quit_message_loop();
        }
    }
}
