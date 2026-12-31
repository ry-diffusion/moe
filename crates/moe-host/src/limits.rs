//! Claude plan usage / rate limits (5-hour session, 7-day weekly, model-scoped, extra usage),
//! matching Claude Desktop's `ccdPlanUsage` (`/api/oauth/usage`) and live `rate_limit_event` stream.

use std::io::Write as _;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

pub use moe_core::say::format_reset_in;

#[derive(Clone, Debug, PartialEq)]
pub struct LimitWindow {
    /// 0.0..=1.0
    pub utilization: f32,
    /// Unix timestamp in seconds when this window resets, if known.
    pub resets_at: Option<i64>,
    /// Optional status from `rate_limit_event` ("allowed", `allowed_warning`, "rejected").
    pub status: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanLimits {
    pub subscription: Option<String>,
    pub five_hour: Option<LimitWindow>,
    pub seven_day: Option<LimitWindow>,
    pub seven_day_opus: Option<LimitWindow>,
    pub seven_day_sonnet: Option<LimitWindow>,
    pub extra_used: Option<f64>,
    pub extra_limit: Option<f64>,
    pub extra_currency: Option<String>,
    pub live_codex: bool,
}

/// Where the 5h window counts as used up. What is left is for the agent to write down what it knows before another takes over (ADR 0200).
pub const FULL_AT: f32 = 0.97;

impl PlanLimits {
    /// Whether the agent can still take one more turn: no window is spent, or was refused.
    pub fn answers(&self) -> bool {
        let spent = |w: &LimitWindow| w.utilization >= 1.0 || w.status.as_deref() == Some("rejected");
        ![&self.five_hour, &self.seven_day, &self.seven_day_opus, &self.seven_day_sonnet].into_iter().flatten().any(spent)
    }

    /// The windows a screen shows, by the name `moe_core::say::limit_name` puts in words. Those of one model only once they are used.
    pub fn shown(&self) -> impl Iterator<Item = (&'static str, &LimitWindow)> {
        let used = |w: &&LimitWindow| w.utilization > 0.0;
        let all = [("5h", self.five_hour.as_ref()), ("7d", self.seven_day.as_ref()), ("7d-opus", self.seven_day_opus.as_ref().filter(used)), ("7d-sonnet", self.seven_day_sonnet.as_ref().filter(used))];
        all.into_iter().filter_map(|(name, w)| Some((name, w?)))
    }

    /// [`Self::shown`] as a client reads them.
    pub fn windows(&self) -> impl Iterator<Item = moe_proto::PlanWindow> {
        self.shown().map(|(window, w)| moe_proto::PlanWindow { window: window.into(), share: w.utilization.clamp(0., 1.), resets_at: w.resets_at })
    }

    pub fn is_empty(&self) -> bool {
        self.five_hour.is_none() && self.seven_day.is_none() && self.seven_day_opus.is_none() && self.seven_day_sonnet.is_none()
    }

    /// How much of the plan is used, from 0 to 1: the fullest window that counts for `model` and did not begin again since.
    pub fn used(&self, model: Option<&str>, now: i64) -> f32 {
        let of = |name: &str| model.is_some_and(|m| m.contains(name));
        let all = [self.five_hour.as_ref(), self.seven_day.as_ref(), self.seven_day_opus.as_ref().filter(|_| of("opus")), self.seven_day_sonnet.as_ref().filter(|_| of("sonnet"))];
        let share = |w: &LimitWindow| if w.status.as_deref() == Some("rejected") { 1. } else { w.utilization };
        all.into_iter().flatten().filter(|w| w.resets_at.is_none_or(|t| t > now)).map(share).fold(0., f32::max)
    }

    /// True when the 5h window reached [`FULL_AT`] or the API rejected it.
    pub fn five_hour_hit(&self) -> bool {
        self.five_hour.as_ref().is_some_and(|w| w.utilization >= FULL_AT || w.status.as_deref() == Some("rejected"))
    }

    /// True when Claude's 5h or 7d quota is near or at the limit (mirrors Claude Code's `near_limit` guard for idle compaction).
    pub fn near_limit(&self) -> bool {
        let hot = |w: Option<&LimitWindow>| {
            w.is_some_and(|w| w.utilization >= 0.90 || w.status.as_deref() == Some("rejected"))
        };
        hot(self.five_hour.as_ref()) || hot(self.seven_day.as_ref())
    }

    /// When a rejected Claude window lifts, or its 5h window reaches the safety threshold.
    pub fn blocking_reset(&self, now: i64) -> Option<i64> {
        let wins = [&self.five_hour, &self.seven_day, &self.seven_day_opus, &self.seven_day_sonnet];
        let future = |w: &&LimitWindow| w.resets_at.filter(|t| *t > now);
        let rejected = wins.iter().copied().flatten().filter(|w| w.status.as_deref() == Some("rejected")).filter_map(|w| future(&w)).max();
        rejected.or_else(|| self.five_hour.as_ref().filter(|w| w.utilization >= FULL_AT).and_then(|w| future(&w)))
    }

    /// True only when the snapshot carries the 5h window and nothing in it blocks. An empty or
    /// partial snapshot (poll failure, missing field) never counts as free quota.
    pub fn confirms_free(&self, codex: bool, now: i64) -> bool {
        self.five_hour.is_some() && if codex { self.codex_blocking_reset(now).is_none() } else { self.blocking_reset(now).is_none() }
    }

    /// Structured Codex snapshots describe the actual, rounded account window percentages.
    pub fn codex_blocking_reset(&self, now: i64) -> Option<i64> {
        // Only the short window keeps something back: two days of a week are too much to give up for one summary.
        [(&self.five_hour, FULL_AT), (&self.seven_day, 1.0)].into_iter()
            .filter_map(|(w, full)| w.as_ref().filter(|w| w.utilization >= full))
            .filter_map(|w| w.resets_at.filter(|t| *t > now))
            .max()
    }

    /// App-server quota notifications are sparse. Missing windows retain their latest value.
    pub fn apply_live_codex(&mut self, update: Self) {
        self.five_hour = update.five_hour.or(self.five_hour.take());
        self.seven_day = update.seven_day.or(self.seven_day.take());
        self.subscription = update.subscription.or(self.subscription.take());
        self.live_codex = true;
    }

    /// Merges a live `rate_limit_info` object from Claude Code's `rate_limit_event`.
    pub fn apply_event(&mut self, info: &Value) {
        let Some(kind) = info["rateLimitType"].as_str().or_else(|| info["rate_limit_type"].as_str()) else { return };
        let status = info["status"].as_str().map(str::to_string);
        let resets_at = parse_timestamp(&info["resetsAt"]).or_else(|| parse_timestamp(&info["resets_at"]));
        let util = info["utilization"].as_f64().map(norm_util).or_else(|| {
            (status.as_deref() == Some("rejected")).then_some(1.0)
        });
        let Some(utilization) = util else { return };
        let win = LimitWindow { utilization, resets_at, status };
        match kind {
            "five_hour" => self.five_hour = Some(win),
            "seven_day" => self.seven_day = Some(win),
            "seven_day_opus" => self.seven_day_opus = Some(win),
            "seven_day_sonnet" => self.seven_day_sonnet = Some(win),
            _ => {}
        }
    }
}

/// Live `rate_limit_event` values: a fraction (0..=1), though a percent has been seen; guess by magnitude.
fn norm_util(raw: f64) -> f32 {
    let f = if raw > 1.0 { raw / 100.0 } else { raw };
    (f as f32).clamp(0.0, 1.0)
}

fn parse_window(v: &Value) -> Option<LimitWindow> {
    if !v.is_object() {
        return None;
    }
    // The OAuth usage API reports PERCENT (1.0 means 1%), never a fraction.
    let utilization = v["utilization"].as_f64().map(|p| (p as f32 / 100.0).clamp(0.0, 1.0))?;
    let resets_at = parse_timestamp(&v["resets_at"]).or_else(|| parse_timestamp(&v["resetsAt"]));
    let status = v["status"].as_str().map(str::to_string);
    Some(LimitWindow { utilization, resets_at, status })
}

/// Parses unix seconds, unix millis, or an RFC3339 UTC timestamp (`2026-11-30T00:00:00Z` / `+00:00`).
pub fn parse_timestamp(v: &Value) -> Option<i64> {
    if let Some(n) = v.as_i64() {
        return Some(if n > 10_000_000_000 { n / 1000 } else { n });
    }
    if let Some(f) = v.as_f64() {
        let n = f as i64;
        return Some(if n > 10_000_000_000 { n / 1000 } else { n });
    }
    let s = v.as_str()?.trim();
    parse_rfc3339_secs(s)
}

/// Parses an RFC3339 timestamp (`2026-11-30T03:00:00.123Z`, `+05:30`, `+0530`) with jiff.
/// Loose shapes the usage payloads have carried stay accepted: a space or lowercase `t`
/// separator, no offset (read as UTC) and no seconds.
fn parse_rfc3339_secs(s: &str) -> Option<i64> {
    let s = s.trim();
    let mut norm = s.to_string();
    if let Some(i) = norm.find(['t', ' ']) {
        norm.replace_range(i..=i, "T");
    }
    if let Ok(ts) = norm.parse::<jiff::Timestamp>() {
        return Some(ts.as_second());
    }
    // `Z` in lowercase, or an offset without a colon, which jiff's timestamp parser refuses.
    let norm = norm.strip_suffix('z').map_or(norm.clone(), |t| format!("{t}Z"));
    if let Ok(ts) = norm.parse::<jiff::Timestamp>() {
        return Some(ts.as_second());
    }
    // No offset: wall-clock UTC. Seconds are optional.
    let dt = norm.parse::<jiff::civil::DateTime>().ok().or_else(|| {
        let (date, time) = norm.split_once('T')?;
        (time.len() == 5).then(|| format!("{date}T{time}:00").parse().ok())?
    })?;
    jiff::tz::TimeZone::UTC.to_timestamp(dt).ok().map(jiff::Timestamp::as_second)
}

pub fn parse_oauth_usage(body: &str, subscription: Option<String>) -> Option<PlanLimits> {
    let v: Value = serde_json::from_str(body).ok()?;
    if !v.is_object() {
        return None;
    }
    let extra = v.get("extra_usage").filter(|e| e["is_enabled"].as_bool().unwrap_or(false));
    let limits = PlanLimits {
        subscription,
        five_hour: parse_window(&v["five_hour"]),
        seven_day: parse_window(&v["seven_day"]),
        seven_day_opus: parse_window(&v["seven_day_opus"]),
        seven_day_sonnet: parse_window(&v["seven_day_sonnet"]),
        extra_used: extra.and_then(|e| e["used_credits"].as_f64()),
        extra_limit: extra.and_then(|e| e["monthly_limit"].as_f64()),
        extra_currency: extra.and_then(|e| e["currency"].as_str().map(str::to_string)),
        ..PlanLimits::default()
    };
    (!limits.is_empty()).then_some(limits)
}

pub fn now_secs() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// First 8 hex chars of the SHA-256, matching Claude Code's `CLAUDE_CONFIG_DIR` Keychain suffix.
#[cfg(any(target_os = "macos", test))]
fn sha256_prefix8(input: &[u8]) -> String {
    use sha2::{Digest as _, Sha256};
    let d = Sha256::digest(input);
    format!("{:08x}", u32::from_be_bytes([d[0], d[1], d[2], d[3]]))
}

/// Keychain service name Claude Code uses for `config_dir` (`None` = default).
#[cfg(any(target_os = "macos", test))]
pub fn claude_keychain_service(config_dir: Option<&std::path::Path>) -> String {
    match config_dir {
        None => "Claude Code-credentials".into(),
        Some(dir) => {
            let s = dir.to_string_lossy();
            format!("Claude Code-credentials-{}", sha256_prefix8(s.as_bytes()))
        }
    }
}

fn read_claude_oauth_in(config_dir: Option<&std::path::Path>) -> Option<(String, Option<String>)> {
    let credentials = || {
        let path = match config_dir {
            Some(dir) => dir.join(".credentials.json"),
            None => moe_db::home_dir().join(".claude/.credentials.json"),
        };
        std::fs::read_to_string(path).ok()
    };
    #[cfg(target_os = "macos")]
    let raw = Command::new("/usr/bin/security")
        .args(["find-generic-password", "-s", &claude_keychain_service(config_dir), "-w"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .or_else(credentials)?;
    #[cfg(not(target_os = "macos"))]
    let raw = credentials()?;
    let v: Value = serde_json::from_str(raw.trim()).ok()?;
    let oauth = &v["claudeAiOauth"];
    let token = oauth["accessToken"].as_str()?.trim();
    if token.is_empty() {
        return None;
    }
    // Skip clearly expired tokens.
    if let Some(exp) = oauth["expiresAt"].as_i64() {
        let exp_s = if exp > 10_000_000_000 { exp / 1000 } else { exp };
        if exp_s > 0 && exp_s < now_secs() {
            return None;
        }
    }
    let sub = oauth["subscriptionType"].as_str().map(str::to_string);
    Some((token.to_string(), sub))
}

/// Fetches Claude's OAuth plan usage (`/api/oauth/usage`) off the UI thread.
pub fn fetch_claude_limits() -> Option<PlanLimits> {
    fetch_claude_limits_in(None)
}

/// Fetches Claude's OAuth plan usage for a specific `CLAUDE_CONFIG_DIR` (`None` = default).
/// Passes the bearer token via curl stdin (`--config -`) so it never appears in process args.
pub fn fetch_claude_limits_in(config_dir: Option<&std::path::Path>) -> Option<PlanLimits> {
    let (token, sub) = read_claude_oauth_in(config_dir)?;
    #[cfg(unix)]
    let curl = "/usr/bin/curl";
    #[cfg(windows)]
    let curl = "curl.exe";
    let mut cmd = Command::new(curl);
    cmd.args(["--silent", "--show-error", "--fail", "--max-time", "8", "--config", "-", "https://api.anthropic.com/api/oauth/usage"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::platform::configure_background_command(&mut cmd);
    let mut child = cmd.spawn().ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = writeln!(stdin, "header = \"Authorization: Bearer {token}\"");
        let _ = writeln!(stdin, "header = \"anthropic-beta: oauth-2025-04-20\"");
    }
    let out = child.wait_with_output().ok()?;
    if !out.status.success() {
        tracing::debug!(code = ?out.status.code(), "claude oauth usage fetch failed");
        return None;
    }
    let body = String::from_utf8(out.stdout).ok()?;
    parse_oauth_usage(&body, sub)
}

/// Parses the Codex account snapshot from the app server or its session log.
pub fn parse_codex_rate_limits(v: &Value) -> Option<PlanLimits> {
    if v["limitId"].as_str().or_else(|| v["limit_id"].as_str()).is_some_and(|id| id != "codex") {
        return None;
    }
    let parse_win = |w: &Value| -> Option<LimitWindow> {
        let pct = w["usedPercent"].as_f64().or_else(|| w["used_percent"].as_f64())? as f32;
        Some(LimitWindow {
            utilization: (pct / 100.0).clamp(0.0, 1.0),
            resets_at: w["resetsAt"].as_i64().or_else(|| w["resets_at"].as_i64()),
            status: None,
        })
    };
    let lim = PlanLimits {
        subscription: v["planType"].as_str().or_else(|| v["plan_type"].as_str()).map(str::to_string),
        five_hour: v.get("primary").and_then(parse_win),
        seven_day: v.get("secondary").and_then(parse_win),
        ..PlanLimits::default()
    };
    (!lim.is_empty()).then_some(lim)
}

/// Reads the latest Codex `rate_limits` snapshot from `~/.codex/sessions`.
pub fn fetch_codex_limits() -> Option<PlanLimits> {
    fetch_codex_limits_in(None)
}

/// Reads the latest Codex `rate_limits` snapshot from `<config_dir>/sessions` (`None` = `~/.codex/sessions`).
pub fn fetch_codex_limits_in(config_dir: Option<&std::path::Path>) -> Option<PlanLimits> {
    let root = match config_dir {
        Some(dir) => dir.join("sessions"),
        None => moe_db::home_dir().join(".codex/sessions"),
    };
    let mut files: Vec<(std::time::SystemTime, std::path::PathBuf)> = Vec::new();
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().and_then(|e| e.to_str()) == Some("jsonl")
                && let Ok(meta) = entry.metadata()
                && let Ok(mtime) = meta.modified()
            {
                files.push((mtime, path));
            }
        }
    }
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    for (_, path) in files.into_iter().take(5) {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for line in text.lines().rev() {
            if !line.contains("rate_limits") {
                continue;
            }
            let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
            let rl = v["payload"].get("rate_limits").or_else(|| v.get("rate_limits"));
            if let Some(lim) = rl.and_then(parse_codex_rate_limits) {
                return Some(lim);
            }
        }
    }
    None
}

/// Parses `agy usage --json` output into [`PlanLimits`] (5h + weekly windows).
/// Prefers the `"Gemini Models"` group, falling back to the first group with buckets.
pub fn parse_agy_usage(body: &str) -> Option<PlanLimits> {
    let v: Value = serde_json::from_str(body.trim()).ok()?;
    let groups = v["command"]["data"]["groups"].as_array()?;
    let group = groups
        .iter()
        .find(|g| g["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("Gemini Models")))
        .or_else(|| groups.iter().find(|g| g["buckets"].as_array().is_some_and(|b| !b.is_empty())))?;
    let buckets = group["buckets"].as_array()?;
    let mut lim = PlanLimits::default();
    for b in buckets {
        let Some(rem) = b["remaining_fraction"].as_f64() else { continue };
        let utilization = (1.0 - rem).clamp(0.0, 1.0) as f32;
        let resets_at = parse_timestamp(&b["reset_time"]).filter(|&ts| ts > 0);
        let status = (utilization >= 1.0).then(|| "rejected".to_string());
        let win = LimitWindow { utilization, resets_at, status };
        match b["window"].as_str() {
            Some("5h") => lim.five_hour = Some(win),
            Some("weekly") => lim.seven_day = Some(win),
            _ => {}
        }
    }
    (!lim.is_empty()).then_some(lim)
}

/// Fetches Antigravity account quota via `agy usage --json` off the UI thread.
pub fn fetch_agy_limits() -> Option<PlanLimits> {
    let bin = moe_acp::which("agy")?;
    let mut cmd = Command::new(bin);
    cmd.args(["usage", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    crate::platform::configure_background_command(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        tracing::debug!(code = ?out.status.code(), "agy usage fetch failed");
        return None;
    }
    let body = String::from_utf8(out.stdout).ok()?;
    parse_agy_usage(&body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn confirms_free_needs_data() {
        let w = |u: f32, status: Option<&str>| LimitWindow { utilization: u, resets_at: Some(500), status: status.map(String::from) };
        let empty = PlanLimits::default();
        assert!(!empty.confirms_free(false, 100));
        assert!(!empty.confirms_free(true, 100));
        let only_week = PlanLimits { seven_day: Some(w(0.1, None)), ..Default::default() };
        assert!(!only_week.confirms_free(false, 100));
        let free = PlanLimits { five_hour: Some(w(0.1, None)), ..Default::default() };
        assert!(free.confirms_free(false, 100));
        let rejected = PlanLimits { five_hour: Some(w(1.0, Some("rejected"))), ..Default::default() };
        assert!(!rejected.confirms_free(false, 100));
    }

    #[test]
    fn blocking_reset_ignores_a_weekly_model_window_near_its_cap() {
        let w = |utilization, resets_at, status: Option<&str>| Some(LimitWindow { utilization, resets_at: Some(resets_at), status: status.map(str::to_string) });
        let hot_opus = PlanLimits { five_hour: w(1.0, 500, None), seven_day_opus: w(0.995, 900_000, None), seven_day: w(0.5, 800_000, None), ..Default::default() };
        assert_eq!(hot_opus.blocking_reset(100), Some(500));
        let rejected = PlanLimits { five_hour: w(0.5, 500, None), seven_day: w(1.0, 800_000, Some("rejected")), ..Default::default() };
        assert_eq!(rejected.blocking_reset(100), Some(800_000));
        let calm = PlanLimits { five_hour: w(0.5, 500, None), seven_day_opus: w(0.995, 900_000, None), ..Default::default() };
        assert_eq!(calm.blocking_reset(100), None);
        assert_eq!(hot_opus.blocking_reset(600), None);
    }

    #[test]
    fn oauth_usage_utilization_is_always_percent() {
        for (raw, want) in [(1.0, 0.01), (0.5, 0.005), (100.0, 1.0), (42.5, 0.425)] {
            let body = format!(r#"{{"five_hour": {{"utilization": {raw}, "resets_at": "2026-11-30T03:00:00Z"}}}}"#);
            let lim = parse_oauth_usage(&body, None).unwrap();
            assert!((lim.five_hour.unwrap().utilization - want).abs() < 1e-6, "raw {raw}");
        }
        let fresh = parse_oauth_usage(r#"{"five_hour": {"utilization": 1.0, "resets_at": 4102444800}}"#, None).unwrap();
        assert_eq!(fresh.blocking_reset(0), None);
    }

    #[test]
    fn event_utilization_keeps_the_fraction_guess() {
        let mut lim = PlanLimits::default();
        lim.apply_event(&json!({"rateLimitType": "five_hour", "utilization": 1.0, "resetsAt": 1_796_000_000}));
        assert_eq!(lim.five_hour.as_ref().unwrap().utilization, 1.0);
        lim.apply_event(&json!({"rateLimitType": "five_hour", "utilization": 0.5}));
        assert_eq!(lim.five_hour.as_ref().unwrap().utilization, 0.5);
        lim.apply_event(&json!({"rateLimitType": "five_hour", "utilization": 50.0}));
        assert_eq!(lim.five_hour.as_ref().unwrap().utilization, 0.5);
    }

    #[test]
    fn parses_oauth_usage_and_live_events() {
        let body = r#"{
            "five_hour": {"utilization": 42.5, "resets_at": "2026-11-30T03:00:00Z"},
            "seven_day": {"utilization": 18.0, "resets_at": "2026-12-05T12:00:00+00:00"},
            "seven_day_opus": null
        }"#;
        let mut lim = parse_oauth_usage(body, Some("max".into())).unwrap();
        assert_eq!(lim.subscription.as_deref(), Some("max"));
        assert!((lim.five_hour.as_ref().unwrap().utilization - 0.425).abs() < 1e-4);
        assert!((lim.seven_day.as_ref().unwrap().utilization - 0.18).abs() < 1e-4);
        assert!(lim.five_hour.as_ref().unwrap().resets_at.is_some());

        lim.apply_event(&json!({"rateLimitType": "five_hour", "status": "allowed_warning", "utilization": 0.85, "resetsAt": 1_796_000_000}));
        assert!((lim.five_hour.as_ref().unwrap().utilization - 0.85).abs() < 1e-4);
        assert_eq!(lim.five_hour.as_ref().unwrap().resets_at, Some(1_796_000_000));
    }

    #[test]
    fn rfc3339_shapes_are_parsed_strictly_with_loose_fallbacks() {
        let at = |s: &str| parse_timestamp(&json!(s));
        // Real usage-API shape: microseconds and a colon offset.
        assert_eq!(at("2026-11-30T03:00:00.123456+00:00"), Some(1_796_007_600));
        assert_eq!(at("2026-11-30T03:00:00Z"), Some(1_796_007_600));
        assert_eq!(at("2026-11-30t03:00:00z"), Some(1_796_007_600));
        // Offsets, with and without the colon.
        assert_eq!(at("2026-11-30T08:30:00+05:30"), Some(1_796_007_600));
        assert_eq!(at("2026-11-30T08:30:00+0530"), Some(1_796_007_600));
        assert_eq!(at("2026-11-30T00:00:00-03:00"), Some(1_796_007_600));
        // Loose shapes accepted before: space separator, no offset (UTC), no seconds.
        assert_eq!(at("2026-11-30 03:00:00Z"), Some(1_796_007_600));
        assert_eq!(at("2026-11-30T03:00:00"), Some(1_796_007_600));
        assert_eq!(at("2026-11-30 03:00:00.5"), Some(1_796_007_600));
        assert_eq!(at("2026-11-30T03:00"), Some(1_796_007_600));
        // Invalid calendar dates and junk are rejected.
        assert_eq!(at("2026-02-31T00:00:00Z"), None);
        assert_eq!(at("2026-13-01T00:00:00Z"), None);
        assert_eq!(at("not a date"), None);
        assert_eq!(at(""), None);
    }

    #[test]
    fn formats_reset_countdowns() {
        assert_eq!(format_reset_in(1000, 1000), None);
        assert_eq!(format_reset_in(1000 + 45 * 60, 1000).as_deref(), Some("45m"));
        assert_eq!(format_reset_in(1000 + 2 * 3600 + 15 * 60, 1000).as_deref(), Some("2h 15m"));
        assert_eq!(format_reset_in(1000 + 3 * 86_400 + 4 * 3600, 1000).as_deref(), Some("3d 4h"));
    }

    #[test]
    fn codex_account_updates_use_the_weekly_reset_and_ignore_model_buckets() {
        let mut snapshot = json!({
            "limitId": "codex",
            "planType": "plus",
            "primary": {"usedPercent": 100, "resetsAt": 500},
            "secondary": {"usedPercent": 100, "resetsAt": 800}
        });
        let mut limits = parse_codex_rate_limits(&snapshot).unwrap();
        assert_eq!(limits.codex_blocking_reset(100), Some(800));
        assert_eq!(limits.codex_blocking_reset(550), Some(800));
        assert_eq!(limits.codex_blocking_reset(800), None);
        // The short window keeps 3% for the last turn (ADR 0200), the week nothing.
        let at = |primary: u8, secondary: u8| parse_codex_rate_limits(&json!({"primary": {"usedPercent": primary, "resetsAt": 900}, "secondary": {"usedPercent": secondary, "resetsAt": 950}})).unwrap();
        assert_eq!([at(97, 0), at(96, 99)].map(|l| l.codex_blocking_reset(100)), [Some(900), None]);
        assert!(at(97, 99).answers() && !at(100, 0).answers() && !at(0, 100).answers());
        let sparse = parse_codex_rate_limits(&json!({"primary": {"usedPercent": 96, "resetsAt": 900}})).unwrap();
        assert_eq!(sparse.codex_blocking_reset(100), None);
        limits.apply_live_codex(sparse);
        assert!(limits.live_codex);
        assert_eq!(limits.five_hour.unwrap().resets_at, Some(900));
        assert_eq!(limits.seven_day.unwrap().resets_at, Some(800));
        snapshot["limitId"] = json!("model-specific");
        assert!(parse_codex_rate_limits(&snapshot).is_none());
    }

    #[test]
    fn parses_codex_rate_limits_payload() {
        let v = json!({
            "plan_type": "plus",
            "primary": {"used_percent": 2.0, "window_minutes": 300, "resets_at": 1_796_064_873},
            "secondary": {"used_percent": 16.0, "window_minutes": 10080, "resets_at": 1_796_576_223}
        });
        let lim = parse_codex_rate_limits(&v).unwrap();
        assert_eq!(lim.subscription.as_deref(), Some("plus"));
        assert!((lim.five_hour.as_ref().unwrap().utilization - 0.02).abs() < 1e-4);
        assert!((lim.seven_day.as_ref().unwrap().utilization - 0.16).abs() < 1e-4);
        assert_eq!(lim.five_hour.as_ref().unwrap().resets_at, Some(1_796_064_873));
    }

    #[test]
    fn claude_keychain_service_hashes_custom_config_dir() {
        assert_eq!(sha256_prefix8(b"abc"), "ba7816bf");
        assert_eq!(claude_keychain_service(None), "Claude Code-credentials");
        let custom = claude_keychain_service(Some(std::path::Path::new("/tmp/claude-work")));
        assert!(custom.starts_with("Claude Code-credentials-"));
        assert_eq!(custom.len(), "Claude Code-credentials-".len() + 8);
    }

    #[test]
    fn parses_agy_usage_json() {
        let body = r#"{
            "status": "SUCCESS",
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "buckets": [
                                {"id": "gemini-weekly", "window": "weekly", "remaining_fraction": 0.93, "reset_time": "2026-12-09T00:44:44Z"},
                                {"id": "gemini-5h", "window": "5h", "remaining_fraction": 0.80, "reset_time": "2026-12-03T00:33:08Z"}
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {"id": "3p-weekly", "window": "weekly", "remaining_fraction": 1.0, "reset_time": "1970-01-01T00:00:00Z"}
                            ]
                        }
                    ]
                }
            }
        }"#;
        let lim = parse_agy_usage(body).unwrap();
        assert!((lim.five_hour.as_ref().unwrap().utilization - 0.20).abs() < 1e-4);
        assert!((lim.seven_day.as_ref().unwrap().utilization - 0.07).abs() < 1e-4);
        assert!(lim.five_hour.as_ref().unwrap().resets_at.is_some());
        assert!(lim.seven_day.as_ref().unwrap().resets_at.is_some());

        // Epoch zero reset_time (unused bucket) becomes None.
        let epoch_zero = r#"{"command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"5h","remaining_fraction":1.0,"reset_time":"1970-01-01T00:00:00Z"}]}]}}}"#;
        let lim0 = parse_agy_usage(epoch_zero).unwrap();
        assert_eq!(lim0.five_hour.as_ref().unwrap().resets_at, None);
    }
}
