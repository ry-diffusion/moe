//! What the conversation says of a tool call and of a group of them (moved from `moe-ui` by MOE-1102, so the two interfaces cannot say
//! different things). Only words: each interface draws them its own way.

use moe_i18n::I18n;

use crate::{Tool, ToolStatus, one_line};

/// A tool's one-line text; an MCP call reads like Claude's: "Used backboard: list tasks".
fn tool_text(i: &I18n, t: &Tool, base: &str) -> String {
    let title = if t.command.is_some() { crate::text::display_command(&t.title) } else { t.title.clone() };
    let title = one_line(&title.replace(base, ""));
    // Nobody saw it end: it is not said that it was used, nor that using it failed.
    if t.server.is_none() || t.cut {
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
    words.extend(cut_tails(i, tools));
    let s = words.join(", ");
    let mut c = s.chars();
    c.next().map_or(s.clone(), |f| f.to_uppercase().chain(c).collect())
}

/// The steps of a group the end of a turn cut, after what failed: "2 interrupted". A script is told by its steps, when it has any.
fn cut_tails<'a>(i: &'a I18n, tools: &'a [&Tool]) -> impl Iterator<Item = String> + 'a {
    let own = |t: &&&Tool| t.cut && !(t.is_script() && tools.iter().any(|s| s.of_script() && s.id.starts_with(t.id.as_str())));
    [("step-interrupted", "sum-interrupted"), ("step-lost", "sum-unanswered")].into_iter().filter_map(move |(one, many)| {
        let n = tools.iter().filter(own).filter(|t| cut_id(t) == one).count();
        (n > 0).then(|| i.ta(many, &[("n", n.into())]))
    })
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
    out.extend(cut_tails(i, tools).map(|text| SumPart { text, name: None }));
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

/// What is said of a step the end of its turn cut: the person stopped the turn, or it ended with no answer from the step.
fn cut_id(t: &Tool) -> &'static str {
    if t.status == ToolStatus::Failed { "step-interrupted" } else { "step-lost" }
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
    let verb = if t.cut { Some(i.t(cut_id(t))) } else { verb_key(t).map(|v| i.t(&verb_id(v, t.status))) };
    StepLabel { verb, what }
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

/// What keeps the last bytes of a command's output keeps this many of them: from here on nobody knows how many lines there were.
const WHOLE_OUTPUT: usize = 20_000;

/// How many lines were read. The ones left out are counted in the last line, "… +120".
fn lines_read(output: &str) -> usize {
    let all = output.lines().count();
    let left = output.lines().last().and_then(|l| l.strip_prefix("… +")?.parse::<usize>().ok());
    left.map_or(all, |left| all - 1 + left)
}

/// What came of a step that ended well, for the end of its line: "6 lines", "3 in 2 files". `None` when nothing is known: a count is only said
/// when it was made.
pub fn came_of(i: &I18n, t: &Tool) -> Option<String> {
    if !t.succeeded() || t.server.is_some() || t.is_script() {
        return None;
    }
    let n = |key: &str, n: usize| i.ta(key, &[("n", n.into())]);
    match t.kind.as_str() {
        "read" if !t.output.is_empty() => Some(n("step-lines", lines_read(&t.output))),
        "search" => {
            let first = t.output.lines().next()?;
            let mut words = first.split(' ');
            let mut number = || words.next().and_then(|w| w.parse::<usize>().ok());
            if let Some((_, files)) = first.split_once(" lines in ") {
                let files = files.strip_suffix(" files")?.parse::<usize>().ok()?;
                return Some(i.ta("step-found", &[("n", number()?.into()), ("files", files.into())]));
            }
            let found = number().filter(|_| first.ends_with(" files") && first.split(' ').count() == 2);
            Some(found.map_or_else(|| n("step-lines", lines_read(&t.output)), |files| n("step-files", files)))
        }
        "execute" if t.output.trim().is_empty() => Some(i.t("tool-no-output")),
        "execute" if t.output.len() < WHOLE_OUTPUT => Some(n("step-lines", t.output.trim_end().lines().count())),
        _ => None,
    }
}

/// The last `most` lines of what a command said, as a terminal shows them: of a line written over itself, the last time.
pub fn last_lines(t: &Tool, most: usize) -> Vec<String> {
    let said = t.output.trim_end();
    if said.is_empty() {
        return Vec::new();
    }
    let last = said.rsplit('\n').take(most).map(|l| {
        let l = l.trim_end_matches('\r');
        crate::ansi::strip_ansi(l.rsplit('\r').next().unwrap_or(l)).replace('\t', "    ")
    });
    let mut last: Vec<String> = last.collect();
    last.reverse();
    last
}

/// The place a step is about with its lines as every tool writes them: "a.rs (1-40)" is "a.rs:1-40".
fn with_lines(what: &str) -> String {
    let lines = what.strip_suffix(')').and_then(|w| w.rsplit_once(" ("));
    let lines = lines.filter(|(_, l)| !l.is_empty() && l.chars().all(|c| c.is_ascii_digit() || c == '-'));
    lines.map_or_else(|| what.to_string(), |(path, lines)| format!("{path}:{lines}"))
}

/// A command an agent typed in a tab of the Terminal, where it goes on by itself.
pub fn is_typed(t: &Tool) -> bool {
    t.server.as_deref() == Some("moe") && t.name.as_deref() == Some("run_in_terminal")
}

/// The tab it was typed in, from the first line of what the agent was told.
pub fn tab_of(t: &Tool) -> Option<String> {
    let told = t.output.lines().next().filter(|_| is_typed(t))?;
    let told: serde_json::Value = serde_json::from_str(told).ok()?;
    told["tab_id"].as_str().map(str::to_string)
}

/// [`StepLabel`] for the style that shows each step: a command is the command, not what it is for, a place has its lines, and a file that was
/// not there was written.
pub fn step_line(i: &I18n, t: &Tool, base: &str) -> StepLabel {
    let is = step_label(i, t, base);
    if let Some(command) = t.command.as_ref().filter(|_| is_typed(t) && !t.cut && t.status != ToolStatus::Failed) {
        return StepLabel { verb: Some(i.t("verb-typed")), what: one_line(command) };
    }
    if t.server.is_some() {
        return is;
    }
    let made = !t.diffs.is_empty() && t.diffs.iter().all(|d| d.old.is_none());
    match (t.kind.as_str(), &t.command) {
        ("execute", Some(c)) => StepLabel { what: one_line(&crate::text::display_command(c).replace(base, "")), ..is },
        ("edit", _) if made && !t.cut => StepLabel { verb: Some(i.t(&verb_id("verb-wrote", t.status))), ..is },
        ("read", _) => StepLabel { what: with_lines(&is.what), ..is },
        _ => is,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(kind: &str, title: &str, output: &str) -> Tool {
        serde_json::from_value(serde_json::json!({"id": "t", "title": title, "kind": kind, "status": "Done", "command": null, "output": output, "diffs": [], "images": []})).unwrap()
    }

    #[test]
    fn what_came_of_a_step_is_said_only_when_it_was_counted() {
        let i = I18n::new(moe_i18n::Lang::PtBr);
        let of = |kind, output: &str| came_of(&i, &a(kind, "Read a.rs", output));
        for (kind, output, said) in [
            ("read", "a\nb", "2 linhas"),
            ("read", "a", "1 linha"),
            ("read", "a\nb\n… +120", "122 linhas"),
            ("search", "3 lines in 2 files\na.rs:1: x", "3 em 2 arquivos"),
            ("search", "1 lines in 1 files\na.rs:1: x", "1 em 1 arquivo"),
            ("search", "0 lines in 0 files", "Nada encontrado"),
            ("search", "4 files\na.rs", "4 arquivos"),
            ("search", "a.rs\nb.rs", "2 linhas"),
            ("execute", "a\nb\n\n", "2 linhas"),
            ("execute", " \n", "Sem saída"),
        ] {
            assert_eq!(of(kind, output).as_deref(), Some(said), "{kind} {output}");
        }
        assert_eq!(of("execute", &"a\n".repeat(WHOLE_OUTPUT)), None, "the start of it was dropped");
        assert_eq!(of("read", ""), None);
        for status in [ToolStatus::Running, ToolStatus::Pending, ToolStatus::Failed] {
            assert_eq!(came_of(&i, &Tool { status, ..a("read", "Read a.rs", "a") }), None, "it did not end well");
        }
    }

    #[test]
    fn a_cut_step_says_that_it_was_interrupted_or_that_no_answer_came() {
        let ran = Tool { command: Some("cargo test".into()), ..a("execute", "Roda os testes", "ok") };
        let diff = crate::Diff { path: "a.rs".into(), old: None, new: "x".into(), at: None };
        let wrote = Tool { diffs: vec![diff], ..a("edit", "Edit a.rs", "") };
        let mcp = Tool { server: Some("moe".into()), ..a("other", "moe: board list", "") };
        for (lang, status, said, tail) in [
            (moe_i18n::Lang::PtBr, ToolStatus::Failed, "Interrompido", "2 interrompidos"),
            (moe_i18n::Lang::PtBr, ToolStatus::Done, "Sem resposta", "2 sem resposta"),
            (moe_i18n::Lang::En, ToolStatus::Failed, "Interrupted", "2 interrupted"),
            (moe_i18n::Lang::En, ToolStatus::Done, "No answer", "2 with no answer"),
        ] {
            let i = I18n::new(lang);
            let cut = |t: &Tool| Tool { status, cut: true, ..t.clone() };
            for t in [&ran, &wrote, &mcp, &a("think", "Pensar", "")] {
                let is = step_line(&i, &cut(t), "");
                assert_eq!(is.verb.as_deref(), Some(said), "{}", t.title);
                assert_eq!(step_label(&i, &cut(t), "").verb.as_deref(), Some(said), "{}", t.title);
                assert_eq!(came_of(&i, &cut(t)), None);
            }
            assert_eq!(step_label(&i, &cut(&mcp), "").what, "moe: board list", "it is not said that it was used");
            let two = [cut(&ran), cut(&ran)];
            let two: Vec<&Tool> = two.iter().collect();
            let summary = steps_summary(&i, &two);
            assert!(summary.ends_with(tail) && !summary.contains("failed") && !summary.contains("falha"), "{summary}");
            assert_eq!(steps_summary_parts(&i, &two).last().unwrap().text, tail);
        }
    }

    #[test]
    fn what_was_typed_in_a_terminal_says_the_command_and_has_its_tab() {
        let i = I18n::new(moe_i18n::Lang::PtBr);
        let told = "{\"cwd\":\"/x\",\"tab_id\":\"9\"}\nRead its output with read_terminal";
        let typed = Tool { server: Some("moe".into()), name: Some("run_in_terminal".into()), command: Some("npm run dev".into()), ..a("other", "moe: run in terminal", told) };
        let is = step_line(&i, &typed, "");
        assert_eq!((is.verb.as_deref(), is.what.as_str()), (Some("No terminal"), "npm run dev"));
        assert_eq!(tab_of(&typed).as_deref(), Some("9"));
        assert_eq!(tab_of(&Tool { output: String::new(), ..typed.clone() }), None, "it is still being opened");
        assert_eq!(tab_of(&Tool { name: Some("read_terminal".into()), ..typed }), None);
    }

    #[test]
    fn a_step_in_sight_says_the_command_the_lines_and_a_new_file() {
        let i = I18n::new(moe_i18n::Lang::PtBr);
        let what = |t: &Tool| step_line(&i, t, "/exemplo/").what;
        assert_eq!(what(&a("read", "Read /exemplo/a.rs (1-40)", "")), "a.rs:1-40");
        assert_eq!(what(&a("read", "Read a (copy).rs", "")), "a (copy).rs");
        let ran = Tool { command: Some("cargo test".into()), ..a("execute", "Roda os testes", "") };
        assert_eq!(what(&ran), "cargo test");
        let diff = |old: Option<&str>| crate::Diff { path: "a.rs".into(), old: old.map(Into::into), new: "x".into(), at: None };
        let verb = |old| step_line(&i, &Tool { diffs: vec![diff(old)], ..a("edit", "Edit a.rs", "") }, "").verb.unwrap();
        assert_eq!((verb(None), verb(Some("y"))), ("Escreveu".into(), "Editou".into()));
    }

    #[test]
    fn the_last_lines_are_what_a_terminal_would_show() {
        let of = |output: &str| last_lines(&a("execute", "x", output), 2);
        assert_eq!(of("a\nb\nc\n\n"), ["b", "c"]);
        assert_eq!(of("10%\r50%\r\nfim"), ["50%", "fim"]);
        assert!(of("\n").is_empty());
    }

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
