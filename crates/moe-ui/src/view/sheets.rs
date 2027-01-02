//! The sheets of the board and its tab of decisions. What they read and do is in [`crate::sheets`].

use moe_core::code;
use moe_core::text::model_label;
use moe_kit::board::{chip, part};
use moe_kit::button::{button, danger, quiet, small};
use moe_kit::containers::{ListRow, card, list_row, sheet};
use moe_kit::controls::{Tone, field, switch, tabs, tag};
use moe_kit::dialog::dialog;
use moe_kit::settings as look;
use moe_kit::tree::tree_note;
use moe_kit::{
    IC_SM, LINE, PALETTE_W, RULES_LINES, SP_1, SP_2, SP_3, SP_4, SPEC_LINES, Width, icons, width,
};
use moe_proto::{
    BoardSettings, Command, CouncilDecisionView, Engine, MigrateScope, TeamPick, WatcherView,
};
use rune::{El, Icon, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Kit, Switch, TextArea, TextInput};

use super::project::{ago, of_read};
use super::who;
use crate::actions;
use crate::app::{State, Surface};
use crate::board::Section;
use crate::model::{Event, Read};
use crate::project;
use crate::sheets::{self, COUNCIL, TEAM, TRIGGERS};
use crate::talk::agent_name;

/// The engines the council may use (`moe_host`).
const COUNCIL_ENGINES: [&str; 2] = ["claude", "codex"];
const ENGINES: [&str; 3] = ["claude", "codex", "agy"];

const SETTINGS: (&str, &str) = ("ui-settings-failed", "ui-settings-wait");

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

/// A line with a switch that is an action of the registry, with what it does.
fn switched(s: &State, k: &Kit, id: &'static str, on: bool, more: Option<String>) -> Option<El> {
    let a = actions::find(id)?;
    let off = a.blocked(s);
    let title = a.name(&s.i18n);
    let look = Switch::new(on)
        .label(title.clone())
        .hide_label()
        .disabled(off.is_some())
        .on_toggle_tx(move |s: &mut State, tx: &mut Tx| a.press_over(s, tx));
    let help = a.help(&s.i18n);
    let help = match more {
        Some(more) => format!("{help} {more}"),
        None => help,
    };
    let look = switch(k, a.path.last()?, look);
    Some(look::line(k, title, Some(help), Some(look)))
}

/// What the project is set to, as the settings of the app: its parts in the place of the sidebar, and the one that is open.
pub(super) fn project_settings(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    of: &str,
    on: Section,
) -> El {
    let i = &s.i18n;
    let named = |id: &str| actions::find(id).map_or_else(|| i.t(id), |a| a.name(i));
    let parts = SECTIONS.iter().flat_map(|(head, all)| {
        let rows = all.iter().map(|(to, id, icon)| {
            let to = *to;
            look::nav_row(k, id, icon, named(id), on == to).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    crate::board::turn_settings(s, tx.clock(), Some(to));
                    s.settings.inside = true;
                },
            )
        });
        std::iter::once(look::nav_head(k, i.t(head))).chain(rows)
    });
    let parts = parts.collect();
    let back = Button::new(i.t("set-back"))
        .leading(rune::icon(&icons::CARET_LEFT, IC_SM).color(k.c.icon_muted))
        .on_press(|s: &mut State, tx: &mut Tx| crate::board::turn_settings(s, tx.clock(), None));
    let title = moe_kit::board::title(k, project::name(s, of));
    let title = row().w_full().px(SP_3).child(title);
    let head = super::settings::menu_head(k, true, quiet(k, "project-back", back), title);
    let nav = look::nav(k, i.t("act-board-queue"), head, parts);
    let body = match on {
        Section::Work => work(s, k, layer, of),
        Section::Team => team(s, k, of),
        Section::Rules => rules(s, k, of),
        Section::Base => base(s, k, of),
        Section::Watch => watch(s, k, of),
        Section::Decisions => decisions(s, k, of),
        Section::About => about(s, k, of),
    };
    let all = SECTIONS.iter().flat_map(|(_, all)| all.iter());
    let id = all.into_iter().find(|p| p.0 == on).map_or("", |p| p.1);
    let help = actions::find(id).map_or_else(|| i.t(&format!("{id}-about")), |a| a.help(i));
    let said = (project::name(s, of), named(id));
    let side = super::settings::frame(s, k, layer, id, said, help, vec![body]);
    if width(k) == Width::Compact {
        let whole = sheet(k, false, side);
        return if s.settings.inside { whole } else { nav };
    }
    row()
        .key("project-settings")
        .grow(1.0)
        .h_full()
        .min_w(0.0)
        .child(nav)
        .child(sheet(k, false, side))
}

type Page = (Section, &'static str, &'static rune::Icon);

/// The pages of a project, under the names of their parts of the menu.
const SECTIONS: [(&str, &[Page]); 3] = [
    (
        "project-grp-how",
        &[
            (Section::Work, "project-work", &icons::PLAY),
            (Section::Team, "board-team", &icons::TREE_STRUCTURE),
            (Section::Decisions, "board-decisions", &icons::CHECK_CIRCLE),
        ],
    ),
    (
        "project-grp-code",
        &[
            (Section::Rules, "board-rules", &icons::FILE_TEXT),
            (Section::Base, "board-base", &icons::GIT_BRANCH),
            (Section::Watch, "board-watch", &icons::GIT_MERGE),
        ],
    ),
    (
        "project-grp-this",
        &[(Section::About, "project-about", &icons::FOLDER_SIMPLE)],
    ),
];

fn work(s: &State, k: &Kit, layer: &mut Vec<El>, of: &str) -> El {
    let i = &s.i18n;
    let starts = settings(s, k, of, |is| {
        let queue = switched(s, k, "board-queue-toggle", is.queue, None);
        let lines = queue.into_iter().chain(autopilot(s, k, is)).collect();
        look::group(k, "project-start", i.t("project-grp-start"), None, lines)
    });
    let place = super::settings::of_project(s, k, layer, of);
    let title = i.t("project-place");
    whole([starts, look::group(k, "project-place", title, None, place)])
}

/// What is done to the project as a whole, each with what it does.
fn about(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let github = {
        let of = of.to_string();
        let title = i.t("gh-set-title");
        let look = Button::new(i.t("gh-set-setup")).on_press(move |s: &mut State, tx: &mut Tx| {
            s.open_github(tx.clock(), of.clone());
        });
        let open = quiet(k, "project-github", look).label(title.clone());
        look::line(k, title, Some(i.t("gh-set-hint")), Some(open))
    };
    let all = [
        ("project-edit", "set-permissions-edit"),
        ("project-migrate", "ui-migrate-yes"),
    ];
    let all = all.into_iter().filter_map(|(id, words)| {
        let a = actions::find(id)?;
        let open = super::board::worded(s, k, id, i.t(words))?.label(a.name(i));
        Some(look::line(k, name(s, id), Some(a.help(i)), Some(open)))
    });
    let mut all: Vec<El> = all.collect();
    all.insert(all.len().min(1), github);
    all.extend(remove(s, k));
    look::group(k, "project-actions", i.t("project-about"), None, all)
}

/// Taking the project off the list, told by its tone.
fn remove(s: &State, k: &Kit) -> Option<El> {
    let a = actions::find("project-remove").filter(|a| a.is_listed(s))?;
    let off = a.blocked(s);
    let look = Button::new(s.i18n.t("set-permissions-remove"))
        .disabled(off.is_some())
        .on_press(|s: &mut State, tx: &mut Tx| {
            s.from_keys = false;
            a.press(s, tx);
        });
    let open = danger(k, a.path.last()?, look)
        .label(a.name(&s.i18n))
        .help(off.unwrap_or_else(|| a.help(&s.i18n)));
    let help = a.help(&s.i18n);
    Some(look::line(
        k,
        name(s, "project-remove"),
        Some(help),
        Some(open),
    ))
}

fn team(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let words = ("ui-engines-failed", "ui-engines-wait");
    let asked = Some(&s.model.sheets.engines);
    let settings = settings(s, k, of, |is| {
        let of = |role: &'static str, picks: &std::collections::BTreeMap<String, TeamPick>| {
            let pick = picks.get(role).cloned().unwrap_or_default();
            member(s, k, role, &pick, is)
        };
        let team = TEAM.map(|role| of(role, &is.team)).into();
        let council: Vec<El> = COUNCIL.map(|role| of(role, &is.council)).into();
        let council = council.into_iter().enumerate().map(|(n, who)| {
            col()
                .w_full()
                .gap(SP_2)
                .child(who)
                .child(skill(s, k, n, is))
        });
        let mut council: Vec<El> = council.collect();
        council.push(asks(s, k, is));
        whole([
            look::group(
                k,
                "team-roles",
                i.t("ui-team-roles"),
                Some(i.t("ui-team-hint")),
                team,
            ),
            look::group(k, "team-council", i.t("council-members"), None, council),
        ])
    });
    // Without the list there is still the engine to pick; only the models wait for it.
    let trouble = asked.filter(|e| e.shown().is_none());
    let trouble = trouble.map(|e| of_read(s, k, Some(e), words, Read::Engines, |_| el()));
    whole([settings].into_iter().chain(trouble))
}

/// The skill a member has always loaded, a field for another, and the way back to the one it starts with.
fn skill(s: &State, k: &Kit, n: usize, is: &BoardSettings) -> El {
    let (i, role) = (&s.i18n, COUNCIL[n]);
    let chosen = is.member_skills.get(role);
    let loaded = chosen
        .map(String::as_str)
        .or_else(|| moe_core::member::default_skill(role));
    let words = match loaded {
        Some(name) => i.ta("team-skill", &[("skill", name.into())]),
        None => i.t("team-skill-none"),
    };
    let off = !s.model.local;
    let send = move |s: &mut State, tx: &mut Tx| sheets::pick_skill(s, tx.clock(), n, Some(()));
    let name = TextInput::new(&s.sheets.skills[n])
        .placeholder(i.t("team-skill-ph"))
        .read_only(off)
        .on_edit(move |s: &mut State| &mut s.sheets.skills[n])
        .on_submit(send);
    let label = i.ta(
        "team-skill-of",
        &[("role", i.t(&format!("council-role-{role}")).into())],
    );
    let back = chosen.is_some().then(|| {
        let look = Button::new(i.t("team-skill-back"))
            .disabled(off)
            .on_press(move |s: &mut State, tx: &mut Tx| sheets::pick_skill(s, tx.clock(), n, None));
        row().child(button(k, &format!("team-skill-back-{role}"), look))
    });
    col()
        .key(format!("team-skill-{role}"))
        .w_full()
        .gap(SP_2)
        .child(faint(k, words))
        .child(field(k, &label, name, None))
        .children(back)
}

/// The switch that lets the agents of the project ask the council.
fn asks(s: &State, k: &Kit, is: &BoardSettings) -> El {
    let i = &s.i18n;
    let title = i.t("team-asks");
    let look = Switch::new(!is.member_ask_off)
        .label(title.clone())
        .hide_label()
        .disabled(!s.model.local)
        .on_toggle_tx(|s: &mut State, tx: &mut Tx| sheets::turn_ask(s, tx.clock()));
    let look = switch(k, "team-asks", look);
    look::line(k, title, Some(i.t("team-asks-help")), Some(look))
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

/// The drawing of a role of the team.
pub(super) fn role_icon(role: &str) -> &'static Icon {
    match role {
        "orchestrator" => &icons::TREE_STRUCTURE,
        "worker" => &icons::LIGHTNING,
        "reviewer" => &icons::CHECK_CIRCLE,
        "product" => &icons::BOOKMARK_SIMPLE,
        "engineering" => &icons::WRENCH,
        "ux" => &icons::EYE,
        _ => &icons::SHIELD,
    }
}

/// Who does this role: the engine, and its profile.
fn member(s: &State, k: &Kit, role: &'static str, is: &TeamPick, of: &BoardSettings) -> El {
    let i = &s.i18n;
    let council = COUNCIL.contains(&role);
    let title = i.t(&match role {
        "orchestrator" => "orchestrator".to_string(),
        "worker" => "orch-workers".to_string(),
        "reviewer" => "orch-reviewers".to_string(),
        role => format!("council-role-{role}"),
    });
    let drawn = is.agent.as_deref().and_then(icons::engine);
    let next = of.next.get(role).cloned();
    let profile = match role {
        "worker" => who::Profile::Effort,
        _ => who::Profile::Pick(next.as_ref().and_then(|n| n.grade.clone())),
    };
    let who = who::Role {
        key: format!("team-{role}"),
        mark: drawn.unwrap_or(role_icon(role)),
        title,
        does: i.t(&format!("team-about-{role}")),
        engines: engines(s, if council { &COUNCIL_ENGINES } else { &ENGINES }),
        engine: is.agent.clone(),
        profile,
        next,
    };
    let drawn = who::role(
        s,
        k,
        who,
        move |s: &mut State, tx: &mut Tx, agent: Option<String>| {
            sheets::pick_engine(s, tx.clock(), role, agent.as_deref());
        },
        move |s: &mut State, tx: &mut Tx, grade: String| {
            sheets::pick_profile(s, tx.clock(), role, grade);
        },
    );
    let dropped = of.dropped_model.as_deref().filter(|_| role == "worker");
    let dropped = dropped.map(|model| {
        let said = i.ta("pick-dropped", &[("model", model_label(model).into())]);
        let ok = Button::new(i.t("pick-dropped-ok"))
            .disabled(!s.model.local)
            .on_press(|s: &mut State, tx: &mut Tx| sheets::seen_dropped(s, tx.clock()));
        col()
            .key("team-dropped-model")
            .w_full()
            .gap(SP_2)
            .child(faint(k, said))
            .child(row().child(button(k, "team-dropped-ok", ok)))
    });
    col()
        .key(format!("member-of-{role}"))
        .w_full()
        .gap(SP_3)
        .child(drawn)
        .children(dropped)
}

/// The models of an engine, the engine's own choice first: side by side, or wrapped when they are many.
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
    let mut all = vec![(None, s.i18n.t("pick-own"))];
    let of = engine.into_iter().flat_map(|e| &e.models);
    all.extend(of.map(|m| (Some(m.id.clone()), m.name.clone())));
    // One the list does not have is still the one in use.
    if let Some(is) = is.filter(|is| !all.iter().any(|m| m.0.as_ref() == Some(is))) {
        all.push((Some(is.clone()), is.clone()));
    }
    let part = |id: &Option<String>| format!("{key}-{}", id.as_deref().unwrap_or("default"));
    if all.len() <= 5 {
        let on = all.iter().position(|m| m.0.as_ref() == is).unwrap_or(0);
        let keys: Vec<String> = all.iter().map(|m| part(&m.0)).collect();
        let (ids, labels): (Vec<_>, Vec<_>) = all.into_iter().unzip();
        let name = s.i18n.t("pick-model");
        return look::segments(
            k,
            key,
            &name,
            (&labels, &keys),
            on,
            !s.model.local,
            move |s: &mut State, n: usize, tx: &mut Tx| {
                if n != on {
                    pick(s, tx, ids[n].clone());
                }
            },
        );
    }
    let buttons = all.into_iter().map(|(id, name)| {
        let on = id.as_ref() == is;
        let part = part(&id);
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

/// The lines of what Moe does without the person.
fn autopilot(s: &State, k: &Kit, is: &BoardSettings) -> impl Iterator<Item = El> {
    let alone = s.model.local && !is.autopilot;
    let alone = alone.then(|| s.i18n.t("fsd-toast-needs-autopilot"));
    let all = [
        switched(s, k, "board-autopilot-toggle", is.autopilot, None),
        switched(s, k, "board-gate", is.gate, None),
        switched(s, k, "board-council", is.fsd, alone),
    ];
    all.into_iter().flatten()
}

fn rules(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let words = ("ui-rules-failed", "ui-rules-wait");
    let read = Read::Rules(of.into());
    let asked = Some(&s.model.sheets.rules);
    of_read(s, k, asked, words, read, |_| {
        let differ = sheets::rules_differ(s).then(|| {
            let look = Button::new(i.t("ui-rules-theirs")).on_press(sheets::take_theirs);
            col()
                .key("rules-differ")
                .w_full()
                .gap(SP_2)
                .child(faint(k, i.t("ui-rules-differ")))
                .child(row().child(button(k, "rules-theirs", look)))
        });
        let area = TextArea::new(&s.sheets.rules.text)
            .label(name(s, "board-rules"))
            .placeholder(i.t("ui-rules-empty"))
            .read_only(!s.model.local)
            .auto_grow(SPEC_LINES, RULES_LINES)
            .width(None)
            .on_edit(|s: &mut State| &mut s.sheets.rules.text);
        let save = Button::new(i.t("proj-save"))
            .variant(ButtonVariant::Submit)
            .disabled(!sheets::can_save_rules(s))
            .on_press(|s: &mut State, tx: &mut Tx| sheets::save_rules(s, tx.clock()));
        let lines = vec![
            area.build(k).key("rules-text").w_full(),
            col()
                .w_full()
                .gap(SP_3)
                .children(differ)
                .child(row().child(button(k, "rules-save", save))),
        ];
        let hint = Some(i.t("ui-rules-hint"));
        let title = name(s, "board-rules");
        let of = look::group(k, "project-rules", title, hint, lines);
        whole(only_here(s, k).into_iter().chain([of]))
    })
}

fn base(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    settings(s, k, of, |is| {
        let words = ("ui-branches-failed", "ui-branches-wait");
        let read = Read::Branches(of.into());
        let none = is.base.is_none().then(|| faint(k, i.t("ui-base-none")));
        let all = of_read(s, k, s.model.branches.get(of), words, read, |known| {
            if known.branches.is_empty() {
                return tree_note(k, i.t("ui-branches-none")).key("branches-none");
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
        let lines = none.into_iter().chain([all]).collect();
        let hint = Some(i.t("ui-base-hint"));
        look::group(k, "project-base", name(s, "board-base"), hint, lines)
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
    let url = field(k, &i.t("ui-watch-url"), url, None);
    let triggers = TRIGGERS.iter().enumerate().map(|(n, code)| {
        let label = i.t(&format!("watcher-trigger-{code}"));
        let look = Switch::new(w.on[n])
            .label(label.clone())
            .hide_label()
            .on_toggle(move |s: &mut State| s.sheets.watch.on[n] = !s.sheets.watch.on[n]);
        let look = switch(k, &format!("trigger-{code}"), look);
        look::line(k, label, None, Some(look))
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
    let words = ("ui-watchers-failed", "ui-watchers-wait");
    let read = Read::Watchers(of.into());
    let asked = Some(&s.model.sheets.watchers);
    let all = of_read(s, k, asked, words, read, |all| {
        if all.is_empty() {
            return faint(k, i.t("ui-watchers-none")).key("watchers-none");
        }
        let all = all.iter().map(|w| watched(s, k, w));
        col().w_full().gap(SP_4).children(all)
    });
    let url = row().key("watch-url").w_full().child(url);
    let lines = std::iter::once(url).chain(triggers).collect();
    let title = i.t("watcher-triggers");
    whole([
        look::group(k, "watch-triggers", title, None, lines),
        row().child(add),
        look::group(k, "watch-all", i.t("ui-watchers"), None, vec![all]),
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
        .child(act("watcher-remove", "ui-watch-remove", remove));
    let session = (w.owner == "session").then(|| faint(k, i.t("ui-watch-session")));
    let body = col()
        .w_full()
        .gap(SP_1)
        .child(head)
        .child(faint(k, on.join(" · ")))
        .children(session);
    body.key(format!("watcher-{}", w.id))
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
            (MigrateScope::All, "ui-migrate-all"),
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
            "ui-migrate-one"
        } else {
            "ui-migrate-follow"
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
        let words = ("ui-engines-failed", "ui-engines-wait");
        let trouble = asked.shown().is_none();
        let trouble = trouble.then(|| of_read(s, k, Some(asked), words, Read::Engines, |_| el()));
        let body = whole([
            part(
                k,
                "migrate-scope",
                i.t("ui-migrate-who"),
                [who, faint(k, follow)],
            ),
            part(
                k,
                "migrate-to",
                i.t("ui-migrate-to"),
                rows.chain(models).chain(trouble),
            ),
        ]);
        let shut = |s: &mut State| s.surface = None;
        let no = Button::new(i.t("proj-cancel"))
            .variant(ButtonVariant::Ghost)
            .on_press(shut);
        let yes = Button::new(i.t("ui-migrate-yes"))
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

/// What the council answered in the person's place, to undo it. What the project decided for good is in Docs.
fn decisions(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let council = of_read(
        s,
        k,
        Some(&s.model.sheets.council),
        ("ui-council-failed", "ui-council-wait"),
        Read::Council(of.into()),
        |all| {
            if all.is_empty() {
                return faint(k, i.t("council-empty")).key("council-none");
            }
            let all = all.iter().map(|d| decided(s, k, d));
            col().w_full().gap(SP_2).children(all)
        },
    );
    col().key("decisions").w_full().gap(SP_4).child(part(
        k,
        "council-part",
        i.t("council-decisions"),
        [council],
    ))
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
        tag(k, &i.t("ui-council-overturned"), Tone::Warning)
    } else {
        let look = Button::new(i.t("council-overturn"))
            .disabled(busy)
            .on_press(move |s: &mut State, tx: &mut Tx| {
                let command = Command::CouncilOverturn { decision: id };
                s.send(tx.clock(), Event::Write(command));
            });
        quiet(k, &format!("overturn-{id}"), look).help(i.t("ui-council-overturn-help"))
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
