//! The side of a made-up Host in a move (MOE-1610). It judges each step as the real one: nothing is closed without the receipt, and nothing opens
//! without the proof.

use std::collections::BTreeMap;

use moe_proto::{
    Command, Envelope, ErrorCode, Event, MoveAsked, MoveDropped, MoveHeld, MoveLook, MovePackage,
    MovePiece, MoveProof, MoveReceipt, MoveSide, MoveState, Moves, ProtoError, Reason, Reply,
    RequestId, SecretText,
};

use super::{Inner, TestHost, reconnecting, told};

/// As much of a package as comes at once.
const PIECE: usize = 500;
/// How much a package has.
pub const PACKAGE: usize = 1_200;

/// What happens to the next step of a kind.
#[derive(Clone, Debug)]
pub enum Trouble {
    /// The link is gone, before the step was done or after it.
    FallsBefore,
    FallsAfter,
    Refuses(ProtoError),
    /// No answer comes until [`TestHost::release`].
    Holds,
}

#[derive(Default)]
pub(super) struct Side {
    /// The id it has in a move. Moves are off in one with none.
    host: String,
    /// The switch was put off after moves were made.
    off: bool,
    pub(super) client: u64,
    rows: Vec<MoveSide>,
    leads: BTreeMap<String, (String, u64)>,
    /// What came of each package.
    inbox: BTreeMap<String, String>,
    /// Each with how many commands of its kind go well before it.
    troubles: Vec<(String, usize, Trouble)>,
    asked: MoveAsked,
    look: MoveLook,
    /// The folder that stays there when one is dropped.
    folder: Option<String>,
    count: u32,
}

/// The made-up package of this move.
pub fn package(id: &str) -> String {
    format!("PACKAGE-{id}-").repeat(PACKAGE)[..PACKAGE].into()
}

fn no(code: ErrorCode, reason: Reason) -> ProtoError {
    ProtoError::because(code, reason, "no")
}

fn wrong() -> ProtoError {
    no(ErrorCode::Conflict, Reason::MoveWrongState)
}

pub(super) fn is_step(cmd: &Command) -> bool {
    let kind = cmd.kind();
    kind.ends_with("_move") || kind == "list_moves"
}

impl Side {
    /// What is to happen with this command, once.
    pub(super) fn trouble(&mut self, cmd: &Command) -> Option<Trouble> {
        let at = self.troubles.iter().position(|t| t.0 == cmd.kind())?;
        let left = &mut self.troubles[at].1;
        if *left > 0 {
            *left -= 1;
            return None;
        }
        Some(self.troubles.remove(at).2)
    }

    /// The switch of the settings.
    pub(super) fn put(&mut self, on: bool) {
        self.off = !on;
    }

    fn row(&mut self, id: &str, out: bool) -> Result<&mut MoveSide, ProtoError> {
        let mut all = self.rows.iter_mut();
        all.find(|m| m.id == id && m.out == out)
            .ok_or(no(ErrorCode::NotFound, Reason::SessionNotFound))
    }

    fn led(&self, id: &str) -> Result<(), ProtoError> {
        let mine = self.leads.get(id).is_some_and(|l| l.1 == self.client);
        mine.then_some(())
            .ok_or(no(ErrorCode::Conflict, Reason::MoveLed))
    }

    pub(super) fn does(&mut self, cmd: &Command) -> Result<Reply, ProtoError> {
        use MoveState as M;
        let begins = matches!(
            cmd,
            Command::AskMove { .. } | Command::LookMove { .. } | Command::LeaveMove { .. }
        );
        if self.host.is_empty() || self.off && begins {
            return Err(no(ErrorCode::NotAvailable, Reason::MoveOff));
        }
        Ok(match cmd.clone() {
            Command::ListMoves => {
                let (leads, client) = (&self.leads, self.client);
                let led = |m: &MoveSide| leads.get(&m.id).is_some_and(|l| l.1 != client);
                let rows = self.rows.iter().map(|m| MoveSide {
                    led: led(m),
                    ..m.clone()
                });
                Moves {
                    host: self.host.clone(),
                    on: !self.off,
                    client,
                    moves: rows.collect(),
                }
                .into()
            }
            Command::AskMove { .. } => self.asked.clone().into(),
            Command::LookMove { .. } => MoveLook {
                host: self.host.clone(),
                ..self.look.clone()
            }
            .into(),
            Command::LeadMove { id, window, on } => {
                let other = self.leads.get(&id).is_some_and(|l| l.0 != window);
                match (on, other) {
                    (true, true) => return Err(no(ErrorCode::Conflict, Reason::MoveLed)),
                    (true, false) => drop(self.leads.insert(id, (window, self.client))),
                    (false, false) => drop(self.leads.remove(&id)),
                    (false, true) => {}
                }
                Reply::Ack
            }
            Command::LeaveMove {
                session_id,
                window,
                to,
                project,
                profile,
                ..
            } => {
                let goes =
                    |m: &MoveSide| m.out && m.session_id == session_id && m.state != M::Undone;
                if self.rows.iter().any(goes) {
                    return Err(no(ErrorCode::Conflict, Reason::MoveAlready));
                }
                self.count += 1;
                let id = format!("{}-{}", self.host, self.count);
                self.leads.insert(id.clone(), (window, self.client));
                self.rows.push(MoveSide {
                    out: true,
                    to: to.host,
                    project,
                    profile,
                    size: PACKAGE as u64,
                    sha256: format!("sha-{id}"),
                    mine: true,
                    ..side(&id, M::Packed, session_id)
                });
                packed(id)
            }
            Command::PackMove { id } => {
                self.led(&id)?;
                let row = self.row(&id, true)?;
                if !matches!(row.state, M::Packing | M::Packed) {
                    return Err(wrong());
                }
                row.state = M::Packed;
                packed(id)
            }
            Command::ReadMove { id, offset } => {
                self.led(&id)?;
                if self.row(&id, true)?.state != M::Packed {
                    return Err(wrong());
                }
                let all = package(&id);
                let from = (offset as usize).min(all.len());
                let data = all[from..(from + PIECE).min(all.len())].into();
                MovePiece {
                    data: SecretText(data),
                }
                .into()
            }
            Command::PutMove {
                id, offset, data, ..
            } => {
                self.led(&id)?;
                if self.row(&id, false).is_ok() {
                    return Err(wrong());
                }
                let here = self.inbox.entry(id).or_default();
                if offset as usize == here.len() {
                    here.push_str(&data.0);
                }
                MoveHeld {
                    bytes: here.len() as u64,
                }
                .into()
            }
            Command::ReceiveMove { id, sha256, .. } => {
                self.led(&id)?;
                let key = format!("{}-came-{id}", self.host);
                match self.row(&id, false).map(|m| m.state) {
                    Ok(M::Waiting | M::Open) => {}
                    Ok(_) => return Err(wrong()),
                    Err(_) => {
                        if self.inbox.remove(&id) != Some(package(&id)) {
                            return Err(no(ErrorCode::BadRequest, Reason::MovePackageBad));
                        }
                        self.rows.push(side(&id, M::Waiting, key.clone()));
                    }
                }
                let proof = SecretText(format!("RECEIPT-{id}"));
                MoveReceipt {
                    id,
                    key,
                    sha256,
                    proof,
                }
                .into()
            }
            Command::CloseMove { receipt } => {
                let id = receipt.id;
                self.led(&id)?;
                if receipt.proof.0 != format!("RECEIPT-{id}") {
                    return Err(no(ErrorCode::Forbidden, Reason::MoveProof));
                }
                let row = self.row(&id, true)?;
                if !matches!(row.state, M::Packed | M::Moved | M::Settled) {
                    return Err(wrong());
                }
                if row.state == M::Packed {
                    (row.state, row.other) = (M::Moved, receipt.key);
                }
                MoveProof {
                    proof: SecretText(format!("CLOSED-{id}")),
                }
                .into()
            }
            Command::OpenMove { id, proof } => {
                self.led(&id)?;
                if proof.0 != format!("CLOSED-{id}") {
                    return Err(no(ErrorCode::Forbidden, Reason::MoveProof));
                }
                let row = self.row(&id, false)?;
                if !matches!(row.state, M::Waiting | M::Open) {
                    return Err(wrong());
                }
                row.state = M::Open;
                Reply::Ack
            }
            Command::SettleMove { id } => {
                self.led(&id)?;
                let row = self.row(&id, true)?;
                if !matches!(row.state, M::Moved | M::Settled) {
                    return Err(wrong());
                }
                row.state = M::Settled;
                Reply::Ack
            }
            Command::GiveUpMove { id } => {
                self.led(&id)?;
                let row = self.row(&id, true)?;
                if matches!(row.state, M::Moved | M::Settled) {
                    return Err(wrong());
                }
                row.state = M::Undone;
                MoveProof {
                    proof: SecretText(format!("UNDONE-{id}")),
                }
                .into()
            }
            Command::DropMove { id, proof } => {
                self.led(&id)?;
                self.inbox.remove(&id);
                if let Ok(row) = self.row(&id, false) {
                    if proof.0 != format!("UNDONE-{id}") {
                        return Err(no(ErrorCode::Forbidden, Reason::MoveProof));
                    }
                    if row.state == M::Open {
                        return Err(wrong());
                    }
                    row.state = M::Undone;
                }
                MoveDropped {
                    folder: self.folder.clone(),
                }
                .into()
            }
            other => return Err(ProtoError::new(ErrorCode::BadRequest, other.kind())),
        })
    }
}

pub(super) fn side(id: &str, state: MoveState, session_id: String) -> MoveSide {
    MoveSide {
        id: id.into(),
        out: false,
        state,
        session_id,
        other: String::new(),
        to: String::new(),
        project: String::new(),
        profile: None,
        size: 0,
        sha256: String::new(),
        mine: false,
        led: false,
        at: 0,
    }
}

fn packed(id: String) -> Reply {
    MovePackage {
        size: PACKAGE as u64,
        sha256: format!("sha-{id}"),
        whole: true,
        stays: Vec::new(),
        id,
    }
    .into()
}

impl Inner {
    /// Answers a step, with what was to happen to it.
    pub(super) fn step_of_move(&mut self, id: RequestId, cmd: &Command) {
        let trouble = self.moving.trouble(cmd);
        match trouble {
            Some(Trouble::Holds) => return self.held.push((id, cmd.clone())),
            Some(Trouble::FallsBefore) => return self.falls(id),
            Some(Trouble::Refuses(error)) => {
                let event = Event::Error {
                    id: Some(id),
                    error,
                };
                return self.push(0, event);
            }
            Some(Trouble::FallsAfter) | None => {}
        }
        let done = self.moving.does(cmd);
        if matches!(trouble, Some(Trouble::FallsAfter)) {
            return self.falls(id);
        }
        let quiet = [
            "list_moves",
            "ask_move",
            "look_move",
            "read_move",
            "put_move",
        ];
        if done.is_ok() && !quiet.contains(&cmd.kind()) {
            self.push(0, Event::MovesChanged);
        }
        let event = match done {
            Ok(reply) => Event::Reply { id, reply },
            Err(error) => Event::Error {
                id: Some(id),
                error,
            },
        };
        self.out.push(Envelope {
            seq: 0,
            ..told(event)
        });
    }

    fn falls(&mut self, id: RequestId) {
        self.link = Some(reconnecting());
        // It comes back as another connection.
        self.moving.client += 1;
        self.lose(id);
    }
}

impl TestHost {
    /// Moves are on, and this is its id in one. Any conversation may go, whole.
    pub fn moves_as(self, id: &str) -> Self {
        self.with(|h| {
            let account = Some(SecretText("ACCOUNT-ana".into()));
            h.moving.host = id.into();
            h.moving.asked = MoveAsked {
                repository: "exemplo.test/ana/loja".into(),
                agent: "claude".into(),
                account: account.clone(),
                remembers: true,
                bytes: PACKAGE as u64,
                ..MoveAsked::default()
            };
            h.moving.look = MoveLook {
                repository: "exemplo.test/ana/loja".into(),
                projects: vec!["/exemplo/outro".into(), super::PROJECTS[0].into()],
                engine: true,
                account,
                ..MoveLook::default()
            };
        });
        self
    }

    /// What it says of a conversation that would go, and of one that would come.
    pub fn says_of_moves(&self, says: impl FnOnce(&mut MoveAsked, &mut MoveLook)) {
        self.with(|h| says(&mut h.moving.asked, &mut h.moving.look));
    }

    /// This happens to the next command of this kind.
    pub fn trouble(&self, kind: &str, what: Trouble) {
        self.trouble_after(kind, 0, what);
    }

    /// The same, once this many of them went well.
    pub fn trouble_after(&self, kind: &str, well: usize, what: Trouble) {
        self.with(|h| h.moving.troubles.push((kind.into(), well, what)));
    }

    /// It has this side of a move, from before the window opened.
    pub fn has_move(&self, side: MoveSide) {
        self.with(|h| h.moving.rows.push(side));
    }

    /// The sides it has of moves.
    pub fn moves(&self) -> Vec<MoveSide> {
        self.with(|h| h.moving.rows.clone())
    }

    /// Its move of this id is so from now on, and nobody is told.
    pub fn move_is(&self, id: &str, state: MoveState) {
        self.with(|h| {
            let mut all = h.moving.rows.iter_mut();
            all.find(|m| m.id == id).expect("it has a side of it").state = state;
        });
    }

    /// The switch of moves is put off, or on again.
    pub fn moves_off(&self, off: bool) {
        self.with(|h| {
            h.moving.off = off;
            h.push(0, Event::MovesChanged);
        });
    }

    /// A conversation leaves by a request that came late, when nobody waits for its answer any more.
    pub fn leaves_late(&self, asked: &Command) {
        self.with(|h| {
            h.moving.does(asked).expect("it leaves");
            h.moving.leads.clear();
            h.push(0, Event::MovesChanged);
        });
    }

    /// Another window leads this one, or the one that did went away.
    pub fn led_by_another(&self, id: &str, led: bool) {
        self.with(|h| {
            h.moving.leads.remove(id);
            if led {
                let other = ("another".into(), u64::MAX);
                h.moving.leads.insert(id.into(), other);
            }
            h.push(0, Event::MovesChanged);
        });
    }

    /// The window that led closed, and nobody is told.
    pub fn leader_goes(&self, id: &str) {
        self.with(|h| h.moving.leads.remove(id));
    }

    /// It opens again: who led is forgotten.
    pub fn opens_again(&self) {
        self.with(|h| {
            h.moving.leads.clear();
            h.moving.client += 1;
        });
    }

    /// Something somebody changed stays there when a move is dropped.
    pub fn keeps_folder(&self, folder: &str) {
        self.with(|h| h.moving.folder = Some(folder.into()));
    }
}
