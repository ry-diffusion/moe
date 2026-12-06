//! FSD council (ADR 0029, card #152). Pure parts: the guardrails, the prompts, the tolerant
//! parsers, the tally and the budget. The model calls, storage and triggers live in the app.
//!
//! Flow: a framing call turns the open question into 2–4 lettered options (one marked
//! conservative); three members answer independently, see each other once, then vote.

use serde::Deserialize;
use serde_json::Value;
use std::fmt::Write as _;

/// A vote below this confidence counts as low; a council whose winning side is low falls back
/// to the conservative option.
pub const LOW_CONFIDENCE: u8 = 50;
/// Default daily token budget per project (estimated: prompt and answer chars / 4).
pub const DEFAULT_BUDGET: i64 = 200_000;

pub const ROLES: [&str; 3] = ["product", "engineering", "risk"];

/// Questions the council never decides (ADR 0029): irreversible or outward-facing actions.
/// Matched on lowercase text, English and Portuguese. Deliberately broad: a false hit only
/// leaves the question with the user.
const GUARDED: [(&str, &[&str]); 7] = [
    ("a command that publishes, writes remotely or deletes", &["git push", "git reset --hard", "git clean", "git branch -d", "git tag", "gh pr merge", "gh release", "gh api", "gh repo", "npm publish", "cargo publish", "pnpm publish", "yarn publish", "docker push", "curl -x", "curl --request", "curl -d", "curl --data", "curl -f", "curl --form", "curl -t", "wget --post", "ssh ", "scp ", "rsync ", "rm ", "rmdir", "unlink", "shred", "sudo ", "kubectl", "terraform apply", "mkfs", "dd if="]),
    ("publishing or pushing to main", &["push to main", "force push", "force-push", "publish", "release to", "deploy to prod", "to production", "em produção", "publicar", "lançar"]),
    ("deleting data or worktrees", &["delete", "drop table", "rm -rf", "wipe", "destroy", "apagar", "excluir", "deletar", "remove the worktree", "remover worktree"]),
    ("spending money", &["billing", "payment", "pay for", "purchase", "subscription", "spend money", "paid plan", "pagamento", "cobrança", "assinatura", "comprar"]),
    ("contacting people", &["send an email", "send email", "send a message", "whatsapp", "post to slack", "tweet", "contact the", "email the", "enviar e-mail", "enviar email", "mandar mensagem"]),
    ("secrets and credentials", &["secret", "credential", "password", "api key", "api_key", "private key", "senha", "segredo", "credencial", "token de acesso"]),
    ("a real user document", &["user document", "customer data", "real data", "production data", "documento do usuário", "dados de clientes", "dados reais"]),
];

/// Why the council must not decide `text`, if so.
pub fn guardrail(text: &str) -> Option<&'static str> {
    let t = text.to_lowercase();
    GUARDED.iter().find(|(_, words)| words.iter().any(|w| starts_a_word(&t, w))).map(|(why, _)| *why)
}

/// `w` appears where a word begins: "rm " must not match "perform ", nor "ssh " "refresh ".
fn starts_a_word(t: &str, w: &str) -> bool {
    t.match_indices(w).any(|(i, _)| t[..i].chars().next_back().is_none_or(|c| !c.is_alphanumeric()))
}

/// Tools whose permission prompt the council may answer: they only read, or edit files in the
/// worktree. Everything else (Bash, network, MCP tools) stays with the user, default-deny.
pub fn permission_eligible(tool: &str) -> bool {
    matches!(tool, "Read" | "Glob" | "Grep" | "LS" | "Edit" | "MultiEdit" | "Write" | "NotebookEdit" | "TodoWrite")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opt {
    pub letter: char,
    pub text: String,
    pub conservative: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Framing {
    pub options: Vec<Opt>,
    /// The framer saw an irreversible or outward-facing option: the user decides.
    pub guarded: bool,
}

impl Framing {
    pub fn conservative(&self) -> char {
        self.options.iter().find(|o| o.conservative).or(self.options.first()).map_or('A', |o| o.letter)
    }

    pub fn text(&self, letter: char) -> &str {
        self.options.iter().find(|o| o.letter == letter).map_or("", |o| o.text.as_str())
    }
}

pub struct Question<'a> {
    pub card_title: &'a str,
    pub card_spec: &'a str,
    pub question: &'a str,
    pub adrs: &'a [String],
}

fn context(q: &Question) -> String {
    let adrs = q.adrs.iter().map(|a| format!("- {a}")).collect::<Vec<_>>().join("\n");
    format!("Card: {}\nSpec: {}\n\nOpen question:\n{}\n\nAccepted ADRs (they bind every option):\n{adrs}", q.card_title, q.card_spec, q.question)
}

fn json_only(shape: &str) -> String {
    format!("Reply with one JSON object and nothing else, shaped exactly like {shape}")
}

pub fn framing_prompt(q: &Question) -> String {
    format!(
        "You frame an open question for a council that decides it. Turn it into 2 to 4 distinct options lettered A, B, C, D. Mark exactly one option conservative: reversible, smaller, closest to the existing ADRs. If any option is irreversible or outward-facing (pushing to main or publishing, deleting user data or worktrees with changes, spending money, contacting people, secrets, a real user document) set \"guarded\" to true.\n\n{}\n\n{}",
        context(q),
        json_only(r#"{"options":[{"letter":"A","text":"...","conservative":true}],"guarded":false}"#)
    )
}

fn json(text: &str) -> Option<Value> {
    let (start, end) = (text.find('{')?, text.rfind('}')?);
    serde_json::from_str(text.get(start..=end)?).ok()
}

pub fn parse_framing(text: &str) -> Option<Framing> {
    let v = json(text)?;
    let options: Vec<Opt> = v["options"]
        .as_array()?
        .iter()
        .filter_map(|o| Some(Opt { letter: o["letter"].as_str()?.trim().chars().next()?.to_ascii_uppercase(), text: o["text"].as_str()?.trim().to_owned(), conservative: o["conservative"].as_bool().unwrap_or(false) }))
        .collect();
    let mut letters: Vec<char> = options.iter().map(|o| o.letter).collect();
    letters.sort_unstable();
    letters.dedup();
    if !(2..=4).contains(&options.len()) || letters.len() != options.len() || options.iter().any(|o| !('A'..='D').contains(&o.letter) || o.text.is_empty()) {
        return None;
    }
    Some(Framing { options, guarded: v["guarded"].as_bool().unwrap_or(false) })
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
pub struct Answer {
    pub choice: char,
    pub rationale: String,
    /// 0–100.
    pub confidence: u8,
}

fn options_block(f: &Framing) -> String {
    f.options.iter().map(|o| format!("{}) {}{}", o.letter, o.text, if o.conservative { " (conservative)" } else { "" })).collect::<Vec<_>>().join("\n")
}

/// `role` is one of [`ROLES`]; `others`: the other members' round-one answers (rebuttal round).
pub fn member_prompt(role: &str, q: &Question, f: &Framing, others: &[(String, Answer)]) -> String {
    let lens = match role {
        "product" => "You speak for the product: what the user needs, scope, and what is worth the cost.",
        "engineering" => "You speak for engineering: feasibility, maintainability, fit with the code and the ADRs.",
        _ => "You speak for risk: what can go wrong, what cannot be undone, who is affected.",
    };
    let mut p = format!("You are the {role} member of a 3-member council. {lens}\n\n{}\n\nOptions:\n{}\n", context(q), options_block(f));
    if !others.is_empty() {
        p.push_str("\nRebuttal round. The other members answered:\n");
        for (r, a) in others {
            let _ = writeln!(p, "- {r}: {} (confidence {}): {}", a.choice, a.confidence, a.rationale);
        }
        p.push_str("Keep or change your choice after weighing them; this is your final vote.\n");
    }
    let _ = write!(p, "\n{}", json_only(r#"{"choice":"A","rationale":"one or two sentences","confidence":0-100}"#));
    p
}

/// A member's answer; a letter outside the options is rejected.
pub fn parse_answer(text: &str, f: &Framing) -> Option<Answer> {
    let v = json(text)?;
    let choice = v["choice"].as_str()?.trim().chars().next()?.to_ascii_uppercase();
    if !f.options.iter().any(|o| o.letter == choice) {
        return None;
    }
    let confidence = v["confidence"].as_f64()?.clamp(0.0, 100.0) as u8;
    Some(Answer { choice, rationale: v["rationale"].as_str().unwrap_or_default().trim().to_owned(), confidence })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub choice: char,
    /// Why it is this option: "majority", "tie", "low confidence".
    pub basis: &'static str,
    /// The votes that did not go to the winner: (role, answer).
    pub dissent: Vec<(String, Answer)>,
}

/// The majority wins. On a tie or when the winning side's mean confidence is low, the
/// conservative option wins. With fewer than two votes there is no council: `None`.
pub fn tally(votes: &[(String, Answer)], f: &Framing) -> Option<Verdict> {
    if votes.len() < 2 {
        return None;
    }
    let count = |c: char| votes.iter().filter(|(_, a)| a.choice == c).count();
    let top = f.options.iter().map(|o| count(o.letter)).max()?;
    let leaders: Vec<char> = f.options.iter().filter(|o| count(o.letter) == top).map(|o| o.letter).collect();
    let (choice, basis) = match leaders.as_slice() {
        [one] if top * 2 > votes.len() => {
            let side: Vec<u32> = votes.iter().filter(|(_, a)| a.choice == *one).map(|(_, a)| u32::from(a.confidence)).collect();
            if side.iter().sum::<u32>() / side.len() as u32 >= u32::from(LOW_CONFIDENCE) { (*one, "majority") } else { (f.conservative(), "low confidence") }
        }
        _ => (f.conservative(), "tie"),
    };
    let dissent = votes.iter().filter(|(_, a)| a.choice != choice).cloned().collect();
    Some(Verdict { choice, basis, dissent })
}

/// The "decided by council" record (card note, or an ADR body for a large one).
pub fn record(q: &Question, f: &Framing, votes: &[(String, Answer)], v: &Verdict) -> String {
    let mut s = format!("Decided by council: {}) {} [{}]\nQuestion: {}\n", v.choice, f.text(v.choice), v.basis, q.question);
    for (role, a) in votes {
        let _ = writeln!(s, "- {role}: {}) {} (confidence {})", a.choice, a.rationale, a.confidence);
    }
    if v.dissent.is_empty() {
        s.push_str("Dissent: none\n");
    } else {
        let _ = writeln!(s, "Dissent: {}", v.dissent.iter().map(|(r, a)| format!("{r} chose {}", a.choice)).collect::<Vec<_>>().join(", "));
    }
    s
}

/// Rough token cost of a call: prompt and answer, 4 chars a token.
pub fn tokens(prompt: &str, answer: &str) -> i64 {
    ((prompt.len() + answer.len()) / 4) as i64
}

/// Whether a council (about 7 calls) still fits the day's budget.
pub fn within_budget(spent: i64, budget: i64, estimate: i64) -> bool {
    spent + estimate <= budget
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Engine {
    Claude,
    Codex,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub role: &'static str,
    pub engine: Engine,
    /// Empty: the engine's own default.
    pub model: String,
}

/// The default roster with the project's picks applied: `pick(role)` is (engine, model) or None for the default.
/// A pick whose CLI is missing keeps the default.
pub fn roster_with(claude: bool, codex: bool, pick: impl Fn(&str) -> Option<(Engine, String)>) -> Vec<Member> {
    let mut members = roster(claude, codex);
    for m in &mut members {
        if let Some((engine, model)) = pick(m.role).filter(|(e, _)| match e { Engine::Claude => claude, Engine::Codex => codex }) {
            m.engine = engine;
            m.model = model;
        }
    }
    members
}

/// Mixed agents when both CLIs exist; otherwise one agent with different models per role.
pub fn roster(claude: bool, codex: bool) -> Vec<Member> {
    let m = |role, engine, model: &str| Member { role, engine, model: model.into() };
    match (claude, codex) {
        (true, true) => vec![m("product", Engine::Claude, "sonnet"), m("engineering", Engine::Codex, ""), m("risk", Engine::Claude, "opus")],
        (true, false) => vec![m("product", Engine::Claude, "sonnet"), m("engineering", Engine::Claude, "opus"), m("risk", Engine::Claude, "haiku")],
        (false, true) => ROLES.iter().map(|&r| m(r, Engine::Codex, "")).collect(),
        (false, false) => vec![],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn framing() -> Framing {
        parse_framing(r#"noise {"options":[{"letter":"A","text":"ship it","conservative":false},{"letter":"b","text":"wait","conservative":true}],"guarded":false} tail"#).unwrap()
    }

    fn vote(role: &str, c: char, conf: u8) -> (String, Answer) {
        (role.into(), Answer { choice: c, rationale: "r".into(), confidence: conf })
    }

    #[test]
    fn guardrails_keep_irreversible_and_outward_actions_with_the_user() {
        for t in ["Push to main now?", "Delete the worktree with changes", "rotate the API key", "Enviar e-mail aos clientes", "pay for the paid plan"] {
            assert!(guardrail(t).is_some(), "{t}");
        }
        assert!(guardrail("Should the list be sorted by date or by name?").is_none());
    }

    #[test]
    fn command_level_guardrails_catch_publishing_remote_writes_and_deletes() {
        for t in ["The worker asks to run the tool Bash on: git push origin main", "gh pr merge 5 --squash", "gh release create v1", "git reset --hard HEAD~3", "npm publish", "curl -X POST https://x.test", "curl --data a=b https://x", "rm foo.txt", "ssh host ls", "wget --post-data=a https://x"] {
            assert!(guardrail(t).is_some(), "{t}");
        }
        assert!(guardrail("The worker asks to run the tool Read on: src/main.rs").is_none());
        assert!(guardrail("perform a full rewrite; the platform transform stays; refresh the cache").is_none(), "only where a word begins");
        assert!(guardrail("then `rm -rf target` and (ssh host)").is_some());
    }

    #[test]
    fn only_read_and_local_edit_tools_are_eligible_for_the_council() {
        assert!(permission_eligible("Edit") && permission_eligible("Read"));
        assert!(!permission_eligible("Bash") && !permission_eligible("WebFetch") && !permission_eligible("mcp__x__post"));
    }

    #[test]
    fn framing_needs_two_to_four_distinct_lettered_options() {
        assert_eq!(framing().conservative(), 'B');
        assert!(parse_framing(r#"{"options":[{"letter":"A","text":"x"}]}"#).is_none());
        assert!(parse_framing(r#"{"options":[{"letter":"A","text":"x"},{"letter":"A","text":"y"}]}"#).is_none());
        assert!(parse_framing("no json").is_none());
        let g = parse_framing(r#"{"options":[{"letter":"A","text":"x"},{"letter":"B","text":"y"}],"guarded":true}"#).unwrap();
        assert!(g.guarded && g.conservative() == 'A', "no conservative mark: the first option");
    }

    #[test]
    fn an_answer_must_pick_an_existing_option() {
        let f = framing();
        assert_eq!(parse_answer(r#"{"choice":"a","rationale":"why","confidence":80}"#, &f).unwrap().choice, 'A');
        assert!(parse_answer(r#"{"choice":"C","rationale":"","confidence":80}"#, &f).is_none());
        assert_eq!(parse_answer(r#"{"choice":"A","confidence":900}"#, &f).unwrap().confidence, 100);
    }

    #[test]
    fn majority_wins_with_dissent_recorded() {
        let f = framing();
        let v = tally(&[vote("product", 'A', 80), vote("engineering", 'A', 70), vote("risk", 'B', 90)], &f).unwrap();
        assert_eq!((v.choice, v.basis, v.dissent.len()), ('A', "majority", 1));
        assert!(record(&Question { card_title: "t", card_spec: "s", question: "q?", adrs: &[] }, &f, &[vote("risk", 'B', 90)], &v).contains("Dissent: risk chose B"));
    }

    #[test]
    fn a_tie_or_low_confidence_picks_the_conservative_option() {
        let f = framing();
        assert_eq!(tally(&[vote("product", 'A', 90), vote("risk", 'B', 90)], &f).unwrap().basis, "tie");
        assert_eq!(tally(&[vote("product", 'A', 90), vote("risk", 'B', 90)], &f).unwrap().choice, 'B');
        let low = tally(&[vote("product", 'A', 30), vote("engineering", 'A', 40), vote("risk", 'B', 90)], &f).unwrap();
        assert_eq!((low.choice, low.basis), ('B', "low confidence"));
        assert!(tally(&[vote("product", 'A', 90)], &f).is_none(), "one vote is not a council");
    }

    #[test]
    fn the_roster_mixes_agents_and_degrades_to_one() {
        assert_eq!(roster(true, true).iter().map(|m| m.engine).collect::<Vec<_>>(), [Engine::Claude, Engine::Codex, Engine::Claude]);
        assert_eq!(roster(true, false).len(), 3);
        assert_eq!(roster(false, false), vec![]);
    }

    #[test]
    fn picks_replace_a_role_only_when_its_cli_exists() {
        let pick = |role: &str| (role == "engineering").then(|| (Engine::Claude, "opus".to_string()));
        let r = roster_with(true, true, pick);
        assert_eq!((r[1].engine, r[1].model.as_str()), (Engine::Claude, "opus"));
        assert_eq!(r[0], roster(true, true)[0], "other roles keep the default");
        let codex_pick = |_: &str| Some((Engine::Codex, String::new()));
        assert_eq!(roster_with(true, false, codex_pick), roster(true, false), "no codex CLI: defaults stay");
    }

    #[test]
    fn the_budget_caps_a_council() {
        assert!(within_budget(100, 1000, 900));
        assert!(!within_budget(101, 1000, 900));
    }
}
