//! The writes the daemon serves without a window (card #634): `Send` and `Steer` into a running turn, `Cancel`, `Stop`, `Archive`,
//! `AnswerPermission`, `UploadBlob`, `MoveCard`, `DecideCard`, `AcknowledgeConsequences`, `AnswerDraft`, `CouncilOverturn` and the
//! settings of the Autopilot dialog (card #1125).
//!
//! Nothing here is a second rule. Each command ends in the function the desktop and the sessions MCP end in: `plan_write` and
//! `deliver_planned` (ADR 0012's steer), `stop_planned`, `archive_sessions`, `answer_permission`, `move_write` + `card_landed` or
//! `move_card_planned`, `decide_card`, `acknowledge_card`. Who may send which command is the daemon's `policy` (ADR 0064), checked once
//! before dispatch, default-deny; a command that gets here is the user's own, as on the desktop (no caller session, no lease).

use moe_proto::{Answered, Archived, BlobStored, CardNote, Command, Delivered as DeliveredReply, ErrorCode, Lane, MessageReply, Moved, Overturned, ProtoError, Reason, Reply, RequestId, SessionStarted, SettingsValues};

use crate::host::Host;
use crate::hub::Hub;
use crate::orchestra::cards::{MoveArgs, moved_message, move_write};
use crate::orchestra::council::OverturnRefusal;
use crate::relay::Outbound;
use crate::store;
use crate::write::{WritePlan, board_failure, priority_code, refused};

fn closing() -> ProtoError {
    ProtoError::new(ErrorCode::Internal, "the database is not answering")
}

impl Host {
    /// Serves `cmd` if the daemon can without a window; `None` for the commands that still need one (`NewSession`).
    pub(crate) fn headless_write(&mut self, hub: &Hub, cmd: &Command) -> Option<Result<Reply, ProtoError>> {
        Some(match cmd {
            Command::Send { .. } | Command::Steer { .. } => self.headless_deliver(cmd),
            Command::Cancel { .. } | Command::Stop { .. } => self.headless_stop(hub, cmd),
            Command::Archive { .. } => self.headless_archive(cmd),
            Command::AnswerPermission { session_id, index, option_id, answers, remember } => {
                let i = moe_i18n::I18n::new(self.i18n.lang);
                let skipped = i.t("ask-skipped");
                self.answer_permission(session_id, None, *index, option_id.clone(), answers.clone(), *remember, skipped, &i).map(|()| Answered { answered: true }.into())
            }
            Command::UploadBlob { mime, data } => crate::write::upload_image(mime, data).map(|img| BlobStored { sha256: self.stash_image(img).sha256 }.into()),
            Command::UploadFile { name, mime, data } => crate::write::upload_file(name, mime, data).map(|up| BlobStored { sha256: self.stash_file(up) }.into()),
            Command::MoveCard { card, lane, note, depends_on, project: _ } => self.headless_move(hub, *card, *lane, note.as_deref(), depends_on.as_deref()),
            Command::DecideCard { card, text, project: _ } => self.decide_card(*card, text).map(|message| CardNote { card: *card, message }.into()),
            Command::AcknowledgeConsequences { card, project: _ } => self.acknowledge_card(*card).map_err(board_failure).map(|message| CardNote { card: *card, message }.into()),
            Command::AnswerDraft { card, project: _, read, go, message, picks } => self.answer_issue(*card, read, *go, message, picks.clone()).map(|()| Reply::Ack),
            Command::EditParts { card, parts } => self.order_parts(*card, parts.clone()).map_err(board_failure).map(|()| Reply::Ack),
            Command::CouncilOverturn { decision } => self.headless_overturn(hub, *decision),
            Command::SetAutopilot { .. } | Command::SetGate { .. } | Command::SetFsd { .. } | Command::SetCouncilPick { .. } | Command::SetMemberSkill { .. } | Command::SetMemberAsk { .. } => crate::settings::write_setting(cmd).map(|(project, values)| {
                self.board_dirty();
                self.autopilot_soon();
                hub.settings_changed(project, values.clone());
                Reply::Settings(values)
            }),
            _ => return None,
        })
    }

    /// `NewSession`, for an app whose window is only a client (ADR 0177): `branch` is what git said of the folder.
    fn new_session(&mut self, cmd: &Command, branch: Option<String>) -> Result<Reply, ProtoError> {
        let Command::NewSession { title, prompt, agent, cwd, model, effort, perm_mode } = cmd else {
            return Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not NewSession", cmd.kind())));
        };
        // Before `start_target`, which takes the default folder for one that is gone: work must not start in a folder nobody asked for.
        if !cwd.is_empty() && !std::path::Path::new(cwd).is_dir() {
            return Err(ProtoError::because(ErrorCode::NotFound, Reason::FolderMissing, "no such folder on this computer"));
        }
        let (agent, cwd) = self.start_target(None, agent.as_deref(), Some(cwd.into()), self.new_session.agent, &self.new_session.cwd.clone());
        let id = self.create_background_session(agent, cwd, None, branch);
        self.name_new_session(id, title.as_deref(), prompt.as_deref());
        // One the person starts has a person's name, as the agents have, and what it is about after it (MOE-1552).
        if title.is_none()
            && let Some(name) = self.drawn_name(id, &[])
            && let Some(s) = self.session_mut(id)
        {
            s.title = if s.title.is_empty() { name.into() } else { format!("{name} · {}", s.title) };
        }
        let key = self.session(id).map(|s| s.key.clone()).ok_or_else(|| ProtoError::new(ErrorCode::Internal, "the session was not created"))?;
        self.apply_new_session_choices(&key, model, effort, perm_mode);
        self.save(id);
        if let Some(prompt) = prompt {
            self.send_prompt(id, prompt.clone(), vec![], vec![], None);
        }
        Ok(SessionStarted { session_id: key, status: "started".into() }.into())
    }

    /// Answers `NewSession` once git, which runs off the actor's thread, has told the folder's branch.
    pub(crate) fn serve_new_session(&mut self, hub: &Hub, cid: u64, id: RequestId, cmd: Command) {
        let Command::NewSession { cwd, .. } = &cmd else { return };
        let (hub, dir) = (hub.clone(), std::path::PathBuf::from(cwd));
        let land = move |h: &mut Host, branch| {
            let r = h.new_session(&cmd, branch);
            if let Err(e) = &r {
                tracing::info!(%id, code = ?e.code, message = %e.message, "new session refused");
            }
            hub.reply(cid, id, r, u64::try_from(moe_db::now()).unwrap_or(0) * 1000);
        };
        let Some(me) = self.mailbox.clone() else { return land(self, None) };
        self.runtime
            .spawn(async move {
                let branch = smol::unblock(move || crate::session::git_branch(&dir)).await;
                me.post_named("new_session", move |h| land(h, branch));
            })
            .detach();
    }

    /// `Send` and `Steer`: the Host plans how the message goes (a turn, the queue, a steer into the running turn, an interrupt) and
    /// `deliver_planned` does it, the one function the desktop and `send_message` use.
    pub(crate) fn headless_deliver(&mut self, cmd: &Command) -> Result<Reply, ProtoError> {
        let WritePlan::Deliver { id, how, sender, images, uploaded } = self.plan_write(cmd, None)? else { return Err(ProtoError::new(ErrorCode::Internal, "not a delivery plan")) };
        let (msg, files, priority) = match cmd {
            Command::Send { message, priority, files, .. } => (message.clone(), files.iter().cloned().chain(uploaded).collect(), priority_code(*priority)),
            Command::Steer { message, .. } => (message.clone(), vec![], "next"),
            other => return Err(ProtoError::new(ErrorCode::UnknownCommand, format!("{} is not a delivery", other.kind()))),
        };
        let out = Outbound { from: None, user: true, to: id, msg, images, files, priority: priority.to_string(), how, sender };
        let d = self.deliver_planned(out, false).map_err(refused)?;
        Ok(DeliveredReply { delivery: d.kind.to_string(), message: d.text }.into())
    }

    fn headless_stop(&mut self, hub: &Hub, cmd: &Command) -> Result<Reply, ProtoError> {
        let WritePlan::Stop { id, target, lane } = self.plan_write(cmd, None)? else { return Err(ProtoError::new(ErrorCode::Internal, "not a stop plan")) };
        let (end, reason) = match cmd {
            Command::Stop { end, reason, .. } => (end.unwrap_or(false), reason.as_deref().unwrap_or("stopped by its orchestrator")),
            _ => (false, ""),
        };
        let (message, moved) = self.stop_planned(id, &target, end, reason, lane);
        if let Some(moved) = moved {
            hub.card_changed(moved.view);
        }
        Ok(MessageReply { message }.into())
    }

    fn headless_archive(&mut self, cmd: &Command) -> Result<Reply, ProtoError> {
        let WritePlan::Archive { ids } = self.plan_write(cmd, None)? else { return Err(ProtoError::new(ErrorCode::Internal, "not an archive plan")) };
        self.archive_sessions(&ids);
        // A card an archived worker left in needs_you stops holding a WIP slot, as after the desktop's archive.
        self.release_orphans();
        Ok(Archived { archived: self.session(ids[0]).is_some_and(|s| s.archived) }.into())
    }

    /// `MoveCard` from a remote client: the user's move (no role gate, no lease). Without dependencies it is the desktop's move (cache
    /// first, write queued); with them it is the MCP's fenced write, with the role `user`. Either way the plan of what follows runs.
    fn headless_move(&mut self, hub: &Hub, card: i64, lane: Lane, note: Option<&str>, deps: Option<&[i64]>) -> Result<Reply, ProtoError> {
        let Some(before) = self.cached_card(card) else {
            return Err(board_failure("no such card".into()));
        };
        // The person asks for changes: a round too (MOE-1592), kept before who made it is told.
        let asked = note.filter(|n| !n.trim().is_empty() && lane == Lane::Building && before.branch.is_some());
        let asked = asked.filter(|_| match before.lane.as_str() {
            "validating" | "ready" => true,
            "needs_you" => self.change_is_asked(card),
            _ => false,
        });
        if let Some(asked) = asked {
            self.sent_back_by_hand(&before, asked, crate::comment::PERSON);
        }
        let moved = match deps {
            None => self.move_card_as(card, lane.code(), note, crate::comment::PERSON).map_err(board_failure)?,
            Some(deps) => {
                let args = MoveArgs { id: card, lane: lane.code().to_string(), epoch: None, note: note.map(str::to_string), deps: Some(deps.to_vec()) };
                let (before, now) = store::with("move card", |db| {
                    let moved = move_write(db, "user", &args)?;
                    if moved.is_ok() {
                        db.moved_by(card, crate::comment::PERSON, "")?;
                    }
                    Ok(moved)
                })
                .ok_or_else(closing)?
                .map_err(board_failure)?;
                self.card_landed(&before, &now, note, "user")
            }
        };
        // The person takes the issue as it is, whatever the review says.
        if moved.card.lane == "ready" {
            self.readied_by_person(card);
        }
        // The plan of a move tells who made it only of what comes back from its validation.
        if asked.is_some() && before.lane == "needs_you" && moved.card.lane == "building" {
            self.tell_maker(&moved.card);
        }
        let message = moved_message(&moved.card);
        let lane = Lane::from_code(&moved.card.lane).ok_or_else(|| ProtoError::new(ErrorCode::Internal, format!("card is in an unknown lane {}", moved.card.lane)))?;
        hub.card_changed(moved.view);
        Ok(Moved { card, lane, message }.into())
    }

    /// `CouncilOverturn`: the atomic flip, then what it owes the card and the worker, as the desktop does.
    fn headless_overturn(&mut self, hub: &Hub, id: i64) -> Result<Reply, ProtoError> {
        let (d, project) = self.overturn_check(id)?;
        match store::with("overturn", |db| db.overturn_council_decision(id)) {
            Some(true) => {}
            Some(false) => return Err(OverturnRefusal::AlreadyOverturned.into()),
            None => return Err(ProtoError::new(ErrorCode::Internal, "the overturn could not be saved")),
        }
        let plan = self.overturned(&d, id);
        if let Some((c, note)) = plan.card
            && let Ok(moved) = self.move_card_planned(c.id, "needs_you", Some(&note))
        {
            hub.card_changed(moved.view);
        }
        if let Some((wid, msg)) = plan.worker {
            self.send_system(wid, msg, "note");
        }
        hub.settings_changed(Some(project), SettingsValues::council_overturned(id));
        Ok(Overturned { decision: id, overturned: true }.into())
    }

    /// `DecideCard`: a decision of the person on the card's log. The card must exist, and the record that releases a sensitive card
    /// (ADR 0085, `leu o diff #<card>: ...`) is the orchestrator's alone, so no command can write it.
    pub fn decide_card(&self, id: i64, text: &str) -> Result<String, ProtoError> {
        if self.cached_card(id).is_none() {
            return Err(board_failure("no such card".into()));
        }
        let mark = moe_core::consequences::READ_MARK;
        if text.trim_start().get(..mark.len()).is_some_and(|h| h.eq_ignore_ascii_case(mark)) {
            return Err(ProtoError::because(ErrorCode::Forbidden, Reason::OrchestratorOnly, "only the orchestrator records that it read the diff"));
        }
        store::log_decision("decision", id, text, crate::comment::PERSON, "");
        Ok(format!("decision logged on card {id_code}", id_code = store::code_of(id)))
    }
}
