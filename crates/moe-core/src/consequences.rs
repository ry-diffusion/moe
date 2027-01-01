//! Consequences report (ADR 0030, card #153): who a card affects and how much friction it
//! creates, scored 0–5 on five axes. Pure: the prompt, the tolerant parser, the badge, the
//! cache key and the gate decision. The model call and the storage live in the app and moe-db.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

pub const AXES: [&str; 5] = ["breaking", "ux", "coordination", "review", "rollback"];
/// A max axis at or above this (or an irreversible impact) stops the card before it starts.
pub const GATE_AT: u8 = 4;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Affected {
    pub who: String,
    pub how: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Axis {
    pub score: u8,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub affected: Vec<Affected>,
    /// In `AXES` order: breaking, ux, coordination, review, rollback.
    pub axes: [Axis; 5],
    pub mitigations: Vec<String>,
    pub irreversible: bool,
    /// The cheap model's own flag: the change touches auth, network, secrets or remote exec (card #618). `None`: the report has no flag
    /// (an older one, or the model left it out), which counts as sensitive.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sensitive: Option<bool>,
    /// Who feels it and what can go wrong, in one sentence for a person who reads no code, in the language of the card (MOE-1611). `None` in an
    /// older report, or when the model left it out.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
}

/// How hard it is to take a change back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Back {
    Yes,
    Hard,
    No,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Badge {
    Low,
    Medium,
    High,
}

impl Badge {
    pub fn code(self) -> &'static str {
        match self {
            Badge::Low => "low",
            Badge::Medium => "medium",
            Badge::High => "high",
        }
    }
}

impl Report {
    pub fn max_axis(&self) -> u8 {
        self.axes.iter().map(|a| a.score).max().unwrap_or(0)
    }

    /// The axis that weighs most, the first of them on a tie; `None` when none does.
    pub fn worst(&self) -> Option<&'static str> {
        let top = self.max_axis();
        AXES.into_iter().zip(&self.axes).find(|(_, a)| top >= 2 && a.score == top).map(|(name, _)| name)
    }

    pub fn back(&self) -> Back {
        match self.axes[ROLLBACK_AXIS].score {
            _ if self.irreversible => Back::No,
            0..=2 => Back::Yes,
            _ => Back::Hard,
        }
    }

    /// Max axis ≤1 low, 2–3 medium, ≥4 high. Irreversible is always high.
    pub fn badge(&self) -> Badge {
        match self.max_axis() {
            _ if self.irreversible => Badge::High,
            0..=1 => Badge::Low,
            2..=3 => Badge::Medium,
            _ => Badge::High,
        }
    }

    /// The question asked of the user (or the council) when the gate stops a card.
    pub fn summary(&self) -> String {
        let axes = AXES.iter().zip(&self.axes).map(|(n, a)| format!("{n} {}/5 ({})", a.score, a.reason)).collect::<Vec<_>>().join("; ");
        let who = self.affected.iter().map(|a| format!("{}: {}", a.who, a.how)).collect::<Vec<_>>().join("; ");
        let irr = if self.irreversible { " Irreversible." } else { "" };
        // First what a person reads: a list shows only the start.
        let line = self.line.as_ref().map(|l| format!("{l} ")).unwrap_or_default();
        format!("{line}Consequences: {axes}.{irr} Affected: {who}. Mitigations: {}. Start this card anyway?", self.mitigations.join("; "))
    }

    /// The mitigations as a block for the worker brief; empty when there are none.
    pub fn brief_block(&self) -> String {
        if self.mitigations.is_empty() {
            return String::new();
        }
        let list = self.mitigations.iter().map(|m| format!("- {m}")).collect::<Vec<_>>().join("\n");
        format!("\n\nMust also do (from the consequences review; max friction {}/5{}):\n{list}", self.max_axis(), if self.irreversible { ", irreversible" } else { "" })
    }
}

// ---- who reads the diff before it lands (card #618) -----------------------------------------

/// A review score at or above this holds the card for the orchestrator to read.
pub const READ_HOLD_AT: u8 = 4;
const REVIEW_AXIS: usize = 3;
const ROLLBACK_AXIS: usize = 4;
/// Why a card must wait for the orchestrator to read its diff; empty when it is common. Fail closed: no report, no flag and no paths
/// and a report without the flag count as sensitive. The rule is the report's own: review >= 4, or its auth/net/secrets/exec mark.
pub fn read_hold_reasons(report: Option<&Report>) -> Vec<String> {
    let Some(r) = report else { return vec!["there is no consequences report".into()] };
    let mut why = vec![];
    if r.axes[REVIEW_AXIS].score >= READ_HOLD_AT {
        why.push(format!("review {}/5", r.axes[REVIEW_AXIS].score));
    }
    match r.sensitive {
        None => why.push("the report has no sensitivity flag".into()),
        Some(true) => why.push("the report flags it sensitive".into()),
        Some(false) => {}
    }
    why
}

/// The marker of the structured decision: `leu o diff <card>: <what was decided>`.
pub const READ_MARK: &str = "leu o diff";

/// Whether a decision asks to keep the card out of the base branch: it begins with this word.
pub fn asks_to_hold(text: &str) -> bool {
    const HOLD: &str = "segurar";
    let t = text.trim_start();
    t.get(..HOLD.len()).is_some_and(|h| h.eq_ignore_ascii_case(HOLD)) && !t[HOLD.len()..].starts_with(char::is_alphanumeric)
}

/// The text to log with `board_decide` for the card written `code` (the decision after the colon).
pub fn read_record(code: &str, decision: &str) -> String {
    format!("{READ_MARK} {code}: {}", decision.trim())
}

/// The card and the decision of a `leu o diff <card>: <decision>` record, the card in any form `code::parse` reads; `None` for any other text, an empty decision included.
pub fn parse_read_record(text: &str) -> Option<(crate::code::CardRef, &str)> {
    let t = text.trim_start();
    let head = t.get(..READ_MARK.len()).filter(|h| h.eq_ignore_ascii_case(READ_MARK))?;
    let (card, decision) = t[head.len()..].split_once(':')?;
    let decision = decision.trim();
    (!decision.is_empty()).then(|| crate::code::parse(card).map(|card| (card, decision)))?
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    Proceed,
    /// Stop in `needs_you` with this question.
    Ask(String),
}

/// Whether a card may start. `acknowledged`: the user (or, later, FSD's council, ADR 0029)
/// already answered for this revision.
pub fn gate(report: &Report, enabled: bool, acknowledged: bool) -> Gate {
    if !enabled || acknowledged || !(report.irreversible || report.max_axis() >= GATE_AT) {
        Gate::Proceed
    } else {
        Gate::Ask(report.summary())
    }
}

/// Cache key of the spec pass: changes with the title or the spec.
pub fn spec_rev(title: &str, spec: &str) -> String {
    rev("spec", &[title, spec])
}

/// Additional inputs to a spec report, captured at a single board/repository revision.
pub fn context_rev(base: &str, board: &[String], adrs: &[String]) -> String {
    rev("context", &[base, &rev("board", &board.iter().map(String::as_str).collect::<Vec<_>>()), &rev("adrs", &adrs.iter().map(String::as_str).collect::<Vec<_>>())])
}

/// Cache key of the pre-integrate pass: changes with the diff.
pub fn diff_rev(diff: &str) -> String {
    rev("diff", &[diff])
}

fn rev(kind: &str, parts: &[&str]) -> String {
    let mut h = Sha256::new();
    h.update(kind);
    for p in parts {
        h.update([0]);
        h.update(p);
    }
    let mut out = String::with_capacity(16);
    for byte in h.finalize().iter().take(8) {
        write!(&mut out, "{byte:02x}").expect("writing to a String cannot fail");
    }
    out
}

/// What the model sees besides the card.
#[derive(Clone, Debug, Default)]
pub struct Input {
    pub title: String,
    pub spec: String,
    /// Other running cards: "#id title (branch) touches a, b".
    pub board: Vec<String>,
    pub adrs: Vec<String>,
    /// Pre-integrate pass: the unified diff (truncated by the caller) and the blast radius audit.
    pub diff: Option<String>,
    pub blast: Option<String>,
}

pub fn build_prompt(i: &Input) -> String {
    let list = |v: &[String]| if v.is_empty() { "none".to_string() } else { v.iter().map(|s| format!("- {s}")).collect::<Vec<_>>().join("\n") };
    let stage = if i.diff.is_some() { "the finished change (diff below)" } else { "a planned change (no code yet)" };
    let code = match (&i.diff, &i.blast) {
        (Some(d), b) => format!("\n\nDiff:\n{d}\n\nBlast radius facts:\n{}", b.as_deref().unwrap_or("none")),
        _ => String::new(),
    };
    format!(
        "You assess the consequences of {stage} on a software project. Answer with ONE JSON object and nothing else:
{{\"line\":\"...\",
 \"affected\":[{{\"who\":\"users\",\"how\":\"...\"}}],
 \"friction\":{{\"breaking\":{{\"score\":0,\"reason\":\"...\"}},\"ux\":{{\"score\":0,\"reason\":\"...\"}},\"coordination\":{{\"score\":0,\"reason\":\"...\"}},\"review\":{{\"score\":0,\"reason\":\"...\"}},\"rollback\":{{\"score\":0,\"reason\":\"...\"}}}},
 \"mitigations\":[\"...\"],\"irreversible\":false,\"sensitive\":false}}
line: one plain sentence of at most 140 characters, in the language of the card, for the owner of the project, who reads no code: who feels this change and what can go wrong. No scores, file names or jargon, and not whether it can be undone.
Scores are integers 0 (none) to 5 (severe); every reason is one short line.
affected: users, features and screens, dependent projects, running cards that overlap, existing user data/settings/transcripts, people who must act.
breaking = breaking change or migration; ux = disruption to users; coordination = clashes with running cards or people; review = review/test effort; rollback = how hard it is to undo. irreversible = true only if it cannot be undone (data loss, published, sent).
sensitive = true if the change touches authentication or authorization, the network (listeners, sockets, pairing, protocols), secrets or credentials, or running commands remotely; false otherwise.

Card: {title}
Spec:
{spec}

Running cards:
{board}

ADRs:
{adrs}{code}",
        title = i.title,
        spec = if i.spec.is_empty() { "(none)" } else { &i.spec },
        board = list(&i.board),
        adrs = list(&i.adrs),
    )
}

/// Finds the first JSON object in model text (fences and chatter around it are fine), clamps
/// scores to 0–5 and rejects anything that is not a report: all five axes must be present.
pub fn parse(text: &str) -> Option<Report> {
    objects(text).iter().find_map(report)
}

const SCORE_KEYS: [&str; 5] = ["friction.breaking.score", "friction.ux.score", "friction.coordination.score", "friction.review.score", "friction.rollback.score"];
const REASON_KEYS: [&str; 5] = ["friction.breaking.reason", "friction.ux.reason", "friction.coordination.reason", "friction.review.reason", "friction.rollback.reason"];

/// The first key a rejected reply lacks (for logs); `None` when every key is present, so a
/// rejection then came from a bad value rather than a missing key.
pub fn missing_key(v: &Value) -> Option<&'static str> {
    if v.get("affected").is_none() {
        return Some("affected");
    }
    let Some(f) = v.get("friction") else { return Some("friction") };
    for (i, name) in AXES.iter().enumerate() {
        let Some(a) = f.get(name) else { return Some(name) };
        if a.get("score").is_none() {
            return Some(SCORE_KEYS[i]);
        }
        if a.get("reason").is_none() {
            return Some(REASON_KEYS[i]);
        }
    }
    if v.get("mitigations").is_none() {
        return Some("mitigations");
    }
    v.get("irreversible").is_none().then_some("irreversible")
}

/// `missing_key` for raw model text: the first JSON object in it that lacks a key.
pub fn missing_key_in(text: &str) -> Option<&'static str> {
    objects(text).first().and_then(missing_key)
}

fn report(v: &Value) -> Option<Report> {
    let f = v.get("friction")?;
    let mut axes: [Axis; 5] = Default::default();
    for (slot, name) in axes.iter_mut().zip(AXES) {
        let a = f.get(name)?;
        let n = a.get("score").and_then(|s| s.as_f64().or_else(|| s.as_str().and_then(|t| t.trim().parse().ok())))?;
        if !n.is_finite() {
            return None;
        }
        slot.score = n.round().clamp(0., 5.) as u8;
        slot.reason = a.get("reason")?.as_str()?.split_whitespace().collect::<Vec<_>>().join(" ");
        if slot.reason.is_empty() {
            return None;
        }
    }
    let affected = v.get("affected")?.as_array()?.iter().map(|x| {
        let who = x.get("who")?.as_str()?.trim();
        let how = x.get("how")?.as_str()?.trim();
        (!who.is_empty() && !how.is_empty()).then(|| Affected { who: who.into(), how: how.into() })
    }).collect::<Option<Vec<_>>>()?;
    let mitigations = v.get("mitigations")?.as_array()?.iter().map(|x| {
        let s = x.as_str()?.trim();
        (!s.is_empty()).then(|| s.to_string())
    }).collect::<Option<Vec<_>>>()?;
    let irreversible = v.get("irreversible")?.as_bool()?;
    let sensitive = v.get("sensitive").and_then(Value::as_bool);
    let line = v.get("line").and_then(Value::as_str).map(|l| crate::text::cut_chars(&l.split_whitespace().collect::<Vec<_>>().join(" "), 200)).filter(|l| !l.is_empty());
    Some(Report { affected, axes, mitigations, irreversible, sensitive, line })
}

/// Every balanced `{…}` in the text that parses as a JSON object.
fn objects(text: &str) -> Vec<Value> {
    let mut found = vec![];
    let b = text.as_bytes();
    let mut from = 0;
    while let Some(s) = text[from..].find('{').map(|i| i + from) {
        let (mut depth, mut in_str, mut esc) = (0, false, false);
        for (k, &c) in b[s..].iter().enumerate() {
            match (in_str, c) {
                (true, _) if esc => esc = false,
                (true, b'\\') => esc = true,
                (true, b'"') => in_str = false,
                (false, b'"') => in_str = true,
                (false, b'{') => depth += 1,
                (false, b'}') => {
                    depth -= 1;
                    if depth == 0 {
                        if let Ok(v @ Value::Object(_)) = serde_json::from_str(&text[s..=s + k]) {
                            found.push(v);
                        }
                        break;
                    }
                }
                _ => {}
            }
        }
        from = s + 1;
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"affected":[{"who":"users","how":"new screen"}],"friction":{"breaking":{"score":1,"reason":"a"},"ux":{"score":2,"reason":"b"},"coordination":{"score":0,"reason":"c"},"review":{"score":3,"reason":"d"},"rollback":{"score":1,"reason":"e"}},"mitigations":["flag it"],"irreversible":false}"#;

    fn with(scores: [u8; 5], irreversible: bool) -> Report {
        let mut r = parse(GOOD).unwrap();
        for (a, s) in r.axes.iter_mut().zip(scores) {
            a.score = s;
        }
        r.irreversible = irreversible;
        r
    }

    #[test]
    fn missing_key_names_the_absent_key() {
        let mut v: Value = serde_json::from_str(GOOD).unwrap();
        assert_eq!(missing_key(&v), None);
        v["friction"]["ux"].as_object_mut().unwrap().remove("reason");
        assert_eq!(missing_key(&v), Some("friction.ux.reason"));
        v.as_object_mut().unwrap().remove("irreversible");
        assert_eq!(missing_key(&v), Some("friction.ux.reason"));
        let v: Value = serde_json::from_str(GOOD.replace(",\"irreversible\":false", "").as_str()).unwrap();
        assert_eq!(missing_key(&v), Some("irreversible"));
        assert_eq!(missing_key_in(r#"{"affected":[]"#), None);
    }

    #[test]
    fn parses_plain_fenced_and_chatty_json() {
        let r = parse(GOOD).unwrap();
        assert_eq!((r.axes[1].score, r.axes[1].reason.as_str()), (2, "b"));
        assert_eq!(r.affected[0].who, "users");
        assert_eq!(r.mitigations, ["flag it"]);
        assert_eq!(parse(&format!("Sure!\n```json\n{GOOD}\n```\nHope it helps {{")), Some(r.clone()));
        assert_eq!(parse(&format!("{{\"note\":\"x\"}} then {GOOD}")), Some(r));
    }

    #[test]
    fn normalizes_axis_reasons_to_one_line() {
        let t = GOOD.replace("\"reason\":\"a\"", "\"reason\":\"a\\n  short reason\"");
        assert_eq!(parse(&t).unwrap().axes[0].reason, "a short reason");
    }

    #[test]
    fn clamps_scores_and_accepts_string_numbers() {
        let t = GOOD.replace("\"score\":3", "\"score\":9").replace("\"score\":0", "\"score\":-4").replace("\"score\":2", "\"score\":\"4\"");
        let r = parse(&t).unwrap();
        assert_eq!([r.axes[1].score, r.axes[2].score, r.axes[3].score], [4, 0, 5]);
    }

    #[test]
    fn garbage_is_rejected() {
        for t in [
            "",
            "no json here",
            "{",
            "[1,2]",
            "{\"friction\":{}}",
            "{\"friction\":{\"breaking\":{\"score\":\"high\"}}}",
            &GOOD.replace("\"score\":1,\"reason\":\"e\"", "\"score\":\"NaN\",\"reason\":\"e\""),
            &GOOD.replace("\"rollback\":{\"score\":1,\"reason\":\"e\"}", "\"x\":1"),
            &GOOD.replace("\"reason\":\"e\"", "\"reason\":\" \""),
            &GOOD.replace("\"how\":\"new screen\"", "\"who\":\"users\""),
            &GOOD.replace(",\"irreversible\":false", ""),
        ] {
            assert_eq!(parse(t), None, "{t}");
        }
    }

    #[test]
    fn badge_follows_the_max_axis() {
        for (s, b) in [([0; 5], Badge::Low), ([1, 0, 1, 0, 0], Badge::Low), ([0, 2, 0, 0, 0], Badge::Medium), ([3, 3, 0, 0, 0], Badge::Medium), ([0, 0, 0, 0, 4], Badge::High), ([5; 5], Badge::High)] {
            assert_eq!(with(s, false).badge(), b, "{s:?}");
        }
        assert_eq!(with([0; 5], true).badge(), Badge::High, "irreversible");
    }

    #[test]
    fn a_report_says_in_words_what_weighs_and_whether_it_comes_back() {
        assert_eq!(with([1, 1, 0, 0, 1], false).worst(), None);
        assert_eq!(with([0, 3, 3, 1, 0], false).worst(), Some("ux"), "the first on a tie");
        assert_eq!([with([0; 5], true), with([0, 0, 0, 0, 3], false), with([5, 5, 5, 5, 2], false)].map(|r| r.back()), [Back::No, Back::Hard, Back::Yes]);
        // An older report has no sentence, and a new one begins with it.
        assert_eq!(parse(GOOD).unwrap().line, None);
        let said = parse(&GOOD.replacen('{', r#"{"line":" Quem compra\n procura o botão. ","#, 1)).unwrap();
        assert_eq!(said.line.as_deref(), Some("Quem compra procura o botão."));
        assert!(said.summary().starts_with("Quem compra procura o botão. Consequences: breaking 1/5"));
        assert_eq!(serde_json::from_str::<Report>(&serde_json::to_string(&said).unwrap()).unwrap(), said);
        assert!(build_prompt(&Input::default()).contains("\"line\":\"...\""));
    }

    #[test]
    fn gate_stops_high_or_irreversible_unless_off_or_acknowledged() {
        let high = with([0, 0, 4, 0, 0], false);
        assert!(matches!(gate(&high, true, false), Gate::Ask(q) if q.contains("coordination 4/5")));
        assert_eq!(gate(&high, false, false), Gate::Proceed, "setting off");
        assert_eq!(gate(&high, true, true), Gate::Proceed, "answered");
        assert!(matches!(gate(&with([0; 5], true), true, false), Gate::Ask(_)));
        assert_eq!(gate(&with([3; 5], false), true, false), Gate::Proceed);
    }

    #[test]
    fn revisions_track_content_and_kind() {
        assert_eq!(spec_rev("a", "b"), spec_rev("a", "b"));
        assert_ne!(spec_rev("a", "b"), spec_rev("a", "c"));
        assert_ne!(spec_rev("ab", ""), spec_rev("a", "b"), "parts are separated");
        assert_ne!(spec_rev("x", ""), diff_rev("x"));
        assert_ne!(diff_rev("x"), diff_rev("y"));
    }

    #[test]
    fn context_revisions_change_with_other_work_and_adr_text() {
        let board = vec!["#2 building feature at old-tip".into()];
        let adrs = vec!["ADR 1 keep it off by default".into()];
        let before = context_rev("base", &board, &adrs);
        assert_ne!(before, context_rev("base", &["#2 ready feature at new-tip".into()], &adrs));
        assert_ne!(before, context_rev("base", &board, &["ADR 1 superseded".into()]));
        assert_ne!(before, context_rev("new-base", &board, &adrs));
    }

    #[test]
    fn prompt_and_brief_carry_their_inputs() {
        let i = Input { title: "T".into(), spec: "S".into(), board: vec!["#2 other".into()], adrs: vec!["ADR 1".into()], diff: Some("+x".into()), blast: Some("risk".into()) };
        let p = build_prompt(&i);
        assert!(["Card: T", "#2 other", "ADR 1", "Diff:\n+x", "risk"].iter().all(|s| p.contains(s)));
        for name in AXES {
            assert!(p.contains(&format!("\"{name}\":{{\"score\":0,\"reason\":\"...\"}}")));
        }
        assert!(!build_prompt(&Input::default()).contains("Diff:"));
        assert!(parse(GOOD).unwrap().brief_block().contains("- flag it"));
        assert!(parse(GOOD).unwrap().brief_block().contains("Must also do (from the consequences review"));
        assert_eq!(Report::default().brief_block(), "");
    }

    fn common() -> Report {
        let mut r = parse(GOOD).unwrap();
        r.sensitive = Some(false);
        r
    }

    #[test]
    fn a_common_report_does_not_hold_the_card() {
        assert_eq!(read_hold_reasons(Some(&common())), Vec::<String>::new());
    }

    #[test]
    fn the_hold_fails_closed_and_follows_the_report() {
        assert_eq!(read_hold_reasons(None).len(), 1, "no report");
        let mut r = common();
        r.sensitive = None;
        assert!(read_hold_reasons(Some(&r))[0].contains("no sensitivity flag"));
        let mut r = common();
        r.axes[REVIEW_AXIS].score = 4;
        assert!(read_hold_reasons(Some(&r))[0].contains("review 4/5"));
        let mut r = common();
        r.sensitive = Some(true);
        assert!(read_hold_reasons(Some(&r))[0].contains("sensitive"));
    }

    #[test]
    fn the_sensitive_flag_is_optional_in_a_reply_and_in_stored_json() {
        assert_eq!(parse(GOOD).unwrap().sensitive, None);
        assert_eq!(parse(&GOOD.replace("\"irreversible\":false", "\"irreversible\":false,\"sensitive\":true")).unwrap().sensitive, Some(true));
        let old = r#"{"affected":[],"axes":[{"score":0,"reason":""},{"score":0,"reason":""},{"score":0,"reason":""},{"score":0,"reason":""},{"score":0,"reason":""}],"mitigations":[],"irreversible":false}"#;
        assert_eq!(serde_json::from_str::<Report>(old).unwrap().sensitive, None);
    }

    #[test]
    fn the_read_record_is_structured() {
        let card = |code: Option<&str>, id| crate::code::CardRef { code: code.map(str::to_string), id };
        assert_eq!(parse_read_record(&read_record("ZED-618", "  ok to land ")), Some((card(Some("ZED"), 618), "ok to land")));
        assert_eq!(parse_read_record("Leu o diff #7: fine"), Some((card(None, 7), "fine")), "the records written before the codes");
        for bad in ["leu o diff", "leu o diff #7", "leu o diff #7:  ", "leu o diff Z-7: x", "leu o diff #x: y", "decided to ship", ""] {
            assert_eq!(parse_read_record(bad), None, "{bad}");
        }
    }
}
