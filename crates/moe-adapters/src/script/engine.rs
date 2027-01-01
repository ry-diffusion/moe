//! One script: JavaScript in a QuickJS of its own, which reaches nothing but the functions of `prelude.js`.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

use rquickjs::context::EvalOptions;
use rquickjs::{Context, Ctx, Error, Function, Runtime, Value};

use super::World;
use super::hands::Hands;

const PRELUDE: &str = include_str!("prelude.js");
const MEMORY: usize = 256 << 20;
const STACK: usize = 1 << 20;
/// How long it may run without an await.
const TURN: Duration = Duration::from_secs(5);
/// How long it may take, but for the time the person takes to answer.
pub(super) const LIMIT: Duration = Duration::from_secs(600);
/// What the model gets of an answer, in characters.
pub(super) const ANSWER: usize = 30_000;
const TICK: Duration = Duration::from_millis(100);

pub(super) struct Answer {
    pub text: String,
    pub images: Vec<serde_json::Value>,
    pub failed: bool,
}

/// Runs `code`. `asked`: Claude asked about this call before it went on.
pub(super) fn run(world: &Arc<World>, call: &str, code: &str, asked: bool, stop: &Arc<AtomicBool>, limit: Duration) -> Answer {
    let (came, inbox) = sync_channel(4096);
    let hands = Rc::new(Hands::new(world.clone(), call.into(), asked, stop.clone(), Arc::new(came), limit));
    let end = play(&hands, &inbox, code);
    // Whoever still writes to it finds nobody, and ends.
    drop(inbox);
    hands.close();
    let mut text = hands.printed.take();
    let failed = end.is_err();
    text.push_str(end.as_deref().unwrap_or_default());
    let mut text = text.trim_end().to_string();
    let all = text.chars().count();
    if all > ANSWER {
        text = text.chars().take(ANSWER).collect();
        text.push_str(&format!("\n[cut: {all} characters in all; print less]"));
    }
    if let Err(e) = end {
        text.push_str(if text.is_empty() { "ERROR " } else { "\nERROR " });
        text.push_str(&e);
    } else if text.is_empty() {
        text = "(no output)".into();
    }
    let images = std::mem::take(&mut *hands.images.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
    Answer { text, images, failed }
}

fn play(hands: &Rc<Hands>, inbox: &Receiver<(u32, String)>, code: &str) -> Result<String, String> {
    let broke = |e: Error| format!("the script's engine: {e}");
    let rt = Runtime::new().map_err(broke)?;
    rt.set_memory_limit(MEMORY);
    rt.set_max_stack_size(STACK);
    let (stop, turn) = (hands.stop.clone(), hands.turn.clone());
    rt.set_interrupt_handler(Some(Box::new(move || stop.load(Ordering::Relaxed) || turn.get().elapsed() > TURN)));
    let context = Context::full(&rt).map_err(broke)?;
    context.with(|ctx| {
        let end: Rc<RefCell<Option<Result<String, String>>>> = Rc::default();
        let (came, follow) = functions(&ctx, hands).map_err(|e| why(&ctx, e))?;
        // Why it was interrupted; the engine's own word for it says nothing.
        let cut = || {
            if hands.stop.load(Ordering::Relaxed) {
                Some("the person stopped it".to_string())
            } else {
                (hands.turn.get().elapsed() > TURN).then(|| format!("it ran for {} seconds without an await: a loop that does not end?", TURN.as_secs()))
            }
        };
        hands.turn.set(Instant::now());
        let main = match start(&ctx, code) {
            // A `return` at the top is not JavaScript, and what one writes all the same.
            Err(e) if e.contains("return") => start(&ctx, &format!("(async () => {{{code}\n}})()")),
            r => r,
        }
        .map_err(|e| cut().unwrap_or(e))?;
        let said = end.clone();
        let tell = Function::new(ctx.clone(), move |good: bool, text: String| {
            *said.borrow_mut() = Some(if good { Ok(text) } else { Err(text) });
        });
        tell.and_then(|tell| follow.call::<_, ()>((main, tell))).map_err(|e| why(&ctx, e))?;
        loop {
            let jobs = ctx.drain_jobs().is_err();
            if let Some(end) = end.borrow_mut().take() {
                return end.map_err(|e| cut().unwrap_or(e));
            }
            if let Some(e) = cut().filter(|_| jobs || hands.stop.load(Ordering::Relaxed)) {
                return Err(e);
            }
            let mut next = match wait(hands, inbox)? {
                None => return Ok(goes_on(&hands.going())),
                next => next,
            };
            hands.turn.set(Instant::now());
            // Several lines at once, so a long output does not go one by one.
            for _ in 0..1000 {
                let Some((id, json)) = next else { break };
                came.call::<_, ()>((id, json)).map_err(|e| why(&ctx, e))?;
                next = inbox.try_recv().ok();
            }
            if let Some((id, json)) = next {
                came.call::<_, ()>((id, json)).map_err(|e| why(&ctx, e))?;
            }
        }
    })
}

/// What a script says when its time ends before the runs it waits for do.
fn goes_on(runs: &[String]) -> String {
    let runs = runs.iter().map(|again| format!("await {again}")).collect::<Vec<_>>().join(", ");
    format!("[10 minutes passed and this script ended, but what it waited for goes on: {runs}. Do not start it again. End your turn if there is nothing else to do: Moe tells you when it ends, and the same await gives what it said. An agent that already ended says it again to the same await]")
}

/// The next thing that comes back to the script. None: its time is over, and a run it waits for is not.
fn wait(hands: &Hands, inbox: &Receiver<(u32, String)>) -> Result<Option<(u32, String)>, String> {
    loop {
        if hands.questions.load(Ordering::Relaxed) == 0 {
            hands.leave();
        }
        // Asked before the inbox: who sends lets go only after it sent.
        let alone = Arc::strong_count(&hands.came) == 1;
        match inbox.recv_timeout(if alone { Duration::ZERO } else { TICK }) {
            Ok(m) => return Ok(Some(m)),
            Err(RecvTimeoutError::Timeout) if !alone => {}
            Err(_) => return Err("it waits for something that never comes".into()),
        }
        if hands.stop.load(Ordering::Relaxed) {
            return Err("the person stopped it".into());
        }
        if hands.questions.load(Ordering::Relaxed) > 0 {
            hands.thinks(TICK);
            continue;
        }
        if Instant::now() > hands.until.get() {
            if !hands.going().is_empty() {
                return Ok(None);
            }
            return Err("stopped: its time (10 minutes) is over. For something longer call moe.run_task({name, args}) and end your turn: Moe tells you when it ends".into());
        }
    }
}

/// Puts the functions in, and gives back the two the engine keeps: what takes an answer to the script, and what follows its end.
fn functions<'js>(ctx: &Ctx<'js>, hands: &Rc<Hands>) -> Result<(Function<'js>, Function<'js>), Error> {
    let g = ctx.globals();
    let h = hands.clone();
    g.set("__now", Function::new(ctx.clone(), move |name: String, args: String| h.now(&name, &args))?)?;
    let h = hands.clone();
    g.set("__later", Function::new(ctx.clone(), move |id: u32, name: String, args: String| h.later(id, &name, &args))?)?;
    g.set("__servers", ctx.json_parse(hands.names())?)?;
    ctx.eval::<(), _>(PRELUDE)?;
    let both = (g.get("__came")?, g.get("__follow")?);
    g.remove("__came")?;
    g.remove("__follow")?;
    Ok(both)
}

fn start<'js>(ctx: &Ctx<'js>, code: &str) -> Result<Value<'js>, String> {
    let mut how = EvalOptions::default();
    how.promise = true;
    how.strict = false;
    how.filename = Some("script.js".into());
    ctx.eval_with_options(code, how).map_err(|e| why(ctx, e))
}

/// An error of the engine in the words of JavaScript.
fn why(ctx: &Ctx<'_>, e: Error) -> String {
    let Error::Exception = e else { return e.to_string() };
    let thrown = ctx.catch();
    let Some(x) = thrown.as_exception() else { return format!("{thrown:?}") };
    let line = x.stack().and_then(|s| s.split("script.js:").nth(1).map(|l| l.chars().take_while(char::is_ascii_digit).collect::<String>())).filter(|l| !l.is_empty());
    let name = x.get::<_, String>("name").unwrap_or_else(|_| "Error".into());
    format!("{name}: {}{}", x.message().unwrap_or_default(), line.map_or_default(|l| format!("\n  at line {l}")))
}
