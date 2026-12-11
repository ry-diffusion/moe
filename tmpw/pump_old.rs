    /// Moves queued work between the host and its in-process clients: answers the commands, then
    /// delivers the recorded changes as one batch. Returns at once when there is none.
    pub fn pump_in_process(&mut self, cx: &mut Context<Self>) {
        if self.hub.idle() {
            return;
        }
        let ts = u64::try_from(moe_db::now()).unwrap_or(0) * 1000;
        let mut work = self.hub.take_deferred();
        work.extend(self.hub.take_commands().into_iter().map(|(cid, id, cmd)| (cid, id, cmd, 0)));
        for (cid, id, cmd, tries) in work {
            tracing::debug!(%id, kind = cmd.kind(), tries, "in-process command");
            // A read of a transcript that is not in memory (an archived session) starts its load and waits for it.
            if let Some(sid) = self.door_unloaded_target(&cmd) {
                let gone = tries > 0 && self.sessions().get(sid).is_some_and(|s| !s.transcript_loading() && !s.transcript_loaded());
                if gone {
                    self.hub.reply(cid, id, Err(ProtoError::new(ErrorCode::NotFound, "the stored transcript was not found")), ts);
                } else {
                    self.ensure_loaded(sid, cx);
                    self.hub.defer((cid, id, cmd, tries.saturating_add(1)));
                }
                continue;
            }
            let r = match cmd {
                Command::NewSession { .. } | Command::Send { .. } | Command::Steer { .. } | Command::Cancel { .. } | Command::Stop { .. } | Command::AnswerPermission { .. } | Command::Archive { .. } | Command::UploadBlob { .. } => self.write_command(&cmd, None, cx),
                Command::MoveCard { .. } | Command::DecideCard { .. } | Command::AcknowledgeConsequences { .. } => self.board_command(&cmd, None, None, cx),
                Command::SetAutopilot { .. } | Command::SetGate { .. } | Command::SetFsd { .. } | Command::SetCouncilPick { .. } => self.settings_command(&cmd, cx),
                // Answered by the awaited task, after the flip landed (see `council_overturn`).
                Command::CouncilOverturn { decision } => {
                    self.council_overturn(cid, id, decision, cx);
                    continue;
                }
                _ => self.read_command(&cmd, None),
            };
            self.hub.reply(cid, id, r, ts);
        }
        if self.hub.sessions_watched() {
            self.hub.diff_sessions(ts, |seen| self.diff_sessions(seen));
        }
        self.hub.flush(ts);
    }

