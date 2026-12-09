//! The host half of the SETTINGS write commands of the protocol (ADR 0049, phase 1.8, card #351): `SetAutopilot`,
//! `SetGate`, `SetFsd`, `SetCouncilPick`. (`CouncilOverturn` is a board effect that must be awaited, so it lives with the
//! council: `Moe::council_overturn`.)
//!
//! They are what the Autopilot dialog changes. Each ends in the function the dialog and the old toolbar pills called
//! (`set_autopilot`, `set_gate_enabled`, `toggle_fsd`, `set_project_pick`), so the keys and value formats in SQLite are
//! the ones older builds read. The sessions MCP exposes none of these settings, so there is no tool to share code with.
//! A change is also recorded on the hub as a `SettingsChanged` event for the clients that follow the board.

use std::path::Path;

use gpui::Context;
use moe_proto::{Command, ErrorCode};
use serde_json::{Map, Value, json};

use super::*;

type Failure = (ErrorCode, String);

/// The engines a council role can be pinned to (the codes stored in `council_<role>_agent`).
const COUNCIL_ENGINES: [&str; 2] = ["claude", "codex"];

fn bad(e: impl Into<String>) -> Failure {
    (ErrorCode::BadRequest, e.into())
}

fn project_of(project: &str) -> Result<&Path, Failure> {
    if project.trim().is_empty() {
        return Err(bad("project is empty"));
    }
    Ok(Path::new(project))
}

impl Moe {
    /// Serves one settings write command for the user's own UI or a remote client.
    pub fn settings_command(&mut self, cmd: &Command, cx: &mut Context<Self>) -> Result<Value, Failure> {
        let mut values = Map::new();
        let project = match cmd {
            Command::SetAutopilot { project, on } => {
                crate::orchestra::set_autopilot(project_of(project)?, *on);
                self.autopilot_soon(cx);
                cx.notify();
                values.insert("autopilot".into(), (*on).into());
                Some(project)
            }
            Command::SetGate { on } => {
                crate::orchestra::set_gate_enabled(*on);
                self.autopilot_soon(cx);
                cx.notify();
                values.insert("gate".into(), (*on).into());
                None
            }
            Command::SetFsd { project, on } => {
                self.toggle_fsd(project_of(project)?, *on, cx);
                values.insert("fsd".into(), (*on).into());
                Some(project)
            }
            Command::SetCouncilPick { project, role, agent, model } => {
                let path = project_of(project)?;
                if !moe_core::council::ROLES.contains(&role.as_str()) {
                    return Err(bad(format!("no council role {role:?}")));
                }
                if let Some(a) = agent
                    && !COUNCIL_ENGINES.contains(&a.as_str())
                {
                    return Err(bad(format!("no engine {a:?} (claude or codex)")));
                }
                if agent.is_none() && model.is_some() {
                    return Err(bad("a model needs an agent"));
                }
                let (ka, km) = (format!("council_{role}_agent"), format!("council_{role}_model"));
                crate::orchestra::set_project_pick(path, &ka, agent.as_deref());
                crate::orchestra::set_project_pick(path, &km, model.as_deref());
                self.board_changed(cx);
                values.insert(ka, json!(agent));
                values.insert(km, json!(model));
                Some(project)
            }
            other => return Err((ErrorCode::UnknownCommand, format!("{} is not a settings write command", other.kind()))),
        };
        self.hub.settings_changed(project.cloned(), values.clone());
        Ok(Value::Object(values))
    }

    /// The Autopilot dialog's switches and pickers: a settings command through the in-process client, as for any client.
    pub(crate) fn set_setting_via_client(&mut self, cmd: Command, cx: &mut Context<Self>) {
        let kind = cmd.kind();
        if let Err((code, message)) = self.ui_command(cmd, cx) {
            tracing::warn!(kind, ?code, %message, "settings command refused");
        }
    }

    /// The overturn button: `CouncilOverturn` through the in-process client. The reply comes after the awaited flip, so
    /// this only sends and pumps; it never waits. Refusals are logged by the reply's reader.
    pub(crate) fn overturn_via_client(&mut self, decision: i64, cx: &mut Context<Self>) {
        let mut client = self.ui_client.take().unwrap_or_else(|| self.hub.connect());
        // Late replies of earlier overturns are of no interest here: drain them so they do not pile up.
        for env in crate::client::Client::poll(&mut client) {
            if let moe_proto::Event::Error { id, code, message } = env.event {
                tracing::warn!(?id, ?code, %message, "council overturn refused");
            }
        }
        crate::client::Client::send(&mut client, Command::CouncilOverturn { decision });
        self.ui_client = Some(client);
        self.pump_in_process(cx);
    }
}

/// The Autopilot dialog's settings are protocol commands (card #351). These tests lock the keys and value formats older
/// builds read, round-trip every command through the in-process client, and hold `CouncilOverturn` to being an awaited,
/// atomic flip that is refused when there is nothing to overturn.
#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use gpui::TestAppContext;
    use moe_proto::{Command, Envelope, ErrorCode, Event};
    use serde_json::{Value, json};

    use crate::app::characterization::{adopt_card, db_card, moe, new_card};
    use crate::client::{Client, Transport};
    use crate::store;

    type Vcx = gpui::VisualTestContext;

    fn run(m: &gpui::Entity<super::Moe>, vcx: &mut Vcx, cmd: Command) -> Result<Value, (ErrorCode, String)> {
        m.update(vcx, |m, cx| m.ui_command(cmd, cx))
    }

    /// A client that follows the board, so it is told of settings changes.
    fn follower(m: &gpui::Entity<super::Moe>, vcx: &mut Vcx) -> Transport {
        let mut c = m.update(vcx, |m, _| m.hub.connect());
        let Transport::InProcess(ip) = &mut c;
        ip.follow_board();
        c
    }

    fn settings_events(envs: Vec<Envelope>) -> Vec<(Option<String>, Value)> {
        envs.into_iter()
            .filter_map(|e| match e.event {
                Event::SettingsChanged { project, values } => Some((project, Value::Object(values))),
                _ => None,
            })
            .collect()
    }

    /// Reads a setting from the database itself, after the writer drained.
    fn stored(key: &str) -> Option<String> {
        store::flush();
        store::with("test: setting", |db| db.setting(key)).flatten()
    }

    /// FIRST, before the dialog was moved: the raw keys and values the old functions wrote are the ones the commands write.
    #[gpui::test]
    fn the_commands_write_the_keys_and_values_the_old_functions_did(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let (old, new) = ("/nonexistent/351-old", "/nonexistent/351-new");
        crate::orchestra::set_autopilot(std::path::Path::new(old), true);
        store::set_setting("test: old fsd", &format!("fsd:{old}"), "1"); // what `set_fsd` writes (it is private to the council)
        crate::orchestra::set_project_pick(std::path::Path::new(old), "council_risk_agent", Some("codex"));
        crate::orchestra::set_project_pick(std::path::Path::new(old), "council_risk_model", Some("some-model"));
        run(&m, vcx, Command::SetAutopilot { project: new.into(), on: true }).unwrap();
        run(&m, vcx, Command::SetFsd { project: new.into(), on: true }).unwrap();
        run(&m, vcx, Command::SetCouncilPick { project: new.into(), role: "risk".into(), agent: Some("codex".into()), model: Some("some-model".into()) }).unwrap();
        for what in ["autopilot", "fsd", "council_risk_agent", "council_risk_model"] {
            assert_eq!(stored(&format!("{what}:{old}")), stored(&format!("{what}:{new}")), "{what}");
        }
        assert_eq!(stored(&format!("autopilot:{new}")).as_deref(), Some("1"));
        assert_eq!(stored(&format!("council_risk_agent:{new}")).as_deref(), Some("codex"));
        // Off, and the cleared pick, in the same formats ("0", and the empty string for a cleared pick).
        run(&m, vcx, Command::SetAutopilot { project: new.into(), on: false }).unwrap();
        run(&m, vcx, Command::SetCouncilPick { project: new.into(), role: "risk".into(), agent: None, model: None }).unwrap();
        assert_eq!(stored(&format!("autopilot:{new}")).as_deref(), Some("0"));
        assert_eq!(stored(&format!("council_risk_agent:{new}")).as_deref(), Some(""));
        assert_eq!(stored(&format!("council_risk_model:{new}")).as_deref(), Some(""));
        run(&m, vcx, Command::SetGate { on: false }).unwrap();
        assert_eq!(stored("consequences_gate").as_deref(), Some("0"));
        run(&m, vcx, Command::SetGate { on: true }).unwrap();
        assert_eq!(stored("consequences_gate").as_deref(), Some("1"));
    }

    #[gpui::test]
    fn each_settings_command_round_trips_and_tells_the_followers(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let p = "/nonexistent/351-rt";
        let mut c = follower(&m, vcx);

        let r = run(&m, vcx, Command::SetAutopilot { project: p.into(), on: false }).unwrap();
        assert_eq!(r, json!({"autopilot": false}));
        assert!(!crate::orchestra::autopilot_enabled(std::path::Path::new(p), true));
        let r = run(&m, vcx, Command::SetAutopilot { project: p.into(), on: true }).unwrap();
        assert_eq!(r, json!({"autopilot": true}));
        assert!(crate::orchestra::autopilot_enabled(std::path::Path::new(p), false));

        run(&m, vcx, Command::SetFsd { project: p.into(), on: true }).unwrap();
        assert!(crate::orchestra::fsd_enabled(std::path::Path::new(p), false));
        run(&m, vcx, Command::SetFsd { project: p.into(), on: false }).unwrap();
        assert!(!crate::orchestra::fsd_enabled(std::path::Path::new(p), false));

        run(&m, vcx, Command::SetGate { on: false }).unwrap();
        assert!(!crate::orchestra::gate_enabled());
        run(&m, vcx, Command::SetGate { on: true }).unwrap();
        assert!(crate::orchestra::gate_enabled());

        let pick = |agent: Option<&str>, model: Option<&str>| Command::SetCouncilPick { project: p.into(), role: "product".into(), agent: agent.map(str::to_string), model: model.map(str::to_string) };
        let r = run(&m, vcx, pick(Some("claude"), Some("m1"))).unwrap();
        assert_eq!(r, json!({"council_product_agent": "claude", "council_product_model": "m1"}));
        let roster = || crate::orchestra::project_pick(std::path::Path::new(p), "council_product_agent");
        assert_eq!(roster().as_deref(), Some("claude"));
        run(&m, vcx, pick(Some("codex"), None)).unwrap();
        assert_eq!(crate::orchestra::project_pick(std::path::Path::new(p), "council_product_model"), None);
        run(&m, vcx, pick(None, None)).unwrap();
        assert_eq!(roster(), None);

        // Refusals change nothing and say why.
        let refused = |r: Result<Value, (ErrorCode, String)>| r.unwrap_err().0;
        assert_eq!(refused(run(&m, vcx, Command::SetCouncilPick { project: p.into(), role: "nope".into(), agent: None, model: None })), ErrorCode::BadRequest);
        assert_eq!(refused(run(&m, vcx, pick(Some("gemini"), None))), ErrorCode::BadRequest);
        assert_eq!(refused(run(&m, vcx, pick(None, Some("m1")))), ErrorCode::BadRequest);
        assert_eq!(refused(run(&m, vcx, Command::SetAutopilot { project: " ".into(), on: true })), ErrorCode::BadRequest);

        // Every accepted change was announced, in order, with the project (the gate is global).
        let events = settings_events(c.poll());
        // The follower's events arrive on the next flush: pump once.
        let events = if events.is_empty() {
            m.update(vcx, super::Moe::pump_in_process);
            settings_events(c.poll())
        } else {
            events
        };
        assert_eq!(events.len(), 9, "{events:?}");
        assert_eq!(events[0], (Some(p.to_string()), json!({"autopilot": false})));
        assert_eq!(events[4], (None, json!({"gate": false})));
        assert_eq!(events[6], (Some(p.to_string()), json!({"council_product_agent": "claude", "council_product_model": "m1"})));
        assert_eq!(events[8], (Some(p.to_string()), json!({"council_product_agent": null, "council_product_model": null})));
    }

    /// A reload (the cache dropped and read back from the database) returns what was set.
    #[gpui::test]
    fn settings_persist_across_a_reload(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let p = "/nonexistent/351-reload";
        run(&m, vcx, Command::SetAutopilot { project: p.into(), on: false }).unwrap();
        run(&m, vcx, Command::SetFsd { project: p.into(), on: true }).unwrap();
        run(&m, vcx, Command::SetGate { on: false }).unwrap();
        run(&m, vcx, Command::SetCouncilPick { project: p.into(), role: "engineering".into(), agent: Some("codex".into()), model: Some("m2".into()) }).unwrap();
        store::flush();
        // What `refresh_settings` does at boot: rows from the database replace the in-memory cache.
        let started = store::settings_generation();
        let rows = store::read("settings", |db| db.settings_small(256)).expect("settings read");
        store::apply_settings(rows, started);
        let path = std::path::Path::new(p);
        assert!(!crate::orchestra::autopilot_enabled(path, true));
        // FSD is on but needs Autopilot, as before.
        assert!(!crate::orchestra::fsd_enabled(path, true));
        assert_eq!(stored(&format!("fsd:{p}")).as_deref(), Some("1"));
        assert!(!crate::orchestra::gate_enabled());
        assert_eq!(crate::orchestra::project_pick(path, "council_engineering_agent").as_deref(), Some("codex"));
        assert_eq!(crate::orchestra::project_pick(path, "council_engineering_model").as_deref(), Some("m2"));
        run(&m, vcx, Command::SetGate { on: true }).unwrap();
    }

    fn reply_of(c: &mut Transport, id: &str) -> Option<Result<Value, (ErrorCode, String)>> {
        c.poll().into_iter().find_map(|e| match e.event {
            Event::Reply { id: rid, data } if rid == id => Some(Ok(data)),
            Event::Error { id: Some(rid), code, message } if rid == id => Some(Err((code, message))),
            _ => None,
        })
    }

    /// Pumps and lets the executor run until the reply of `id` shows up (the io thread wakes the foreground), or 10 s pass.
    fn await_reply(m: &gpui::Entity<super::Moe>, vcx: &mut Vcx, c: &mut Transport, id: &str) -> Result<Value, (ErrorCode, String)> {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            vcx.run_until_parked();
            m.update(vcx, super::Moe::pump_in_process);
            if let Some(r) = reply_of(c, id) {
                return r;
            }
            assert!(Instant::now() < end, "no reply to {id}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    #[gpui::test]
    fn overturn_is_refused_when_there_is_no_council_decision(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let mut c = follower(&m, vcx);
        let id = c.send(Command::CouncilOverturn { decision: 9_999_999 });
        let (code, _) = await_reply(&m, vcx, &mut c, &id).unwrap_err();
        assert_eq!(code, ErrorCode::NotFound);
        // The refusal made no change a follower would hear of.
        assert_eq!(settings_events(c.poll()).len(), 0);
    }

    #[gpui::test]
    fn overturn_is_one_awaited_atomic_flip(cx: &mut TestAppContext) {
        let (m, vcx) = moe(cx);
        let project = "/nonexistent/351-overturn";
        let card = new_card(project, "council card");
        store::with("test: lane", |db| db.move_card(card, "building", None, None)).unwrap();
        adopt_card(&m, vcx, card);
        let decision = store::with("test: decision", |db| db.add_council_decision(card, project, "Which?", "A) yes", "record")).unwrap();
        let mut c = follower(&m, vcx);
        // A second client only listens: the first one's polls consume what they see.
        let mut watcher = follower(&m, vcx);

        let id = c.send(Command::CouncilOverturn { decision });
        m.update(vcx, super::Moe::pump_in_process);
        // Awaited: the command is accepted and pumped, yet nothing answered and nothing changed until the flip landed
        // and the foreground task ran. A fire-and-forget would have replied (or moved the card) already.
        assert!(reply_of(&mut c, &id).is_none(), "the reply must wait for the flip");
        assert_eq!(db_card(card).lane, "building", "the card moves only after the flip landed");

        let r = await_reply(&m, vcx, &mut c, &id).unwrap();
        assert_eq!(r, json!({"decision": decision, "overturned": true}));
        let (d, _) = store::with("test: decision", |db| db.council_decision(decision)).flatten().unwrap();
        assert!(d.overturned, "the flag is on in the database when the reply arrives");
        assert_eq!(db_card(card).lane, "needs_you", "an overturned decision sends its card back to the user");
        let events = settings_events(watcher.poll());
        assert_eq!(events, vec![(Some(project.to_string()), json!({"council_overturned": decision}))]);

        // Once only: a second overturn changes nothing and is a conflict (the flip is the check).
        let id = c.send(Command::CouncilOverturn { decision });
        let (code, _) = await_reply(&m, vcx, &mut c, &id).unwrap_err();
        assert_eq!(code, ErrorCode::Conflict);
        assert_eq!(settings_events(watcher.poll()).len(), 0);
    }
}
