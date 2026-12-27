//! What Moe and the engine say to each other: one JSON value on a line, over the pipes the engine is started with. Frames do not
//! go here (they cross as Mach ports). The engine is not trusted: lines are bounded, and Moe checks what they say.

use std::io::{self, BufRead, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Both sides are built from this file; an engine of another one is not spoken with.
pub const VERSION: u32 = 3;
pub const LONGEST_LINE: u64 = 4 << 20;
/// Of a frame, in pixels, each way.
pub const WIDEST: u32 = 8192;
/// The Mach message of a frame: 64 bytes, with one port.
pub const FRAME_BYTES: u32 = 64;
pub const FRAME_ID: i32 = 0x004d_6f65;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
    pub scale: f32,
}

/// What the person does in a page, in the page's own points.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Input {
    Move {
        x: f32,
        y: f32,
    },
    Down {
        x: f32,
        y: f32,
    },
    Up {
        x: f32,
        y: f32,
    },
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
    },
    /// One of `Enter`, `Tab`, `Escape`, `Backspace` and the four arrows.
    Key(String),
    Text(String),
    /// A press of the secondary button.
    Context {
        x: f32,
        y: f32,
    },
}

/// The modifiers held with what a person does.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Held {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub meta: bool,
}

/// An editing command of the person, done by the page's focused frame.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Edit {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

/// What the person does in their own page (ADR 0203), in the page's points. An engine started for agents takes none of it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Hand {
    /// `down`: with the main button held.
    Move {
        x: f32,
        y: f32,
        down: bool,
        held: Held,
    },
    /// `clicks` is 1, then 2 and 3 for the ones that follow at once.
    Button {
        x: f32,
        y: f32,
        right: bool,
        up: bool,
        clicks: u8,
        held: Held,
    },
    /// Where the view goes.
    Wheel {
        x: f32,
        y: f32,
        dx: f32,
        dy: f32,
        held: Held,
    },
    /// A name of the DOM (`Enter`, `ArrowLeft`) or one character.
    Key {
        key: String,
        held: Held,
    },
    /// Words an input method finished, or an emoji.
    Text(String),
    Edit(Edit),
}

/// The pointer's shape over the person's page.
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub enum Shape {
    #[default]
    Default,
    Pointer,
    Text,
    Grab,
    Grabbing,
    NotAllowed,
    Move,
    ResizeEw,
    ResizeNs,
    ResizeNwse,
    ResizeNesw,
}

/// Something a person's page did that Moe says or answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// The file's name in the Downloads folder, and whether it is whole there.
    Downloaded { name: String, done: bool },
    /// Camera, microphone, location or notifications were refused.
    Denied,
    /// The page waits for files: [`ToEngine::Chose`] with this number.
    Files { ask: u64, many: bool },
}

/// How the pictures of a page are made while somebody looks: JPEG, no wider and no taller than this.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct Cast {
    pub quality: u8,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub enum Nav {
    Back,
    Forward,
    Reload,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ToEngine {
    Open {
        page: u64,
        load: u64,
        url: String,
        size: Size,
    },
    Go {
        page: u64,
        load: u64,
        url: String,
    },
    /// Runs the body of a function that returns a string, in a world of its own.
    Run {
        page: u64,
        seq: u64,
        body: String,
    },
    Size {
        page: u64,
        size: Size,
    },
    Input {
        page: u64,
        input: Input,
    },
    /// `Some` while somebody looks; `None` stops the pictures.
    Watch {
        page: u64,
        cast: Option<Cast>,
    },
    Nav {
        page: u64,
        nav: Nav,
    },
    /// A frozen page runs no script and draws nothing.
    Freeze {
        page: u64,
        frozen: bool,
    },
    Close {
        page: u64,
    },
    /// Only for a person's engine.
    Hand {
        page: u64,
        hand: Hand,
    },
    /// The answer of [`FromEngine::Files`]; no path is the person giving up.
    Chose {
        page: u64,
        ask: u64,
        paths: Vec<String>,
    },
    Quit,
}

#[derive(Debug, Serialize, Deserialize)]
pub enum FromEngine {
    Ready {
        version: u32,
    },
    Loaded {
        page: u64,
        load: u64,
    },
    Refused {
        page: u64,
        url: String,
    },
    Ran {
        page: u64,
        seq: u64,
        said: String,
    },
    Console {
        page: u64,
        level: String,
        text: String,
    },
    /// The page's renderer ended. Going somewhere starts another.
    Crashed {
        page: u64,
    },
    /// A picture of the page as it is now, a JPEG in base64.
    Shot {
        page: u64,
        jpeg: String,
    },
    /// Where the page is and what it calls itself.
    At {
        page: u64,
        url: Option<String>,
        title: Option<String>,
    },
    /// The page asked for another one beside it (`window.open`, a link to a new tab).
    Popup {
        page: u64,
        url: String,
    },
    /// The rest is said only by a person's engine. `None`: the page is there.
    Loading {
        page: u64,
        progress: Option<f32>,
    },
    /// The page did not come, and why.
    Failed {
        page: u64,
        why: String,
    },
    Cursor {
        page: u64,
        shape: Shape,
    },
    /// A file of the page is now in the Downloads folder, or did not get there.
    Downloaded {
        page: u64,
        name: String,
        done: bool,
    },
    /// The page asked for the camera, the microphone, the location or notifications, and was refused.
    Denied {
        page: u64,
    },
    /// The page asked for files of the person; [`ToEngine::Chose`] answers it.
    Files {
        page: u64,
        ask: u64,
        many: bool,
    },
}

/// What a viewer of a view says on its stream (ADR 0197), one JSON value on a line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Viewer {
    /// The room it has, in points, and the pixels to a point. No picture comes before it.
    Room(Size),
    /// The same, for a viewer that draws the engine's own surface: no picture comes.
    Surface(Size),
    Input(Input),
    /// It draws where the others who are in the view point: [`WHO`] packets come among the pictures.
    Others,
}

/// Someone else in a view (card MOE-1379): 0 is the person whose it is, and the rest came by its link.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Who {
    pub n: u8,
    /// Empty: nobody said it.
    pub name: String,
    /// In the page's points. `None`: they did not point at anything yet.
    pub at: Option<(f32, f32)>,
}

/// In the length of a packet of a view's stream: it is no picture, but the list of [`Who`] is in the view, in JSON.
pub const WHO: u32 = 1 << 31;

/// Before each picture on a view's stream: the length of the JPEG and the page's size in points, little endian.
pub const PICTURE_HEADER: usize = 8;
/// The most bytes of a picture.
pub const PICTURE_MOST: usize = 2 << 20;
/// The stream kind of a view; its `port` is the number of the view.
pub const VIEW_KIND: &str = "view";

pub fn write(to: &mut impl Write, what: &impl Serialize) -> io::Result<()> {
    let mut line = serde_json::to_vec(what)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// The next message. A line that is not one is skipped; a line that is too long, or the end, is `None`.
pub fn read<T: DeserializeOwned>(from: &mut impl BufRead) -> Option<T> {
    loop {
        let mut line = Vec::new();
        from.by_ref()
            .take(LONGEST_LINE)
            .read_until(b'\n', &mut line)
            .ok()?;
        if line.pop() != Some(b'\n') {
            return None;
        }
        if let Ok(what) = serde_json::from_slice(&line) {
            return Some(what);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_a_message_is_skipped_and_what_is_too_long_ends_it() {
        let mut said = b"[0722/1] noise\n{\"Ready\":{\"version\":1}}\n".to_vec();
        said.extend(vec![b'a'; LONGEST_LINE as usize + 1]);
        let mut from = &said[..];
        assert!(matches!(
            read(&mut from),
            Some(FromEngine::Ready { version: 1 })
        ));
        assert!(read::<FromEngine>(&mut from).is_none());
    }
}
