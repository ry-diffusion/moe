//! The steps of a move as commands of a window (MOE-1610): who may ask for each, and the words of a refusal.

use std::path::PathBuf;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use moe_acp::AgentKind;
use moe_db::moves::{self, Move, OUT};
use moe_proto::{
    Command, ErrorCode, MoveAsked, MoveDropped, MoveHeld, MoveLook, MovePackage, MovePiece, MoveProof, MoveReceipt, MoveSide, MoveState, MoveWait, Moves, ProtoError, Reason, Reply, RequestId, SecretText,
};

use super::{Bring, Going, Left, Look, PIECE, Question, Receipt, Refused, Sealed, Wait, arrive, ask, close, db, give_up, give_up_there, host_id, leave, look, on, open, pack_again, package, put, read, receive, settled};
use crate::actor::HostHandle;
use crate::host::Host;
use crate::hub::Hub;

pub(crate) fn is_move_command(cmd: &Command) -> bool {
    matches!(
        cmd,
        Command::ListMoves
            | Command::AskMove { .. }
            | Command::LookMove { .. }
            | Command::LeadMove { .. }
            | Command::LeaveMove { .. }
            | Command::PackMove { .. }
            | Command::ReadMove { .. }
            | Command::PutMove { .. }
            | Command::ReceiveMove { .. }
            | Command::CloseMove { .. }
            | Command::OpenMove { .. }
            | Command::SettleMove { .. }
            | Command::GiveUpMove { .. }
            | Command::DropMove { .. }
    )
}

/// The move that began, which a command is a step of.
fn step_of(cmd: &Command) -> Option<&str> {
    match cmd {
        Command::PackMove { id }
        | Command::ReadMove { id, .. }
        | Command::PutMove { id, .. }
        | Command::ReceiveMove { id, .. }
        | Command::OpenMove { id, .. }
        | Command::SettleMove { id }
        | Command::GiveUpMove { id }
        | Command::DropMove { id, .. } => Some(id),
        Command::CloseMove { receipt } => Some(&receipt.id),
        _ => None,
    }
}

impl From<Refused> for ProtoError {
    fn from(r: Refused) -> Self {
        use ErrorCode as C;
        use Reason as R;
        let (code, reason) = match &r {
            Refused::Off => (C::NotAvailable, R::MoveOff),
            Refused::Unknown => (C::NotFound, R::SessionNotFound),
            Refused::Busy => (C::Busy, R::MoveBusy),
            Refused::Led => (C::Conflict, R::MoveLed),
            Refused::Already => (C::Conflict, R::MoveAlready),
            Refused::Stays => (C::Conflict, R::MoveStays),
            Refused::Waits(_) => (C::Conflict, R::MoveWaits),
            Refused::Git(_) => (C::Conflict, R::MoveFolder),
            Refused::Account(Question::OtherAccount) => (C::Conflict, R::MoveOtherAccount),
            Refused::Account(Question::UnknownAccount) => (C::Conflict, R::MoveUnknownAccount),
            Refused::Package(_) => (C::BadRequest, R::MovePackageBad),
            Refused::NotForHere => (C::BadRequest, R::MoveNotForHere),
            Refused::OtherRepository => (C::Conflict, R::MoveOtherRepository),
            Refused::NoRoom { .. } => (C::Conflict, R::MoveNoRoom),
            Refused::EngineFileThere => (C::Conflict, R::MoveEngineFile),
            Refused::Proof => (C::Forbidden, R::MoveProof),
            Refused::State(_) => (C::Conflict, R::MoveWrongState),
            Refused::NotYours => return ProtoError::new(C::Forbidden, r.to_string()),
            Refused::Failed(_) => return ProtoError::new(C::Internal, r.to_string()),
            #[cfg(any(test, feature = "test-support"))]
            Refused::Fell => return ProtoError::new(C::Internal, r.to_string()),
        };
        ProtoError::because(code, reason, r.to_string())
    }
}

fn waits(w: Wait) -> MoveWait {
    match w {
        Wait::Turn => MoveWait::Turn,
        Wait::Message => MoveWait::Message,
        Wait::Question => MoveWait::Question,
        Wait::Task => MoveWait::Task,
        Wait::Terminal => MoveWait::Terminal,
        Wait::Watch => MoveWait::Watch,
        Wait::Helper => MoveWait::Helper,
        Wait::Loading => MoveWait::Loading,
    }
}

fn ready(l: Left) -> Reply {
    MovePackage { id: l.id, size: l.sealed.size, sha256: l.sealed.sha256, whole: l.whole, stays: l.stays }.into()
}

fn engine(code: &str) -> Result<AgentKind, ProtoError> {
    AgentKind::from_code(code).ok_or_else(|| ProtoError::because(ErrorCode::BadRequest, Reason::EngineUnknown, "no such engine"))
}

fn state(s: &str) -> MoveState {
    match s {
        moves::PACKING => MoveState::Packing,
        moves::PACKED => MoveState::Packed,
        moves::MOVED => MoveState::Moved,
        moves::SETTLED => MoveState::Settled,
        moves::ARRIVING => MoveState::Arriving,
        moves::WAITING => MoveState::Waiting,
        moves::OPEN => MoveState::Open,
        moves::UNDONE => MoveState::Undone,
        _ => MoveState::Unknown,
    }
}

impl Host {
    /// Answers `cmd` of `cid`. The steps run off this thread, and go on when who asked is gone.
    pub(crate) fn serve_move_command(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let (out, kind) = (hub.clone(), cmd.kind());
        let now = || u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let Some(me) = self.mailbox.clone() else {
            return hub.reply(cid, id, Err(ProtoError::new(ErrorCode::Internal, super::CLOSING)), now());
        };
        // A step that moves no state is no news.
        let silent = matches!(cmd, Command::ListMoves | Command::AskMove { .. } | Command::LookMove { .. } | Command::ReadMove { .. } | Command::PutMove { .. });
        let begins = match &cmd {
            Command::LeaveMove { window, .. } => Some(window.clone()),
            _ => None,
        };
        if let Command::LeadMove { id: of, window, on } = &cmd {
            let led = self.lead(hub, cid, of, window, *on);
            if led == Ok(true) {
                hub.moves_changed(now());
            }
            return hub.reply(cid, id, led.map(|_| Reply::Ack).map_err(Into::into), now());
        }
        if let Some(of) = step_of(&cmd)
            && let Err(e) = self.moving.leads.steps(of, cid)
        {
            return hub.reply(cid, id, Err(e.into()), now());
        }
        let Some(by) = hub.who(cid) else {
            return hub.reply(cid, id, Err(ProtoError::new(ErrorCode::Forbidden, "who asks has no name here")), now());
        };
        // From here on a list waits for it: nobody is told that there is no move while one may be beginning.
        let (begun, lists) = smol::channel::bounded(1);
        self.moving.begins.retain(|b| !b.is_closed());
        let asked = self.moving.begins.clone();
        if begins.is_some() {
            self.moving.begins.push(lists);
        }
        let of = match &cmd {
            Command::AskMove { session_id } | Command::LeaveMove { session_id, .. } => match self.resolve_session(session_id, None) {
                Ok(sid) => sid,
                Err(e) => return hub.reply(cid, id, Err(ProtoError::because(ErrorCode::NotFound, Reason::SessionNotFound, e)), now()),
            },
            _ => 0,
        };
        self.runtime
            .spawn(async move {
                let answer = match cmd {
                    Command::ListMoves => match known(asked).await {
                        Ok(()) => sides(&me, &out, cid, &by).await,
                        Err(e) => Err(e.into()),
                    },
                    cmd => does(&me, &by, of, cmd, begun).await,
                };
                me.post_named("move_command", move |h| {
                    if let Err(e) = &answer {
                        tracing::info!(%id, kind, code = ?e.code, reason = ?e.reason, message = %e.message, "a step of a move was refused");
                    }
                    if let (Some(window), Ok(Reply::MovePackage(p))) = (begins, &answer) {
                        let _ = h.lead(&out, cid, &p.id, &window, true);
                    }
                    if !silent {
                        out.moves_changed(now());
                    }
                    out.reply(cid, id, answer, now());
                });
            })
            .detach();
    }

    /// True when who leads `id` changed.
    fn lead(&mut self, hub: &Hub, cid: u64, id: &str, window: &str, on: bool) -> Result<bool, Refused> {
        if !package::is_hex(id, 32) {
            return Err(Refused::Unknown);
        }
        if window.is_empty() || window.len() > 64 {
            return Err(Refused::Led);
        }
        if !on {
            return Ok(self.moving.leads.leave(id, window));
        }
        let busy = self.moving.busy.clone();
        let busy = |id: &str| busy.lock().unwrap_or_else(std::sync::PoisonError::into_inner).contains(id);
        self.moving.leads.take(id, window, cid, busy, |c| hub.is_here(c))
    }
}

/// How long a list waits for a conversation that was asked to leave. To look at a big folder may take longer, and it is asked again.
const KNOWN_WITHIN: Duration = Duration::from_secs(10);

/// Until each that was asked to leave before is written down, or was refused.
async fn known(asked: Vec<smol::channel::Receiver<()>>) -> Result<(), Refused> {
    let all = async {
        for one in asked {
            // It says nothing: it closes.
            let _ = one.recv().await;
        }
        Ok(())
    };
    let late = async {
        smol::Timer::after(KNOWN_WITHIN).await;
        Err(Refused::Busy)
    };
    smol::future::or(all, late).await
}

/// The moves this Host has a side of. With the switch off and none of them there is nothing to say.
async fn sides(h: &HostHandle, hub: &Hub, cid: u64, by: &str) -> Result<Reply, ProtoError> {
    let rows = db("moves", |db| db.moves()).await?;
    if !on() && rows.is_empty() {
        return Err(Refused::Off.into());
    }
    let (ids, hub) = (rows.iter().map(|m| m.id.clone()).collect::<Vec<_>>(), hub.clone());
    let led = h.call_async("move_leads", move |h| {
        let of = |id: &String| h.moving.leads.by_another(id, cid, h.moving.is_busy(id), |c| hub.is_here(c));
        ids.iter().map(of).collect::<Vec<_>>()
    });
    let led = led.await.ok_or_else(super::closing)?;
    let side = |(m, led): (Move, bool)| {
        let (id, session_id, other) = (m.id.clone(), m.session_key.clone(), m.other_key.clone());
        let (out, state) = (m.side == OUT, state(&m.state));
        let side = MoveSide { id, out, state, session_id, other, to: String::new(), project: String::new(), profile: None, size: 0, sha256: String::new(), mine: false, led, at: m.updated };
        if out { leave::said(&m, by, side) } else { side }
    };
    Ok(Moves { host: host_id().await?, on: on(), client: cid, moves: rows.into_iter().zip(led).map(side).collect() }.into())
}

async fn does(h: &HostHandle, by: &str, sid: u64, cmd: Command, begun: smol::channel::Sender<()>) -> Result<Reply, ProtoError> {
    Ok(match cmd {
        Command::AskMove { .. } => match ask(h, sid).await {
            Ok(a) => MoveAsked { waits: vec![], repository: a.repository, agent: a.agent.code().into(), account: a.account.map(SecretText), remembers: a.remembers, stays: a.stays, bytes: a.bytes }.into(),
            Err(Refused::Waits(all)) => MoveAsked { waits: all.into_iter().map(waits).collect(), ..MoveAsked::default() }.into(),
            Err(e) => return Err(e.into()),
        },
        Command::LookMove { repository, agent, profile } => {
            let Look { host, repository, projects, commits, engine, account, free } = look(h, &repository, engine(&agent)?, profile.as_deref()).await?;
            let projects = projects.iter().map(|p| p.display().to_string()).collect();
            MoveLook { host, repository, projects, commits, engine, account: account.map(SecretText), free }.into()
        }
        Command::LeaveMove { to, project, profile, whole, .. } => {
            let MoveLook { host, repository, projects, commits, engine, account, free } = to;
            let to = Look { host, repository, projects: projects.into_iter().map(PathBuf::from).collect(), commits, engine, account: account.map(|a| a.0), free };
            ready(leave::leave_telling(h, sid, Going { by: by.into(), to, project: project.into(), profile, whole }, begun).await?)
        }
        Command::PackMove { id } => ready(pack_again(h, &id).await?),
        Command::ReadMove { id, offset } => MovePiece { data: SecretText(STANDARD.encode(read(h, &id, by, offset).await?)) }.into(),
        Command::PutMove { id, offset, size, data } => {
            // Judged on the text, before it is decoded.
            if data.0.len() > PIECE.div_ceil(3) * 4 {
                return Err(Refused::Package("a piece is bigger than it may be".into()).into());
            }
            let piece = STANDARD.decode(data.0).map_err(|_| Refused::Package("a piece does not read".into()))?;
            MoveHeld { bytes: put(h, &id, offset, size, piece).await? }.into()
        }
        Command::ReceiveMove { id, size, sha256, project, profile, words } => {
            let bring = Bring { id: id.clone(), sealed: Sealed { size, sha256 }, project: project.into(), profile, words };
            let done = receive(h, bring).await;
            if matches!(done, Err(Refused::Package(_))) {
                arrive::discard(h, &id).await;
            }
            let Receipt { id, key, sha256, proof } = done?;
            MoveReceipt { id, key, sha256, proof: SecretText(proof) }.into()
        }
        Command::CloseMove { receipt: MoveReceipt { id, key, sha256, proof } } => {
            let receipt = Receipt { id, key, sha256, proof: proof.0 };
            MoveProof { proof: SecretText(close(h, &receipt.id, &receipt).await?) }.into()
        }
        Command::OpenMove { id, proof } => open(h, &id, &proof.0).await.map(|()| Reply::Ack)?,
        Command::SettleMove { id } => settled(h, &id).await.map(|()| Reply::Ack)?,
        Command::GiveUpMove { id } => MoveProof { proof: SecretText(give_up(h, &id).await?) }.into(),
        Command::DropMove { id, proof } => MoveDropped { folder: give_up_there(h, &id, &proof.0).await?.map(|d| d.display().to_string()) }.into(),
        other => return Err(ProtoError::new(ErrorCode::BadRequest, other.kind())),
    })
}
