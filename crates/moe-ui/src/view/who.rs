//! Who does the work of a role (MOE-1587): its engine, then its profile, and under them what the next one runs on. The team of a project and
//! the settings of every project draw it with this one piece. The words of "today" come from what the Host says it would start.

use moe_core::grade::GRADES;
use moe_core::text::model_label;
use moe_kit::beside::pick;
use moe_kit::settings as look;
use moe_kit::{SP_1, SP_3, Width, width};
use moe_proto::Next;
use rune::{El, Tx, col, row, text};
use rune_kit::Kit;

use crate::app::State;
use crate::talk::agent_name;

/// What the second line of a role says.
pub(super) enum Profile {
    /// One of the four is picked, or none when it runs a model by its name.
    Pick(Option<String>),
    /// The executors: each issue says its effort.
    Effort,
}

pub(super) struct Role {
    /// The start of the keys of its parts: `team-reviewer`, `set-orchestrator`.
    pub key: String,
    pub mark: &'static rune::Icon,
    pub title: String,
    pub does: String,
    /// The engines to pick from, code and name, after "Automatic".
    pub engines: Vec<(String, String)>,
    /// The saved engine; `None` is automatic.
    pub engine: Option<String>,
    pub profile: Profile,
    /// What the next one runs on, once the Host said.
    pub next: Option<Next>,
}

/// The name of a model of an engine, as the engine calls it.
pub(super) fn model_name(s: &State, engine: &str, model: &str) -> String {
    let all = s.model.sheets.engines.shown().into_iter().flatten();
    let mut of = all.filter(|e| e.agent == engine).flat_map(|e| &e.models);
    of.find(|m| m.id == model)
        .map_or_else(|| model_label(model), |m| m.name.clone())
}

/// "Today: Opus": what the next one runs on. `chose` is whether the engine was picked here: then its name is over these words already.
fn today(s: &State, next: &Next, chose: bool) -> String {
    let i = &s.i18n;
    let engine = |code: &str| agent_name(code).to_string();
    let model = next.model.as_deref();
    let mut what = model.map_or_else(|| i.t("pick-own"), |m| model_name(s, &next.agent, m));
    if !chose || next.spent.is_some() {
        what = format!("{} · {what}", engine(&next.agent));
    }
    if let Some(spare) = next.reserve.as_deref().filter(|_| !chose) {
        let words = i.ta("pick-reserve", &[("engine", engine(spare).into())]);
        what = format!("{what}, {words}");
    }
    if let Some(spent) = next.spent.as_deref() {
        let with = [("engine", engine(spent).into()), ("n", next.percent.into())];
        what = format!("{what}, {}", i.ta("pick-spent", &with));
    }
    i.ta("pick-today", &[("what", what.into())])
}

/// One of a few. Where there is room they are one control; on a phone they wrap, so none is out of sight, and one that cannot be changed
/// from there only says which is on.
fn choose(
    k: &Kit,
    key: &str,
    name: &str,
    (labels, keys): (&[String], &[String]),
    at: usize,
    off: bool,
    to: impl Fn(&mut State, usize, &mut Tx) + Clone + 'static,
) -> El {
    if width(k) != Width::Compact {
        return look::segments(k, key, name, (labels, keys), at, off, to);
    }
    if off {
        let on = labels.get(at).cloned().unwrap_or_default();
        let on = text(on).font(k.ty.ui).color(k.c.text_base);
        return on.key(key.to_string()).label(name.to_string());
    }
    let all = labels.iter().zip(keys).enumerate().map(|(n, (said, key))| {
        let to = to.clone();
        let one = pick(k, key.clone(), said.clone(), n == at);
        one.on_press(move |s: &mut State, tx: &mut Tx| to(s, n, tx))
    });
    let all = row().w_full().flex_wrap().gap(SP_1).children(all);
    all.key(key.to_string())
        .role("group")
        .label(name.to_string())
}

/// The lines of one role. `on_engine` and `on_profile` are only called for another than the one that is on.
pub(super) fn role(
    s: &State,
    k: &Kit,
    of: Role,
    on_engine: impl Fn(&mut State, &mut Tx, Option<String>) + Clone + 'static,
    on_profile: impl Fn(&mut State, &mut Tx, String) + Clone + 'static,
) -> El {
    let i = &s.i18n;
    let off = !s.model.local;
    let Role {
        key,
        mark,
        title,
        does,
        engines,
        engine,
        profile,
        next,
    } = of;
    let quiet = |said: String| text(said).font(k.ty.small).color(k.c.text_muted).wrap();

    let labels: Vec<String> = std::iter::once(i.t("pick-auto"))
        .chain(engines.iter().map(|e| e.1.clone()))
        .collect();
    let codes: Vec<String> = engines.into_iter().map(|e| e.0).collect();
    let keys: Vec<String> = std::iter::once("default")
        .chain(codes.iter().map(String::as_str))
        .map(|code| format!("{key}-{code}"))
        .collect();
    // One from a newer Moe is on none of them.
    let at = match &engine {
        None => 0,
        Some(is) => codes
            .iter()
            .position(|c| c == is)
            .map_or(labels.len(), |n| n + 1),
    };
    let named = format!("{title}: {}", i.t("pick-engine"));
    let engines = choose(
        k,
        &format!("{key}-engine"),
        &named,
        (&labels, &keys),
        at,
        off,
        move |s: &mut State, n: usize, tx: &mut Tx| {
            if n != at {
                on_engine(s, tx, n.checked_sub(1).map(|n| codes[n].clone()));
            }
        },
    );

    let chose = engine.is_some();
    let mut said = next.as_ref().map(|next| today(s, next, chose));
    let second = match profile {
        Profile::Effort => {
            said = Some(i.ta("pick-today", &[("what", i.t("pick-effort-who").into())]));
            quiet(i.t("pick-by-effort")).key(format!("{key}-by-effort"))
        }
        Profile::Pick(grade) => {
            let labels: Vec<String> = GRADES
                .iter()
                .map(|(g, _)| i.t(&format!("grade-{g}")))
                .collect();
            let keys: Vec<String> = GRADES
                .iter()
                .map(|(g, _)| format!("{key}-grade-{g}"))
                .collect();
            let at = GRADES
                .iter()
                .position(|(g, _)| grade.as_deref() == Some(*g));
            let at = at.unwrap_or(GRADES.len());
            let named = format!("{title}: {}", i.t("pick-profile"));
            choose(
                k,
                &format!("{key}-profile"),
                &named,
                (&labels, &keys),
                at,
                off,
                move |s: &mut State, n: usize, tx: &mut Tx| {
                    if n != at {
                        on_profile(s, tx, GRADES[n].0.to_string());
                    }
                },
            )
        }
    };

    let missing = next.as_ref().filter(|n| n.missing).map(|n| {
        let with = [("engine", agent_name(&n.agent).to_string().into())];
        let said = i.ta("pick-missing", &with);
        look::said(k, said, k.c.warning.fg).key(format!("{key}-missing"))
    });
    let said = said.map(|said| {
        row()
            .key(format!("{key}-today"))
            .w_full()
            .justify_end()
            .child(quiet(said).shrink())
    });
    let head = look::marked(k, Some(look::mark(k, mark)), title, Some(does), None);
    col()
        .key(format!("{key}-who"))
        .w_full()
        .gap(SP_3)
        .child(head)
        .child(look::line(k, i.t("pick-engine"), None, Some(engines)))
        .child(
            col()
                .w_full()
                .gap(SP_1)
                .child(look::line(k, i.t("pick-profile"), None, Some(second)))
                .children(said)
                .children(missing),
        )
}
