/// (added, removed, files) of uncommitted work, untracked files counted as added lines.
/// Ends a session's agent for good (it would otherwise outlive Moe under its holder).
/// `stop_session`'s rule: a session may stop itself or one it started; a worker only itself.
/// A coordinator also stops the workers of its own project (Autopilot starts those, not it).
pub fn may_stop(
    caller: u64,
    role: &str,
    target: u64,
    target_parent: Option<u64>,
    same_project_worker: bool,
) -> Result<(), String> {
    if caller == target
        || (role != "worker" && target_parent == Some(caller))
        || (role == "coordinator" && same_project_worker)
    {
        Ok(())
    } else {
        Err(format!(
            "session {caller} may only stop itself{}",
            if role == "worker" {
                ""
            } else {
                " or sessions it started"
            }
        ))
    }
}

/// Resolves a `session_id`: a key, or the aliases "orchestrator" (the caller's project coordinator)
/// and "parent" (the caller's parent). `live` is (numeric id, key, title) per session; an alias
/// resolves only when exactly one session fits. A numeric id is never acted on (it is renumbered
/// at every launch), but the error names the key when the number is a live session.
pub fn resolve_target(
    v: &str,
    live: &[(u64, &str, &str)],
    orchestrators: &[u64],
    parent: Option<u64>,
) -> Result<u64, String> {
    if let Some((id, ..)) = live.iter().find(|(_, k, _)| *k == v) {
        return Ok(*id);
    }
    match v {
        "orchestrator" => match orchestrators {
            [id] => Ok(*id),
            [] => Err("no orchestrator: this project has none running (it is off or archived); address a session by its session_id from list_sessions".into()),
            _ => Err("\"orchestrator\" is ambiguous: this project has several orchestrators; use a session_id from list_sessions".into()),
        },
        "parent" => parent.filter(|p| live.iter().any(|(id, ..)| id == p)).ok_or_else(|| "no parent: this session was not started by another live session; use a session_id from list_sessions".into()),
        _ => Err(match v.parse::<u64>().ok().and_then(|n| live.iter().find(|(id, ..)| *id == n)) {
            Some((_, k, t)) => format!("numeric ids change when Moe restarts, so {v} is refused: use {k} ({t})"),
            None => format!("no session {v}: use a session_id from list_sessions, or \"orchestrator\" / \"parent\" (numeric ids change when Moe restarts)"),
        }),
    }
}

/// How `send_message` delivers to a session.
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Delivery {
    /// Idle: a turn of its own.
    Send,
    /// Joins the running turn.
    Steer,
    /// Waits in `Session::queued` for the turn's end.
    Queue,
    /// Stops the running turn and goes first in the queue.
    Interrupt,
}

/// `send_message`'s choice by the target's state and the caller's `priority` (Claude Code's
/// `now`/`next`/`later`); `steers` is whether the agent can join a running turn.
pub fn delivery(running: bool, priority: &str, steers: bool) -> Result<Delivery, String> {
    Ok(match priority {
        "now" | "next" | "later" if !running => Delivery::Send,
        "now" => Delivery::Interrupt,
        "next" if steers => Delivery::Steer,
        "next" | "later" => Delivery::Queue,
        p => return Err(format!("priority must be now, next or later, not {p:?}")),
    })
}

/// How much of `last_message` `list_sessions` keeps by default.
pub const LAST_MESSAGE_CUT: usize = 300;

/// `t` cut to at most `max` bytes on a char boundary, with an ellipsis when something was dropped.
pub fn cut_text(t: &str, max: usize) -> String {
    if t.len() <= max {
        return t.to_string();
    }
    let end = (0..=max)
        .rev()
        .find(|&i| t.is_char_boundary(i))
        .unwrap_or(0);
    format!("{}…", &t[..end])
}

/// The arguments of `list_sessions`, from MCP or from `Command::ListSessions`.
#[derive(Clone, Copy)]
pub struct ListArgs<'a> {
    pub all: Option<bool>,
    pub status: Option<&'a str>,
    pub project: Option<&'a str>,
    pub session_id: Option<&'a str>,
}

/// What `list_sessions` needs of a session to choose it.
pub struct ListRow {
    pub status: &'static str,
    pub parent: Option<u64>,
    pub folder: String,
    pub cwd: String,
}

pub struct ListQuery<'a> {
    pub all: bool,
    pub status: Option<&'a str>,
    pub project: Option<&'a str>,
}

/// Indices of the sessions `list_sessions` returns. Default: not closed, plus the caller's own
/// children. `all` or an explicit `status` start from every session; `project` matches the folder
/// name or the full path.
pub fn select_sessions(rows: &[ListRow], caller: Option<u64>, q: &ListQuery) -> Vec<usize> {
    rows.iter()
        .enumerate()
        .filter(|(_, r)| {
            let base = q.all
                || q.status.is_some()
                || r.status != "closed"
                || (caller.is_some() && r.parent == caller);
            base && q.status.is_none_or(|s| r.status == s)
                && q.project.is_none_or(|p| r.folder == p || r.cwd == p)
        })
        .map(|(i, _)| i)
        .collect()
}

/// Who a sessions-MCP call is: the proven session (if any) and the role its tools are limited by.
#[derive(Debug, PartialEq, Eq)]
pub struct Caller {
    pub session: Option<u64>,
    pub role: String,
}

pub fn same_secret(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

/// `sessions` are `(id, key, role)`, `tokens` `(key, token)`. `from` is only a claim:
/// - a valid token names its session, whatever `from` says, and gives that session's role;
/// - a wrong token, or no token and no session under that key, or a numeric id: no session, role
///   `untrusted`, never the empty role that allows everything;
/// - no token but a key of a session that has none yet (it was started before tokens existed and
///   its agent still holds the old `MOE_SESSION` environment): that session, with the role it really
///   has. Once a session connects it gets a token, and the key alone stops working for it.
pub fn authenticate(
    sessions: &[(u64, &str, &str)],
    tokens: &[(String, String)],
    from: Option<&str>,
    token: Option<&str>,
) -> Caller {
    let untrusted = || Caller {
        session: None,
        role: crate::orchestra::UNTRUSTED.into(),
    };
    let as_session = |key: &str| {
        sessions.iter().find(|s| s.1 == key).map(|s| Caller {
            session: Some(s.0),
            role: s.2.into(),
        })
    };
    match token {
        Some(t) => tokens
            .iter()
            .find(|(_, k)| same_secret(k, t))
            .and_then(|(key, _)| as_session(key))
            .unwrap_or_else(untrusted),
        None => from
            .filter(|f| !tokens.iter().any(|(k, _)| k == f))
            .and_then(as_session)
            .unwrap_or_else(untrusted),
    }
}

/// [`authenticate`] where the token list may have failed to load (`None`): that must not look like
/// "no tokens", which would accept bare keys, so the caller is untrusted.
pub fn authenticate_checked(
    sessions: &[(u64, &str, &str)],
    tokens: Option<&[(String, String)]>,
    from: Option<&str>,
    token: Option<&str>,
) -> Caller {
    match tokens {
        Some(t) => authenticate(sessions, t, from, token),
        None => Caller {
            session: None,
            role: crate::orchestra::UNTRUSTED.into(),
        },
    }
}
