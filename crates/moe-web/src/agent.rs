//! The page an agent drives (ADR 0190): a web view of its own, with a store that is not kept, that only goes to this computer.
//! Everything that comes from the page is untrusted data; what it posts is only ever listed.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use moe_core::web::agent_address;
use objc2::MainThreadMarker;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSError, NSString};
use objc2_web_kit::WKContentWorld;
use raw_window_handle::HasWindowHandle;
use wry::{NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder, WebViewExtMacOS};

use crate::{Rect, Result, checked, held};

const TOUCHED: &str = "moe-touch";
/// Input of the person is `isTrusted`; what a script sends is not. A page can post this itself, which only holds the agent back.
const TOUCH_JS: &str = r"(function(){
['pointerdown','keydown'].forEach(function(kind){window.addEventListener(kind,function(e){
if(e.isTrusted){try{window.webkit.messageHandlers.ipc.postMessage('moe-touch')}catch(x){}}},true)});
})();";
const LOG_PREFIX: &str = "moe-log\x1e";
/// How many console entries are kept, and how long each may be.
const KEPT: usize = 200;
const LONGEST: usize = 2000;

const CONSOLE_JS: &str = r"(function(){
function say(level,parts){try{
var text=Array.prototype.map.call(parts,function(p){
if(p instanceof Error)return p.stack?String(p)+'\n'+p.stack:String(p);
if(typeof p==='object'&&p!==null){try{return JSON.stringify(p)}catch(e){return String(p)}}
return String(p)}).join(' ');
window.ipc.postMessage('moe-log\x1e'+level+'\x1e'+text.slice(0,2000));
}catch(e){}}
['debug','log','info','warn','error'].forEach(function(level){
var was=console[level];
console[level]=function(){say(level,arguments);return was.apply(console,arguments)}});
window.addEventListener('error',function(e){
if(e.message)say('error',['Uncaught: '+e.message+' ('+e.filename+':'+e.lineno+')']);
else if(e.target&&e.target!==window)say('error',['Failed to load '+(e.target.src||e.target.href||e.target.tagName)]);
},true);
window.addEventListener('unhandledrejection',function(e){say('error',['Unhandled rejection:',e.reason])});
})();";

type Log = Mutex<VecDeque<(String, String)>>;

fn keep(log: &Log, body: &str) {
    let Some((level, text)) = body
        .strip_prefix(LOG_PREFIX)
        .and_then(|r| r.split_once('\x1e'))
    else {
        return;
    };
    if !matches!(level, "debug" | "log" | "info" | "warn" | "error") {
        return;
    }
    let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
    if log.len() == KEPT {
        log.pop_front();
    }
    log.push_back((level.to_string(), text.chars().take(LONGEST).collect()));
}

pub struct AgentWeb {
    view: WebView,
    loaded: Arc<AtomicBool>,
    refused: Arc<Mutex<Option<String>>>,
    log: Arc<Log>,
    taken: Arc<AtomicBool>,
}

impl AgentWeb {
    /// Must be called on the main thread, with a parent that is in a window. `news` is called when a load ends and when the person
    /// takes over.
    pub fn new(
        parent: &impl HasWindowHandle,
        url: &str,
        news: impl Fn() + Clone + 'static,
    ) -> Result<Self> {
        let loaded = Arc::new(AtomicBool::new(false));
        let refused = Arc::new(Mutex::new(None));
        let log = Arc::new(Log::default());
        let taken = Arc::new(AtomicBool::new(false));
        let (touched, told) = (taken.clone(), news.clone());
        let (ended, no, heard) = (loaded.clone(), refused.clone(), log.clone());
        let url = checked(url.to_string())?;
        let builder = WebViewBuilder::new()
            .with_bounds(Rect::SMALL.into())
            // Never the store of the person's pane.
            .with_incognito(true)
            .with_focused(false)
            .with_navigation_handler(move |to| {
                let ok = to.starts_with("about:") || agent_address(&to).is_ok();
                if !ok {
                    *no.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(to.chars().take(LONGEST).collect());
                }
                ok
            })
            .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
            .with_download_started_handler(|_, _| false)
            .with_initialization_script(CONSOLE_JS)
            .with_initialization_script_for_main_only(TOUCH_JS, false)
            .with_ipc_handler(move |req| {
                if req.body() != TOUCHED {
                    keep(&heard, req.body());
                } else if !touched.swap(true, Ordering::Relaxed) {
                    told();
                }
            })
            .with_on_page_load_handler(move |event, _| {
                if matches!(event, PageLoadEvent::Finished) {
                    ended.store(true, Ordering::Relaxed);
                    news();
                }
            })
            .with_url(url);
        let view = held(|| Ok(builder.build_as_child(parent)?))?;
        Ok(Self {
            view,
            loaded,
            refused,
            log,
            taken,
        })
    }

    pub fn load(&self, url: &str) {
        self.loaded.store(false, Ordering::Relaxed);
        *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = None;
        let went = checked(url.to_string()).and_then(|url| held(|| Ok(self.view.load_url(&url)?)));
        if let Err(e) = went {
            tracing::warn!(error = %e, %url, "load failed");
            *self.refused.lock().unwrap_or_else(PoisonError::into_inner) = Some(url.to_string());
        }
    }

    /// Whether the last load ended.
    pub fn loaded(&self) -> bool {
        self.loaded.load(Ordering::Relaxed)
    }

    /// The last address the page was not let go to, since the last [`Self::load`].
    pub fn refused(&self) -> Option<String> {
        self.refused
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Whether the person clicked or typed in the page since [`Self::give_back`].
    pub fn taken(&self) -> bool {
        self.taken.load(Ordering::Relaxed)
    }

    pub fn give_back(&self) {
        self.taken.store(false, Ordering::Relaxed);
    }

    pub fn console(&self) -> Vec<(String, String)> {
        self.log
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .cloned()
            .collect()
    }

    /// Runs the body of a function that returns a string, in a content world of its own: the page cannot change what the script sees
    /// of the language. `done` gets "" when it failed.
    #[allow(unsafe_code)]
    pub fn run(&self, body: &str, done: Box<dyn FnOnce(String)>) {
        let Some(mtm) = MainThreadMarker::new() else {
            return done(String::new());
        };
        let done = Cell::new(Some(done));
        let handler = block2::RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
            // SAFETY: WebKit gives nil or an object that lives for this call.
            let value = unsafe { value.as_ref() };
            let text = value
                .and_then(|v| v.downcast_ref::<NSString>())
                .map(ToString::to_string);
            if let Some(done) = done.take() {
                done(text.unwrap_or_default());
            }
        });
        let view = self.view.webview();
        // SAFETY: on the main thread, with no arguments and the main frame.
        unsafe {
            view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(body),
                None,
                None,
                &WKContentWorld::defaultClientWorld(mtm),
                Some(&handler),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn what_a_page_posts_is_only_listed_and_capped() {
        let log = super::Log::default();
        for no in [
            "moe-pick:cancel",
            "moe-log\x1eclick\x1ex",
            "moe-log\x1eerror",
        ] {
            super::keep(&log, no);
        }
        assert!(log.lock().unwrap().is_empty());
        for n in 0..250 {
            super::keep(
                &log,
                &format!("moe-log\x1eerror\x1e{n}{}", "é".repeat(3000)),
            );
        }
        let log = log.lock().unwrap();
        assert_eq!(log.len(), super::KEPT);
        assert!(log[0].1.starts_with("50") && log[0].1.chars().count() == super::LONGEST);
    }
}
