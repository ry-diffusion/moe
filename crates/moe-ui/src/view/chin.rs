//! The row under the box: the folder, the branch and the machine of the conversation, its model, its mode and how full its window is (`moe-ui`:
//! `composer.rs`). What a choice does is in [`crate::chin`].

use std::time::UNIX_EPOCH;

use moe_core::tasks::card::{StateIcon, full_parts, kind_name};
use moe_core::tasks::record::{State as Stage, duration};
use moe_core::tasks::view::{QueueSum, SessionTasks};
use moe_core::tiles::Layout;
use moe_core::{say, sleep};
use moe_kit::button::small;
use moe_kit::composer as look;
use moe_kit::floating::on_glass;
use moe_kit::menu::{Anchor, Choice, lead, pick_one};
use moe_kit::nav::tight;
use moe_kit::talk::{Going, going};
use moe_kit::{
    ASK_BUTTON_H, IC_SM, MENU_MACHINE_W, MENU_MODE_W, MENU_MODEL_W, SP_3, Width, icons, width,
};
use moe_proto::client::Link;
use moe_proto::{Command, Composer, ContextPart, ContextUse, PlanWindow};
use rune::{El, Icon, Tx, icon};
use rune_kit::{ButtonVariant, Kit};

use crate::actions;
use crate::app::{State, Surface};
use crate::chin::in_use;
use crate::columns::Of;
use crate::model::Event;
use crate::panel;
use crate::settings::{Page, form};
use crate::talk::agent_name;
use crate::tree::folder;

/// `last` is one more button of it, at the end of the first half.
pub(super) fn chin(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    on: Of<'_>,
    last: Option<El>,
) -> Option<El> {
    let info = on.info()?;
    let of = on.offers();
    let here = folder(&info.cwd).to_string();
    let tasks = tasks(s, k, on);
    // With a pane beside, or with the whole line of the tasks, there is no room for these words and the ones of the tasks: the signs stay and
    // their tips say the names.
    let full = s.model.own().is_some_and(|p| p.tasks_full) && tasks.is_some();
    let short = full || tight(k) || panel::layout_of(s, on.key()).is_some_and(Layout::side_open);
    let is = (false, short);
    let here = look::fact(k, "composer-folder", &icons::FOLDER_SIMPLE, here, is);
    let branch = of.as_ref().and_then(|of| of.branch.clone());
    let branch =
        branch.map(|b| look::fact(k, "composer-branch", &icons::GIT_BRANCH, b, (true, short)));
    // A phone has room for what is changed there, not for where the work is.
    let there = width(k) != Width::Compact;
    // The project is in the title: only another folder is worth its room.
    let project = crate::tree::project_of(info, s.model.grouped());
    let elsewhere = folder(&project) != folder(&info.cwd);
    let here = elsewhere.then_some(here);
    let facts = here.into_iter().chain(branch);
    let facts = facts.filter(|_| there).collect();
    let machine = there.then(|| machine(s, k, layer, on, short));
    let buttons = machine.into_iter().chain(tasks);
    let buttons = buttons.chain(last).collect();
    // Until the Host says what it offers there is nothing to pick from.
    let right = of.as_ref().map(|of| {
        let ring = of.context.as_ref().map(|c| context(s, k, layer, on, c));
        let both = [model(s, k, layer, on, of), mode(s, k, layer, on, of)];
        both.into_iter().chain(ring).collect()
    });
    Some(look::chin(facts, buttons, right.unwrap_or_default()))
}

/// The key of a button whose menu opens over it. A menu looks for its button in all of the window, so with columns each has a key of its own,
/// the same whether its column is the active one or not: a press that makes it so goes on being a press on it.
pub(super) fn button_key(s: &State, on: Of<'_>, name: &str) -> String {
    if !s.phone.get() && s.model.columns.has(on.key()) {
        format!("{name}-{}", on.key())
    } else {
        name.to_string()
    }
}

/// How full the model's window is; more about it while the pointer or the keyboard is there, unless a menu is open.
fn context(s: &State, k: &Kit, layer: &mut Vec<El>, on: Of<'_>, c: &ContextUse) -> El {
    let i = &s.i18n;
    let used = i.ta("ctx-used", &[("pct", c.percent().into())]);
    let ring = look::ring(k, used, c.share(), |s: &mut State, on, tx| {
        s.on_ring = on;
        if on {
            s.send(tx.clock(), Event::Context);
        }
    });
    if s.on_ring && s.surface.is_none() && on.is_active() {
        look::usage(&on_glass(k), layer, usage(s, c), |s: &mut State| {
            s.on_ring = false
        });
    }
    ring
}

/// What fills the model's window, the limits of the plan and the session so far.
pub(super) fn usage(s: &State, c: &ContextUse) -> look::Usage {
    let i = &s.i18n;
    let used = i.ta("ctx-used", &[("pct", c.percent().into())]);
    let now = moe_core::transcript::now();
    let secs = now.duration_since(UNIX_EPOCH).unwrap_or_default();
    let secs = i64::try_from(secs.as_secs()).unwrap_or(i64::MAX);
    let part = |p: &ContextPart| look::UsePart {
        label: say::context_part(i, &p.name),
        name: p.name.clone(),
        tokens: say::tokens_text(p.tokens),
        share: c.share_of(p.tokens),
        kind: p.kind.clone(),
    };
    let limit = |l: &PlanWindow| look::UseLimit {
        label: say::limit_name(i, &l.window),
        resets: say::limit_resets(i, l.resets_at, secs),
        share: l.share,
    };
    let of_all = format!(
        "{} / {}",
        say::tokens_text(c.used),
        say::tokens_text(c.size)
    );
    let idle = c.idle.and_then(|state| say::idle_compact(i, state, now));
    look::Usage {
        title: i.t("ctx-window"),
        full: c.share(),
        used: if c.size > 0 {
            Ok((used, of_all))
        } else {
            Err(i.t("ctx-send-hint"))
        },
        parts: c.parts.iter().map(part).collect(),
        idle: idle.map(|(words, near)| (i.t("idle-compact-label"), words, near)),
        limits_title: i.t("limits-title"),
        limits: c.limits.iter().map(limit).collect(),
        stats: say::session_stats(i, c.cost.as_ref(), c.tokens, c.turns, c.secs),
    }
}

/// Opens or closes a menu of this row.
fn toggle(surface: Surface) -> impl Fn(&mut State, &mut Tx) + 'static {
    move |s, tx| {
        s.toggle(surface);
        if s.surface == Some(Surface::Machine) {
            s.send(tx.clock(), Event::Places);
        }
    }
}

/// One of the three menus, whose entries each send a command.
#[derive(Clone)]
enum Act {
    Write(Command),
    /// The same, once the person said yes.
    Ask(Command),
    /// Shows the page where the machines are added.
    Machines,
    /// It is in use already.
    Nothing,
}

fn menu(
    k: &Kit,
    layer: &mut Vec<El>,
    s: &State,
    on: Of<'_>,
    (surface, key, wide): (Surface, &str, f32),
    (trigger, end): (El, bool),
    all: Vec<(Choice, Act)>,
) -> El {
    let (choices, acts): (Vec<_>, Vec<_>) = all.into_iter().unzip();
    pick_one(
        &on_glass(k),
        layer,
        key,
        Anchor::Above { trigger, end },
        wide,
        s.surface == Some(surface) && on.is_active(),
        choices,
        move |s: &mut State, i, tx: &mut Tx| {
            s.surface = None;
            match acts[i].clone() {
                Act::Write(command) => s.send(tx.clock(), Event::Write(command)),
                Act::Ask(command) => {
                    form::doubt(s, command);
                    true
                }
                Act::Machines => {
                    form::open(s, tx.clock(), Some(Page::Devices));
                    true
                }
                Act::Nothing => false,
            };
        },
        move |s: &mut State| {
            s.surface.take_if(|open| *open == surface);
        },
    )
}

/// The name of an effort. One this version does not know is shown as the engine writes it.
fn effort(s: &State, code: &str) -> String {
    const KNOWN: [&str; 7] = ["low", "medium", "high", "xhigh", "max", "minimal", "none"];
    if KNOWN.contains(&code) {
        s.i18n.t(&format!("effort-{code}"))
    } else {
        code.into()
    }
}

fn model(s: &State, k: &Kit, layer: &mut Vec<El>, on: Of<'_>, of: &Composer) -> El {
    let (i, id) = (&s.i18n, on.key());
    let (engine, now) = in_use(of);
    let named = now.map(|m| m.name.clone());
    let named = named.or_else(|| engine.map(|e| e.name.clone()));
    let mut words = named.unwrap_or_else(|| of.agent.clone());
    if let Some(e) = &of.effort {
        words = format!("{words}  {}", effort(s, e));
    }
    let set = |agent: Option<&str>, model: Option<&str>, effort: Option<&str>| {
        Act::Write(Command::SetSessionModel {
            session_id: id.into(),
            agent: agent.map(Into::into),
            model: model.map(Into::into),
            effort: effort.map(Into::into),
            script: None,
            stop: false,
        })
    };
    let mut all = Vec::new();
    for e in &of.engines {
        // A conversation that began cannot change its engine: it goes on in another.
        let (on, act) = if of.unstarted {
            (Some(e.agent == of.agent), set(Some(&e.agent), None, None))
        } else if e.agent == of.agent {
            continue;
        } else {
            let to = Command::MigrateSession {
                session_id: id.into(),
                agent: e.agent.clone(),
                account: None,
                model: None,
            };
            (None, Act::Write(to))
        };
        let head = i.t(if of.unstarted {
            "pick-agent"
        } else {
            "m-migrate"
        });
        let choice = Choice {
            key: format!("model-agent-{}", e.agent),
            label: e.name.clone(),
            lead: engine_mark(&e.agent),
            head: all.is_empty().then_some(head),
            on,
            ..Choice::default()
        };
        all.push((choice, act));
    }
    for (n, m) in engine.iter().flat_map(|e| &e.models).enumerate() {
        // The effort stays when the new model takes it.
        let kept = of
            .effort
            .as_deref()
            .filter(|e| m.efforts.iter().any(|x| x == e));
        let first = m.efforts.first().map(String::as_str);
        let to = of.effort.as_ref().and_then(|_| kept.or(first));
        let choice = Choice {
            key: format!("model-{}", m.id),
            label: m.name.clone(),
            lead: engine_mark(&of.agent),
            head: (n == 0).then(|| i.t("pick-model")),
            on: Some(now.is_some_and(|now| now.id == m.id)),
            part: 1,
            ..Choice::default()
        };
        all.push((choice, set(None, Some(&m.id), to)));
    }
    let efforts = now
        .into_iter()
        .flat_map(|m| m.efforts.iter().map(move |e| (m, e)));
    for (n, (m, e)) in efforts.enumerate() {
        let choice = Choice {
            key: format!("effort-{e}"),
            label: effort(s, e),
            lead: Some(lead(k, &icons::LIGHTNING)),
            head: (n == 0).then(|| i.t("pick-effort")),
            on: Some(of.effort.as_ref() == Some(e)),
            part: 2,
            ..Choice::default()
        };
        all.push((choice, set(None, Some(&m.id), Some(e))));
    }
    let leaving = on.is_leaving(|c| {
        matches!(
            c,
            Command::SetSessionModel { .. } | Command::MigrateSession { .. }
        )
    });
    let name = format!("{}: {words}", i.t("pick-model"));
    let lead = icons::engine(&of.agent).map(|e| (e, SP_3));
    let press = toggle(Surface::Model);
    let button = look::picker(
        k,
        &button_key(s, on, "composer-model"),
        name,
        lead,
        words,
        (false, leaving),
        |b| b.on_press(press),
    );
    let of = (Surface::Model, "model", MENU_MODEL_W);
    // The last of the row to give way.
    menu(k, layer, s, on, of, (button, true), all)
        .min_w(moe_kit::GLYPH_LG)
        .shrink()
}

/// The mark of an engine, in its own colours.
fn engine_mark(code: &str) -> Option<El> {
    icons::engine(code).map(|i| icon(i, moe_kit::IC_MD).a11y_hidden())
}

/// What the agent may do with no question.
fn mode_icon(mode: &str) -> &'static Icon {
    match mode {
        "auto" => &icons::ROBOT,
        "plan" => &icons::LIST_CHECKS,
        "acceptEdits" => &icons::PENCIL_SIMPLE,
        "bypassPermissions" => &icons::LIGHTNING,
        "dontAsk" => &icons::SLASH_CIRCLE,
        _ => &icons::SHIELD,
    }
}

fn mode(s: &State, k: &Kit, layer: &mut Vec<El>, on: Of<'_>, of: &Composer) -> El {
    let (i, id) = (&s.i18n, on.key());
    let name_of = |mode: &str| {
        let known = moe_core::permrules::MODES.contains(&mode);
        if known {
            i.t(&format!("perm-{mode}"))
        } else {
            mode.into()
        }
    };
    let all = of.perm_modes.iter().enumerate().map(|(n, m)| {
        let choice = Choice {
            key: format!("mode-{m}"),
            label: name_of(m),
            lead: Some(lead(k, mode_icon(m))),
            about: (name_of(m) != *m).then(|| i.t(&format!("perm-{m}-d"))),
            head: (n == 0).then(|| i.t("mode")),
            on: Some(*m == of.perm_mode),
            ..Choice::default()
        };
        let set = Command::SetPermMode {
            session_id: id.into(),
            mode: m.clone(),
        };
        (choice, Act::Write(set))
    });
    let all = all.collect();
    let words = name_of(&of.perm_mode);
    let leaving = on.is_leaving(|c| matches!(c, Command::SetPermMode { .. }));
    let name = format!("{}: {words}", i.t("mode"));
    let press = toggle(Surface::Mode);
    let button = look::picker(
        k,
        &button_key(s, on, "composer-mode"),
        name,
        Some((&icons::SHIELD, SP_3)),
        words,
        (false, leaving),
        |b| b.on_press(press),
    );
    let of = (Surface::Mode, "mode", MENU_MODE_W);
    menu(k, layer, s, on, of, (button, true), all)
}

/// The two computers of a conversation (card MOE-1411): the one whose agent it is, and the one its project's builds and tests run on. The same
/// computers are in both parts, each by its one name.
fn machine(s: &State, k: &Kit, layer: &mut Vec<El>, on: Of<'_>, short: bool) -> El {
    let i = &s.i18n;
    let names = crate::connection::names(s);
    let own = names.get(s.model.connection).cloned().unwrap_or_default();
    let mut all = vec![owner(s, k, on, &own)];
    let picked = on.task_machine().map(str::to_string);
    all.extend(task_places(s, k, on, &own, picked.as_deref()));
    let picked = picked.map(|to| crate::machines::called(s, &to));
    let set = Choice {
        key: "machine-set".into(),
        label: i.t("computers-set"),
        lead: Some(lead(k, &icons::GEAR_SIX)),
        part: 2,
        ..Choice::default()
    };
    all.push((set, Act::Machines));
    // The two names, in the order of the menu: which is which is in the tip, for the branch beside it needs the room.
    let (brief, words) = match picked {
        Some(tasks) => {
            let brief = format!("{own} · {tasks}");
            let both = [("owner", own.into()), ("tasks", tasks.into())];
            (brief, i.ta("machine-both", &both))
        }
        None => (own.clone(), own),
    };
    let mut leaving = s.model.pending.iter();
    let leaving = leaving.any(|p| matches!(p.command, Command::SetTaskPlace { .. }));
    let name = format!("{}: {words}", i.t("machine-where"));
    let lead = Some((&icons::LAPTOP, IC_SM));
    let press = toggle(Surface::Machine);
    let button = look::picker(
        k,
        &button_key(s, on, "composer-machine"),
        name,
        lead,
        if short { String::new() } else { brief.clone() },
        (true, leaving),
        |b| b.on_press(press),
    );
    let button = if short || brief != words {
        button.help(words)
    } else {
        button
    };
    let of = (Surface::Machine, "machine", MENU_MACHINE_W);
    // In a narrow conversation it gives way to what is on the other side.
    menu(k, layer, s, on, of, (button, false), all)
}

/// Whose the conversation is. It stays where it began.
fn owner(s: &State, k: &Kit, on: Of<'_>, name: &str) -> (Choice, Act) {
    let i = &s.i18n;
    let agent = agent_name(on.info().map_or("", |of| &of.agent));
    let about = match &s.model.link {
        None | Some(Link::Connected { .. }) => i.ta("session-here", &[("agent", agent.into())]),
        Some(Link::Connecting | Link::Reconnecting { .. }) => i.t("machine-connecting"),
        _ => i.t("machine-disconnected"),
    };
    let choice = Choice {
        key: "machine-owner".into(),
        label: name.into(),
        about: Some(about),
        lead: Some(lead(k, crate::connection::mark(s, s.in_use()))),
        head: Some(i.t("session-owner")),
        on: Some(true),
        ..Choice::default()
    };
    (choice, Act::Nothing)
}

/// Where the builds and the tests of its project run: all of it, not only what this conversation asks for. With one computer there is nothing to pick.
fn task_places(
    s: &State,
    k: &Kit,
    on: Of<'_>,
    own: &str,
    picked: Option<&str>,
) -> Vec<(Choice, Act)> {
    let i = &s.i18n;
    let project = on.project();
    let known = project
        .as_ref()
        .and_then(|p| s.model.places.get(p)?.load.shown());
    let (Some(project), Some(known)) = (project, known) else {
        return Vec::new();
    };
    let machines = known.machines.iter().map(String::as_str);
    // The one that is picked and left the list is still the one that is picked.
    let gone = picked.filter(|to| !known.machines.iter().any(|m| m == to));
    if known.machines.is_empty() && gone.is_none() {
        return Vec::new();
    }
    // Who works there goes on, and is told of first, as in the settings of the project.
    let works = super::settings::machines::lives(s, &project).is_some_and(|(_, n)| n > 0);
    let all = std::iter::once(None).chain(machines.chain(gone).map(Some));
    let each = all.enumerate().map(|(n, to)| {
        let now = to == picked;
        let mark = match to {
            None => crate::connection::mark(s, s.model.connection),
            Some(to) => crate::connection::mark_by_name(s, &crate::machines::called(s, to)),
        };
        let off = match to {
            Some(_) if to == gone => Some("tasks-gone"),
            _ if !s.model.local && !now => Some("tasks-far"),
            _ => None,
        };
        let choice = Choice {
            key: format!("tasks-on-{n}"),
            label: to.map_or_else(|| own.to_string(), |to| crate::machines::called(s, to)),
            about: now.then(|| i.t("tasks-here")),
            lead: Some(lead(k, mark)),
            head: (n == 0).then(|| i.t("tasks-place")),
            on: Some(now),
            off: off.map(|why| i.t(why)),
            part: 1,
            ..Choice::default()
        };
        let set = Command::SetTaskPlace {
            project: project.clone(),
            machine: to.map(str::to_string),
        };
        let act = match (now, works) {
            (true, _) => Act::Nothing,
            (_, true) => Act::Ask(set),
            _ => Act::Write(set),
        };
        (choice, act)
    });
    each.collect()
}

/// The run that goes on, waits or ended last, or the queue that is taken; a press opens the pane of the tasks. With nothing to tell it is not there.
fn tasks(s: &State, k: &Kit, on: Of<'_>) -> Option<El> {
    let i = &s.i18n;
    let a = actions::find("panel-tasks")?;
    let all = on.tasks().shown()?;
    if s.model.own().is_some_and(|p| p.tasks_full) {
        return full_tasks(s, k, a, all);
    }
    let waits = |n: usize| i.ta("tasks-waiting", &[("n", n.into())]);
    let (is, words) = if let Some(t) = all.lead() {
        let queue = all.queues.iter().find(|q| q.kind == t.kind);
        let (is, more) = match t.state {
            Stage::Running => {
                let time = duration(t.secs);
                let far = t.percent().map(|n| match tight(k) {
                    true => format!("{n}%"),
                    false => format!("{n}% · {time}"),
                });
                (Going::Running, Some(far.unwrap_or(time)))
            }
            Stage::Queued => (Going::Queued, queue.map(|q| waits(q.waiting.max(1)))),
            Stage::Done => (Going::Done, None),
            Stage::Failed => (Going::Failed, None),
            Stage::Cancelled => (Going::Stopped, None),
        };
        let name = kind_name(i, t.kind);
        (
            is,
            match more {
                Some(more) if tight(k) => more,
                Some(more) => format!("{name}  {more}"),
                None => name.clone(),
            },
        )
    } else {
        let taken = |q: &&QueueSum| q.waiting + q.running > 0;
        let q = all.queues.iter().find(taken)?;
        let name = kind_name(i, q.kind);
        if q.waiting > 0 {
            (Going::Queued, format!("{name}  {}", waits(q.waiting)))
        } else {
            (Going::Running, name)
        }
    };
    let name = format!("{}: {words}", a.name(i));
    let chip = look::chip(k, "composer-tasks", name, going(k, is, IC_SM), words);
    Some(chip.on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx)))
}

/// What the ground of the box says of the run that goes on: how far it is, when its tool tells.
pub(super) fn going_on(on: Of<'_>) -> Option<Option<f32>> {
    let lead = on.tasks().shown()?.lead()?;
    let runs = lead.state == Stage::Running;
    runs.then(|| lead.progress.as_ref().and_then(|p| p.fraction()))
}

/// The line of the setting "Linha completa": the run that goes on or waits and the other queues, in the words of the current interface.
fn full_tasks(s: &State, k: &Kit, a: &'static actions::Action, all: &SessionTasks) -> Option<El> {
    let parts = full_parts(&s.i18n, all);
    if parts.is_empty() {
        return None;
    }
    let said = parts.iter().map(|p| p.text.as_str()).collect::<Vec<_>>();
    let name = format!("{}: {}", a.name(&s.i18n), said.join(" · "));
    let sign = |icon| {
        let is = match icon {
            StateIcon::Spinner => Going::Running,
            StateIcon::Clock => Going::Queued,
            StateIcon::Check => Going::Done,
            StateIcon::Fail => Going::Failed,
            StateIcon::Slash => Going::Stopped,
        };
        going(k, is, IC_SM)
    };
    let parts = parts.into_iter().map(|p| (p.icon.map(sign), p.text));
    let line = look::full_line(k, "composer-tasks", name, parts.collect());
    Some(line.on_press(|s: &mut State, tx: &mut Tx| a.press(s, tx)))
}

/// A conversation that came from another computer, and its agent is not on this one.
pub(super) fn lacks(s: &State, k: &Kit, on: Of<'_>) -> Option<El> {
    if !crate::moving::lacks_agent(s, on.key()) {
        return None;
    }
    let agent = crate::talk::agent_name(&on.info()?.agent).to_string();
    let words = s.i18n.ta("composer-lacks", &[("agent", agent.into())]);
    let id = on.key().to_string();
    let choose = small(
        k,
        "composer-lacks-choose",
        s.i18n.t("composer-lacks-choose"),
        |b| {
            b.variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    crate::columns::enter_talk(s, tx.clock(), &id);
                    s.surface = Some(Surface::Model);
                })
        },
    );
    Some(look::lacks(
        k,
        words,
        choose.h(ASK_BUTTON_H).press_on_return(),
    ))
}

/// Over the box while the agent's account sleeps.
pub(super) fn sleeps(s: &State, k: &Kit, on: Of<'_>) -> Option<El> {
    let until = on.about().as_ref()?.asleep_until?;
    let i = &s.i18n;
    let at = sleep::clock(until, None);
    let words = i.ta("sleep-composer", &[("at", at.into())]);
    let off = on.is_leaving(|c| matches!(c, Command::WakeSession { .. }));
    let id = on.key().to_string();
    let wake = small(k, "composer-wake", i.t("sleep-wake-now"), |b| {
        let b = b.variant(ButtonVariant::GhostMuted).disabled(off);
        b.on_press(move |s: &mut State, tx: &mut Tx| {
            let session_id = id.clone();
            s.send(
                tx.clock(),
                Event::Write(Command::WakeSession { session_id }),
            );
        })
    });
    Some(look::sleeps(k, words, wake.h(ASK_BUTTON_H)))
}
