//! The page of the browser pane: the web view of the current app (`moe-web`) in the place Rune keeps for it.

use std::rc::Rc;

#[cfg(target_os = "macos")]
use moe_rune::agent_browser::{AgentOpens, AgentPage};
use moe_rune::browser::{Go, Opening, Opens, Page, Picked};
use moe_web::{Rect, Web};

struct Shown(Web);

impl Page for Shown {
    fn go(&self, to: Go) -> Result<(), String> {
        match to {
            Go::To(url) => return self.0.load(&url).map_err(|e| e.to_string()),
            Go::Back => self.0.back(),
            Go::Forward => self.0.forward(),
            Go::Reload => self.0.reload(),
        }
        Ok(())
    }

    fn opening(&self) -> Opening {
        match self.0.opening() {
            moe_web::Opening::Goes(done) => Opening::Goes(done),
            moe_web::Opening::There => Opening::There,
            moe_web::Opening::Failed => Opening::Failed,
        }
    }

    fn address(&self) -> Option<String> {
        self.0.url()
    }

    fn pick(&self, on: bool) {
        if on {
            self.0.start_pick();
        } else {
            self.0.stop_pick();
        }
    }

    fn picked(&self) -> Option<Picked> {
        let all = self.0.take_picked();
        if self.0.take_pick_cancelled() {
            return Some(Picked::Nothing);
        }
        let words: Vec<String> = all
            .iter()
            .map(moe_web::PickedElement::format_for_composer)
            .collect();
        (!words.is_empty()).then(|| Picked::Element(words.join("\n\n")))
    }
}

pub(crate) fn opens() -> Opens {
    Rc::new(|place, url, waker| {
        if !place.in_window() {
            return Ok(None);
        }
        // Rune makes it as large as its place.
        let web = Web::telling(place, Rect::SMALL, url, move || waker());
        let web = web.map_err(|e| e.to_string())?;
        Ok(Some(Box::new(Shown(web)) as Box<dyn Page>))
    })
}

#[cfg(target_os = "macos")]
struct Driven(moe_web::AgentWeb);

#[cfg(target_os = "macos")]
impl AgentPage for Driven {
    fn go(&self, url: &str) {
        self.0.load(url);
    }

    fn loaded(&self) -> bool {
        self.0.loaded()
    }

    fn refused(&self) -> Option<String> {
        self.0.refused()
    }

    fn run(&self, body: &str, done: Box<dyn FnOnce(String)>) {
        self.0.run(body, done);
    }

    fn console(&self) -> Vec<(String, String)> {
        self.0.console()
    }

    fn taken(&self) -> bool {
        self.0.taken()
    }

    fn give_back(&self) {
        self.0.give_back();
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn agent_opens() -> AgentOpens {
    Rc::new(|place, url, waker| {
        if !place.in_window() {
            return Ok(None);
        }
        let web = moe_web::AgentWeb::new(place, url, move || waker()).map_err(|e| e.to_string())?;
        Ok(Some(Box::new(Driven(web)) as Box<dyn AgentPage>))
    })
}
