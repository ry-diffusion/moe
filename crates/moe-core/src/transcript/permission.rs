use super::{Deserialize, Item, Serialize, Transcript, Value, command_of};

/// A JSON-RPC request id: a number or a string, as the wire has it (so a stored transcript reads unchanged).
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RpcId {
    Num(i64),
    Str(String),
}

impl RpcId {
    /// From an id off the wire. Anything that is neither an integer nor a string (a null or a float is not a valid id) is kept as its text.
    pub fn from_json(v: &Value) -> Self {
        match v {
            Value::Number(n) if n.as_i64().is_some() => RpcId::Num(n.as_i64().unwrap_or_default()),
            Value::String(s) => RpcId::Str(s.clone()),
            other => RpcId::Str(other.to_string()),
        }
    }

    /// The id as the JSON-RPC reply carries it.
    pub fn to_json(&self) -> Value {
        match self {
            RpcId::Num(n) => Value::from(*n),
            RpcId::Str(s) => Value::String(s.clone()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum StepStatus {
    Pending,
    Running,
    Done,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub content: String,
    pub status: StepStatus,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PermOption {
    pub id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once`, `reject_always`.
    pub kind: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Permission {
    /// JSON-RPC id to answer.
    pub rpc_id: RpcId,
    pub title: String,
    pub command: Option<String>,
    /// Tool asking (`Bash`, `Edit`, ...) and its main argument, for persistent rules; absent in older transcripts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<String>,
    /// The user chose "Always allow" for this tool earlier in the session: the app allows it unless a rule denies.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub session_always: bool,
    pub options: Vec<PermOption>,
    /// Name of the option picked, once answered.
    pub answer: Option<String>,
    /// Claude's `AskUserQuestion`: questions to answer instead of allow/reject.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub questions: Vec<Question>,
    /// Option indexes picked per question while answering; `options.len()` is "Other".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub picked: Vec<Vec<usize>>,
    /// The question on screen (Claude shows one at a time).
    #[serde(default)]
    pub page: usize,
    /// "Other" text per question.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub other: Vec<String>,
    /// Questions the user skipped (answered "[No preference]").
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skipped: Vec<bool>,
    /// Keyboard highlight on the page (multi-select: Enter toggles it).
    #[serde(default)]
    pub cursor: usize,
    /// Set when the FSD council answered this form (ADR 0069): "Decidido pelo conselho: …" with the tally, for the user to audit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub council: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Question {
    /// Never shown: Claude Desktop doesn't either.
    pub header: String,
    pub question: String,
    pub multi: bool,
    /// (label, description)
    pub options: Vec<(String, String)>,
    /// Markdown preview per option ("" = none), shown under the picked option on single-select.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previews: Vec<String>,
}

/// The kind of tool that asks, which picks the card's layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    /// A shell command.
    Command,
    /// A change to a file.
    Edit,
    /// A tool of an MCP server (`mcp__server__tool`).
    Mcp,
    /// Anything else (the old card).
    Other,
}

/// The layout a request gets, from the tool the adapter named (and whether it carries a command).
pub fn tool_kind(perm: &Permission) -> ToolKind {
    let tool = perm.tool.as_deref().map(str::to_ascii_lowercase);
    match tool.as_deref() {
        Some(t) if t.starts_with("mcp__") => ToolKind::Mcp,
        Some("bash" | "shell" | "execute" | "exec" | "terminal" | "run" | "powershell" | "cmd") => ToolKind::Command,
        Some("edit" | "write" | "multiedit" | "notebookedit" | "applypatch" | "apply_patch" | "patch" | "create") => ToolKind::Edit,
        _ if perm.tool.is_none() && perm.command.is_some() => ToolKind::Command,
        _ => ToolKind::Other,
    }
}

/// `mcp__github__create_issue` → (`github`, `create_issue`).
pub fn mcp_parts(tool: &str) -> (String, String) {
    let rest = tool.strip_prefix("mcp__").unwrap_or(tool);
    match rest.split_once("__") {
        Some((server, name)) => (server.to_string(), name.to_string()),
        None => (String::new(), rest.to_string()),
    }
}

/// The reserved `header` of a form question the orchestrator keeps for the user (ADR 0069), compared case-insensitively.
pub const USER_HEADERS: [&str; 3] = ["user", "usuário", "usuario"];

impl Question {
    /// The orchestrator marked this question as the user's own: the council never answers it.
    pub fn is_users(&self) -> bool {
        let h = self.header.trim().to_lowercase();
        USER_HEADERS.contains(&h.as_str())
    }
}

/// What a skipped question answers, as in Claude Desktop.
pub const NO_PREFERENCE: &str = "[No preference]";

impl Permission {
    /// A rule can be made of the answer: it names the tool, and the argument when that tool has one.
    pub fn can_be_remembered(&self) -> bool {
        self.tool.as_deref().is_some_and(|t| self.target.is_some() || !crate::permrules::takes_argument(t))
    }

    fn fit(&mut self) {
        let n = self.questions.len();
        self.picked.resize(n, vec![]);
        self.other.resize(n, String::new());
        self.skipped.resize(n, false);
    }

    /// Picks option `o` of question `q` (`options.len()` = "Other"): toggles it on a multi-select, replaces the pick otherwise.
    pub fn pick(&mut self, q: usize, o: usize) {
        let Some(x) = self.questions.get(q) else { return };
        let multi = x.multi;
        if o > x.options.len() {
            return;
        }
        self.fit();
        self.skipped[q] = false;
        self.cursor = o;
        let p = &mut self.picked[q];
        if !multi {
            *p = vec![o];
        } else if let Some(i) = p.iter().position(|&x| x == o) {
            p.remove(i);
        } else {
            p.push(o);
        }
    }

    /// The council may answer this form (ADR 0069): still open, one single-select question of at least two options, not marked as the user's.
    pub fn council_answerable(&self) -> bool {
        self.answer.is_none() && matches!(self.questions.as_slice(), [q] if !q.multi && q.options.len() >= 2 && !q.is_users())
    }

    pub fn is_picked(&self, q: usize, o: usize) -> bool {
        self.picked.get(q).is_some_and(|p| p.contains(&o))
    }

    /// Question `q` has a pick or was skipped.
    pub fn answered(&self, q: usize) -> bool {
        self.skipped.get(q).copied().unwrap_or(false) || self.picked.get(q).is_some_and(|p| !p.is_empty())
    }

    /// First question still without an answer.
    pub fn unanswered(&self) -> Option<usize> {
        (0..self.questions.len()).find(|&q| !self.answered(q))
    }

    pub fn set_other(&mut self, q: usize, text: &str) {
        if q < self.questions.len() {
            self.fit();
            self.other[q] = text.to_string();
        }
    }

    pub fn other_of(&self, q: usize) -> &str {
        self.other.get(q).map_or("", String::as_str)
    }

    /// Shows question `page` (ignored out of range).
    pub fn go(&mut self, page: usize) {
        if page < self.questions.len() && page != self.page {
            self.page = page;
            self.cursor = self.picked.get(page).and_then(|p| p.first().copied()).unwrap_or(0);
        }
    }

    pub fn is_last(&self) -> bool {
        self.page + 1 >= self.questions.len()
    }

    /// Next / Submit: moves on when the page is answered; true when it's time to send.
    pub fn next(&mut self) -> bool {
        if self.is_last() {
            return self.unanswered().is_none();
        }
        if self.answered(self.page) {
            self.go(self.page + 1);
        }
        false
    }

    /// Skip: this question answers "[No preference]"; moves on, and on the last page goes back to
    /// the first unanswered one or, with none left, returns true (send).
    pub fn skip(&mut self) -> bool {
        let q = self.page;
        if q >= self.questions.len() {
            return false;
        }
        self.fit();
        (self.picked[q], self.other[q], self.skipped[q]) = (vec![], String::new(), true);
        if !self.is_last() {
            self.go(q + 1);
            return false;
        }
        match self.unanswered() {
            Some(u) => {
                self.go(u);
                false
            }
            None => true,
        }
    }

    /// ↑/↓ over the page's options and "Other", wrapping; on a single-select the highlight picks.
    pub fn move_cursor(&mut self, down: bool) {
        let Some(x) = self.questions.get(self.page) else { return };
        let (n, multi) = (x.options.len() + 1, x.multi);
        self.cursor = if down { (self.cursor + 1) % n } else { (self.cursor + n - 1) % n };
        if !multi {
            self.pick(self.page, self.cursor);
        }
    }

    /// Markdown preview of the picked option of question `q` (single-select only, like Claude).
    pub fn preview(&self, q: usize) -> Option<&str> {
        let x = self.questions.get(q).filter(|x| !x.multi)?;
        let o = *self.picked.get(q)?.first()?;
        x.previews.get(o).map(String::as_str).filter(|s| !s.is_empty())
    }

    /// `AskUserQuestion`'s `answers` (`{question: label}`, multi-select labels joined by ", " as the CLI does).
    /// None until every question has a pick or was skipped; "Other" left empty answers "Something else".
    pub fn answers(&self) -> Option<std::collections::BTreeMap<String, String>> {
        self.questions
            .iter()
            .enumerate()
            .map(|(q, x)| {
                if self.skipped.get(q).copied().unwrap_or(false) {
                    return Some((x.question.clone(), NO_PREFERENCE.to_string()));
                }
                let mut picks = self.picked.get(q)?.clone();
                picks.sort_unstable();
                let labels: Vec<String> = picks
                    .iter()
                    .filter_map(|&o| match x.options.get(o) {
                        Some((l, _)) => Some(l.clone()),
                        None if o == x.options.len() => Some(Some(self.other_of(q).trim()).filter(|t| !t.is_empty()).unwrap_or("Something else").to_string()),
                        None => None,
                    })
                    .collect();
                (!labels.is_empty()).then(|| (x.question.clone(), labels.join(", ")))
            })
            .collect()
    }
}

/// `AskUserQuestion`'s `questions` input → [`Question`]s.
pub(super) fn questions_of(v: &Value) -> Vec<Question> {
    let s = |v: &Value| v.as_str().unwrap_or_default().to_string();
    v.as_array()
        .into_iter()
        .flatten()
        .map(|q| Question {
            header: s(&q["header"]),
            question: s(&q["question"]),
            multi: q["multiSelect"].as_bool().unwrap_or(false),
            options: q["options"].as_array().into_iter().flatten().map(|o| (s(&o["label"]), s(&o["description"]))).collect(),
            previews: q["options"].as_array().into_iter().flatten().map(|o| s(&o["preview"])).collect(),
        })
        .collect()
}

impl Transcript {
    pub fn push_permission(&mut self, rpc_id: Value, params: &Value) {
        let tc = &params["toolCall"];
        let options = params["options"]
            .as_array()
            .map_or_default(|a| {
                a.iter()
                    .map(|o| PermOption {
                        id: o["optionId"].as_str().unwrap_or_default().to_string(),
                        name: o["name"].as_str().unwrap_or_default().to_string(),
                        kind: o["kind"].as_str().unwrap_or_default().to_string(),
                    })
                    .collect()
            });
        let raw_title = tc["title"].as_str().unwrap_or_default();
        let command = command_of(&tc["rawInput"]);
        let parsed_mcp = command.is_none().then(|| super::tools::parse_mcp_title(raw_title)).flatten();
        let title = match &parsed_mcp {
            Some((server, name)) => super::tools::format_mcp_label(server, name),
            None => raw_title.to_string(),
        };
        let tool_owned = tc["_meta"]["moe"]["tool"]
            .as_str()
            .map(str::to_string)
            .or_else(|| parsed_mcp.map(|(server, name)| format!("mcp__{server}__{name}")));
        let tool = tool_owned.as_deref();
        self.items.push(Item::Permission(Permission {
            rpc_id: RpcId::from_json(&rpc_id),
            title,
            command,
            tool: tool.map(str::to_string),
            target: tool.and_then(|t| crate::permrules::main_argument(t, &tc["rawInput"])),
            session_always: tc["_meta"]["moe"]["sessionAlways"].as_bool().unwrap_or(false),
            options,
            answer: None,
            questions: questions_of(&tc["_meta"]["moe"]["questions"]),
            picked: vec![],
            page: 0,
            other: vec![],
            skipped: vec![],
            cursor: 0,
            council: None,
        }));
    }
}

#[cfg(test)]
mod kind_tests {
    use super::*;

    fn perm(tool: Option<&str>, command: Option<&str>) -> Permission {
        serde_json::from_value(serde_json::json!({"rpc_id": 1, "title": "t", "command": command, "answer": null, "tool": tool, "options": []})).unwrap()
    }

    #[test]
    fn the_tool_picks_the_layout() {
        assert_eq!(tool_kind(&perm(Some("Bash"), Some("ls"))), ToolKind::Command);
        assert_eq!(tool_kind(&perm(Some("Edit"), None)), ToolKind::Edit);
        assert_eq!(tool_kind(&perm(Some("MultiEdit"), None)), ToolKind::Edit);
        assert_eq!(tool_kind(&perm(Some("mcp__github__create_issue"), Some("{}"))), ToolKind::Mcp);
        assert_eq!(tool_kind(&perm(None, Some("ls"))), ToolKind::Command, "an adapter that names no tool but sends a command");
        assert_eq!(tool_kind(&perm(Some("WebFetch"), None)), ToolKind::Other);
        assert_eq!(tool_kind(&perm(None, None)), ToolKind::Other);
    }

    #[test]
    fn an_mcp_tool_name_splits_into_server_and_tool() {
        assert_eq!(mcp_parts("mcp__github__create_issue"), ("github".into(), "create_issue".into()));
        assert_eq!(mcp_parts("mcp__moe__board__move"), ("moe".into(), "board__move".into()));
        assert_eq!(mcp_parts("mcp__lonely"), (String::new(), "lonely".into()));
    }
}
