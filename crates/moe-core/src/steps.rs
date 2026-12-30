//! What the conversation says of a tool call and of a group of them (moved from `moe-ui` by MOE-1102, so the two interfaces cannot say
//! different things). Only words: each interface draws them its own way.

use moe_i18n::I18n;

use crate::{Diff, Tool, ToolStatus, one_line};

/// A tool's one-line text; an MCP call reads like Claude's: "Used backboard: list tasks".
fn tool_text(i: &I18n, t: &Tool, base: &str) -> String {
    let title = if t.command.is_some() { crate::text::display_command(&t.title) } else { t.title.clone() };
    let title = one_line(&title.replace(base, ""));
    if t.server.is_none() {
        return title;
    }
    let key = match t.status {
        ToolStatus::Done => "mcp-used",
        ToolStatus::Failed => "mcp-use-failed",
        ToolStatus::Pending | ToolStatus::Running => "mcp-using",
    };
    i.ta(key, &[("label", title.into())])
}

/// The verb a step wears, as the base of its i18n keys (None: the row is one text). Only kinds the engine already reports in
/// `Tool.kind`: a page fetch is "fetch" and a web search is "fetch" too, told apart by its title ("Search q"; card #675).
pub fn verb_key(t: &Tool) -> Option<&'static str> {
    match t.kind.as_str() {
        _ if t.server.is_some() => None,
        _ if t.title.starts_with("Agent: ") => Some("verb-agent"),
        "execute" => Some("verb-ran"),
        "read" => Some("verb-read"),
        "edit" => Some("verb-edited"),
        "search" => Some("verb-searched"),
        "fetch" if t.title.starts_with("Search ") => Some("verb-websearched"),
        "fetch" => Some("verb-fetched"),
        _ => None,
    }
}

/// What a step is for, in the words the agent gave it: the description of a command, a script or a subagent. `None` when all there is to say of
/// it is what it ran.
pub fn purpose(t: &Tool) -> Option<&str> {
    let ran = t.kind == "execute" && t.server.is_none();
    let said = t.title.strip_prefix("Agent: ").or_else(|| ran.then_some(t.title.as_str()))?;
    let said = said.lines().map(str::trim).find(|l| !l.is_empty())?;
    let itself = t.command.as_deref().is_some_and(|c| c.trim_start().starts_with(said));
    (!itself && said != "Script").then_some(said)
}

/// The i18n key of a verb in a state: "doing" while it runs, "did" when done, "failed to" when it failed.
pub fn verb_id(verb: &str, status: ToolStatus) -> String {
    match status {
        ToolStatus::Failed => format!("{verb}-failed"),
        ToolStatus::Pending | ToolStatus::Running => format!("{verb}-live"),
        ToolStatus::Done => verb.to_string(),
    }
}

/// The caption for a settled group of steps: "Ran 3 commands, read 2 files, used a tool", at most
/// 3 kinds (or 2 and "and 4 more steps"), the failures as one tail: "Ran 3 commands, read 2 files, 1 failed".
pub fn steps_summary(i: &I18n, tools: &[&Tool]) -> String {
    use crate::StepWork as W;
    let (parts, more) = crate::step_counts(tools);
    let mut words: Vec<String> = parts
        .iter()
        .map(|c| {
            let n = ("n", c.n.into());
            match &c.work {
                W::Commands => i.ta("sum-ran", &[n]),
                W::Reads => i.ta("sum-read", &[n]),
                W::Edits => i.ta("sum-edited", &[n]),
                W::Creates => i.ta("sum-created", &[n]),
                W::Searches => i.t("sum-searched"),
                W::Fetches => i.ta("sum-fetched", &[n]),
                W::Subagents => i.ta("sum-agents", &[n]),
                W::Server(s) => i.ta("sum-used", &[n, ("name", s.clone().into())]),
                W::Tools => i.ta("sum-other", &[n]),
            }
        })
        .collect();
    let failed = parts.iter().map(|c| c.failed).sum::<usize>() + more.as_ref().map_or(0, |m| m.failed);
    words.extend(more.map(|m| i.ta("sum-more", &[("n", m.n.into())])));
    if failed > 0 {
        words.push(i.ta("sum-failed", &[("n", failed.into())]));
    }
    let s = words.join(", ");
    let mut c = s.chars();
    c.next().map_or(s.clone(), |f| f.to_uppercase().chain(c).collect())
}

/// One piece of a settled group's caption: quiet words and, when the piece is about a single file, that file's name (drawn in the text
/// colour after the words).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SumPart {
    pub text: String,
    pub name: Option<String>,
}

/// The name of the only file a kind of work touched in a group (`None` when the kind has no file or more than one).
fn single_file(tools: &[&Tool], work: &crate::StepWork) -> Option<String> {
    use crate::StepWork as W;
    let t = tools.iter().find(|t| {
        let created = !t.diffs.is_empty() && t.diffs.iter().all(|d| d.old.is_none());
        t.server.is_none()
            && !t.title.starts_with("Agent: ")
            && match (work, t.kind.as_str()) {
                (W::Reads, "read") => true,
                (W::Creates, "edit") => created,
                (W::Edits, "edit") => !created,
                (W::Edits, "delete" | "move") => true,
                _ => false,
            }
    })?;
    match t.diffs.first() {
        Some(d) => d.path.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).map(str::to_string),
        None => file_name_of(&t.title),
    }
}

/// [`steps_summary`] in pieces (card #734): the same words and order, but a kind of file work that touched one file names it
/// ("ran a command, read h.png") instead of counting it ("read a file"). The failures stay the last piece.
pub fn steps_summary_parts(i: &I18n, tools: &[&Tool]) -> Vec<SumPart> {
    use crate::StepWork as W;
    let (parts, more) = crate::step_counts(tools);
    let mut out: Vec<SumPart> = parts
        .iter()
        .map(|c| {
            let n = ("n", c.n.into());
            let named = |key: &str| (c.n == 1).then(|| single_file(tools, &c.work)).flatten().map(|name| SumPart { text: i.t(key), name: Some(name) });
            let plain = |text: String| SumPart { text, name: None };
            match &c.work {
                W::Commands => plain(i.ta("sum-ran", &[n])),
                W::Reads => named("sum-read-named").unwrap_or_else(|| plain(i.ta("sum-read", &[n]))),
                W::Edits => named("sum-edited-named").unwrap_or_else(|| plain(i.ta("sum-edited", &[n]))),
                W::Creates => named("sum-created-named").unwrap_or_else(|| plain(i.ta("sum-created", &[n]))),
                W::Searches => plain(i.t("sum-searched")),
                W::Fetches => plain(i.ta("sum-fetched", &[n])),
                W::Subagents => plain(i.ta("sum-agents", &[n])),
                W::Server(s) => plain(i.ta("sum-used", &[n, ("name", s.clone().into())])),
                W::Tools => plain(i.ta("sum-other", &[n])),
            }
        })
        .collect();
    let failed = parts.iter().map(|c| c.failed).sum::<usize>() + more.as_ref().map_or(0, |m| m.failed);
    out.extend(more.map(|m| SumPart { text: i.ta("sum-more", &[("n", m.n.into())]), name: None }));
    if failed > 0 {
        out.push(SumPart { text: i.ta("sum-failed", &[("n", failed.into())]), name: None });
    }
    if let Some(first) = out.first_mut() {
        let mut c = first.text.chars();
        first.text = c.next().map_or_default(|f| f.to_uppercase().chain(c).collect());
    }
    out
}

/// The pictures the tools of a group brought (a picture that was read, a screenshot a tool took), in order.
pub fn group_images<'a>(tools: &[&'a Tool]) -> Vec<&'a crate::Img> {
    tools.iter().flat_map(|t| t.images.iter()).collect()
}

/// The file name a tool title ends with ("Read docs/a/h.png" → "h.png"; "Read a.rs (1-40)" → "a.rs"), or `None` when the title has no subject.
pub fn file_name_of(title: &str) -> Option<String> {
    let subject = title.split_once(' ').map(|(_, r)| r.trim())?;
    // A line range or a note after the path is not part of the name.
    let path = subject.split(" (").next().unwrap_or(subject).trim();
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// Lines of Input shown in the row before it is cut with "…".
pub const INPUT_LINES: usize = 3;

/// The extension of the file a Read/Edit/Write title names (its last word), if any.
fn path_ext(title: &str) -> Option<&str> {
    let (_, ext) = title.split_whitespace().last()?.rsplit_once('.')?;
    (!ext.is_empty() && ext.len() <= 6 && ext.chars().all(|c| c.is_ascii_alphanumeric())).then_some(ext)
}

fn looks_like_diff(text: &str) -> bool {
    let mut lines = text.lines().filter(|l| !l.trim().is_empty());
    text.lines().any(|l| l.starts_with("@@ ")) || (lines.clone().count() >= 2 && lines.any(|l| l.starts_with("+++ ") || l.starts_with("--- ")))
}

/// The fence language a tool's text is highlighted with ("" = plain). `input`: the Input box, not the Output.
pub fn lang_for(t: &Tool, text: &str, input: bool) -> String {
    let by_ext = || {
        path_ext(&t.title).map(|e| match e.to_ascii_lowercase().as_str() {
            "rs" => "rust".into(),
            "ts" => "typescript".into(),
            "py" => "python".into(),
            "zsh" => "bash".into(),
            "yml" => "yaml".into(),
            e => e.to_string(),
        })
    };
    if !input && looks_like_diff(text) {
        return "diff".into();
    }
    if t.command.is_some() || t.kind == "execute" {
        return if input { if t.is_script() { "javascript" } else { "bash" }.into() } else { String::new() };
    }
    if t.server.is_some() || t.input.is_some() {
        let s = text.trim_start();
        return if s.starts_with('{') || s.starts_with('[') { "json".into() } else { String::new() };
    }
    by_ext().unwrap_or_default()
}

/// The Input text of a tool: its shell command, or an MCP call's arguments as pretty JSON.
pub fn input_text(t: &Tool) -> Option<String> {
    t.command.as_deref().map(crate::text::display_command).or_else(|| t.server.as_ref().and(t.input.as_ref()).and_then(crate::ToolInput::pretty))
}

/// At most `max` lines; when cut, the shown lines plus a "…" line.
pub fn compact(text: &str, max: usize) -> (String, bool) {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= max {
        return (text.to_string(), false);
    }
    (format!("{}\n…", lines[..max].join("\n")), true)
}

/// A fenced block whose fence outgrows any backtick run inside the text.
pub fn fence(text: &str, lang: &str) -> String {
    let run = text.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let f = "`".repeat((run + 1).max(3));
    format!("{f}{lang}\n{text}\n{f}")
}

/// A step's line in two parts: a quiet verb ("Ran", "Read", "Failed to read") and the subject (a command's description or the command, a
/// file, a subagent's description). Other tools (MCP calls say "Used …" themselves) are one text, with no verb.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepLabel {
    pub verb: Option<String>,
    pub what: String,
}

/// A file from outside of the session's folder, by its folder and its name: a row cuts the end of a long path, which is what tells it apart.
fn by_its_end(path: &str) -> String {
    let parts: Vec<&str> = path.split('/').collect();
    if path.starts_with('/') && parts.len() > 4 { format!("…/{}", parts[parts.len() - 2..].join("/")) } else { path.to_string() }
}

/// [`StepLabel`] of `t`; `base` is the session's folder, which is taken out of the paths.
pub fn step_label(i: &I18n, t: &Tool, base: &str) -> StepLabel {
    let text = tool_text(i, t, base);
    let agent = t.title.strip_prefix("Agent: ");
    let what = match t.kind.as_str() {
        _ if t.server.is_some() => text,
        _ if let Some(d) = agent => one_line(d),
        // "Read a.rs", "Grep x", "Fetch url", "Search q": the first word is the old verb; the subject is what is left.
        "read" | "edit" => by_its_end(text.split_once(' ').map_or(text.as_str(), |(_, r)| r)),
        "search" | "fetch" => text.split_once(' ').map_or(text.as_str(), |(_, r)| r).to_string(),
        _ => text,
    };
    StepLabel { verb: verb_key(t).map(|v| i.t(&verb_id(v, t.status))), what }
}

/// What a step says after its label: a running subagent's latest tool and how many it called ("Read · 4"), or how many it did.
pub fn step_activity(i: &I18n, t: &Tool) -> Option<String> {
    if t.status.is_live() {
        t.activity.as_ref().map(|(name, n)| format!("{} · {n}", crate::text::ellipsize(name, 24)))
    } else if !t.subagent_steps.is_empty() {
        Some(i.ta("subagent-steps", &[("n", (t.subagent_steps.len() as i64).into())]))
    } else {
        None
    }
}

/// Lines of the output an open step shows: the last ones.
pub const OUTPUT_LINES: usize = 400;

pub fn output_tail(t: &Tool) -> String {
    let lines: Vec<&str> = t.output.lines().collect();
    lines[lines.len().saturating_sub(OUTPUT_LINES)..].join("\n")
}

/// The lines a change took out and put in, as an open step shows them (at most 40 and 60).
pub fn changed_lines(d: &Diff) -> (Vec<&str>, Vec<&str>) {
    let old: Vec<&str> = d.old.as_deref().unwrap_or("").lines().collect();
    let new: Vec<&str> = d.new.lines().collect();
    let gone = old.iter().filter(|l| !new.contains(l)).take(40).copied().collect();
    let come = new.iter().filter(|l| !old.contains(l)).take(60).copied().collect();
    (gone, come)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_path_from_outside_is_told_by_its_end() {
        assert_eq!(by_its_end("/var/folders/y8/T/tasks/moe-1/ab12-nextest.txt"), "…/moe-1/ab12-nextest.txt");
        for same in ["/tmp/a.txt", "crates/moe-core/src/transcript/tools.rs", "a.rs (1-40)"] {
            assert_eq!(by_its_end(same), same);
        }
    }

    /// MOE-1483: the code of a script is not a line of a shell, and is not kept twice.
    #[test]
    fn a_script_is_told_from_a_command() {
        let mut t = crate::Transcript::default();
        for (id, meta) in [("s", serde_json::json!({"moe": {"tool": "script"}})), ("c", serde_json::Value::Null)] {
            t.apply(&serde_json::json!({"update": {"sessionUpdate": "tool_call", "toolCallId": id, "title": "See", "kind": "execute", "rawInput": {"command": "ls"}, "_meta": meta}}));
            t.apply(&serde_json::json!({"update": {"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed"}}));
        }
        let is: Vec<_> = t.items.iter().filter_map(|i| if let crate::Item::Tool(t) = i { Some((t.is_script(), lang_for(t, "ls", true), t.input.is_none())) } else { None }).collect();
        assert_eq!(is, [(true, "javascript".into(), true), (false, "bash".into(), true)]);
    }

    #[test]
    fn a_step_is_for_what_the_agent_said_and_never_for_the_command_itself() {
        let tool = |kind: &str, title: &str, command: Option<&str>| -> Tool {
            let command = serde_json::json!(command);
            serde_json::from_value(serde_json::json!({"id": "t", "title": title, "kind": kind, "status": "Done", "command": command, "output": "", "diffs": [], "images": []})).unwrap()
        };
        let of = |t: Tool| purpose(&t).map(str::to_string);
        assert_eq!(of(tool("execute", "Read the docs\nand more", Some("cat docs/*.md"))).as_deref(), Some("Read the docs"));
        assert_eq!(of(tool("other", "Agent: Look for the cause", None)).as_deref(), Some("Look for the cause"));
        // No description came: the title is the command, or says nothing.
        for (kind, title, command) in [("execute", "ls -la", Some("ls -la")), ("execute", "ls\ncat a", Some("ls\ncat a")), ("execute", "Script", Some("await x()")), ("read", "Read a.rs", None), ("execute", " ", None)] {
            assert_eq!(of(tool(kind, title, command)), None, "{title}");
        }
    }
}
