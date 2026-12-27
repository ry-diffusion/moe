//! Embedded browser: a wry `WebView` (`WKWebView` on macOS) added as a child view of the host window.
//! No GPUI here; the caller hands over a `raw_window_handle` window handle.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

pub use moe_core::web::normalize_url;
use raw_window_handle::HasWindowHandle;
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{WebView, WebViewBuilder};

#[cfg(target_os = "macos")]
mod agent;
#[cfg(target_os = "macos")]
pub use agent::AgentWeb;

pub const PICK_PREFIX: &str = "moe-pick:v1\x1e";
pub const PICK_CANCEL: &str = "moe-pick:cancel";

/// Metadata of a DOM element clicked in the embedded browser while Pick Element mode is active.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PickedElement {
    pub selector: String,
    pub tag: String,
    pub text: String,
    pub html: String,
}

impl PickedElement {
    /// Formats the picked element as a concise composer context snippet.
    pub fn format_for_composer(&self) -> String {
        let mut out = format!("[Selected Element: `<{}>` (`{}`)]", self.tag, self.selector);
        if !self.text.is_empty() {
            out.push_str(&format!("\nText: {}", self.text));
        }
        if !self.html.is_empty() {
            out.push_str(&format!("\n```html\n{}\n```", self.html));
        }
        out
    }
}

/// Parses an IPC payload emitted by the injected Pick Element overlay.
pub fn parse_picked_payload(body: &str) -> Option<PickedElement> {
    let rest = body.strip_prefix(PICK_PREFIX)?;
    let mut parts = rest.splitn(4, '\x1e');
    let selector = parts.next()?.trim().to_string();
    let tag = parts.next()?.trim().to_string();
    let text = parts.next()?.trim().to_string();
    let html = parts.next()?.trim().to_string();
    if selector.is_empty() && tag.is_empty() {
        return None;
    }
    Some(PickedElement { selector, tag, text, html })
}

pub const PICK_START_JS: &str = r"(function(){
if(window.__moePickStop){window.__moePickStop();}
var box=document.createElement('div');
box.setAttribute('data-moe-pick','1');
box.style.cssText='position:fixed;pointer-events:none;z-index:2147483647;border:2px solid #2563eb;background:rgba(37,99,235,0.12);border-radius:3px;display:none;box-sizing:border-box;';
var tip=document.createElement('div');
tip.setAttribute('data-moe-pick','1');
tip.style.cssText='position:fixed;pointer-events:none;z-index:2147483647;background:#111827;color:#f9fafb;font:11px/1.35 ui-monospace,monospace;padding:2px 6px;border-radius:3px;display:none;max-width:340px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;';
(document.body||document.documentElement).appendChild(box);
(document.body||document.documentElement).appendChild(tip);
var cssEsc=(typeof CSS!=='undefined'&&CSS.escape)?CSS.escape:function(s){return String(s).replace(/([^a-zA-Z0-9_-])/g,'\\$1');};
function clean(s,max){s=String(s||'').replace(/[\x1e\r\n]+/g,' ').trim();return s.length>max?s.slice(0,max-1)+'…':s;}
function selOf(el){
  if(!el||el.nodeType!==1)return '';
  if(el.id)return '#'+cssEsc(el.id);
  var parts=[],cur=el;
  while(cur&&cur.nodeType===1&&parts.length<4){
    var tag=cur.tagName.toLowerCase();
    if(cur.id){parts.unshift('#'+cssEsc(cur.id));break;}
    var seg=tag;
    var cls=typeof cur.className==='string'?cur.className.trim().split(/\s+/).filter(Boolean).slice(0,2):[];
    if(cls.length){seg+='.'+cls.map(cssEsc).join('.');}
    var p=cur.parentElement;
    if(p){
      var same=0,idx=0;
      for(var i=0;i<p.children.length;i++){
        if(p.children[i].tagName===cur.tagName){same++;if(p.children[i]===cur)idx=same;}
      }
      if(same>1&&idx>0)seg+=':nth-of-type('+idx+')';
    }
    parts.unshift(seg);
    if(tag==='body'||tag==='html')break;
    cur=p;
  }
  return parts.join(' > ');
}
function stop(){
  document.removeEventListener('mousemove',onMove,true);
  document.removeEventListener('click',onClick,true);
  document.removeEventListener('keydown',onKey,true);
  if(box.parentNode)box.parentNode.removeChild(box);
  if(tip.parentNode)tip.parentNode.removeChild(tip);
  window.__moePickStop=null;
}
function onMove(e){
  var el=e.target;
  if(!el||el.nodeType!==1||(el.getAttribute&&el.getAttribute('data-moe-pick')))return;
  var r=el.getBoundingClientRect();
  box.style.display='block';
  box.style.left=r.left+'px';box.style.top=r.top+'px';box.style.width=r.width+'px';box.style.height=r.height+'px';
  tip.style.display='block';
  tip.textContent=selOf(el)||el.tagName.toLowerCase();
  tip.style.left=Math.max(4,Math.min(window.innerWidth-220,r.left))+'px';
  tip.style.top=(r.top>24?r.top-22:r.bottom+4)+'px';
}
function onClick(e){
  var el=e.target;
  if(!el||el.nodeType!==1)return;
  e.preventDefault();e.stopPropagation();if(e.stopImmediatePropagation)e.stopImmediatePropagation();
  var payload='moe-pick:v1\x1e'+clean(selOf(el),200)+'\x1e'+clean(el.tagName.toLowerCase(),32)+'\x1e'+clean(el.innerText||el.textContent||'',240)+'\x1e'+clean(el.outerHTML||'',600);
  stop();
  if(window.ipc&&window.ipc.postMessage)window.ipc.postMessage(payload);
}
function onKey(e){
  if(e.key==='Escape'){
    e.preventDefault();e.stopPropagation();
    stop();
    if(window.ipc&&window.ipc.postMessage)window.ipc.postMessage('moe-pick:cancel');
  }
}
window.__moePickStop=stop;
document.addEventListener('mousemove',onMove,true);
document.addEventListener('click',onClick,true);
document.addEventListener('keydown',onKey,true);
})();";

pub const PICK_STOP_JS: &str = "if(window.__moePickStop){window.__moePickStop();}";

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("webview: {0}")]
    Wry(#[from] wry::Error),
    #[error("not an address: {0}")]
    Address(String),
    #[error("the web view failed")]
    Fell,
}

/// `wry` unwraps what the system gives it, and is called from callbacks of the system, where a panic ends the whole app. No page is worth that.
fn held<T>(call: impl FnOnce() -> Result<T>) -> Result<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(call)).unwrap_or(Err(Error::Fell))
}

/// The address, when the system takes it for one: for any other, `wry` panics.
fn checked(url: String) -> Result<String> {
    #[cfg(target_os = "macos")]
    if objc2_foundation::NSURL::URLWithString(&objc2_foundation::NSString::from_str(&url)).is_none() {
        return Err(Error::Address(url));
    }
    Ok(url)
}

/// How far the page that was asked for is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Opening {
    /// On its way: how much of it is here, from 0 to 1.
    Goes(f32),
    There,
    /// Nobody answered, or what draws it died.
    Failed,
}

pub type Result<T> = std::result::Result<T, Error>;

/// Logical points. Origin is the TOP-LEFT of the window content area, y grows downward
/// (the GPUI convention). wry flips to `AppKit`'s bottom-left space itself.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    /// For a page whose window makes it as large as its place.
    pub const SMALL: Self = Self { x: 0.0, y: 0.0, w: 1.0, h: 1.0 };
}

impl From<Rect> for wry::Rect {
    fn from(r: Rect) -> Self {
        wry::Rect {
            position: LogicalPosition::new(r.x, r.y).into(),
            size: LogicalSize::new(r.w, r.h).into(),
        }
    }
}

pub struct Web {
    view: WebView,
    url: Arc<Mutex<Option<String>>>,
    picked: Arc<Mutex<Vec<PickedElement>>>,
    pick_cancelled: Arc<AtomicBool>,
    pick_active: Arc<AtomicBool>,
    /// The last page that was asked for, and whether it ended loading.
    asked: Mutex<String>,
    ended: Arc<AtomicBool>,
    /// The process that draws the page died.
    died: Arc<AtomicBool>,
}

/// Handles one IPC message from the page. Pick messages are dropped unless pick mode is active:
/// any page can call `window.ipc.postMessage`, so they are untrusted outside it.
fn handle_ipc(body: &str, active: &AtomicBool, cancelled: &AtomicBool, picked: &Mutex<Vec<PickedElement>>) {
    if !active.load(Ordering::Relaxed) {
        return;
    }
    if body == PICK_CANCEL {
        cancelled.store(true, Ordering::Relaxed);
    } else if let Some(el) = parse_picked_payload(body)
        && let Ok(mut g) = picked.lock()
    {
        g.push(el);
    }
}

impl Web {
    /// Must be called on the main thread (`WKWebView` requirement).
    pub fn new(parent: &impl HasWindowHandle, bounds: Rect, url: &str) -> Result<Web> {
        Self::telling(parent, bounds, url, || {})
    }

    /// The same; `news` is called when the page changes and when an element is picked, so nobody has to ask over and over.
    pub fn telling(parent: &impl HasWindowHandle, bounds: Rect, url: &str, news: impl Fn() + Clone + 'static) -> Result<Web> {
        #[cfg(target_os = "macos")]
        let told = news.clone();
        let current = Arc::new(Mutex::new(None));
        let seen = current.clone();
        let picked = Arc::new(Mutex::new(Vec::new()));
        let picked_tx = picked.clone();
        let pick_cancelled = Arc::new(AtomicBool::new(false));
        let cancel_tx = pick_cancelled.clone();
        let pick_active = Arc::new(AtomicBool::new(false));
        let active_rx = pick_active.clone();
        let url = checked(normalize_url(url))?;
        tracing::debug!(%url, "opening embedded browser");
        let loaded = news.clone();
        let ended = Arc::new(AtomicBool::new(false));
        let died = Arc::new(AtomicBool::new(false));
        let ends = ended.clone();
        let builder = WebViewBuilder::new()
            .with_bounds(bounds.into())
            .with_url(&url)
            .with_on_page_load_handler(move |event, u| {
                if matches!(event, wry::PageLoadEvent::Finished) {
                    ends.store(true, Ordering::Relaxed);
                }
                if let Ok(mut g) = seen.lock() {
                    *g = Some(u);
                }
                loaded();
            })
            .with_ipc_handler(move |req| {
                handle_ipc(req.body().as_str(), &active_rx, &cancel_tx, &picked_tx);
                news();
            });
        #[cfg(target_os = "macos")]
        let builder = {
            use wry::WebViewBuilderExtDarwin;
            let (dies, told) = (died.clone(), told);
            builder.with_on_web_content_process_terminate_handler(move || {
                dies.store(true, Ordering::Relaxed);
                told();
            })
        };
        let view = held(|| Ok(builder.build_as_child(parent)?))?;
        Ok(Web { view, url: current, picked, pick_cancelled, pick_active, asked: Mutex::new(url), ended, died })
    }

    pub fn set_bounds(&self, bounds: Rect) {
        if let Err(e) = self.view.set_bounds(bounds.into()) {
            tracing::warn!(error = %e, "set_bounds failed");
        }
    }

    /// An error when it cannot even try.
    pub fn load(&self, url: &str) -> Result<()> {
        let url = checked(normalize_url(url))?;
        self.ended.store(false, Ordering::Relaxed);
        self.died.store(false, Ordering::Relaxed);
        if let Ok(mut asked) = self.asked.lock() {
            asked.clone_from(&url);
        }
        held(|| Ok(self.view.load_url(&url)?))
    }

    /// How far the page last asked for is. Where the system does not say, it is there.
    #[allow(unsafe_code)]
    pub fn opening(&self) -> Opening {
        if self.died.load(Ordering::Relaxed) {
            return Opening::Failed;
        }
        #[cfg(target_os = "macos")]
        if !self.ended.load(Ordering::Relaxed) {
            use wry::WebViewExtMacOS;
            let view = self.view.webview();
            // SAFETY: a `Web` never leaves the main thread, and these only read.
            let (loading, done, at) = unsafe { (view.isLoading(), view.estimatedProgress(), view.URL()) };
            if loading {
                return Opening::Goes(done as f32);
            }
            // Another part of the page that is open is a load that never ends.
            let at = at.and_then(|at| at.absoluteString()).map(|at| at.to_string());
            let same = |asked: &str| at.is_some_and(|at| at.trim_end_matches('/') == asked.trim_end_matches('/'));
            if !self.asked.lock().is_ok_and(|asked| same(&asked)) {
                return Opening::Failed;
            }
        }
        Opening::There
    }

    pub fn back(&self) {
        self.script("history.back()");
    }

    pub fn forward(&self) {
        self.script("history.forward()");
    }

    pub fn reload(&self) {
        self.script("location.reload()");
    }

    pub fn set_visible(&self, on: bool) {
        if let Err(e) = self.view.set_visible(on) {
            tracing::warn!(error = %e, "set_visible failed");
        }
    }

    pub fn url(&self) -> Option<String> {
        self.url.lock().ok()?.clone()
    }

    /// Injects the interactive element-picker overlay into the active page.
    pub fn start_pick(&self) {
        self.pick_cancelled.store(false, Ordering::Relaxed);
        self.pick_active.store(true, Ordering::Relaxed);
        self.script(PICK_START_JS);
    }

    /// Removes the element-picker overlay from the active page.
    pub fn stop_pick(&self) {
        self.pick_active.store(false, Ordering::Relaxed);
        self.script(PICK_STOP_JS);
    }

    /// Drains any elements picked via the IPC bridge since the last call.
    pub fn take_picked(&self) -> Vec<PickedElement> {
        self.picked.lock().map_or_else(|_| vec![], |mut g| std::mem::take(&mut *g))
    }

    /// Returns true once if the user cancelled Pick Element mode with `Escape`.
    pub fn take_pick_cancelled(&self) -> bool {
        self.pick_cancelled.swap(false, Ordering::Relaxed)
    }

    fn script(&self, js: &str) {
        if let Err(e) = self.view.evaluate_script(js) {
            tracing::warn!(error = %e, js, "script failed");
        }
    }
}

#[cfg(test)]
mod tests {
    /// What crashed Moe on 2026-12-26: an address the system does not take.
    #[test]
    fn a_bad_address_is_an_error_and_never_a_panic() {
        for bad in ["http://[", "https://a b:x/", "http://:::", "http://a:b:c", "https://%", "http://é\u{0}", "data:", "file:", "about:"] {
            let _ = super::checked(super::normalize_url(bad));
        }
        #[cfg(target_os = "macos")]
        assert!(matches!(super::checked("http://[".into()), Err(super::Error::Address(_))));
        assert!(super::checked("https://example.com/a?b=c#d".into()).is_ok());
        assert!(matches!(super::held::<()>(|| None.unwrap()), Err(super::Error::Fell)));
    }

    #[test]
    fn parses_picked_payload_and_formats_for_composer() {
        assert_eq!(super::parse_picked_payload("other"), None);
        assert_eq!(super::parse_picked_payload("moe-pick:v1\x1e \x1e \x1etext\x1ehtml"), None);

        let payload = "moe-pick:v1\x1ebtn.primary\x1ebutton\x1eSave changes\x1e<button class=\"primary\">Save changes</button>";
        let el = super::parse_picked_payload(payload).expect("valid payload");
        assert_eq!(el.selector, "btn.primary");
        assert_eq!(el.tag, "button");
        assert_eq!(el.text, "Save changes");
        let md = el.format_for_composer();
        assert!(md.contains("[Selected Element: `<button>` (`btn.primary`)]"), "{md}");
        assert!(md.contains("Text: Save changes"), "{md}");
        assert!(md.contains("```html\n<button class=\"primary\">Save changes</button>\n```"), "{md}");
    }

    #[test]
    fn ipc_pick_messages_are_dropped_unless_pick_mode_is_active() {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Mutex;
        let (active, cancelled, picked) = (AtomicBool::new(false), AtomicBool::new(false), Mutex::new(Vec::new()));
        let payload = "moe-pick:v1\x1ebtn\x1ebutton\x1etext\x1e<button>";
        super::handle_ipc(payload, &active, &cancelled, &picked);
        super::handle_ipc(super::PICK_CANCEL, &active, &cancelled, &picked);
        assert!(picked.lock().unwrap().is_empty() && !cancelled.load(Ordering::Relaxed));
        active.store(true, Ordering::Relaxed);
        super::handle_ipc(payload, &active, &cancelled, &picked);
        super::handle_ipc(super::PICK_CANCEL, &active, &cancelled, &picked);
        assert_eq!(picked.lock().unwrap().len(), 1);
        assert!(cancelled.load(Ordering::Relaxed));
    }
}
