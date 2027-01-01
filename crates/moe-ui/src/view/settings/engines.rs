//! The engine and the model of each role, what happens at the limit of a plan, how commits are signed, and the accounts of each engine.

use moe_core::grade::{GRADES, NEARLY, spare_of};
use moe_core::text::model_label;
use moe_kit::controls::{Tone, tag};
use moe_kit::settings::{command, ends, group, line};
use moe_kit::{PROFILE_CELL_W, PROFILE_TABLE_W, SP_1, SP_2, SP_3, Width, icons, width};
use moe_proto::{AccountEdit, Accounts, Command, EngineAccounts, Preference, Preferences};
use rune::{El, Tx, col, el, row, text};
use rune_kit::Kit;

use super::super::who;
use super::{
    Ask, Option_, State, To, choice, doubts, engines, faint, go, input, menu, named_by, press,
    projects, save, sends, shown, stale, warns,
};

/// The value of a choice that leaves it to Moe.
const AUTO: &str = "";

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>, window_w: f32) -> Vec<El> {
    if let Err(until) = shown(s, k, &s.model.set.prefs, Ask::Preferences) {
        return until;
    }
    let Some(p) = s.model.preferences() else {
        return Vec::new();
    };
    let accounts = match shown(s, k, &s.model.set.accounts, Ask::Accounts) {
        Ok(all) => all,
        Err(until) => return until,
    };
    let stale = stale(s, k, &s.model.set.prefs, Ask::Preferences)
        .or_else(|| stale(s, k, &s.model.set.accounts, Ask::Accounts));
    let groups = [
        roles(s, k, layer, &p),
        grades(s, k, layer, &p, accounts, window_w),
        automatic(s, k, layer, &p),
        limit(s, k, layer, &p),
        signature(s, k, layer, &p, accounts),
        installed(s, k, accounts),
    ];
    stale.into_iter().chain(groups).collect()
}

fn set(preference: Preference) -> To {
    To::Write(Command::SetPreference { preference })
}

fn some(v: String) -> Option<String> {
    (v != AUTO).then_some(v)
}

fn models(s: &State, engine: &str) -> Vec<Option_> {
    let all = s.model.sheets.engines.shown().into_iter().flatten();
    let of = all.filter(|e| e.agent == engine).flat_map(|e| &e.models);
    // The placeholder of an engine that did not say its models yet is its own.
    let of = of.filter(|m| m.id != "default");
    of.map(|m| (m.id.clone(), m.name.clone())).collect()
}

/// The control of one cell of the table: the model a profile is on an engine.
fn cell(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    grade: &'static str,
    (engine, name): (&str, &str),
    p: &Preferences,
) -> El {
    let i = &s.i18n;
    let now = p.profiles.get(grade).and_then(|all| all.get(engine));
    let now = now.map_or(AUTO, String::as_str);
    let mut all = models(s, engine);
    // Claude's profiles always have a model by its name.
    if engine != "claude" {
        all.insert(0, (AUTO.to_string(), i.t("pick-own")));
    }
    if !all.iter().any(|m| m.0 == now) {
        all.push((now.to_string(), model_label(now)));
    }
    let title = format!("{} · {name}", i.t(&format!("grade-{grade}")));
    let engine = engine.to_string();
    menu(
        s,
        k,
        layer,
        &format!("set-profile-{grade}-{engine}"),
        &title,
        now,
        all,
        move |v| {
            set(Preference::ProfileModel {
                grade: grade.into(),
                engine: engine.clone(),
                model: some(v),
            })
        },
    )
}

/// What each profile is on each engine: one table, and a change here is a change wherever the profile is used.
fn grades(
    s: &State,
    k: &Kit,
    layer: &mut Vec<El>,
    p: &Preferences,
    of: &Accounts,
    window_w: f32,
) -> El {
    let i = &s.i18n;
    let all = engines(s);
    let narrow = window_w < PROFILE_TABLE_W;
    let missing = |code: &str| {
        of.engines
            .iter()
            .any(|e| e.agent == code && e.path.is_none())
    };
    let head = |code: &str, name: &str| {
        let gone = missing(code).then(|| warns(k, i.t("set-cli-missing")));
        col()
            .gap(SP_1)
            .child(
                text(name.to_string())
                    .font(k.ty.small_medium)
                    .color(k.c.text_muted),
            )
            .children(gone)
    };
    let mut lines = Vec::new();
    if s.model.sheets.engines.shown().is_none() {
        lines.push(faint(k, i.t("ui-engines-wait")));
    }
    if !narrow {
        let names = all
            .iter()
            .map(|(code, name)| head(code, name).w(PROFILE_CELL_W));
        let names = row().gap(SP_3).children(names);
        let head = row()
            .key("set-profiles-head")
            .w_full()
            .child(el().grow(1.0));
        lines.push(head.child(names));
    }
    for (grade, _) in GRADES {
        let name = i.t(&format!("grade-{grade}"));
        let hint = Some(i.t(&format!("grade-{grade}-hint")));
        let cells: Vec<(&Option_, El)> = all
            .iter()
            .map(|engine| {
                let control = cell(s, k, layer, grade, (&engine.0, &engine.1), p);
                (engine, control)
            })
            .collect();
        if narrow {
            let cells = cells.into_iter().map(|((code, name), control)| {
                let name = if missing(code) {
                    format!("{name} · {}", i.t("set-cli-missing"))
                } else {
                    name.clone()
                };
                line(k, name, None, Some(control))
            });
            let words = line(k, name, hint, None);
            let col = col()
                .key(format!("set-profiles-{grade}"))
                .w_full()
                .gap(SP_2);
            lines.push(col.child(words).children(cells));
        } else {
            let cells = cells
                .into_iter()
                .map(|(_, control)| row().w(PROFILE_CELL_W).min_w(0.0).child(control));
            let cells = row().gap(SP_3).children(cells);
            lines.push(line(k, name, hint, Some(cells)));
        }
    }
    // One that runs the same on all four says so: picking a profile changes nothing there.
    for (code, name) in &all {
        let of = |grade: &str| p.profiles.get(grade).and_then(|all| all.get(code));
        if GRADES.iter().all(|(g, _)| of(g) == of(GRADES[0].0)) {
            let said = i.ta("set-grades-same", &[("engine", name.clone().into())]);
            lines.push(faint(k, said).key(format!("set-same-{code}")));
        }
    }
    let hint = Some(i.t("set-grades-hint"));
    group(k, "set-grades", i.t("set-grades"), hint, lines)
}

/// Who comes first for each profile while the engine is automatic, and who takes over near the end of that plan.
fn automatic(s: &State, k: &Kit, layer: &mut Vec<El>, p: &Preferences) -> El {
    let i = &s.i18n;
    let all = engines(s);
    let mut lines = Vec::new();
    for (grade, _) in GRADES {
        let chose = |role: String| p.roles.get(&role).and_then(|r| r.agent.clone());
        let first = chose(grade.to_string()).unwrap_or_else(|| p.default_agent.clone());
        let claude = first == "claude";
        let spare = chose(spare_of(grade));
        let spare = spare.unwrap_or_else(|| if claude { AUTO } else { "claude" }.to_string());
        let mut spares: Vec<Option_> = all.iter().filter(|e| e.0 != first).cloned().collect();
        if claude {
            spares.insert(0, (AUTO.to_string(), i.t("grade-spare-none")));
        }
        let name = i.t(&format!("grade-{grade}"));
        let to = move |spare: bool| {
            move |v: String| {
                set(Preference::ProfileEngine {
                    grade: grade.into(),
                    spare,
                    engine: some(v),
                })
            }
        };
        let first_title = format!("{name} · {}", i.t("pick-engine"));
        let spare_title = format!("{name} · {}", i.t("grade-spare"));
        let key = format!("set-first-{grade}");
        let first = menu(
            s,
            k,
            layer,
            &key,
            &first_title,
            &first,
            all.clone(),
            to(false),
        );
        let key = format!("set-spare-{grade}");
        let spare = menu(s, k, layer, &key, &spare_title, &spare, spares, to(true));
        let between = i.ta("grade-spare-between", &[("n", NEARLY.into())]);
        let between = text(between).font(k.ty.small).color(k.c.text_muted).wrap();
        // On a phone one under the other: a row that wraps would go out of its line.
        let both = if width(k) == Width::Compact {
            col().w_full().min_w(0.0)
        } else {
            row().flex_wrap().items_center()
        };
        let both = both
            .gap(SP_2)
            .child(first)
            .child(between.shrink())
            .child(spare);
        lines.push(line(k, name, None, Some(both)));
    }
    let hint = Some(i.t("set-auto-hint"));
    group(k, "set-auto", i.t("set-auto"), hint, lines)
}

/// Who works where a project says nothing: the same lines the team of a project has.
fn roles(s: &State, k: &Kit, layer: &mut Vec<El>, p: &Preferences) -> El {
    let i = &s.i18n;
    let saved = |role: &str| p.roles.get(role).and_then(|r| r.agent.clone());
    let default = choice(
        s,
        k,
        layer,
        "set-default-engine",
        (
            i.t("set-default-engine"),
            Some(i.t("set-default-engine-hint")),
        ),
        &p.default_agent,
        engines(s),
        |v| set(Preference::DefaultAgent(v)),
    );
    let next = p.next.get("orchestrator").cloned();
    let orchestrator = who::Role {
        key: "set-orch-agent".into(),
        mark: &icons::TREE_STRUCTURE,
        title: i.t("orchestrator"),
        does: i.t("team-about-orchestrator"),
        engines: engines(s),
        engine: saved("orchestrator"),
        profile: who::Profile::Pick(next.as_ref().and_then(|n| n.grade.clone())),
        next,
    };
    let orchestrator = who::role(
        s,
        k,
        orchestrator,
        |s: &mut State, tx: &mut Tx, agent: Option<String>| {
            let role = "orchestrator".into();
            let preference = Preference::RoleAgent { role, agent };
            go(s, tx.clock(), set(preference));
        },
        |s: &mut State, tx: &mut Tx, grade: String| {
            let role = "orchestrator".into();
            let grade = Some(grade);
            go(s, tx.clock(), set(Preference::RoleGrade { role, grade }));
        },
    );
    let worker = who::Role {
        key: "set-worker-agent".into(),
        mark: &icons::LIGHTNING,
        title: i.t("orch-workers"),
        does: i.t("team-about-worker"),
        engines: engines(s),
        engine: saved("worker"),
        profile: who::Profile::Effort,
        next: p.next.get("worker").cloned(),
    };
    let worker = who::role(
        s,
        k,
        worker,
        |s: &mut State, tx: &mut Tx, agent: Option<String>| {
            let role = "worker".into();
            let preference = Preference::RoleAgent { role, agent };
            go(s, tx.clock(), set(preference));
        },
        |_, _, _| {},
    );
    let mut lines = vec![default, orchestrator, worker];
    if let Some(model) = p.dropped_model.as_deref() {
        let said = i.ta("pick-dropped", &[("model", model_label(model).into())]);
        let seen = Command::SetPreference {
            preference: Preference::ExecutorModelSeen { project: None },
        };
        let ok = sends(s, k, "set-dropped-ok", i.t("pick-dropped-ok"), seen);
        let col = col().key("set-dropped-model").w_full().gap(SP_2);
        lines.push(col.child(faint(k, said)).child(row().child(ok)));
    }
    let hint = Some(i.t("ui-team-hint"));
    group(k, "set-roles", i.t("ui-team-roles"), hint, lines)
}

fn limit(s: &State, k: &Kit, layer: &mut Vec<El>, p: &Preferences) -> El {
    let i = &s.i18n;
    let line = choice(
        s,
        k,
        layer,
        "set-limit-mode",
        (i.t("set-limit-mode"), Some(i.t("set-limit-hint"))),
        &p.limit_mode,
        named_by(s, "set-limit", &["sleep", "migrate"]),
        |v| set(Preference::LimitMode(v)),
    );
    group(k, "set-limit", i.t("set-limit-title"), None, vec![line])
}

const COMMIT: &str = "sign/commit";
const PR: &str = "sign/pr";

fn signature(s: &State, k: &Kit, layer: &mut Vec<El>, p: &Preferences, of: &Accounts) -> El {
    let i = &s.i18n;
    let modes = named_by(s, "set-sign", &["none", "agent", "custom"]);
    let mut lines = vec![choice(
        s,
        k,
        layer,
        "set-sign-mode",
        (i.t("set-sign-mode"), None),
        &p.signature,
        modes.clone(),
        |v| {
            set(Preference::Signature {
                project: None,
                mode: Some(v),
            })
        },
    )];
    lines.push(own(
        s,
        k,
        COMMIT,
        "set-sign-commit",
        &p.signature_commit,
        Preference::SignatureCommit,
    ));
    lines.push(own(s, k, PR, "set-sign-pr", &p.signature_pr, |v| {
        Preference::SignaturePr(v)
    }));
    if of.engines.iter().any(|e| !e.signs) {
        lines.push(faint(k, i.t("set-sign-limit")));
    }
    for (project, name) in projects(s) {
        let follow = (AUTO.to_string(), i.t("set-sign-follow"));
        let all = std::iter::once(follow).chain(modes.clone()).collect();
        let title = i.ta("set-sign-project", &[("project", name.into())]);
        let now = p.project_signatures.get(&project);
        lines.push(choice(
            s,
            k,
            layer,
            &format!("set-of-sign-{project}"),
            (title, None),
            now.map_or(AUTO, String::as_str),
            all,
            |v| {
                set(Preference::Signature {
                    project: Some(project.clone()),
                    mode: some(v),
                })
            },
        ));
    }
    let hint = Some(i.t("set-sign-hint"));
    group(k, "set-sign", i.t("set-sign-title"), hint, lines)
}

/// A text of the person's own, with its button from the first change on.
fn own(
    s: &State,
    k: &Kit,
    name: &'static str,
    id: &str,
    saved: &str,
    to: fn(String) -> Preference,
) -> El {
    let i = &s.i18n;
    let had = saved.to_string();
    let keep = s.settings.typed(name, saved).map(|_| {
        let words = i.t("set-permissions-save");
        ends([press(
            s,
            k,
            &format!("set-save-{name}"),
            words,
            false,
            move |s, tx| {
                let preference = to(s.settings.now(name, &had));
                let command = Command::SetPreference { preference };
                save(s, tx.clock(), name, command);
            },
        )])
    });
    col()
        .w_full()
        .gap(SP_2)
        .child(input(s, k, name, &i.t(id), saved, |t| t))
        .child(faint(k, i.t(&format!("{id}-hint"))))
        .children(keep)
}

fn installed(s: &State, k: &Kit, of: &Accounts) -> El {
    let i = &s.i18n;
    let lines = of.engines.iter().map(|e| engine(s, k, e)).collect();
    let hint = Some(i.t("set-agents-hint"));
    group(k, "set-cli", i.t("set-cli-status"), hint, lines)
}

fn engine(s: &State, k: &Kit, e: &EngineAccounts) -> El {
    let i = &s.i18n;
    let badge = match &e.path {
        Some(_) => tag(k, &i.t("set-cli-found"), Tone::Success),
        None => tag(k, &i.t("set-cli-missing"), Tone::Warning),
    };
    let head = line(k, e.name.clone(), e.path.clone(), Some(badge));
    let who = |signed: &Option<String>| match signed {
        Some(who) => who.clone(),
        None => i.t("set-account-none"),
    };
    let found = e.path.is_some();
    let own = line(k, i.t("set-account-default"), Some(who(&e.signed_in)), None);
    let others = e.accounts.iter().map(|a| {
        let id = a.id.clone();
        let sign_in = Command::EditAccounts {
            edit: AccountEdit::SignIn { id: id.clone() },
        };
        let remove = Command::EditAccounts {
            edit: AccountEdit::Remove { id: id.clone() },
        };
        let sign_in = a.signed_in.is_none().then(|| {
            let words = i.t("set-account-signin");
            sends(s, k, &format!("set-signin-{id}"), words, sign_in)
        });
        let words = i.t("set-account-remove");
        let remove = doubts(s, k, &format!("set-signout-{id}"), words, remove);
        let both = ends(sign_in.into_iter().chain([remove]));
        line(k, a.label.clone(), Some(who(&a.signed_in)), Some(both))
    });
    let others: Vec<El> = others.collect();
    let add = (found && e.many).then(|| {
        let edit = AccountEdit::Add {
            agent: e.agent.clone(),
            label: None,
        };
        let key = format!("set-account-add-{}", e.agent);
        let words = i.t("set-account-add");
        ends([sends(s, k, &key, words, Command::EditAccounts { edit })])
    });
    let signs = (!found).then(|| warns(k, i.t("set-cli-install")));
    let run = e.install.clone().or_else(|| e.sign_in.clone());
    let run = run.map(|run| row().w_full().child(command(k, run)));
    col()
        .w_full()
        .gap(SP_3)
        .child(head)
        .children(signs)
        .children(found.then_some(own))
        .children(run)
        .children(others)
        .children(add)
}
