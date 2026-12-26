//! The sheets of the board and its tab of decisions. What they read and do is in [`crate::sheets`].

use moe_core::code;
use moe_kit::board::{chip, part};
use moe_kit::button::{button, quiet, quiet_icon, small};
use moe_kit::containers::{ListRow, card, list_row};
use moe_kit::controls::{Tone, field, switch, tabs, tabs_off, tag};
use moe_kit::dialog::dialog;
use moe_kit::talk::said;
use moe_kit::tree::tree_note;
use moe_kit::{
    DIALOG_CARD_W, LINE, PALETTE_W, RULES_LINES, SP_1, SP_2, SP_3, SP_4, SPEC_LINES, icons,
};
use moe_proto::{
    AdrInfo, BoardSettings, Command, CouncilDecisionView, Engine, MachineWorkers, MigrateScope,
    TeamPick, WatcherView,
};
use rune::{El, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, IconButton, Kit, Markdown, Switch, TextArea, TextInput};

use super::project::{ago, of_read};
use crate::actions;
use crate::app::{State, Surface};
use crate::model::{Event, Read};
use crate::project;
use crate::sheets::{self, COUNCIL, MACHINE_MAX, PROJECT_MAX, TEAM, TRIGGERS};
use crate::talk::agent_name;

/// The limits of a machine that are one click away; the buttons beside them reach the others.
const LIMITS: [u32; 9] = [0, 1, 2, 3, 4, 6, 8, 12, 16];
/// The engines the council may use (`moe_host`).
const COUNCIL_ENGINES: [&str; 2] = ["claude", "codex"];
const ENGINES: [&str; 3] = ["claude", "codex", "agy"];

const SETTINGS: (&str, &str) = ("rune-settings-failed", "rune-settings-wait");

fn faint(k: &Kit, said: String) -> El {
    let said = text(said).font(k.ty.small).color(k.c.text_muted);
    said.wrap().w_full()
}

fn strong(k: &Kit, said: String) -> El {
    text(said).font(k.ty.ui_medium).color(k.c.text_base).wrap()
}

/// The name of an action, without the dots that say that more is asked.
fn name(s: &State, id: &str) -> String {
    let name = actions::find(id).map_or_else(String::new, |a| a.name(&s.i18n));
    name.trim_end_matches('…').to_string()
}

pub(super) fn over(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let board = s.model.board.as_deref();
    let mut sheet = |key: &str, open, wide: f32, id: &str, body: &dyn Fn(&str) -> El| {
        let there = board.filter(|_| s.surface == Some(open));
        dialog(k, layer, window, key, &name(s, id), there.is_some(), |d| {
            let of = there.unwrap_or_default();
            d.width(wide)
                .description(project::name(s, of))
                .body_padded(true)
                .body_scrollable(true)
                .child(body(of))
                .focus_return(id)
                .close_label(s.i18n.t("act-close"))
                .on_close(|s: &mut State| s.surface = None)
        });
    };
    let wide = DIALOG_CARD_W;
    sheet("queue-sheet", Surface::Queue, wide, "board-queue", &|of| {
        queue(s, k, of)
    });
    sheet("team-sheet", Surface::Team, wide, "board-team", &|of| {
        team(s, k, of)
    });
    sheet(
        "autopilot-sheet",
        Surface::Autopilot,
        PALETTE_W,
        "board-autopilot",
        &|of| settings(s, k, of, |is| autopilot(s, k, is)),
    );
    sheet("rules-sheet", Surface::Rules, wide, "board-rules", &|of| {
        rules(s, k, of)
    });
    sheet(
        "base-sheet",
        Surface::Base,
        PALETTE_W,
        "board-base",
        &|of| base(s, k, of),
    );
    sheet(
        "watch-sheet",
        Surface::Watch,
        PALETTE_W,
        "board-watch",
        &|of| watch(s, k, of),
    );
    sheet(
        "decisions-sheet",
        Surface::Decisions,
        wide,
        "board-decisions",
        &|of| decisions(s, k, of),
    );
    decision(s, k, layer, window);
    migrate(s, k, layer, window);
}

/// Why what is here is off, when the Host is on another computer.
fn only_here(s: &State, k: &Kit) -> Option<El> {
    let said = || faint(k, s.i18n.t("act-only-here")).key("only-here");
    (!s.model.local).then(said)
}

fn whole(parts: impl IntoIterator<Item = El>) -> El {
    col().w_full().gap(SP_4).children(parts)
}

/// What the settings of the board draw, or why they are not here.
fn settings(s: &State, k: &Kit, of: &str, draw: impl FnOnce(&BoardSettings) -> El) -> El {
    let read = Read::Board(of.into());
    of_read(s, k, Some(&s.model.settings), SETTINGS, read, |was| {
        let now = s.model.board_settings();
        let body = draw(now.as_ref().unwrap_or(was));
        whole(only_here(s, k).into_iter().chain([body]))
    })
}

/// A switch that is an action of the registry, with what it does beside it.
fn switched(s: &State, k: &Kit, id: &'static str, on: bool, more: Option<String>) -> Option<El> {
    let a = actions::find(id)?;
    let off = a.blocked(s);
    let title = a.name(&s.i18n);
    let look = Switch::new(on)
        .label(title.clone())
        .hide_label()
        .disabled(off.is_some())
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| a.press_over(s, tx));
    let words = col()
        .grow(1.0)
        .shrink()
        .min_w(0.0)
        .gap(SP_1)
        .child(strong(k, title))
        .child(faint(k, a.help(&s.i18n)))
        .children(more.map(|m| faint(k, m)));
    let look = switch(k, a.path.last()?, look);
    Some(row().w_full().gap(SP_4).child(words).child(look))
}

/// Tabs that change nothing when the Host is elsewhere.
fn choice(
    s: &State,
    k: &Kit,
    key: &str,
    labels: &[String],
    on: usize,
    pick: impl Fn(&mut State, usize, &mut Tx) + Clone + 'static,
) -> El {
    if s.model.local {
        tabs(k, key, labels, on, pick)
    } else {
        tabs_off(k, key, labels, on)
    }
}

fn queue(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let project = settings(s, k, of, |is| {
        let all: Vec<String> = (1..=PROJECT_MAX).map(|n| n.to_string()).collect();
        let on = is.worker_limit.clamp(1, PROJECT_MAX) as usize - 1;
        let limit = choice(s, k, "project-limit", &all, on, |s, at, tx| {
            sheets::limit(s, tx.clock(), at as u32 + 1);
        });
        let limit = part(k, "queue-project", i.t("orch-wip"), [limit]);
        whole(
            switched(s, k, "board-queue-toggle", is.queue, None)
                .into_iter()
                .chain([limit]),
        )
    });
    let words = ("rune-machines-failed", "rune-machines-wait");
    let asked = Some(&s.model.sheets.machines);
    let machines = of_read(s, k, asked, words, Read::Machines, |_| {
        let all = s.model.machines();
        let all = all.iter().map(|m| machine(s, k, m));
        col().w_full().gap(SP_3).children(all)
    });
    let later = faint(k, i.t("rune-machines-later"));
    let machines = part(k, "queue-machines", i.t("rune-machines"), [later, machines]);
    whole([project, machines])
}

fn machine(s: &State, k: &Kit, m: &MachineWorkers) -> El {
    let i = &s.i18n;
    let title = match m.machine.as_str() {
        "local" => i.t("this-computer"),
        name => name.to_string(),
    };
    let mut all = LIMITS.to_vec();
    if let Err(at) = all.binary_search(&m.limit) {
        all.insert(at, m.limit);
    }
    let labels: Vec<String> = all
        .iter()
        .map(|n| match n {
            0 => i.t("set-machines-no-limit"),
            n => n.to_string(),
        })
        .collect();
    let on = all.iter().position(|n| *n == m.limit).unwrap_or(0);
    let of = m.machine.clone();
    let picks = choice(
        s,
        k,
        &format!("machine-limit-{of}"),
        &labels,
        on,
        move |s, at, tx| sheets::limit_of(s, tx.clock(), &of, all[at]),
    );
    let step = |key: &str, words: &str, look, to: Option<u32>| {
        let label = i.ta(words, &[("machine", title.as_str().into())]);
        let of = m.machine.clone();
        let look = IconButton::new(look)
            .label(label.clone())
            .disabled(!s.model.local || to.is_none())
            .on_press(move |s: &mut State, tx: &mut Tx| {
                if let Some(to) = to {
                    sheets::limit_of(s, tx.clock(), &of, to);
                }
            });
        quiet_icon(k, &format!("machine-{key}-{}", m.machine), look).help(label)
    };
    let less = m.limit.checked_sub(1);
    let more = Some(m.limit + 1).filter(|n| *n <= MACHINE_MAX);
    let running = i.ta("set-machines-workers", &[("n", m.running.into())]);
    let line = row()
        .w_full()
        .flex_wrap()
        .gap(SP_1)
        .items_center()
        .child(step("less", "rune-machine-less", &icons::MINUS, less))
        .child(picks)
        .child(step("more", "rune-machine-more", &icons::PLUS, more));
    col()
        .w_full()
        .gap(SP_1)
        .child(strong(k, title.clone()))
        .child(faint(k, running))
        .child(line)
}

fn team(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let words = ("rune-engines-failed", "rune-engines-wait");
    let asked = Some(&s.model.sheets.engines);
    let settings = settings(s, k, of, |is| {
        let of = |role: &'static str, picks: &std::collections::BTreeMap<String, TeamPick>| {
            let pick = picks.get(role).cloned().unwrap_or_default();
            member(s, k, role, &pick)
        };
        let team = TEAM.map(|role| of(role, &is.team));
        let council = COUNCIL.map(|role| of(role, &is.council));
        whole([
            part(k, "team-roles", i.t("rune-team-roles"), team),
            part(k, "team-council", i.t("council-members"), council),
        ])
    });
    // Without the list there is still the engine to pick; only the models wait for it.
    let trouble = asked.filter(|e| e.shown().is_none());
    let trouble = trouble.map(|e| of_read(s, k, Some(e), words, Read::Engines, |_| el()));
    whole([settings].into_iter().chain(trouble))
}

/// The engines there are to pick from, and their names.
fn engines(s: &State, only: &[&'static str]) -> Vec<(String, String)> {
    let known = s.model.sheets.engines.shown();
    let named = |code: &&'static str| (code.to_string(), agent_name(code).to_string());
    known.map_or_else(
        || only.iter().map(named).collect(),
        |all| {
            let fit = all.iter().filter(|e| only.contains(&e.agent.as_str()));
            fit.map(|e| (e.agent.clone(), e.name.clone())).collect()
        },
    )
}

/// Who does this role: the engine, and one of its models when one was picked.
fn member(s: &State, k: &Kit, role: &'static str, is: &TeamPick) -> El {
    let i = &s.i18n;
    let council = COUNCIL.contains(&role);
    let title = i.t(&match role {
        "orchestrator" => "orchestrator".to_string(),
        "worker" => "orch-workers".to_string(),
        "reviewer" => "orch-reviewers".to_string(),
        role => format!("council-role-{role}"),
    });
    let default = match role {
        "worker" => Some("orch-workers-auto"),
        "reviewer" => Some("orch-reviewers-auto"),
        _ => None,
    };
    let default = default.filter(|_| is.agent.is_none());
    let all = engines(s, if council { &COUNCIL_ENGINES } else { &ENGINES });
    let labels: Vec<String> = std::iter::once(i.t("rune-team-default"))
        .chain(all.iter().map(|e| e.1.clone()))
        .collect();
    let at = all.iter().position(|e| Some(&e.0) == is.agent.as_ref());
    let codes: Vec<String> = all.into_iter().map(|e| e.0).collect();
    let tabs = choice(
        s,
        k,
        &format!("team-{role}"),
        &labels,
        at.map_or(0, |at| at + 1),
        move |s, at, tx| {
            let agent = at.checked_sub(1).map(|at| codes[at].as_str());
            sheets::pick(s, tx.clock(), role, agent, None);
        },
    );
    let models = is.agent.as_ref().map(|agent| {
        let of = agent.clone();
        let key = format!("pick-{role}");
        models(s, k, &key, agent, is.model.as_ref(), move |s, tx, model| {
            sheets::pick(s, tx.clock(), role, Some(&of), model.as_deref());
        })
    });
    col()
        .key(format!("member-of-{role}"))
        .w_full()
        .gap(SP_1)
        .child(strong(k, title))
        .child(tabs)
        .children(default.map(|id| faint(k, i.t(id))))
        .children(models)
}

/// The models of an engine, side by side, the engine's own choice first.
fn models(
    s: &State,
    k: &Kit,
    key: &str,
    agent: &str,
    is: Option<&String>,
    pick: impl Fn(&mut State, &mut Tx, Option<String>) + Clone + 'static,
) -> El {
    let known = s.model.sheets.engines.shown();
    let engine: Option<&Engine> = known.and_then(|all| all.iter().find(|e| e.agent == agent));
    let mut all = vec![(None, s.i18n.t("rune-model-default"))];
    let of = engine.into_iter().flat_map(|e| &e.models);
    all.extend(of.map(|m| (Some(m.id.clone()), m.name.clone())));
    // One the list does not have is still the one in use.
    if let Some(is) = is.filter(|is| !all.iter().any(|m| m.0.as_ref() == Some(is))) {
        all.push((Some(is.clone()), is.clone()));
    }
    let buttons = all.into_iter().map(|(id, name)| {
        let on = id.as_ref() == is;
        let part = format!("{key}-{}", id.as_deref().unwrap_or("default"));
        let pick = pick.clone();
        small(k, &part, name, |b| {
            let look = if on {
                ButtonVariant::Submit
            } else {
                ButtonVariant::Ghost
            };
            b.variant(look)
                .disabled(!s.model.local)
                .on_press(move |s: &mut State, tx: &mut Tx| pick(s, tx, id.clone()))
        })
        .a11y_selected(on)
    });
    row().w_full().flex_wrap().gap(SP_1).children(buttons)
}

fn autopilot(s: &State, k: &Kit, is: &BoardSettings) -> El {
    let alone = s.model.local && !is.autopilot;
    let alone = alone.then(|| s.i18n.t("fsd-toast-needs-autopilot"));
    let all = [
        switched(s, k, "board-autopilot-toggle", is.autopilot, None),
        switched(s, k, "board-gate", is.gate, None),
        switched(s, k, "board-council", is.fsd, alone),
    ];
    whole(all.into_iter().flatten())
}

fn rules(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let words = ("rune-rules-failed", "rune-rules-wait");
    let read = Read::Rules(of.into());
    let asked = Some(&s.model.sheets.rules);
    of_read(s, k, asked, words, read, |_| {
        let differ = sheets::rules_differ(s).then(|| {
            let look = Button::new(i.t("rune-rules-theirs")).on_press(sheets::take_theirs);
            col()
                .key("rules-differ")
                .w_full()
                .gap(SP_2)
                .child(faint(k, i.t("rune-rules-differ")))
                .child(row().child(button(k, "rules-theirs", look)))
        });
        let area = TextArea::new(&s.sheets.rules.text)
            .label(name(s, "board-rules"))
            .placeholder(i.t("rune-rules-empty"))
            .read_only(!s.model.local)
            .auto_grow(SPEC_LINES, RULES_LINES)
            .width(None)
            .on_edit(|s: &mut State| &mut s.sheets.rules.text);
        let save = Button::new(i.t("proj-save"))
            .variant(ButtonVariant::Submit)
            .disabled(!sheets::can_save_rules(s))
            .on_press(|s: &mut State, tx: &mut Tx| sheets::save_rules(s, tx.clock()));
        whole(
            only_here(s, k).into_iter().chain([
                faint(k, i.t("rune-rules-hint")),
                area.build(k).key("rules-text").w_full(),
                col()
                    .w_full()
                    .gap(SP_3)
                    .children(differ)
                    .child(row().child(button(k, "rules-save", save))),
            ]),
        )
    })
}

fn base(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    settings(s, k, of, |is| {
        let words = ("rune-branches-failed", "rune-branches-wait");
        let read = Read::Branches(of.into());
        let none = is.base.is_none().then(|| faint(k, i.t("rune-base-none")));
        let all = of_read(s, k, s.model.branches.get(of), words, read, |known| {
            if known.branches.is_empty() {
                return tree_note(k, i.t("rune-branches-none")).key("branches-none");
            }
            let rows = known.branches.iter().map(|b| {
                let look = ListRow {
                    title: b.clone(),
                    selected: is.base.as_ref() == Some(b),
                    state: if s.model.local {
                        rune_kit::State::Rest
                    } else {
                        rune_kit::State::Disabled
                    },
                    ..ListRow::default()
                };
                let row = list_row(k, "bases", &format!("base-{b}"), look);
                if !s.model.local {
                    return row;
                }
                let to = b.clone();
                row.on_press(move |s: &mut State, tx: &mut Tx| {
                    sheets::base(s, tx.clock(), to.clone());
                })
            });
            col().w_full().gap(LINE).children(rows)
        });
        whole(
            none.into_iter()
                .chain([faint(k, i.t("rune-base-hint")), all]),
        )
    })
}

fn watch(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let w = &s.sheets.watch;
    let send = |s: &mut State, tx: &mut Tx| sheets::watch(s, tx.clock());
    let url = TextInput::new(&w.url)
        .placeholder(i.t("watcher-paste-ph"))
        .autofocus()
        .on_edit(|s: &mut State| &mut s.sheets.watch.url)
        .on_submit(send);
    let url = field(k, &i.t("rune-watch-url"), url, None);
    let triggers = TRIGGERS.iter().enumerate().map(|(n, code)| {
        let label = i.t(&format!("watcher-trigger-{code}"));
        let look = Switch::new(w.on[n])
            .label(label.clone())
            .hide_label()
            .on_toggle(move |s: &mut State| s.sheets.watch.on[n] = !s.sheets.watch.on[n]);
        let words = text(label).font(k.ty.ui).color(k.c.text_base).wrap();
        row()
            .w_full()
            .gap(SP_4)
            .items_center()
            .child(words.grow(1.0).shrink())
            .child(switch(k, &format!("trigger-{code}"), look))
    });
    let off = sheets::cannot_watch(s);
    let add = Button::new(i.t("watcher-add"))
        .variant(ButtonVariant::Submit)
        .disabled(off.is_some())
        .on_press(send);
    let add = button(k, "watch-add", add);
    let add = match off {
        Some(why) => add.help(i.t(why)),
        None => add,
    };
    let words = ("rune-watchers-failed", "rune-watchers-wait");
    let read = Read::Watchers(of.into());
    let asked = Some(&s.model.sheets.watchers);
    let all = of_read(s, k, asked, words, read, |all| {
        if all.is_empty() {
            return faint(k, i.t("rune-watchers-none")).key("watchers-none");
        }
        let all = all.iter().map(|w| watched(s, k, w));
        col().w_full().gap(SP_2).children(all)
    });
    whole([
        row().key("watch-url").w_full().child(url),
        part(k, "watch-triggers", i.t("watcher-triggers"), triggers),
        row().child(add),
        part(k, "watch-all", i.t("rune-watchers"), [all]),
    ])
}

fn watched(s: &State, k: &Kit, w: &WatcherView) -> El {
    let i = &s.i18n;
    let tone = match w.state.as_str() {
        "watching" => Tone::Accent,
        "fired" => Tone::Success,
        _ => Tone::Neutral,
    };
    let state = match w.state.as_str() {
        "watching" | "fired" | "paused" | "ended" => i.t(&format!("watcher-state-{}", w.state)),
        other => other.to_string(),
    };
    let on = w.triggers.iter().map(|t| match t.as_str() {
        t if TRIGGERS.contains(&t) => i.t(&format!("watcher-trigger-{t}")),
        other => other.to_string(),
    });
    let on: Vec<String> = on.collect();
    let busy = s.model.pending.iter().any(|p| match &p.command {
        Command::PauseWatcher { id, .. } | Command::RemoveWatcher { id } => *id == w.id,
        _ => false,
    });
    let act = |key: &str, words: &str, command: Command| {
        small(k, &format!("{key}-{}", w.id), i.t(words), |b| {
            b.disabled(busy)
                .on_press(move |s: &mut State, tx: &mut Tx| {
                    s.send(tx.clock(), Event::Write(command.clone()));
                })
        })
    };
    let paused = w.state == "paused";
    let pause = (paused || w.state == "watching").then(|| {
        let command = Command::PauseWatcher {
            id: w.id.clone(),
            paused: !paused,
        };
        let words = if paused {
            "watcher-resume"
        } else {
            "watcher-pause"
        };
        act("watcher-pause", words, command)
    });
    let remove = Command::RemoveWatcher { id: w.id.clone() };
    let target = text(w.target.clone()).font(k.ty.ui_medium).truncate();
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .child(target.color(k.c.text_base).shrink())
        .child(tag(k, &state, tone))
        .child(el().grow(1.0))
        .children(pause)
        .child(act("watcher-remove", "rune-watch-remove", remove));
    let session = (w.owner == "session").then(|| faint(k, i.t("rune-watch-session")));
    let body = col()
        .w_full()
        .gap(SP_1)
        .child(head)
        .child(faint(k, on.join(" · ")))
        .children(session);
    card(k, body).key(format!("watcher-{}", w.id))
}

/// Where the sessions of a project go, all at once.
fn migrate(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let i = &s.i18n;
    let project = project::project(s).filter(|_| s.surface == Some(Surface::Migrate));
    let title = name(s, "project-migrate");
    let open = project.is_some();
    dialog(k, layer, window, "migrate-sheet", &title, open, |d| {
        let to = &s.sheets.migrate;
        let scopes = [
            (MigrateScope::All, "rune-migrate-all"),
            (MigrateScope::Workers, "orch-workers"),
            (MigrateScope::Orchestrator, "orchestrator"),
        ];
        let labels = scopes.map(|(_, id)| i.t(id));
        let at = scopes.iter().position(|(scope, _)| *scope == to.scope);
        let who = tabs(
            k,
            "migrate-who",
            &labels,
            at.unwrap_or(0),
            move |s: &mut State, at, _| s.sheets.migrate.scope = scopes[at].0,
        );
        let follow = i.t(if to.scope == MigrateScope::Orchestrator {
            "rune-migrate-one"
        } else {
            "rune-migrate-follow"
        });
        let rows = engines(s, &ENGINES).into_iter().map(|(code, name)| {
            let look = ListRow {
                title: name,
                selected: to.agent.as_ref() == Some(&code),
                ..ListRow::default()
            };
            let key = format!("migrate-to-{code}");
            list_row(k, "migrate", &key, look).on_press(move |s: &mut State| {
                s.sheets.migrate.agent = Some(code.clone());
                s.sheets.migrate.model = None;
            })
        });
        let models = to.agent.as_ref().map(|agent| {
            let is = to.model.as_ref();
            models(s, k, "pick-migrate", agent, is, |s, _, model| {
                s.sheets.migrate.model = model;
            })
        });
        let asked = &s.model.sheets.engines;
        let words = ("rune-engines-failed", "rune-engines-wait");
        let trouble = asked.shown().is_none();
        let trouble = trouble.then(|| of_read(s, k, Some(asked), words, Read::Engines, |_| el()));
        let body = whole([
            part(
                k,
                "migrate-scope",
                i.t("rune-migrate-who"),
                [who, faint(k, follow)],
            ),
            part(
                k,
                "migrate-to",
                i.t("rune-migrate-to"),
                rows.chain(models).chain(trouble),
            ),
        ]);
        let shut = |s: &mut State| s.surface = None;
        let no = Button::new(i.t("proj-cancel"))
            .variant(ButtonVariant::Ghost)
            .on_press(shut);
        let yes = Button::new(i.t("rune-migrate-yes"))
            .variant(ButtonVariant::Submit)
            .disabled(to.agent.is_none())
            .on_press(|s: &mut State, tx: &mut Tx| sheets::migrate(s, tx.clock()));
        let ends = row()
            .gap(SP_2)
            .child(button(k, "migrate-cancel", no).press_on_return())
            .child(button(k, "migrate-yes", yes).press_on_return());
        let of = project.as_deref().unwrap_or_default();
        d.width(PALETTE_W)
            .description(project::name(s, of))
            .body_padded(true)
            .body_scrollable(true)
            .child(body)
            .footer(ends)
            .focus_return(project::back_to(s))
            .close_label(i.t("act-close"))
            .on_close(shut)
    });
}

/// The tab of the decisions: what the council answered in the person's place, and what the project decided for good.
fn decisions(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let council = of_read(
        s,
        k,
        Some(&s.model.sheets.council),
        ("rune-council-failed", "rune-council-wait"),
        Read::Council(of.into()),
        |all| {
            if all.is_empty() {
                return faint(k, i.t("council-empty")).key("council-none");
            }
            let all = all.iter().map(|d| decided(s, k, d));
            col().w_full().gap(SP_2).children(all)
        },
    );
    let adrs = of_read(
        s,
        k,
        Some(&s.model.sheets.adrs),
        ("rune-adrs-failed", "rune-adrs-wait"),
        Read::Adrs(of.into()),
        |all| {
            if all.is_empty() {
                return faint(k, i.t("rune-adrs-none")).key("adrs-none");
            }
            let rows = all.iter().map(|a| {
                let look = ListRow {
                    title: titled(a),
                    detail: Some(a.status.clone()),
                    ..ListRow::default()
                };
                let number = a.number;
                list_row(k, "adrs", &format!("adr-{number}"), look).on_press(
                    move |s: &mut State, tx: &mut Tx| {
                        sheets::show(s, tx.clock(), Surface::Adr(number));
                    },
                )
            });
            col().w_full().children(rows)
        },
    );
    col()
        .key("decisions")
        .w_full()
        .gap(SP_4)
        .child(part(k, "council-part", i.t("council-decisions"), [council]))
        .child(part(
            k,
            "adrs-part",
            i.t("rune-adrs"),
            [faint(k, i.t("rune-adrs-hint")), adrs],
        ))
}

fn titled(a: &AdrInfo) -> String {
    format!("{:04} · {}", a.number, a.title)
}

pub(super) fn decided(s: &State, k: &Kit, d: &CouncilDecisionView) -> El {
    let i = &s.i18n;
    let of = d.card.map(|id| {
        let known = s.model.card_of(id).map(|c| c.code.clone());
        let code = known.unwrap_or_else(|| code::write(None, id));
        chip(k, None, code, Tone::Neutral)
    });
    let id = d.id;
    let busy = s
        .model
        .is_sending(&Command::CouncilOverturn { decision: id });
    let end = if d.overturned {
        tag(k, &i.t("rune-council-overturned"), Tone::Warning)
    } else {
        let look = Button::new(i.t("council-overturn"))
            .disabled(busy)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let command = Command::CouncilOverturn { decision: id };
                s.send(tx.clock(), Event::Write(command));
            });
        quiet(k, &format!("overturn-{id}"), look).help(i.t("rune-council-overturn-help"))
    };
    let when = text(ago(s, d.at)).font(k.ty.small).color(k.c.text_faint);
    let head = row()
        .w_full()
        .gap(SP_2)
        .items_center()
        .children(of)
        .child(when)
        .child(el().grow(1.0))
        .child(end);
    let record = (!d.record.trim().is_empty()).then(|| faint(k, d.record.clone()));
    let body = col()
        .w_full()
        .gap(SP_1)
        .child(head)
        .child(faint(k, d.question.clone()))
        .child(strong(k, d.choice.clone()).w_full())
        .children(record);
    card(k, body).key(format!("decision-{id}"))
}

/// A decision of the project, whole.
fn decision(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let number = match s.surface {
        Some(Surface::Adr(number)) => s.model.board.as_ref().map(|of| (of, number)),
        _ => None,
    };
    let known = s.model.sheets.adrs.shown().into_iter().flatten();
    let mut known = known.filter(|a| number.is_some_and(|n| n.1 == a.number));
    let about = known.next();
    let title = about.map_or_else(|| s.i18n.t("rune-adrs"), titled);
    dialog(k, layer, window, "adr", &title, number.is_some(), |d| {
        let body = number.map(|(of, number)| {
            let asked = s.model.sheets.adr.as_ref().filter(|a| a.0 == number);
            let words = ("rune-adr-failed", "rune-adr-wait");
            let read = Read::Adr(of.clone(), number);
            of_read(s, k, asked.map(|a| &a.1), words, read, |text| {
                said(k, Markdown::new(text.clone()), false)
            })
        });
        let back = number.map_or_else(String::new, |n| format!("adr-{}", n.1));
        d.width(DIALOG_CARD_W)
            .description(about.map(|a| a.status.clone()).unwrap_or_default())
            .body_padded(true)
            .body_scrollable(true)
            .child(col().w_full().children(body))
            .focus_return(back)
            .close_label(s.i18n.t("act-close"))
            // It was opened from the list of all of them.
            .on_close(|s: &mut State| s.surface = Some(Surface::Decisions))
    });
}
