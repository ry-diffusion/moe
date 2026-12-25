//! What the agent did and used in a conversation (`moe-ui`, `inspector.rs`): where it runs, how full its window is, its connectors, what it changed and
//! made, and its subagents.

use moe_core::ToolStatus;
use moe_core::tiles::Pane;
use moe_kit::button::small;
use moe_kit::composer::use_parts;
use moe_kit::diff as look;
use moe_kit::talk::{Going, going, sub_step};
use moe_kit::{IC_SM, icons};
use moe_proto::{IndexedTool, SessionDigest};
use rune::{El, Icon, Tx, col};
use rune_kit::Kit;

use super::lacks;
use super::tasks::{below, kid};
use crate::acts;
use crate::app::State;
use crate::model::Read;
use crate::panel;
use crate::panes::Ask;
use crate::tree::folder;
use crate::view::chin::usage;
use crate::view::talk::artifact_icon;

/// How many subagents show before the rest is asked for, and how many of the files.
const SUBS: usize = 5;
const FILES: usize = 12;

pub(super) fn body(s: &State, k: &Kit, key: &str) -> El {
    let i = &s.i18n;
    let mut all = vec![environment(s, k, key)];
    if let Some(c) = s.model.offers().and_then(|of| of.context.clone()) {
        all.push(look::rule(k));
        all.extend(use_parts(k, usage(s, &c)));
    }
    all.extend(changed(s, k));
    all.push(look::rule(k));
    let read = Read::Panel(Ask::Digest(key.to_string()));
    let fetch = &s.model.panes.digest;
    all.extend(lacks(
        s,
        k,
        fetch,
        ("activity-failed", "activity-wait"),
        read,
    ));
    if let Some(d) = fetch.shown() {
        all.extend(connectors(s, k, d));
        all.extend(artifacts(s, k, d));
        all.extend(files(s, k, d));
    }
    let none = SessionDigest {
        total: 0,
        agent_tools: vec![],
        review_files: vec![],
        connectors: vec![],
        artifacts: vec![],
    };
    all.extend(subagents(s, k, key, fetch.shown().unwrap_or(&none)));
    let said = look::part(k, i.t("env"), vec![]);
    look::body(
        format!("activity-{key}"),
        std::iter::once(said).chain(all).collect(),
    )
}

fn environment(s: &State, k: &Kit, key: &str) -> El {
    let i = &s.i18n;
    let here = s.model.local;
    let machine = if here {
        look::fact(k, &icons::LAPTOP, i.t("this-computer"))
    } else {
        let name = s.connections[s.model.connection].name.clone();
        look::fact(k, &icons::GLOBE_SIMPLE, name)
    };
    let info = s.model.session(key);
    let cwd = info.map(|info| {
        let up = info.cwd.rsplit_once('/').map_or("", |(up, _)| up);
        let said = format!("{} · {up}", folder(&info.cwd));
        look::fact(k, &icons::FOLDER_SIMPLE, said)
    });
    let branch = s.model.offers().and_then(|of| of.branch.clone());
    let branch = branch.map(|b| look::fact(k, &icons::GIT_BRANCH, b));
    col().w_full().child(machine).children(cwd).children(branch)
}

/// What the folder has that is not committed, and the pane that commits it.
fn changed(s: &State, k: &Kit) -> Vec<El> {
    let i = &s.i18n;
    let Some(c) = s.model.panes.changes.shown() else {
        return Vec::new();
    };
    let sum = |of: fn(&moe_proto::ChangedFile) -> u64| c.files.iter().map(of).sum();
    let counts = look::counts(k, sum(|f| f.added), sum(|f| f.removed));
    let n = look::hint_end(k, i.ta("files-n", &[("n", c.files.len().into())]));
    let title = look::part(k, i.t("changes"), vec![counts, n]);
    let open = (!c.files.is_empty()).then(|| {
        let b = small(k, "activity-commit", i.t("commit-changes"), |b| {
            b.on_press(|s: &mut State| panel::show(s, Pane::Changes))
        });
        look::line_of(vec![b])
    });
    [look::rule(k), title].into_iter().chain(open).collect()
}

fn connectors(s: &State, k: &Kit, d: &SessionDigest) -> Vec<El> {
    let i = &s.i18n;
    let bad = |m: &&moe_core::McpServer| matches!(m.status.as_str(), "failed" | "needs-auth");
    let (n, wrong) = (d.connectors.len(), d.connectors.iter().filter(bad).count());
    let count = if wrong > 0 {
        i.ta("connectors-attention", &[("n", wrong.into())])
    } else {
        i.ta("connectors-n", &[("n", n.into())])
    };
    let count = (n > 0).then(|| look::hint_end(k, count));
    let mut all = vec![look::part(
        k,
        i.t("connectors"),
        count.into_iter().collect(),
    )];
    if n == 0 {
        all.push(look::hint(k, i.t("connectors-none"), false));
    }
    all.extend(d.connectors.iter().map(|m| {
        // "plugin:linear:linear" is "linear" for people.
        let name = m.name.rsplit(':').next().unwrap_or(&m.name).to_string();
        let (is, said) = match m.status.as_str() {
            "connected" => (Going::Done, None),
            "needs-auth" => (Going::Failed, Some("mcp-needs-auth")),
            "failed" => (Going::Failed, Some("mcp-failed")),
            "disabled" => (Going::Stopped, Some("mcp-disabled")),
            _ => (Going::Queued, Some("mcp-pending")),
        };
        let line = sub_step(k, is, name, said.map(|said| i.t(said)));
        match &m.error {
            Some(why) => line.help(why.clone()),
            None => line,
        }
    }));
    all
}

/// The last version of each; a press goes to it in the conversation, where it opens.
fn artifacts(s: &State, k: &Kit, d: &SessionDigest) -> Vec<El> {
    if d.artifacts.is_empty() {
        return Vec::new();
    }
    let n = d.artifacts.len().into();
    let title = look::part(k, s.i18n.ta("artifacts-n", &[("n", n)]), vec![]);
    let one = |a: &moe_proto::ArtifactAt| {
        let at = a.index;
        let icon = drawn(k, artifact_icon(&a.kind));
        let row = look::file(
            k,
            &format!("made-{at}"),
            a.title.clone(),
            false,
            Some(icon),
            col(),
        );
        row.on_press(move |s: &mut State, tx: &mut Tx| acts::go_to(s, tx, at))
    };
    let rows = d.artifacts.iter().map(one);
    [look::rule(k), title].into_iter().chain(rows).collect()
}

fn drawn(k: &Kit, i: &'static Icon) -> El {
    rune::icon(i, IC_SM).color(k.c.icon_muted).a11y_hidden()
}

/// What the agent changed since the conversation began, committed or not.
fn files(s: &State, k: &Kit, d: &SessionDigest) -> Vec<El> {
    let i = &s.i18n;
    let all = &d.review_files;
    if all.is_empty() {
        return Vec::new();
    }
    let wide = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
    let sum = |of: fn(&moe_proto::ReviewFile) -> usize| wide(all.iter().map(of).sum());
    let counts = look::counts(k, sum(|f| f.added), sum(|f| f.removed));
    let title = look::part(k, i.t("review"), vec![counts]);
    let rows = all.iter().take(FILES).map(|f| {
        let counts = look::counts(k, wide(f.added), wide(f.removed));
        look::said(k, f.path.clone(), counts)
    });
    let more = all.len().saturating_sub(FILES);
    let more = (more > 0).then(|| look::hint(k, i.ta("files-more", &[("n", more.into())]), false));
    let head = [look::rule(k), title].into_iter();
    head.chain(rows).chain(more).collect()
}

/// The sessions this one started and the agents of its own agent, the ones at work first.
fn subagents(s: &State, k: &Kit, key: &str, d: &SessionDigest) -> Vec<El> {
    let i = &s.i18n;
    let works = s.model.running();
    let live = |t: &IndexedTool| works && t.tool.status.is_live();
    let kids = below(s, key);
    let mut all: Vec<(bool, El)> = kids
        .into_iter()
        .map(|info| (crate::tree::running(info), kid(s, k, info)))
        .collect();
    let own = d.agent_tools.iter().rev();
    all.extend(own.map(|t| (live(t), agent(s, k, t, live(t)))));
    all.sort_by_key(|(live, _)| !live);
    let n = all.len();
    if n == 0 {
        return Vec::new();
    }
    let open = s.tasks.all_subs;
    let ends = (n > SUBS).then(|| {
        let said = if open {
            i.t("subagents-less")
        } else {
            i.ta("subagents-more", &[("n", (n - SUBS).into())])
        };
        small(k, "subs-more", said, |b| {
            b.variant(rune_kit::ButtonVariant::GhostMuted)
                .on_press(|s: &mut State| s.tasks.all_subs = !s.tasks.all_subs)
        })
    });
    let title = look::part(k, i.ta("subagents", &[("n", n.into())]), vec![]);
    let shown = if open { n } else { SUBS };
    let rows = all.into_iter().take(shown).map(|(_, row)| row);
    let ends = ends.map(|b| look::line_of(vec![b]));
    let head = [look::rule(k), title].into_iter();
    head.chain(rows).chain(ends).collect()
}

/// One of its agents; a press shows its steps.
fn agent(s: &State, k: &Kit, t: &IndexedTool, live: bool) -> El {
    let (tool, at) = (&t.tool, t.index);
    let is = match tool.status {
        _ if live => Going::Running,
        ToolStatus::Failed => Going::Failed,
        _ => Going::Done,
    };
    let steps = tool.subagent_steps.len();
    let more = match &tool.activity {
        Some((label, n)) if live => Some(format!("{label} · {n}")),
        _ => (steps > 0).then(|| steps.to_string()),
    };
    let name = tool.title.trim_start_matches("Agent: ").to_string();
    let end = more.map_or_else(col, |m| look::hint_end(k, m));
    let open = s.tasks.sub.as_ref() == Some(&tool.id) && steps > 0;
    let row = look::file(
        k,
        &format!("sub-{at}"),
        name,
        open,
        Some(going(k, is, IC_SM)),
        end,
    );
    let id = tool.id.clone();
    // With no steps of its own to show it is found in the conversation.
    let row = row.on_press(move |s: &mut State, tx: &mut Tx| {
        if steps == 0 {
            acts::go_to(s, tx, at);
        } else {
            s.tasks.sub = (!open).then(|| id.clone());
        }
    });
    let inside = open.then(|| {
        let steps = tool.subagent_steps.iter().map(|st| {
            let is = match (st.done, st.failed) {
                (false, _) => Going::Running,
                (true, true) => Going::Failed,
                (true, false) => Going::Done,
            };
            sub_step(k, is, st.name.clone(), st.detail.clone())
        });
        look::under(col().children(steps))
    });
    col().w_full().child(row).children(inside)
}
