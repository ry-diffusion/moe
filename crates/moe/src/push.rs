//! Optional push to the phone (ntfy) for what needs the person away from the Mac: a card that
//! reached `needs_you`, and one line a day on what landed. Off unless a topic URL is set in
//! Settings. The URL is a secret (anyone holding it can read the topic): it is never logged, never
//! in an error and never in the process arguments. The payload is only card number + short title +
//! "precisa de você" (the repo is public, the work is private): never spec, code or notes.
//!
//! `decide` is the pure rule (batching + one push per card per hour), `push` the no-op-when-off send.

use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::Mutex;

/// A card is pushed at most once in this many seconds.
pub const PER_CARD_SECS: u64 = 3600;
/// The summary goes out once in this many seconds.
pub const SUMMARY_SECS: u64 = 86_400;
const MAX_LINES: usize = 5;
const TITLE_CHARS: usize = 60;

/// The configured topic URL (already validated), set from Settings.
static URL: Mutex<Option<String>> = Mutex::new(None);

pub fn configure(url: Option<&str>) {
    let ok = url.map(str::trim).filter(|u| !u.is_empty()).filter(|u| valid_url(u).is_ok()).map(str::to_string);
    *URL.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = ok;
}

pub fn configured() -> bool {
    URL.lock().unwrap_or_else(std::sync::PoisonError::into_inner).is_some()
}

/// Why a topic URL is refused. Never carries the URL itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UrlError {
    #[error("the address is not an http(s) URL with a topic, like https://ntfy.sh/your-topic")]
    Shape,
    #[error("use https (plain http only for a self-hosted server on your own network)")]
    Insecure,
}

/// `https://host/topic`, or `http://` only for an explicit self-host address (loopback, private
/// network, `.local`, `.internal`).
pub fn valid_url(url: &str) -> Result<(), UrlError> {
    if url.chars().any(|c| c.is_whitespace() || c.is_control() || matches!(c, '"' | '\\')) {
        return Err(UrlError::Shape);
    }
    let (https, rest) = match (url.strip_prefix("https://"), url.strip_prefix("http://")) {
        (Some(r), _) => (true, r),
        (_, Some(r)) => (false, r),
        _ => return Err(UrlError::Shape),
    };
    let (host_port, path) = rest.split_once('/').ok_or(UrlError::Shape)?;
    let host = host_port.rsplit_once('@').map_or(host_port, |(_, h)| h);
    let host = host.rsplit_once(':').filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit())).map_or(host, |(h, _)| h);
    if host.is_empty() || path.trim_matches('/').is_empty() || path.contains(['?', '#']) {
        return Err(UrlError::Shape);
    }
    if !https && !self_hosted(host) {
        return Err(UrlError::Insecure);
    }
    Ok(())
}

fn self_hosted(host: &str) -> bool {
    let h = host.to_ascii_lowercase();
    if h == "localhost" || h.ends_with(".local") || h.ends_with(".internal") {
        return true;
    }
    let o: Vec<u8> = h.split('.').filter_map(|p| p.parse().ok()).collect();
    h.split('.').count() == 4 && o.len() == 4 && (o[0] == 127 || o[0] == 10 || (o[0] == 192 && o[1] == 168) || (o[0] == 172 && (16..32).contains(&o[1])))
}

/// What `decide` remembers between ticks.
#[derive(Default)]
pub struct State {
    primed: bool,
    waiting: HashSet<i64>,
    last_push: HashMap<i64, u64>,
}

fn short(title: &str) -> String {
    let t = title.split_whitespace().collect::<Vec<_>>().join(" ");
    match t.char_indices().nth(TITLE_CHARS) {
        Some((i, _)) => format!("{}…", &t[..i]),
        None => t,
    }
}

/// The only text that ever leaves the Mac about cards: code and short title (the caller joins them), "precisa de você".
pub fn message(cards: &[(i64, String)]) -> (String, String) {
    let line = |(_, t): &(i64, String)| format!("{} — precisa de você", short(t));
    let title = match cards {
        [_] => "Moe".to_string(),
        _ => format!("Moe: {} cards precisam de você", cards.len()),
    };
    let mut body: Vec<String> = cards.iter().take(MAX_LINES).map(line).collect();
    if cards.len() > MAX_LINES {
        body.push(format!("+{} outros", cards.len() - MAX_LINES));
    }
    (title, body.join("\n"))
}

/// Cards that newly entered `needs_you`, minus those pushed in the last hour, as one message.
/// The first call only learns what already waits at launch (not news).
pub fn decide(st: &mut State, now: u64, needs: &[(i64, String)]) -> Option<(String, String)> {
    let fresh: Vec<&(i64, String)> = needs.iter().filter(|(id, _)| !st.waiting.contains(id)).collect();
    st.waiting = needs.iter().map(|(id, _)| *id).collect();
    st.last_push.retain(|_, at| now.saturating_sub(*at) < PER_CARD_SECS);
    if !std::mem::replace(&mut st.primed, true) {
        return None;
    }
    let send: Vec<(i64, String)> = fresh.into_iter().filter(|(id, _)| !st.last_push.contains_key(id)).cloned().collect();
    if send.is_empty() {
        return None;
    }
    for (id, _) in &send {
        st.last_push.insert(*id, now);
    }
    Some(message(&send))
}

/// The daily line: a count only, no titles.
pub fn summary(done_last_day: usize) -> Option<(String, String)> {
    (done_last_day > 0).then(|| ("Moe".into(), format!("Resumo do dia: {done_last_day} {} concluído{}", if done_last_day == 1 { "card" } else { "cards" }, if done_last_day == 1 { "" } else { "s" })))
}

/// Whether the summary is due (`last` is the previous one, `None` before the first run).
pub fn summary_due(now: u64, last: Option<u64>) -> bool {
    last.is_some_and(|l| now.saturating_sub(l) >= SUMMARY_SECS)
}

/// Sends `title`/`body` to the configured topic off the calling thread. A no-op (returns false)
/// when push is not configured.
pub fn push(title: &str, body: &str) -> bool {
    let Some(url) = URL.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone() else { return false };
    let payload = payload(&url, title, body);
    std::thread::Builder::new().name("moe-push".into()).spawn(move || {
        let (url, json) = payload;
        match post(&url, &json) {
            Ok(()) => tracing::info!("push sent"),
            Err(why) => tracing::warn!(why, "push not delivered"),
        }
    }).expect("thread spawn");
    true
}

/// ntfy takes JSON at the server root with the topic inside: no header encoding for accents.
fn payload(url: &str, title: &str, body: &str) -> (String, String) {
    let (base, topic) = url.rsplit_once('/').map_or((url, ""), |(b, t)| (b, t));
    (format!("{base}/"), serde_json::json!({ "topic": topic, "title": title, "message": body }).to_string())
}

fn cfg(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n")
}

/// curl with the URL and body on stdin: nothing secret in the process arguments.
fn post(url: &str, json: &str) -> Result<(), String> {
    #[cfg(unix)]
    let (curl, null) = ("/usr/bin/curl", "/dev/null");
    #[cfg(windows)]
    let (curl, null) = ("curl.exe", "NUL");
    let mut cmd = Command::new(curl);
    cmd.args(["--silent", "--fail", "--max-time", "10", "--output", null, "--config", "-"]).stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
    moe_host::platform::configure_background_command(&mut cmd);
    let mut child = cmd.spawn().map_err(|_| "could not start curl".to_string())?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "url = \"{}\"", cfg(url));
        let _ = writeln!(stdin, "header = \"Content-Type: application/json\"");
        let _ = writeln!(stdin, "data = \"{}\"", cfg(json));
    }
    let out = child.wait_with_output().map_err(|_| "curl failed".to_string())?;
    if out.status.success() { Ok(()) } else { Err(format!("curl exit code {:?}", out.status.code())) }
}

fn now_secs() -> u64 {
    moe_db::now().max(0) as u64
}

/// Called by the notification poll (twice a second): pushes new `needs_you` cards and, once a
/// day, the summary. Cheap and silent when push is off.
pub fn tick(st: &mut State, needs: &[(i64, String)]) {
    if !configured() {
        st.waiting = needs.iter().map(|(id, _)| *id).collect();
        st.primed = true;
        return;
    }
    let now = now_secs();
    if let Some((t, b)) = decide(st, now, needs) {
        push(&t, &b);
    }
    if daily_gate(now) {
        // Database reads and the POST stay off the UI thread.
        std::thread::Builder::new().name("moe-push-daily".into()).spawn(move || daily(now)).expect("thread spawn");
    }
}

const SUMMARY_KEY: &str = "push_summary_at";

/// Looks at the summary at most every ten minutes.
fn daily_gate(now: u64) -> bool {
    static CHECKED: Mutex<u64> = Mutex::new(0);
    let mut c = CHECKED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if now.saturating_sub(*c) < 600 {
        return false;
    }
    *c = now;
    true
}

fn daily(now: u64) {
    let last = moe_host::store::setting(SUMMARY_KEY).and_then(|v| v.parse().ok());
    if last.is_none() {
        moe_host::store::set_setting("push summary", SUMMARY_KEY, &now.to_string());
        return;
    }
    if !summary_due(now, last) {
        return;
    }
    moe_host::store::set_setting("push summary", SUMMARY_KEY, &now.to_string());
    let since = now.saturating_sub(SUMMARY_SECS) as i64;
    let n = moe_host::store::read("cards", |db| db.cards(None)).unwrap_or_default().iter().filter(|c| c.lane == "done" && c.updated_at >= since).count();
    if let Some((t, b)) = summary(n) {
        push(&t, &b);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(id: i64, t: &str) -> (i64, String) {
        (id, t.to_string())
    }

    #[test]
    fn nothing_is_sent_when_unconfigured() {
        configure(None);
        assert!(!configured());
        assert!(!push("Moe", "#1 x — precisa de você"));
        configure(Some("   "));
        assert!(!push("Moe", "x"));
        configure(Some("not a url"));
        assert!(!configured(), "an invalid address is not kept");
    }

    #[test]
    fn launch_is_silent_then_new_cards_are_batched_in_one_message() {
        let mut st = State::default();
        assert_eq!(decide(&mut st, 0, &[c(1, "old")]), None, "waiting at launch is not news");
        assert_eq!(decide(&mut st, 1, &[c(1, "old")]), None);
        let (title, body) = decide(&mut st, 2, &[c(1, "old"), c(2, "a"), c(3, "b")]).unwrap();
        assert_eq!(title, "Moe: 2 cards precisam de você");
        assert_eq!(body, "a — precisa de você\nb — precisa de você");
        assert_eq!(decide(&mut st, 3, &[c(1, "old"), c(2, "a"), c(3, "b")]), None, "still waiting: no repeat");
    }

    #[test]
    fn a_card_is_pushed_once_an_hour() {
        let mut st = State::default();
        decide(&mut st, 0, &[]);
        assert!(decide(&mut st, 10, &[c(7, "x")]).is_some());
        assert_eq!(decide(&mut st, 20, &[]), None);
        assert_eq!(decide(&mut st, 30, &[c(7, "x")]), None, "back within the hour");
        decide(&mut st, 40, &[]);
        assert!(decide(&mut st, 10 + PER_CARD_SECS + 5, &[c(7, "x")]).is_some(), "an hour later it counts again");
    }

    #[test]
    fn a_batch_is_capped_and_titles_are_short() {
        let many: Vec<_> = (1..=8).map(|i| c(i, &"long ".repeat(40))).collect();
        let (_, body) = message(&many);
        assert_eq!(body.lines().count(), MAX_LINES + 1);
        assert!(body.ends_with("+3 outros"));
        assert!(body.lines().next().unwrap().chars().count() < 100);
    }

    #[test]
    fn spec_code_and_notes_never_reach_the_payload() {
        let card = moe_db::Card {
            id: 270,
            project_code: None,
            project: "/secret/project".into(),
            title: "Aviso no celular".into(),
            spec: "SPEC-SECRET fn hidden() {}".into(),
            lane: "needs_you".into(),
            urgent: false,
            session_key: Some("KEY-SECRET".into()),
            branch: Some("BRANCH-SECRET".into()),
            worktree: Some("/WT-SECRET".into()),
            lease_epoch: 1,
            lease_until: None,
            heartbeat_at: None,
            attempts: 0,
            heal_attempts: 0,
            agent_secs: 0,
            budget_tokens: None,
            spent_tokens: 0,
            external_id: Some("EXT-SECRET".into()),
            note: Some("NOTE-SECRET".into()),
            created_at: 0,
            updated_at: 0,
            pack_id: None,
            bundle: false,
            model: None,
            agent: None,
            queue_pos: None,
            paused_session: None,
            issue: None,
            person: None,
            public_spec: false,
        };
        let (t, b) = message(&[(card.id, format!("{} {}", card.code(), card.title))]);
        let (_, json) = payload("https://ntfy.sh/topic", &t, &b);
        assert!(json.contains("#270") && json.contains("Aviso no celular") && json.contains("precisa de você"));
        for secret in ["SECRET", "/secret", "hidden"] {
            assert!(!json.contains(secret), "{secret} leaked");
        }
        assert!(!json.contains("ntfy.sh"), "the URL is not in the body");
    }

    #[test]
    fn payload_puts_the_topic_in_json() {
        let (url, json) = payload("https://ntfy.example.com/abc-123", "Moe", "x");
        assert_eq!(url, "https://ntfy.example.com/");
        assert!(json.contains("\"topic\":\"abc-123\""));
    }

    #[test]
    fn urls_must_be_https_or_an_explicit_self_host() {
        for ok in ["https://ntfy.sh/a-long-random-topic", "https://ntfy.example.com:8443/t", "http://localhost:2586/t", "http://192.168.1.5/t", "http://10.0.0.2/t", "http://nas.local/t", "http://172.20.0.1/t"] {
            assert_eq!(valid_url(ok), Ok(()), "{ok}");
        }
        assert_eq!(valid_url("http://ntfy.sh/t"), Err(UrlError::Insecure));
        assert_eq!(valid_url("http://172.40.0.1/t"), Err(UrlError::Insecure));
        for bad in ["", "ntfy.sh/t", "https://ntfy.sh", "https://ntfy.sh/", "ftp://x/t", "https:///t", "https://ntfy.sh/a b", "https://ntfy.sh/t\"", "https://ntfy.sh/t?x=1"] {
            assert_eq!(valid_url(bad), Err(UrlError::Shape), "{bad}");
        }
        assert!(!UrlError::Shape.to_string().contains("http://x"));
    }

    #[test]
    fn the_summary_is_a_count_once_a_day() {
        assert_eq!(summary(0), None);
        assert_eq!(summary(1).unwrap().1, "Resumo do dia: 1 card concluído");
        assert_eq!(summary(3).unwrap().1, "Resumo do dia: 3 cards concluídos");
        assert!(!summary_due(100, None));
        assert!(!summary_due(100 + SUMMARY_SECS - 1, Some(100)));
        assert!(summary_due(100 + SUMMARY_SECS, Some(100)));
    }

    #[test]
    fn config_lines_escape_quotes_and_newlines() {
        assert_eq!(cfg("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }
}
