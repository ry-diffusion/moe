//! The Host's service of the in-process hub (card #502, ADR 0055): runs on the actor's thread after each message, where the shell's
//! `pump_in_process` used to run on the UI thread. It only queues replies and events in the hub; the shell polls them.

use std::sync::Mutex;

use moe_proto::{Command, ErrorCode, ProtoError, RequestId};

use crate::edit::{Edited, SessionEdit};
use crate::host::{Change, Host};
use crate::hub::{Hub, SeenSession};

/// The commands the actor hands to the shell: (client, command id, command).
pub type Shell = Mutex<Vec<(u64, RequestId, Command)>>;

impl Host {
    /// What the actor does for the in-process hub after each message (card #502; this was the shell's `pump_in_process`): answers the
    /// reads, parks a read until its archived transcript is in, hands the commands the shell owns to the shell, diffs the sessions for
    /// their followers and flushes the board's recorded changes. Runs on the actor's thread; returns at once when nothing is queued.
    /// Replies and events are only queued in the hub: the shell polls them, so no frame waits for this.
    pub fn serve_hub(&mut self, hub: &Hub, shell: &Shell) {
        if hub.idle() {
            return;
        }
        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let mut work = hub.take_deferred();
        work.extend(hub.take_commands().into_iter().map(|(cid, id, cmd)| (cid, id, cmd, 0)));
        let mut to_shell = false;
        for (cid, id, cmd, tries) in work {
            tracing::debug!(%id, kind = cmd.kind(), tries, "in-process command");
            // A read of a transcript that is not in memory (an archived session) starts its load and waits for it.
            if let Some(sid) = self.unloaded_target(&cmd) {
                let gone = tries > 0 && self.session(sid).is_some_and(|s| !s.transcript_loading && !s.transcript_loaded);
                if gone {
                    hub.reply(cid, id, Err(ProtoError::new(ErrorCode::NotFound, "the stored transcript was not found")), ts);
                } else {
                    if let Some(Edited::Key(Some(key))) = self.edit(sid, SessionEdit::BeginLoad) {
                        self.load_transcripts_bg::<()>("load transcript", vec![key], None::<fn()>);
                    }
                    hub.defer((cid, id, cmd, tries.saturating_add(1)));
                }
                continue;
            }
            if is_shell_command(&cmd) {
                shell.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push((cid, id, cmd));
                to_shell = true;
            } else {
                let r = self.read_command(&cmd, None, hub.board_version());
                hub.reply(cid, id, r, ts);
            }
        }
        if hub.sessions_watched() {
            hub.diff_sessions(ts, |seen| diff_sessions(self, seen));
        }
        hub.flush(ts);
        let _ = to_shell;
        self.changes.notify(Change::Hub);
    }
}

/// The commands that spawn GPUI work or settle on the shell's tasks: the actor passes them on.
pub fn is_shell_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::NewSession { .. }
            | Command::Send { .. }
            | Command::Steer { .. }
            | Command::Cancel { .. }
            | Command::Stop { .. }
            | Command::AnswerPermission { .. }
            | Command::Archive { .. }
            | Command::UploadBlob { .. }
            | Command::MoveCard { .. }
            | Command::DecideCard { .. }
            | Command::AcknowledgeConsequences { .. }
            | Command::SetAutopilot { .. }
            | Command::SetGate { .. }
            | Command::SetFsd { .. }
            | Command::SetCouncilPick { .. }
            | Command::CouncilOverturn { .. }
    )
}


/// The events for what changed in the sessions since the followers were last told (see [`SeenSession`]):
/// a new or changed session is `SessionUpserted`, a new status `StatusChanged`, each new transcript item
/// `ItemAppended`, a changed last item `ItemUpdated`. A session seen for the first time gets only its
/// `SessionUpserted`: the transcript comes by `GetSession`/`GetTranscriptPage`.
fn diff_sessions(host: &Host, seen: &mut std::collections::HashMap<String, SeenSession>) -> Vec<moe_proto::Event> {
    use moe_proto::Event;
    let mut out = Vec::new();
    for s in &host.sessions {
        let info = host.session_info(s, Some(crate::mcp_rules::LAST_MESSAGE_CUT));
        let s: &dyn moe_proto::SessionRead = s;
        let (items, key) = (&s.transcript().items, info.session_id.clone());
        let Some(old) = seen.get_mut(&key) else {
            out.push(Event::SessionUpserted { session: info.clone() });
            seen.insert(key, SeenSession { info, loaded: s.transcript_loaded(), items: items.len(), last_item: items.last().cloned(), open_permissions: Vec::new() });
            continue;
        };
        // A transcript that just came in from the store is not an append: followers read it by page.
        if s.transcript_loaded() && !old.loaded {
            old.loaded = true;
            old.items = items.len();
            old.last_item = items.last().cloned();
            old.open_permissions.clear();
        }
        if old.info.status != info.status {
            out.push(Event::StatusChanged { session_id: key.clone(), status: info.status });
        }
        if old.info != info {
            out.push(Event::SessionUpserted { session: info.clone() });
        }
        if items.len() > old.items {
            for (index, item) in items.iter().enumerate().skip(old.items) {
                out.push(Event::ItemAppended { session_id: key.clone(), index, item: item.clone() });
                // A request still waiting for an answer (the auto-answer rules have already had their say).
                if let moe_proto::Item::Permission(p) = item
                    && p.answer.is_none()
                {
                    out.push(Event::PermissionRequested { session_id: key.clone(), index, permission: p.clone() });
                    old.open_permissions.push(index);
                }
            }
        } else if let (Some(last), true) = (items.last(), items.len() == old.items)
            && old.last_item.as_ref() != Some(last)
        {
            out.push(Event::ItemUpdated { session_id: key.clone(), index: items.len() - 1, item: last.clone() });
        }
        // An answered request that is no longer the last item still changed: say so once.
        let last = items.len().wrapping_sub(1);
        let answered: Vec<usize> = old.open_permissions.iter().copied().filter(|i| !matches!(items.get(*i), Some(moe_proto::Item::Permission(p)) if p.answer.is_none())).collect();
        for index in answered {
            old.open_permissions.retain(|i| *i != index);
            if index != last && let Some(item) = items.get(index) {
                out.push(Event::ItemUpdated { session_id: key.clone(), index, item: item.clone() });
            }
        }
        if items.len() != old.items || old.last_item.as_ref() != items.last() {
            old.last_item = items.last().cloned();
        }
        old.items = items.len();
        old.info = info;
    }
    seen.retain(|k, _| host.sessions.iter().any(|s| s.key == *k));
    out
}

