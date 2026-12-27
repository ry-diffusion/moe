//! A Playwright test is a view while it runs (card MOE-1356): nobody asks for one, and it goes when the test ends. What it was stays in the
//! results.
//!
//! There is no way into the test's browser. Playwright writes each frame of its trace to the disk as it comes, and the reporter of
//! `moe browser` says in `live.jsonl` which tests are on and where theirs are: the newest one is the picture.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use moe_engine::wire::{Cast, Input, PICTURE_MOST, Size};
use moe_proto::ViewKind;
use serde_json::Value;

use crate::views::{Engine, Views};

/// Of the list of one run.
const LIST: u64 = 4 << 20;
/// Of one run, at once: a run with fifty workers is not fifty views.
const MOST: usize = 8;
/// The folder is read at most this often, whoever looks.
const LOOK: Duration = Duration::from_millis(120);

/// A run of `run_task` that has not ended: the folder it leaves its Views in and its session.
pub struct Run {
    pub folder: PathBuf,
    pub session: Option<String>,
}

pub fn runs() -> Vec<Run> {
    let on = moe_host::run_task::tracked().into_iter().filter(|r| !r.state.ended() && r.remote().is_none());
    on.map(|r| Run { folder: moe_host::saved_views::folder(Path::new(&r.log), &r.id), session: r.session }).collect()
}

/// The views there are, by run and test.
#[derive(Default)]
pub struct Live(Vec<(PathBuf, String, u16)>);

impl Live {
    pub fn turn(&mut self, views: &Views, runs: &[Run]) {
        let mut on = Vec::new();
        for run in runs {
            for (id, title, since, frames) in running(&run.folder).into_iter().take(MOST) {
                let known = self.0.iter().position(|(of, is, _)| *of == run.folder && *is == id);
                let view = match known {
                    Some(at) => self.0.swap_remove(at).2,
                    None => {
                        let screen = Screen { frames, since, last: Mutex::default() };
                        // One that opens no page is nothing to look at.
                        let Some((_, jpeg)) = screen.newest(0) else { continue };
                        let Some((width, height)) = size_of(&jpeg) else { continue };
                        views.show(ViewKind::App, Arc::new(screen), title, Size { width, height, scale: 1.0 }, run.session.clone())
                    }
                };
                on.push((run.folder.clone(), id, view));
            }
        }
        for (.., view) in std::mem::replace(&mut self.0, on) {
            views.close(view);
        }
    }
}

/// The tests that began and did not end.
fn running(folder: &Path) -> Vec<(String, String, u64, PathBuf)> {
    use std::io::Read as _;
    let mut text = String::new();
    let read = std::fs::File::open(folder.join("live.jsonl")).and_then(|f| f.take(LIST).read_to_string(&mut text));
    if read.is_err() {
        return Vec::new();
    }
    let mut on: Vec<(String, String, u64, PathBuf)> = Vec::new();
    for said in text.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        let word = |key: &str| said.get(key).and_then(Value::as_str);
        if let Some(ended) = word("ends") {
            on.retain(|(id, ..)| id != ended);
        } else if let (Some(id), Some(title), Some(frames)) = (word("begins"), word("title"), word("frames")) {
            on.push((id.into(), title.into(), said.get("at").and_then(Value::as_u64).unwrap_or(0), frames.into()));
        }
    }
    on
}

/// The frames of one test. The number of a picture is when it was made, which is in its name.
struct Screen {
    frames: PathBuf,
    /// What is older is of the test before it, on the same worker.
    since: u64,
    last: Mutex<Option<(Instant, u64)>>,
}

impl Screen {
    /// The newest picture that is not number `seen`.
    fn newest(&self, seen: u64) -> Option<(u64, Vec<u8>)> {
        let made = |name: &std::ffi::OsStr| name.to_str()?.strip_suffix(".jpeg")?.rsplit_once('-')?.1.parse::<u64>().ok();
        let all = std::fs::read_dir(&self.frames).ok()?.filter_map(Result::ok);
        let (at, file) = all.filter_map(|f| Some((made(&f.file_name())?, f.path()))).filter(|(at, _)| *at >= self.since).max()?;
        if at == seen || std::fs::metadata(&file).ok()?.len() > PICTURE_MOST as u64 {
            return None;
        }
        // It may be half written: the next look has it whole.
        std::fs::read(file).ok().filter(|b| b.ends_with(&[0xff, 0xd9])).map(|b| (at, b))
    }
}

impl Engine for Screen {
    fn gone(&self) -> bool {
        false
    }
    fn size(&self, _: u64, _: Size) {}
    fn input(&self, _: u64, _: Input) {}
    fn watch(&self, _: u64, _: Option<Cast>) {}
    fn takes(&self) -> bool {
        false
    }
    fn shot(&self, _: u64, seen: u64) -> Option<(u64, Arc<str>)> {
        let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
        // Who has not seen the last one has it at once; else the folder is asked again.
        if last.is_some_and(|(looked, at)| looked.elapsed() < LOOK && at == seen) {
            return None;
        }
        let found = self.newest(seen);
        *last = Some((Instant::now(), found.as_ref().map_or(seen, |(at, _)| *at)));
        found.map(|(at, jpeg)| (at, base64::engine::general_purpose::STANDARD.encode(jpeg).into()))
    }
}

/// The width and height a JPEG says it has.
fn size_of(jpeg: &[u8]) -> Option<(u32, u32)> {
    let two = |at: usize| Some(u32::from(u16::from_be_bytes([*jpeg.get(at)?, *jpeg.get(at + 1)?])));
    let mut at = 2;
    while *jpeg.get(at)? == 0xff {
        // The frame's header, of any kind but the three that share its numbers.
        if matches!(jpeg.get(at + 1)?, 0xc0..=0xcf) && !matches!(jpeg[at + 1], 0xc4 | 0xc8 | 0xcc) {
            return Some((two(at + 7)?, two(at + 5)?)).filter(|(w, h)| *w > 0 && *h > 0);
        }
        at += 2 + two(at + 2)? as usize;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::Source;

    struct NoEngine;
    impl Source for NoEngine {
        fn ready(&self) -> bool {
            false
        }
        fn start(&self) -> Result<Arc<dyn Engine>, String> {
            Err("no engine".into())
        }
    }

    fn jpeg(width: u16, height: u16, mark: u8) -> Vec<u8> {
        let mut all = vec![0xff, 0xd8, 0xff, 0xe0, 0, 4, 0, 0, 0xff, 0xc0, 0, 17, 8];
        all.extend(height.to_be_bytes());
        all.extend(width.to_be_bytes());
        all.extend([mark, 0xff, 0xd9]);
        all
    }

    #[test]
    fn a_test_is_a_view_while_it_runs_and_only_when_it_has_a_page() {
        let dir = moe_tmp::TempPath::dir("moe-live");
        let (folder, frames) = (dir.path().join("run-views"), dir.path().join("frames"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&frames).unwrap();
        let say = |line: serde_json::Value| {
            use std::io::Write as _;
            let mut f = std::fs::File::options().create(true).append(true).open(folder.join("live.jsonl")).unwrap();
            writeln!(f, "{line}").unwrap();
        };
        let frame = |at: u64, bytes: &[u8]| std::fs::write(frames.join(format!("page@ab-{at}.jpeg")), bytes).unwrap();
        let views = Views::new(Box::new(NoEngine));
        let runs = || [Run { folder: folder.clone(), session: Some("s1".into()) }];
        let mut live = Live::default();

        live.turn(&views, &runs());
        assert!(views.list().is_empty(), "nothing began");
        frame(90, &jpeg(9, 9, 0));
        say(serde_json::json!({"begins": "a-0", "title": "login › goes in", "at": 100, "frames": frames}));
        live.turn(&views, &runs());
        assert!(views.list().is_empty(), "the frame is of the test before it");
        frame(120, &jpeg(800, 450, 1));
        live.turn(&views, &runs());
        let info = views.list().remove(0);
        assert_eq!((info.title.as_str(), info.kind, info.blocked, info.session_id.as_deref()), ("login › goes in", ViewKind::App, false, Some("s1")));

        let mut look = views.look(info.view).unwrap();
        look.say(moe_engine::wire::Viewer::Room(Size { width: 400, height: 700, scale: 2.0 }), true);
        let picture = look.picture().unwrap().expect("its last frame");
        assert_eq!(picture[4..8], [0x20, 0x03, 0xc2, 0x01], "800 by 450");
        assert!(look.picture().unwrap().is_none(), "it has not moved");
        frame(130, &jpeg(800, 450, 2)[..12]);
        std::thread::sleep(LOOK);
        assert!(look.picture().unwrap().is_none(), "half a picture is none");
        frame(130, &jpeg(800, 450, 2));
        std::thread::sleep(LOOK);
        assert!(look.picture().unwrap().is_some());
        look.say(moe_engine::wire::Viewer::Input(Input::Down { x: 1.0, y: 1.0 }), true);
        assert_eq!(views.list()[0].driver, moe_proto::ViewDriver::Nobody, "a touch takes nothing");

        live.turn(&views, &runs());
        assert_eq!(views.list()[0].view, info.view, "it is the same view for as long as it runs");
        say(serde_json::json!({"ends": "a-0"}));
        live.turn(&views, &runs());
        assert!(views.list().is_empty() && look.picture().is_err());
        // A run that was killed says no end.
        say(serde_json::json!({"begins": "b-0", "title": "b", "at": 100, "frames": frames}));
        live.turn(&views, &runs());
        assert_eq!(views.list().len(), 1);
        live.turn(&views, &[]);
        assert!(views.list().is_empty());
    }
}
