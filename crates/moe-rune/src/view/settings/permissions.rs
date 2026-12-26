//! The rules that answer an agent's permission requests without asking.

use moe_core::permrules::{PermRule, Verdict};
use moe_kit::button::danger;
use moe_kit::containers::empty;
use moe_kit::controls::{Tone, tag};
use moe_kit::icons;
use moe_kit::settings::{ends, group, line};
use moe_proto::Command;
use rune::El;
use rune_kit::Kit;

use super::{
    Ask, Sheet, State, To, choice, faint, input, press, projects, save, scope, shown, stale,
};
use super::{looks, main_press, write};

/// The scope of a rule that is of every project.
const ALL: &str = "";

pub(super) fn page(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let rules = match shown(s, k, &s.model.set.prefs, Ask::Preferences) {
        Ok(p) => &p.permissions,
        Err(until) => return until,
    };
    let mut out: Vec<El> = stale(s, k, &s.model.set.prefs, Ask::Preferences)
        .into_iter()
        .collect();
    out.push(faint(k, i.t("set-permissions-hint")).key("set-permissions-hint"));
    if rules.is_empty() {
        let words = i.t("set-permissions-empty");
        out.push(empty(
            k,
            "set-permissions-empty",
            &icons::SHIELD,
            words,
            None,
        ));
    }
    // The ones of every project, and then each project's in the order they were made.
    let mut scopes: Vec<Option<&str>> = vec![None];
    for r in rules {
        if !scopes.contains(&r.project.as_deref()) {
            scopes.push(r.project.as_deref());
        }
    }
    for (n, of) in scopes.into_iter().enumerate() {
        let these = rules.iter().enumerate();
        let these = these.filter(|(_, r)| r.project.as_deref() == of);
        let lines: Vec<El> = these.map(|(at, r)| rule(s, k, at, r)).collect();
        if !lines.is_empty() {
            let key = format!("set-permissions-{n}");
            out.push(group(k, &key, scope(s, of), None, lines));
        }
    }
    out
}

/// The start of the names of the fields of the rule at this place.
fn start(at: usize) -> String {
    format!("rule-{at}/")
}

fn code(v: Verdict) -> &'static str {
    match v {
        Verdict::Allow => "allow",
        Verdict::Deny => "deny",
    }
}

fn rule(s: &State, k: &Kit, at: usize, r: &PermRule) -> El {
    let i = &s.i18n;
    let of = start(at);
    let words = i.t(&format!("set-permissions-{}", code(r.verdict)));
    let tone = match r.verdict {
        Verdict::Allow => Tone::Success,
        Verdict::Deny => Tone::Danger,
    };
    let change = press(
        s,
        k,
        &format!("set-edit-rule-{at}"),
        i.t("set-permissions-edit"),
        false,
        move |s, _| s.settings.open = Some(of.clone()),
    );
    let remove = Command::EditPermissions {
        remove: Some(r.clone()),
        add: None,
    };
    // It asks nothing, so its tone says what it does.
    let off = s.model.is_sending(&remove);
    let name = i.t("set-permissions-remove");
    let remove = looks(s, name, off, move |s, tx| {
        write(s, tx.clock(), remove.clone());
    });
    let remove = danger(k, &format!("set-drop-rule-{at}"), remove);
    let all = ends([tag(k, &words, tone), change, remove]);
    line(k, r.label(), None, Some(all))
}

/// The rule that is being changed.
pub(super) fn sheet(s: &State, k: &Kit, layer: &mut Vec<El>) -> Option<Sheet> {
    let open = s.settings.open.as_ref()?;
    let mut rules = s.model.set.prefs.shown()?.permissions.iter().enumerate();
    let (at, r) = rules.find(|(at, _)| start(*at) == *open)?;
    Some(edit(s, k, layer, at, r))
}

fn edit(s: &State, k: &Kit, layer: &mut Vec<El>, at: usize, r: &PermRule) -> Sheet {
    let i = &s.i18n;
    let of = start(at);
    let name = |field: &str| format!("{of}{field}");
    let pattern = r.pattern.clone().unwrap_or_default();
    let project = r.project.clone().unwrap_or_default();
    let now = |field: &str, had: &str| s.settings.now(&name(field), had);
    let (verdict, to) = (now("verdict", code(r.verdict)), now("project", &project));
    let new = PermRule {
        verdict: if verdict == code(Verdict::Deny) {
            Verdict::Deny
        } else {
            Verdict::Allow
        },
        tool: now("tool", &r.tool),
        pattern: Some(now("pattern", &pattern)),
        project: Some(to.clone()).filter(|p| p != ALL),
    }
    .cleaned();
    let mut scopes = vec![(ALL.to_string(), i.t("set-permissions-global"))];
    scopes.extend(projects(s));
    // The project of a rule may have left the list.
    if !scopes.iter().any(|(p, _)| *p == project) {
        scopes.push((project.clone(), scope(s, Some(&project))));
    }
    let verdicts = super::named_by(s, "set-permissions", &["allow", "deny"]);
    let verdict = choice(
        s,
        k,
        layer,
        &format!("set-of-{}", name("verdict")),
        (i.t("set-permissions-answer"), None),
        &verdict,
        verdicts,
        |v| To::Put(name("verdict"), v),
    );
    let scoped = choice(
        s,
        k,
        layer,
        &format!("set-of-{}", name("project")),
        (i.t("set-permissions-scope"), None),
        &to,
        scopes,
        |v| To::Put(name("project"), v),
    );
    let (old, leaving) = (r.clone(), of.clone());
    let saving = of.clone();
    let off = new.is_none() || new.as_ref() == Some(r);
    let keep = main_press(
        s,
        k,
        &format!("set-save-rule-{at}"),
        i.t("set-permissions-save"),
        off,
        move |s, tx| {
            let command = Command::EditPermissions {
                remove: Some(old.clone()),
                add: new.clone(),
            };
            save(s, tx.clock(), &saving, command);
        },
    );
    let leave = press(
        s,
        k,
        &format!("set-leave-rule-{at}"),
        i.t("set-permissions-cancel"),
        false,
        move |s, _| s.settings.give_up(&leaving),
    );
    let tool = i.t("set-permissions-tool");
    let glob = i.t("set-permissions-pattern");
    let lines = vec![
        verdict,
        input(s, k, &name("tool"), &tool, &r.tool, |t| t),
        input(s, k, &name("pattern"), &glob, &pattern, |t| t),
        scoped,
    ];
    Sheet {
        title: r.label(),
        back: format!("set-edit-rule-{at}"),
        lines,
        ends: ends([leave, keep]),
        start: of,
    }
}
