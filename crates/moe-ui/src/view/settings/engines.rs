//! The engine and the model of each role, what happens at the limit of a plan, how commits are signed, and the accounts of each engine.

use moe_core::grade::{GRADES, NEARLY, spare_of};
use moe_kit::controls::{Tone, tag};
use moe_kit::settings::{command, ends, group, line};
use moe_kit::{SP_2, SP_3};
use moe_proto::{
    AccountEdit, Accounts, Command, EngineAccounts, Preference, Preferences, TeamPick,
};
use rune::{El, col, row};
use rune_kit::Kit;

use super::{
    Ask, Option_, State, To, choice, doubts, engines, faint, input, named_by, press, projects,
    save, sends, shown, stale, warns,
};

/// The value of a choice that leaves it to Moe.
const AUTO: &str = "";

pub(super) fn page(s: &State, k: &Kit, layer: &mut Vec<El>) -> Vec<El> {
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
        grades(s, k, layer, &p),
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
    of.map(|m| (m.id.clone(), m.name.clone())).collect()
}

/// `all`, after the choice called `name` that leaves it to Moe.
fn with(s: &State, name: &str, all: Vec<Option_>) -> Vec<Option_> {
    let first = (AUTO.to_string(), s.i18n.t(name));
    std::iter::once(first).chain(all).collect()
}

fn agent(role: &'static str) -> impl Fn(String) -> To {
    move |v| {
        set(Preference::RoleAgent {
            role: role.into(),
            agent: some(v),
        })
    }
}

fn model(role: &'static str) -> impl Fn(String) -> To {
    move |v| {
        set(Preference::RoleModel {
            role: role.into(),
            model: some(v),
        })
    }
}

/// Every engine with every model of it, as one choice: `codex/gpt-5`, and `codex/` for the model that is its own.
fn engine_models(s: &State) -> Vec<Option_> {
    let own = s.i18n.t("grade-model-auto");
    let mut all = Vec::new();
    for (engine, name) in engines(s) {
        all.push((format!("{engine}/"), format!("{name} · {own}")));
        // The placeholder of an engine that did not say its models yet is its own.
        let known = models(s, &engine).into_iter().filter(|m| m.0 != "default");
        all.extend(
            known.map(|(id, model)| (format!("{engine}/{id}"), format!("{name} · {model}"))),
        );
    }
    all
}

/// What is behind each grade an agent asks for, and what takes over near the end of that plan.
fn grades(s: &State, k: &Kit, layer: &mut Vec<El>, p: &Preferences) -> El {
    let i = &s.i18n;
    let mut lines = Vec::new();
    for (grade, _) in GRADES {
        let is = |role: &str| p.roles.get(role).cloned().unwrap_or_default();
        let code = |pick: &TeamPick| {
            let engine = pick.agent.as_ref()?;
            Some(format!(
                "{engine}/{}",
                pick.model.as_deref().unwrap_or_default()
            ))
        };
        let to = move |spare: bool| {
            move |v: String| {
                let chose = v.split_once('/');
                set(Preference::Grade {
                    grade: grade.into(),
                    spare,
                    agent: chose.map(|(engine, _)| engine.into()),
                    model: chose.and_then(|(_, model)| some(model.into())),
                })
            }
        };
        let name = i.t(&format!("grade-{grade}"));
        let first = code(&is(grade));
        lines.push(choice(
            s,
            k,
            layer,
            &format!("set-grade-{grade}"),
            (name.clone(), Some(i.t(&format!("grade-{grade}-hint")))),
            first.as_deref().unwrap_or(AUTO),
            with(s, "grade-auto", engine_models(s)),
            to(false),
        ));
        // With nothing chosen the grade is of whoever asks, and has no spare.
        if let Some(first) = first {
            let alone = first.starts_with("claude/");
            let auto = if alone {
                "grade-spare-none"
            } else {
                "grade-spare-auto"
            };
            let share = [("n", ((NEARLY * 100.) as u32).into())];
            lines.push(choice(
                s,
                k,
                layer,
                &format!("set-spare-{grade}"),
                (
                    format!("{name} · {}", i.t("grade-spare")),
                    Some(i.ta("grade-spare-hint", &share)),
                ),
                code(&is(&spare_of(grade))).as_deref().unwrap_or(AUTO),
                with(s, auto, engine_models(s)),
                to(true),
            ));
        }
    }
    let hint = Some(i.t("set-grades-hint"));
    group(k, "set-grades", i.t("set-grades"), hint, lines)
}

fn roles(s: &State, k: &Kit, layer: &mut Vec<El>, p: &Preferences) -> El {
    let i = &s.i18n;
    let pick = |role: &str| p.roles.get(role).cloned().unwrap_or_default();
    let (orchestrator, worker) = (pick("orchestrator"), pick("worker"));
    let main = orchestrator.agent.clone();
    let main = main.unwrap_or_else(|| p.default_agent.clone());
    let with = |name: &str, all: Vec<Option_>| with(s, name, all);
    let of_model = |id: &str| (format!("{} · {}", i.t(id), i.t("pick-model")), None);
    let now = |v: &Option<String>| v.clone().unwrap_or_default();
    let mut lines = vec![
        choice(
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
        ),
        choice(
            s,
            k,
            layer,
            "set-orch-agent",
            (i.t("orch-agent"), None),
            &now(&orchestrator.agent),
            with("model-default", engines(s)),
            agent("orchestrator"),
        ),
        choice(
            s,
            k,
            layer,
            "set-orch-model",
            of_model("orch-agent"),
            &now(&orchestrator.model),
            with("model-default", models(s, &main)),
            model("orchestrator"),
        ),
        choice(
            s,
            k,
            layer,
            "set-worker-agent",
            (i.t("orch-workers"), None),
            &now(&worker.agent),
            with("orch-workers-auto", engines(s)),
            agent("worker"),
        ),
    ];
    // Without an engine of its own a worker has the model of nobody.
    if let Some(engine) = &worker.agent {
        let all = models(s, engine);
        // What the orchestrator picks is of its own engine.
        let all = if *engine == main || worker.model.is_none() {
            with("model-default", all)
        } else {
            all
        };
        lines.push(choice(
            s,
            k,
            layer,
            "set-worker-model",
            of_model("orch-workers"),
            &now(&worker.model),
            all,
            model("worker"),
        ));
    }
    let hint = Some(i.t("set-role-engines-hint"));
    group(k, "set-roles", i.t("set-role-engines"), hint, lines)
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
