//! A tab of the person's on Moe's engine (ADR 0203): an engine of the person's own, started the first time a page is
//! asked for, and the web view of the system while the engine is not installed or not on.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use moe_daemon::views::SIZE;
use moe_engine::host::{Engine, Person, Sinks};
use moe_engine::wire::{Nav, Size};
use moe_rune::browser::{
    Engine as _, EngineHas, Failed, Go, Hand, News, Opening, Opens, Page, Picked, Shape,
};
use moe_web::{PICK_CANCEL, PICK_START_JS, PICK_STOP_JS};
use rune::{NativeSurface, Waker};

use crate::engine::Files;

/// What the picker says, kept in the engine's own world, out of the page's sight.
const HEARS: &str = "globalThis.__moePicks = []; window.ipc = { postMessage(m) { globalThis.__moePicks.push(m); \
                     globalThis.__moeWake?.(); } };";
/// Comes back when something was picked, or after a while.
const WAITS: &str = "if (!globalThis.__moePicks?.length) await new Promise(done => { globalThis.__moeWake = done; \
                     setTimeout(done, 5000); }); return JSON.stringify((globalThis.__moePicks || []).splice(0));";

#[derive(Default)]
enum Running {
    #[default]
    No,
    Starting(Receiver<Result<Engine, String>>),
    Up(Arc<Engine>),
}

/// The pages of the person: the engine's while it is installed and on, else `otherwise`'s.
pub(crate) fn opens(data: &Path, files: Rc<Files>, downloads: PathBuf, otherwise: Opens) -> Opens {
    let data = data.to_path_buf();
    let running = RefCell::new(Running::No);
    Rc::new(move |place, url, waker| {
        if !(matches!(files.has(), EngineHas::Installed { .. }) && files.on()) {
            return otherwise(place, url, waker);
        }
        let data = data.clone();
        let downloads = downloads.clone();
        let start = move || {
            let program = moe_daemon::views::engine_program(&data, false)?;
            Ok((program, person(&data, &downloads)))
        };
        let engine = engine(&mut running.borrow_mut(), start, &waker)?;
        Ok(engine.map(|engine| Box::new(Drawn::new(engine, url, waker)) as Box<dyn Page>))
    })
}

fn person(data: &Path, downloads: &Path) -> Person {
    Person {
        profile: data.join("browser-profile"),
        downloads: downloads.to_path_buf(),
        own_clipboard: false,
    }
}

/// The engine, started on a thread of its own: `None` while it starts. One that ended is started again.
fn engine(
    running: &mut Running,
    start: impl FnOnce() -> Result<(PathBuf, Person), String> + Send + 'static,
    waker: &Waker,
) -> Result<Option<Arc<Engine>>, String> {
    match running {
        Running::Up(engine) if !engine.gone() => return Ok(Some(engine.clone())),
        Running::Starting(started) => {
            return match started.try_recv() {
                Ok(Ok(engine)) => {
                    let engine = Arc::new(engine);
                    *running = Running::Up(engine.clone());
                    Ok(Some(engine))
                }
                Err(TryRecvError::Empty) => Ok(None),
                Ok(Err(why)) => {
                    *running = Running::No;
                    Err(why)
                }
                Err(TryRecvError::Disconnected) => {
                    *running = Running::No;
                    Err("the engine did not start".into())
                }
            };
        }
        _ => {}
    }
    *running = Running::No;
    let (to, started) = channel();
    let waker = waker.clone();
    std::thread::Builder::new()
        .name("moe-engine-person".into())
        .spawn(move || {
            let engine = start().and_then(|(program, person)| {
                Engine::start_for_a_person(&program, &person).map_err(|e| e.to_string())
            });
            let _ = to.send(engine);
            waker();
        })
        .map_err(|e| e.to_string())?;
    *running = Running::Starting(started);
    Ok(None)
}

struct Drawn {
    engine: Arc<Engine>,
    id: u64,
    surface: NativeSurface,
    size: Cell<Size>,
    picking: Cell<bool>,
    /// The script that waits for a pick.
    asked: Cell<Option<u64>>,
}

impl Drawn {
    fn new(engine: Arc<Engine>, url: &str, waker: Waker) -> Self {
        let surface = NativeSurface::new();
        surface.set_waker(waker.clone());
        let sinks = Sinks {
            frame: Box::new(crate::owner::shown_on(&surface)),
            news: Box::new(move || waker()),
        };
        let id = engine.open(url, SIZE, sinks);
        Self {
            engine,
            id,
            surface,
            size: Cell::new(SIZE),
            picking: Cell::new(false),
            asked: Cell::new(None),
        }
    }
}

impl Drop for Drawn {
    fn drop(&mut self) {
        self.engine.close(self.id);
    }
}

impl Page for Drawn {
    fn go(&self, to: Go) -> Result<(), String> {
        if self.engine.gone() {
            return Err("the engine stopped".into());
        }
        match to {
            Go::To(url) => self.engine.go(self.id, &url),
            Go::Back => self.engine.nav(self.id, Nav::Back),
            Go::Forward => self.engine.nav(self.id, Nav::Forward),
            Go::Reload => self.engine.nav(self.id, Nav::Reload),
        }
        Ok(())
    }

    fn opening(&self) -> Opening {
        let (engine, id) = (&self.engine, self.id);
        if engine.failed(id).is_some() || engine.refused(id).is_some() {
            return Opening::Failed;
        }
        match engine.loading(id) {
            Some(done) => Opening::Goes(done),
            None if engine.loaded(id) => Opening::There,
            None => Opening::Goes(0.0),
        }
    }

    fn why(&self) -> Option<Failed> {
        let why = self.engine.failed(self.id).map(Failed::Other);
        why.or_else(|| self.engine.refused(self.id).map(|_| Failed::Refused))
    }

    fn address(&self) -> Option<String> {
        let (url, _) = self.engine.at(self.id)?;
        (!url.is_empty()).then_some(url)
    }

    fn title(&self) -> Option<String> {
        self.engine.at(self.id).map(|(_, title)| title)
    }

    fn pick(&self, on: bool) {
        self.picking.set(on);
        self.asked.set(None);
        let script = if on {
            format!("{HEARS}\n{PICK_START_JS}\nreturn '[]';")
        } else {
            format!("{PICK_STOP_JS}\nglobalThis.__moeWake?.();\nreturn '[]';")
        };
        self.engine.run(self.id, &script);
    }

    fn picked(&self) -> Option<Picked> {
        if !self.picking.get() {
            return None;
        }
        let mut found = None;
        if let Some(seq) = self.asked.get() {
            let said = self.engine.ran(self.id, seq)?;
            self.asked.set(None);
            found = picked(&said);
        }
        if found.is_none() {
            self.asked.set(Some(self.engine.run(self.id, WAITS)));
        }
        found
    }

    fn surface(&self) -> Option<NativeSurface> {
        Some(self.surface.clone())
    }

    fn resize(&self, width: f32, height: f32, scale: f32) {
        let size = Size {
            width: width as u32,
            height: height as u32,
            scale,
        };
        if self.size.replace(size) != size {
            self.engine.size(self.id, size);
        }
    }

    fn hand(&self, hand: Hand) {
        self.engine.hand(self.id, hand);
    }

    fn cursor(&self) -> Shape {
        self.engine.cursor(self.id)
    }

    fn news(&self) -> Vec<News> {
        self.engine.news(self.id)
    }

    fn chose(&self, ask: u64, files: Vec<PathBuf>) {
        // A name that is not Unicode cannot cross to the engine.
        let paths = files.iter().filter_map(|p| p.to_str().map(str::to_owned));
        self.engine.chose(self.id, ask, paths.collect());
    }

    fn hidden(&self, hidden: bool) {
        self.engine.freeze(self.id, hidden);
    }

    fn gone(&self) -> bool {
        self.engine.gone() || self.engine.crashed(self.id)
    }
}

/// What the picker posted, as the pane takes it.
fn picked(said: &str) -> Option<Picked> {
    let all: Vec<String> = serde_json::from_str(said).ok()?;
    if all.iter().any(|m| m == PICK_CANCEL) {
        return Some(Picked::Nothing);
    }
    let words: Vec<String> = all
        .iter()
        .filter_map(|m| moe_web::parse_picked_payload(m))
        .map(|p| p.format_for_composer())
        .collect();
    (!words.is_empty()).then(|| Picked::Element(words.join("\n\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_picked_is_read_and_giving_up_is_told() {
        let one = "moe-pick:v1\u{1e}#salvar\u{1e}button\u{1e}Salvar\u{1e}<button>";
        let said = serde_json::to_string(&[one]).unwrap();
        assert!(matches!(picked(&said), Some(Picked::Element(words)) if words.contains("#salvar")));
        let gave_up = serde_json::to_string(&[PICK_CANCEL]).unwrap();
        assert_eq!(picked(&gave_up), Some(Picked::Nothing));
        for nothing in ["[]", "", "{}", "[\"junk\"]"] {
            assert_eq!(picked(nothing), None, "{nothing}");
        }
    }

    #[test]
    fn an_engine_that_does_not_start_says_why_and_is_tried_again() {
        let waker: Waker = Arc::new(|| {});
        let mut running = Running::No;
        let data = moe_tmp::TempPath::dir("moe-person-engine");
        let path = data.path().to_path_buf();
        let start = move || {
            let program = path.join("no-such-engine");
            Ok((program, person(&path, &path)))
        };
        assert!(matches!(engine(&mut running, start, &waker), Ok(None)));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let why = loop {
            match engine(&mut running, || Err("not twice".into()), &waker) {
                Ok(None) => assert!(std::time::Instant::now() < end),
                Ok(Some(_)) => panic!("there is no engine there"),
                Err(why) => break why,
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        assert!(!why.is_empty() && matches!(running, Running::No));
    }
}
