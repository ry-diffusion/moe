//! The page of the browser pane: the web view of the current app (`moe-web`) in the place Rune keeps for it.

use std::rc::Rc;

use moe_rune::browser::{Go, Opens, Page, Picked};
use moe_web::{Rect, Web};

struct Shown(Web);

impl Page for Shown {
    fn go(&self, to: Go) {
        match to {
            Go::To(url) => self.0.load(&url),
            Go::Back => self.0.back(),
            Go::Forward => self.0.forward(),
            Go::Reload => self.0.reload(),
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
        let small = Rect {
            x: 0.0,
            y: 0.0,
            w: 1.0,
            h: 1.0,
        };
        let web = Web::telling(place, small, url, move || waker());
        let web = web.map_err(|e| e.to_string())?;
        Ok(Some(Box::new(Shown(web)) as Box<dyn Page>))
    })
}
