//! Transient turn failures and the retry schedule (card #458).
//!
//! A turn that dies of the Mac sleeping, a network error, an overloaded API or a cut stream is not
//! the agent's answer: the same turn would succeed a little later. This module is the pure half:
//! it classifies a failure ([`classify`]) and decides when the next automatic "continue" may go
//! ([`next_try`]). The Host half (state, persistence, who is eligible) is in [`crate::retry_host`].
//! Plan limits are not here: the sleep flow (ADR 0034) owns them.

/// Why a turn was cut off, as far as Moe can tell from what the engine reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transient {
    /// "Your computer went to sleep mid-response".
    Slept,
    /// A connection, DNS or timeout failure.
    Network,
    /// 529 / "overloaded".
    Overloaded,
    /// A 5xx from the API.
    ServerError,
    /// The stream ended without a stop reason.
    StreamCut,
}

impl Transient {
    /// Stored in `pending_queues` and used as the i18n key suffix (`retry-reason-<code>`).
    pub fn code(self) -> &'static str {
        match self {
            Self::Slept => "slept",
            Self::Network => "network",
            Self::Overloaded => "overloaded",
            Self::ServerError => "server",
            Self::StreamCut => "cut",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        [
            Self::Slept,
            Self::Network,
            Self::Overloaded,
            Self::ServerError,
            Self::StreamCut,
        ]
        .into_iter()
        .find(|r| r.code() == code)
    }
}

/// What an engine says about a turn that did not end cleanly. Built by the adapters
/// (`_meta.moe.turnError`) or, for older paths, from the error text alone.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TurnFailure {
    pub message: String,
    /// HTTP status when the engine gave one (Claude `api_error_status`).
    pub status: Option<u16>,
    /// The engine's own error class (Codex `codexErrorInfo`).
    pub code: Option<String>,
    /// The turn ended with no stop reason at all.
    pub no_stop_reason: bool,
}

impl TurnFailure {
    pub fn text(message: &str) -> Self {
        Self {
            message: message.to_string(),
            ..Self::default()
        }
    }

    /// Reads `_meta.moe.turnError` off a turn result (see the adapters).
    pub fn from_result(result: &serde_json::Value) -> Option<Self> {
        let e = &result["_meta"]["moe"]["turnError"];
        let message = e["message"].as_str()?.to_string();
        Some(Self {
            message,
            status: e["status"].as_u64().and_then(|s| u16::try_from(s).ok()),
            code: e["code"].as_str().map(str::to_string),
            no_stop_reason: e["noStopReason"] == true,
        })
    }
}

/// Codex error classes that never fix themselves (or belong to another flow).
const FATAL_CODES: &[&str] = &[
    "usageLimitExceeded",
    "unauthorized",
    "badRequest",
    "contextWindowExceeded",
    "sandboxError",
    "threadRollbackFailed",
    "other",
];
/// Codex error classes that are the network or the service, not the request.
const NETWORK_CODES: &[&str] = &[
    "httpConnectionFailed",
    "responseStreamConnectionFailed",
    "responseStreamDisconnected",
    "responseTooManyFailedAttempts",
];

/// Words that mean the connection, not the request, failed.
const NETWORK: &[&str] = &[
    "unable to connect",
    "connection error",
    "connection refused",
    "connection reset",
    "connection closed",
    "econnreset",
    "econnrefused",
    "enotfound",
    "etimedout",
    "eai_again",
    "socket hang up",
    "fetch failed",
    "network error",
    "network is unreachable",
    "error sending request",
    "stream disconnected",
    "timed out",
    "request timeout",
];

/// `Some(reason)` when the failure is the kind a plain "continue" fixes. Plan limits, rate limits
/// (429), auth and bad-request errors are `None`.
pub fn classify(f: &TurnFailure) -> Option<Transient> {
    let m = f.message.to_lowercase();
    if moe_core::sleep::is_plan_limit(&f.message)
        || moe_core::sleep::is_codex_plan_limit(&f.message)
    {
        return None;
    }
    if let Some(code) = f.code.as_deref() {
        if FATAL_CODES.contains(&code) {
            return None;
        }
        if code == "serverOverloaded" {
            return Some(Transient::Overloaded);
        }
        if code == "internalServerError" {
            return Some(Transient::ServerError);
        }
        if NETWORK_CODES.contains(&code) {
            return Some(Transient::Network);
        }
    }
    match f.status {
        Some(529) => return Some(Transient::Overloaded),
        Some(500..=599) => return Some(Transient::ServerError),
        Some(400..=499) => return None,
        _ => {}
    }
    if m.contains("went to sleep") {
        return Some(Transient::Slept);
    }
    if m.contains("overloaded") || has_status(&m, "529") {
        return Some(Transient::Overloaded);
    }
    if ["500", "502", "503", "504"]
        .iter()
        .any(|s| has_status(&m, s))
        || m.contains("internal server error")
        || m.contains("service unavailable")
        || m.contains("bad gateway")
        || m.contains("gateway timeout")
    {
        return Some(Transient::ServerError);
    }
    if NETWORK.iter().any(|n| m.contains(n)) {
        return Some(Transient::Network);
    }
    // A missing stop reason only means a cut stream when the engine said nothing else: "Invalid API key" and
    // "Prompt is too long" also come with a null stop reason and are final.
    if (f.no_stop_reason && m.trim().is_empty())
        || m.contains("stream ended")
        || m.contains("stream closed")
        || m.contains("without a stop reason")
    {
        return Some(Transient::StreamCut);
    }
    None
}

/// "API Error: 529 {...}" / "status 503" / "HTTP 502": the code as a whole number after a status word.
fn has_status(m: &str, code: &str) -> bool {
    m.match_indices(code).any(|(i, _)| {
        let before = m[..i].chars().next_back();
        let after = m[i + code.len()..].chars().next();
        !before.is_some_and(|c| c.is_ascii_alphanumeric())
            && !after.is_some_and(|c| c.is_ascii_alphanumeric())
    })
}

/// Seconds to wait before try 1, 2 and 3.
pub const DELAYS_SECS: [i64; 3] = [30, 120, 600];
/// At most this many automatic continues per session per window.
pub const MAX_PER_WINDOW: usize = DELAYS_SECS.len();
pub const WINDOW_SECS: i64 = 3600;

/// What to do after a transient end, given when the automatic continues already went out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Next {
    /// Send one continue after this many seconds.
    After(i64),
    /// The window's tries are used: tell the orchestrator and stop.
    Exhausted,
}

/// The sends of the last hour decide: none yet → 30 s, one → 2 min, two → 10 min, three → stop.
pub fn next_try(sent: &[i64], now: i64) -> Next {
    let n = sent.iter().filter(|t| now - **t < WINDOW_SECS).count();
    DELAYS_SECS
        .get(n)
        .map_or(Next::Exhausted, |d| Next::After(*d))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn text(m: &str) -> Option<Transient> {
        classify(&TurnFailure::text(m))
    }

    #[test]
    fn the_sleep_error_seen_on_card_454() {
        assert_eq!(
            text(
                "API Error: Your computer went to sleep mid-response. The response above may be incomplete."
            ),
            Some(Transient::Slept)
        );
    }

    #[test]
    fn overloaded_and_5xx_from_the_claude_api() {
        assert_eq!(
            text(
                r#"API Error: 529 {"type":"error","error":{"type":"overloaded_error","message":"Overloaded"}}"#
            ),
            Some(Transient::Overloaded)
        );
        assert_eq!(
            text(
                r#"API Error: 500 {"type":"error","error":{"type":"api_error","message":"Internal server error"}}"#
            ),
            Some(Transient::ServerError)
        );
        assert_eq!(
            text("API Error: 503 Service Unavailable"),
            Some(Transient::ServerError)
        );
        assert_eq!(
            classify(&TurnFailure {
                message: "x".into(),
                status: Some(502),
                ..Default::default()
            }),
            Some(Transient::ServerError)
        );
        assert_eq!(
            classify(&TurnFailure {
                message: "x".into(),
                status: Some(529),
                ..Default::default()
            }),
            Some(Transient::Overloaded)
        );
    }

    #[test]
    fn network_errors() {
        for m in [
            "API Error: Unable to connect to API (ConnectionRefused)",
            "API Error: Connection error.",
            "API Error: Request timed out.",
            "fetch failed",
            "read ECONNRESET",
            "getaddrinfo ENOTFOUND api.anthropic.com",
            "error sending request for url (https://api.openai.com/v1/responses)",
            "stream disconnected before completion: error decoding response body",
        ] {
            assert_eq!(text(m), Some(Transient::Network), "{m}");
        }
    }

    #[test]
    fn a_stream_cut_off_with_no_stop_reason() {
        assert_eq!(
            classify(&TurnFailure {
                message: String::new(),
                no_stop_reason: true,
                ..Default::default()
            }),
            Some(Transient::StreamCut)
        );
        assert_eq!(
            text("The stream ended without a stop reason"),
            Some(Transient::StreamCut)
        );
    }

    #[test]
    fn codex_error_classes() {
        let c = |code: &str, m: &str| {
            classify(&TurnFailure {
                message: m.into(),
                code: Some(code.into()),
                ..Default::default()
            })
        };
        assert_eq!(
            c("serverOverloaded", "Selected model is at capacity"),
            Some(Transient::Overloaded)
        );
        assert_eq!(
            c("internalServerError", "boom"),
            Some(Transient::ServerError)
        );
        assert_eq!(
            c("responseStreamDisconnected", "stream closed"),
            Some(Transient::Network)
        );
        assert_eq!(c("httpConnectionFailed", "x"), Some(Transient::Network));
        assert_eq!(c("usageLimitExceeded", "You've hit your usage limit"), None);
        assert_eq!(
            c("unauthorized", "overloaded?"),
            None,
            "a fatal class wins over the words"
        );
        assert_eq!(c("badRequest", "x"), None);
    }

    #[test]
    fn what_a_continue_does_not_fix() {
        for m in [
            "You've hit your 5-hour limit · resets 3pm",
            "API Error: 429 rate_limit_error",
            "API Error: 401 authentication_error",
            "API Error: 400 invalid_request_error: prompt is too long",
            "model gone",
            "tool failed: port 5290 in use",
            "",
        ] {
            assert_eq!(text(m), None, "{m}");
        }
        assert_eq!(
            classify(&TurnFailure {
                message: "x".into(),
                status: Some(429),
                no_stop_reason: true,
                ..Default::default()
            }),
            None,
            "a 4xx is final even when the stop reason is missing"
        );
    }

    #[test]
    fn a_null_stop_reason_with_a_real_message_is_final() {
        for m in [
            "Invalid API key · Please run /login",
            "Prompt is too long",
            "API Error: 400 invalid_request_error",
        ] {
            let f = TurnFailure {
                message: m.into(),
                no_stop_reason: true,
                ..Default::default()
            };
            assert_eq!(classify(&f), None, "{m}");
        }
        let r = json!({"_meta": {"moe": {"turnError": {"message": "Invalid API key · Please run /login", "status": null, "noStopReason": true}}}});
        assert_eq!(classify(&TurnFailure::from_result(&r).unwrap()), None);
    }

    #[test]
    fn status_numbers_match_whole_words_only() {
        assert!(!has_status("port 5290 busy", "529"));
        assert!(has_status("api error: 529 {", "529"));
        assert!(has_status("status=503.", "503"));
    }

    #[test]
    fn reads_the_failure_off_a_turn_result() {
        let r = json!({"stopReason": "end_turn", "_meta": {"moe": {"turnError": {"message": "API Error: 529 overloaded_error", "status": 529, "noStopReason": true}}}});
        let f = TurnFailure::from_result(&r).unwrap();
        assert_eq!(
            (f.status, f.no_stop_reason, f.code.as_deref()),
            (Some(529), true, None)
        );
        assert_eq!(classify(&f), Some(Transient::Overloaded));
        assert!(TurnFailure::from_result(&json!({"stopReason": "end_turn"})).is_none());
    }

    #[test]
    fn reason_codes_round_trip() {
        for r in [
            Transient::Slept,
            Transient::Network,
            Transient::Overloaded,
            Transient::ServerError,
            Transient::StreamCut,
        ] {
            assert_eq!(Transient::from_code(r.code()), Some(r));
        }
        assert_eq!(Transient::from_code("nope"), None);
    }

    #[test]
    fn backoff_is_30s_2min_10min_then_stops() {
        let now = 10_000;
        assert_eq!(next_try(&[], now), Next::After(30));
        assert_eq!(next_try(&[now - 40], now), Next::After(120));
        assert_eq!(next_try(&[now - 400, now - 40], now), Next::After(600));
        assert_eq!(
            next_try(&[now - 900, now - 400, now - 40], now),
            Next::Exhausted
        );
    }

    #[test]
    fn the_cap_is_per_hour_so_old_tries_stop_counting() {
        let now = 100_000;
        let sent = [
            now - 3 * WINDOW_SECS,
            now - 2 * WINDOW_SECS,
            now - WINDOW_SECS - 1,
        ];
        assert_eq!(next_try(&sent, now), Next::After(30));
        // The edge: a send exactly one window ago has aged out, so two count and the third try waits 10 min.
        assert_eq!(
            next_try(&[now - WINDOW_SECS, now - 100, now - 50], now),
            Next::After(600)
        );
    }
}
