//! When a load of Moe's ended. It is followed by the ids DevTools gives to documents: the events of the load before may still come,
//! and a change of only the fragment has no load at all.

use serde_json::Value;

#[derive(Default)]
pub struct Nav {
    /// The document asked for, and whether it was shown: what takes its place from then on is still the same load.
    awaited: Option<String>,
    shown: bool,
    /// The main frame, the last document that was shown and the last one that ended to load.
    frame: String,
    committed: String,
    ended: String,
}

impl Nav {
    /// A new navigation was asked for.
    pub fn asked(&mut self) {
        self.awaited = None;
        self.shown = false;
    }

    /// What `Page.navigate` answered. `true`: there is nothing more to wait for.
    pub fn answered(&mut self, result: &Value) -> bool {
        if let Some(frame) = result["frameId"].as_str() {
            self.frame = frame.to_string();
        }
        let Some(document) = result["loaderId"].as_str() else {
            // Inside the same document, unless it failed.
            return result["frameId"].is_string() && result["errorText"].is_null();
        };
        if self.ended == document {
            return true;
        }
        self.shown = self.committed == document;
        self.awaited = Some(document.to_string());
        false
    }

    /// Whether a DevTools event says that a document of the page itself loaded, asked for or not.
    pub fn whole(&self, method: &str, p: &Value) -> bool {
        method == "Page.lifecycleEvent" && p["name"] == "load" && self.main(p)
    }

    /// Before the first answer the frame is not known; that of the main one is told first.
    fn main(&self, p: &Value) -> bool {
        self.frame.is_empty() || p["frameId"] == self.frame.as_str()
    }

    /// A DevTools event. `true`: the load asked for ended. Only the lifecycle ones are read: the first load is over before
    /// `Page.enable` holds, and these are told again then.
    pub fn event(&mut self, method: &str, p: &Value) -> bool {
        if method != "Page.lifecycleEvent" {
            return false;
        }
        let document = p["loaderId"].as_str().unwrap_or_default();
        let main = self.main(p);
        match p["name"].as_str() {
            Some("commit") if main => {
                self.committed = document.to_string();
                self.shown |= self.awaited.as_deref() == Some(document);
                false
            }
            Some("load") if main => {
                self.ended = document.to_string();
                let done = self.shown || self.awaited.as_deref() == Some(document);
                if done {
                    self.asked();
                }
                done
            }
            _ => false,
        }
    }
}
