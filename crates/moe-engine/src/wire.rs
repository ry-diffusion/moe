//! What Moe and the engine say to each other: one JSON value on a line, over the pipes the engine is started with. Frames do not
//! go here (they cross as Mach ports). The engine is not trusted: lines are bounded, and Moe checks what they say.

use std::io::{self, BufRead, Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Both sides are built from this file; an engine of another one is not spoken with.
pub const VERSION: u32 = 2;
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
}

/// What a viewer of a view says on its stream (ADR 0197), one JSON value on a line.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub enum Viewer {
    /// The room it has, in points, and the pixels to a point. No picture comes before it.
    Room(Size),
    /// The same, for a viewer that draws the engine's own surface: no picture comes.
    Surface(Size),
    Input(Input),
}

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
