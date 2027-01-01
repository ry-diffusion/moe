use super::{Deserialize, Img, Serialize, Value, block_image, block_text};
use crate::diff::{Kind, between};

/// The raw arguments of an external MCP tool call: arbitrary JSON, opaque to the protocol (ADR 0058). The `Value` is
/// private and the serde form is transparent, so the wire and the saved SQLite JSON are the bare value as before.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ToolInput(Value);

impl ToolInput {
    pub fn new(v: Value) -> Self {
        Self(v)
    }
    /// A string argument.
    pub fn str_field(&self, key: &str) -> Option<&str> {
        self.0[key].as_str()
    }
    /// An integer argument.
    pub fn i64_field(&self, key: &str) -> Option<i64> {
        self.0[key].as_i64()
    }
    /// The arguments as indented JSON, for display.
    pub fn pretty(&self) -> Option<String> {
        serde_json::to_string_pretty(&self.0).ok()
    }
    /// Read-only view for renderers that walk the arguments (the Moe cards).
    pub fn value(&self) -> &Value {
        &self.0
    }
}

/// A name this build does not know, saved or sent by a later one, is read as `Pending`: it says neither that the step ran well nor that it failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "String")]
pub enum ToolStatus {
    Pending,
    Running,
    Done,
    Failed,
}

impl ToolStatus {
    /// It has not ended: its line shimmers.
    pub const fn is_live(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}

impl From<String> for ToolStatus {
    fn from(saved: String) -> Self {
        match saved.as_str() {
            "Running" => Self::Running,
            "Done" => Self::Done,
            "Failed" => Self::Failed,
            _ => Self::Pending,
        }
    }
}

impl ToolStatus {
    pub(super) fn parse(s: &str) -> Self {
        match s {
            "in_progress" => ToolStatus::Running,
            "completed" => ToolStatus::Done,
            "failed" => ToolStatus::Failed,
            _ => ToolStatus::Pending,
        }
    }
}

/// One tool call executed inside a subagent (stored on its parent `Agent` tool row, card #36).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubagentStep {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default)]
    pub done: bool,
    #[serde(default)]
    pub failed: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Diff {
    pub path: String,
    pub old: Option<String>,
    pub new: String,
    /// The number of the first line of `old` and of `new` in the file, when who changed it told.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<(u32, u32)>,
}

impl Diff {
    /// Its lines in order: what each is, its number, when that is known, and the line.
    pub fn lines(&self) -> Vec<(Kind, Option<u32>, &str)> {
        let old: Vec<&str> = self.old.as_deref().unwrap_or("").lines().collect();
        let new: Vec<&str> = self.new.lines().collect();
        // A file that was not there starts at its first line.
        let at = self.at.or(self.old.is_none().then_some((1, 1)));
        let number = |from: u32, n: usize| from.saturating_add(u32::try_from(n).unwrap_or(u32::MAX));
        let line = |(is, x, y)| match is {
            Kind::Del => (is, at.map(|a| number(a.0, x)), old[x]),
            _ => (is, at.map(|a| number(a.1, y)), new[y]),
        };
        between(&old, &new).into_iter().map(line).collect()
    }

    /// Lines removed and added.
    pub fn stats(&self) -> (usize, usize) {
        let all = self.lines();
        let count = |is| all.iter().filter(|l| l.0 == is).count();
        (count(Kind::Del), count(Kind::Add))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tool {
    pub id: String,
    pub title: String,
    /// ACP tool kind: read, edit, delete, move, search, execute, think, fetch, other.
    pub kind: String,
    pub status: ToolStatus,
    /// Shell command, when the tool ran one.
    pub command: Option<String>,
    pub output: String,
    pub diffs: Vec<Diff>,
    pub images: Vec<Img>,
    /// The MCP server that ran the call (Moe's `_meta.moe.server`), shown as "Used <title>".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub server: Option<String>,
    /// The MCP tool's own name (Moe's `_meta.moe.tool`) and its raw input, for tools Moe draws itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub input: Option<ToolInput>,
    /// A subagent's work under this Agent call (Moe's `_meta.moe.subagent`): its latest tool and
    /// how many it called, shown as "Read · 4" while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activity: Option<(String, u32)>,
    /// Ordered list of tool calls executed by this subagent (card #36).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subagent_steps: Vec<SubagentStep>,
    /// The turn ended before the step did: nobody saw how it ended. `status` is still `Failed` when the person stopped the turn and `Done`
    /// otherwise, which is what a build without this field shows (MOE-1561).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cut: bool,
}

impl Tool {
    /// Its end was seen, and it failed.
    pub fn failed(&self) -> bool {
        !self.cut && self.status == ToolStatus::Failed
    }

    /// Its end was seen, and it ran well.
    pub fn succeeded(&self) -> bool {
        !self.cut && self.status == ToolStatus::Done
    }

    /// Its `command` is the code of a script (MOE-1466), and not a line of a shell.
    pub fn is_script(&self) -> bool {
        self.server.is_none() && self.name.as_deref() == Some("script")
    }

    /// It is a step of a script: `<the script's id>/3`.
    pub fn of_script(&self) -> bool {
        self.id.rsplit_once('/').is_some_and(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
    }

    pub fn edits(&self) -> bool {
        matches!(self.kind.as_str(), "edit" | "delete" | "move") || !self.diffs.is_empty()
    }
}

/// What a group of steps did, for Claude's caption: "Ran 3 commands, read 2 files, used a tool".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StepWork {
    Commands,
    Reads,
    Edits,
    /// Files a step wrote for the first time (an edit with no old text).
    Creates,
    Searches,
    Fetches,
    Subagents,
    /// MCP calls to one server: "used backboard 3 times".
    Server(String),
    Tools,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepCount {
    pub work: StepWork,
    pub n: usize,
    pub failed: usize,
}

/// A settled group's caption parts, like Claude's rule: ordered by count (largest first; the generic
/// "used a tool" and per-server buckets lose ties), at most 3 kinds, or 2 plus an "and N more steps"
/// fold when there are more. File work counts distinct files, not calls (five edits of one file are one
/// file edited). `failed` counts failed calls; the caption shows their total as a tail.
/// A script (MOE-1466) is what its steps did, `<id>/1`, `<id>/2`…, and not one more command, unless it failed and they did not.
pub fn step_counts(tools: &[&Tool]) -> (Vec<StepCount>, Option<StepCount>) {
    let mut parts: Vec<(StepCount, std::collections::HashSet<String>)> = vec![];
    for (i, t) in tools.iter().enumerate() {
        let mut steps = tools[i + 1..].iter().take_while(|s| s.id.strip_prefix(t.id.as_str()).is_some_and(|r| r.starts_with('/'))).peekable();
        if steps.peek().is_some() && (!t.failed() || steps.any(|s| s.failed())) {
            continue;
        }
        let created = !t.diffs.is_empty() && t.diffs.iter().all(|d| d.old.is_none());
        let work = match t.kind.as_str() {
            _ if let Some(s) = &t.server => StepWork::Server(s.clone()),
            _ if t.title.starts_with("Agent: ") => StepWork::Subagents,
            "execute" => StepWork::Commands,
            "read" => StepWork::Reads,
            "edit" if created => StepWork::Creates,
            "edit" | "delete" | "move" => StepWork::Edits,
            "search" => StepWork::Searches,
            "fetch" => StepWork::Fetches,
            _ => StepWork::Tools,
        };
        let failed = usize::from(t.failed());
        let idx = parts.iter().position(|(p, _)| p.work == work).unwrap_or_else(|| {
            parts.push((StepCount { work: work.clone(), n: 0, failed: 0 }, std::collections::HashSet::default()));
            parts.len() - 1
        });
        let (p, files) = &mut parts[idx];
        p.failed += failed;
        if matches!(work, StepWork::Reads | StepWork::Edits | StepWork::Creates) {
            // Distinct files: the diff paths when there are any, else the row title ("Read a.rs").
            let keys: Vec<String> = if t.diffs.is_empty() { vec![t.title.clone()] } else { t.diffs.iter().map(|d| d.path.clone()).collect() };
            files.extend(keys);
            p.n = files.len();
        } else {
            p.n += 1;
        }
    }
    let mut parts: Vec<StepCount> = parts.into_iter().map(|(p, _)| p).collect();
    let generic = |w: &StepWork| matches!(w, StepWork::Server(_) | StepWork::Tools);
    parts.sort_by_key(|p| (std::cmp::Reverse(p.n), generic(&p.work)));
    if parts.len() <= 3 {
        return (parts, None);
    }
    let rest = parts.split_off(2);
    let more = StepCount { work: StepWork::Tools, n: rest.iter().map(|p| p.n).sum(), failed: rest.iter().map(|p| p.failed).sum() };
    (parts, Some(more))
}

/// What a one-line row shows of a title: its first non-empty line, with "…" when more follows
/// (a heredoc command would otherwise break the row into many lines; `truncate()` keeps newlines).
pub fn one_line(s: &str) -> String {
    let mut lines = s.lines().filter(|l| !l.trim().is_empty());
    match (lines.next(), lines.next()) {
        (Some(l), Some(_)) => format!("{}…", l.trim_end()),
        (Some(l), None) => l.to_string(),
        (None, _) => String::new(),
    }
}

/// Parses an unformatted MCP tool title (`"Run mcp_<server>_<tool>"`, `"mcp_<server>_<tool>"`,
/// or `"mcp__<server>__<tool>"`, e.g. from Antigravity's plain ACP) into `(server, tool)`.
pub fn parse_mcp_title(title: &str) -> Option<(String, String)> {
    let raw = title.trim();
    let token = raw.strip_prefix("Run ").unwrap_or(raw).trim();
    if token.is_empty() || !token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-') {
        return None;
    }
    if let Some(rest) = token.strip_prefix("mcp__") {
        let (server, tool) = rest.rsplit_once("__")?;
        return (!server.is_empty() && !tool.is_empty()).then(|| (server.to_string(), tool.to_string()));
    }
    if let Some(rest) = token.strip_prefix("mcp_")
        && !rest.starts_with('_')
    {
        // shortcut: a server name with "_" splits wrong (mcp_claude_ai_x → claude / ai_x); match against known servers if that shows up.
        let (server, tool) = rest.split_once('_')?;
        return (!server.is_empty() && !tool.is_empty()).then(|| (server.to_string(), tool.to_string()));
    }
    None
}

/// Formats an MCP `(server, tool)` as `"server: human tool"` (matching Claude Desktop / adapters).
pub fn format_mcp_label(server: &str, tool: &str) -> String {
    let prefix = server.split('_').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let seps = ['_', '.', '-', ':', ' '];
    let t = if tool.chars().any(char::is_lowercase) { tool.to_string() } else { tool.to_lowercase() };
    let t = if t.contains(seps) {
        t
    } else {
        let mut out = String::new();
        let mut prev_low = false;
        for c in t.chars() {
            if c.is_uppercase() && prev_low {
                out.push(' ');
            }
            prev_low = c.is_lowercase() || c.is_ascii_digit();
            out.push(c);
        }
        out
    };
    let words: Vec<String> = t
        .split(seps)
        .filter(|w| !w.is_empty())
        .map(|w| if w.chars().skip(1).any(char::is_uppercase) { w.to_string() } else { w.to_lowercase() })
        .collect();
    let name = if words.is_empty() { tool.to_string() } else { words.join(" ") };
    format!("{prefix}: {name}")
}

/// Fills missing MCP metadata and pretty-formats `"Run mcp_<server>_<tool>"` titles from plain ACP agents.
pub(super) fn normalize_mcp_tool(t: &mut Tool, raw_input: Option<&Value>) {
    if t.command.is_some() {
        return;
    }
    if let Some((server, tool)) = parse_mcp_title(&t.title) {
        if t.server.is_none() {
            t.server = Some(server.replace('_', " "));
        }
        if t.name.is_none() {
            t.name = Some(tool.clone());
        }
        t.title = format_mcp_label(&server, &tool);
        if t.input.is_none()
            && let Some(raw) = raw_input.filter(|v| v.is_object())
        {
            t.input = Some(ToolInput::new(raw.clone()));
        }
    }
}

pub(super) fn fill_tool(t: &mut Tool, u: &Value) {
    if let Some(s) = u["_meta"]["moe"]["server"].as_str() {
        t.server = Some(s.to_string());
    }
    if let Some(n) = u["_meta"]["moe"]["tool"].as_str() {
        t.name = Some(n.to_string());
        // The code of a script is its `command` already.
        t.input = u["rawInput"].as_object().filter(|_| !t.is_script()).map(|_| ToolInput::new(u["rawInput"].clone()));
    }
    normalize_mcp_tool(t, Some(&u["rawInput"]));
    let sub = &u["_meta"]["moe"]["subagent"];
    if let (Some(latest), Some(n)) = (sub["latest"].as_str(), sub["count"].as_u64()) {
        t.activity = Some((latest.to_string(), n as u32));
    }
    if let Some(call) = sub.get("call").filter(|c| c.is_object())
        && let Some(name) = call["name"].as_str().filter(|s| !s.is_empty())
    {
        let id = call["id"].as_str().unwrap_or_default().to_string();
        let detail = call["detail"].as_str().filter(|s| !s.is_empty()).map(str::to_string);
        if !id.is_empty() && let Some(existing) = t.subagent_steps.iter_mut().find(|s| s.id == id) {
            existing.name = name.to_string();
            if detail.is_some() {
                existing.detail = detail;
            }
        } else if t.subagent_steps.len() < 200 {
            t.subagent_steps.push(SubagentStep { id, name: name.to_string(), detail, done: false, failed: false });
        }
    }
    if let Some(res) = sub.get("result").filter(|r| r.is_object())
        && let Some(id) = res["id"].as_str()
        && let Some(step) = t.subagent_steps.iter_mut().find(|s| s.id == id)
    {
        step.done = true;
        step.failed = res["failed"].as_bool().unwrap_or(false);
    }
    if matches!(t.status, ToolStatus::Done | ToolStatus::Failed) {
        for step in &mut t.subagent_steps {
            step.done = true;
        }
    }
    if let Some(content) = u["content"].as_array() {
        let mut out = String::new();
        let mut diffs = vec![];
        let mut images = vec![];
        for c in content {
            match c["type"].as_str() {
                Some("content") => {
                    if let Some(s) = block_text(&c["content"]) {
                        out.push_str(&s);
                        out.push('\n');
                    }
                    images.extend(block_image(&c["content"]));
                }
                Some("diff") => diffs.push(Diff {
                    path: c["path"].as_str().unwrap_or_default().to_string(),
                    old: c["oldText"].as_str().map(str::to_string),
                    new: c["newText"].as_str().unwrap_or_default().to_string(),
                    at: serde_json::from_value(c["_meta"]["moe"]["at"].clone()).ok(),
                }),
                _ => {}
            }
        }
        t.output = out.trim_end().to_string();
        t.diffs = diffs;
        t.images = images;
    }
    if t.output.is_empty() {
        match &u["rawOutput"] {
            Value::String(s) => t.output.clone_from(s),
            Value::Object(o) => {
                if let Some(s) = o.get("output").or(o.get("stdout")).and_then(Value::as_str) {
                    t.output = s.to_string();
                }
            }
            _ => {}
        }
    }
}
