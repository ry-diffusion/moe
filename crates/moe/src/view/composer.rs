use gpui::{AnyElement, Context};

use crate::app::Moe;
use crate::theme::Pal;
use moe_ui::composer::{AgentOpt, ComposerProps, ModelPick, SleepBand, SlashList};
use super::*;

/// The id of this computer in the composer's machine picker.
const HERE: &str = "here";

impl Moe {
    /// "Where the session runs" (card #749): this computer, where every session of this window runs, and the other Moe the Connect screen
    /// links to (ADR 0087; debug builds only, as that screen). "Add machine…" opens that screen, so it is offered only where it exists.
    pub(crate) fn machine_pick(&self, cx: &gpui::App) -> moe_ui::composer::MachinePick {
        use moe_ui::composer::{Machine, MachinePick, MachineState, TaskPlace};
        let os = match std::env::consts::OS {
            "macos" => "macOS",
            "linux" => "Linux",
            "windows" => "Windows",
            other => other,
        };
        let mut machines = vec![Machine { id: HERE.into(), name: self.i18n.t("this-computer"), os: Some(os.into()), state: MachineState::Here, current: true }];
        if let Some((addr, state)) = self.settings_shell.connect_ui.as_ref().and_then(|c| c.read(cx).machine()) {
            machines.push(Machine { id: format!("link:{addr}"), name: addr, os: None, state, current: false });
        }
        let chosen = moe_host::orchestra::environment(&self.composer_project());
        let mut names = moe_host::run_task::remote::known();
        // A machine taken off the list stays shown while the project points at it: its tasks are refused until the user picks again.
        names.extend(chosen.clone().filter(|c| !names.contains(c)));
        let tasks = if names.is_empty() { vec![] } else { std::iter::once(None).chain(names.into_iter().map(Some)).map(|machine| TaskPlace { current: machine == chosen, machine }).collect() };
        MachinePick { machines, tasks, can_add: cfg!(debug_assertions) }
    }

    /// The project the composer writes to: the open session's, or the folder of a new conversation.
    pub(crate) fn composer_project(&self) -> std::path::PathBuf {
        self.current_id().and_then(|id| self.door_project_of(id)).unwrap_or_else(|| self.cwd.clone())
    }

    /// A machine picked in the composer: this computer is where the session already runs; another one is reached through its own screen
    /// (Settings → Connect to another Moe), which owns the link and its token. Nothing here opens a connection.
    pub(crate) fn pick_machine(&mut self, id: &str, window: &mut gpui::Window, cx: &mut Context<Self>) {
        if id == HERE {
            return;
        }
        tracing::info!(machine = id, "composer: another machine picked; opening its screen in Settings");
        self.open_settings_page(moe_ui::settings::PAGE_CONNECTIONS, window, cx);
    }

    /// "Sleeping until 13:00 · Message will be sent at 13:00" with a Wake now button (card #151).
    pub(crate) fn sleep_snap(&self) -> Option<(u64, String)> {
        let sid = self.current_id()?;
        Some((sid, Self::sleep_clock(self.sleeping_until(sid)?)))
    }

    /// The engines the model picker offers.
    fn agent_opts() -> Vec<AgentOpt> {
        moe_acp::AgentKind::ALL.into_iter().map(|a| AgentOpt { code: a.code().to_string(), name: a.name().to_string() }).collect()
    }

    /// What the model picker shows now: the open session's engine, models and effort, or the new conversation's choice.
    fn model_pick(&self) -> ModelPick {
        let (agent, models, model, effort, locked) = match self.current() {
            Some(s) => {
                let agent = Self::agent_of(s);
                let models = if moe_host::session::is_placeholder_models(s.models()) { self.models_for(agent) } else { s.models().to_vec() };
                (agent, models, s.model().map(str::to_string), s.effort().map(str::to_string), s.engine_locked())
            }
            None => (self.agent, self.models_for(self.agent), self.new_model.clone(), self.new_effort.clone(), false),
        };
        let current = model.as_ref().and_then(|id| models.iter().find(|m| &m.id == id)).or(models.first()).cloned();
        ModelPick { agent: AgentOpt { code: agent.code().to_string(), name: agent.name().to_string() }, agents: Self::agent_opts(), models, current, effort, locked: self.current_id().filter(|_| locked) }
    }

    /// The request waiting for an answer in the open session (the oldest one), drawn for the composer's dock (card #682): pinned above the
    /// box, not in the flow of the chat. The answered ones stay in the flow as a line.
    fn pending_card(&self, p: &Pal, cx: &mut Context<Self>) -> Option<AnyElement> {
        let s = self.current()?;
        let items = self.items_of(s);
        let (idx, perm) = items.iter().enumerate().find_map(|(n, it)| match it {
            moe_core::Item::Permission(perm) if perm.answer.is_none() => Some((items.base() + n, perm.clone())),
            _ => None,
        })?;
        Some(self.ui.permission_card(self, s.id(), idx, &perm, moe_ui::ask::Place::Dock, p, cx))
    }

    /// The composer: the shell gathers what one frame reads; the box itself is `moe_ui`'s (card #680).
    pub(crate) fn composer_props(&self, p: &Pal, gutter: gpui::Pixels, cx: &mut Context<Self>) -> ComposerProps {
        let running = self.current().is_some_and(moe_proto::SessionRead::running);
        let typed = self.composer.read(cx).value().to_string();
        let empty = typed.trim().is_empty() && self.attachments.is_empty() && self.files.is_empty() && self.ui.design_refs.list.is_empty();
        let slash_leaving = self.exits.slash.is_leaving();
        let slash = self.exits.slash.shown().map(|(snap, _)| SlashList { cmds: snap.cmds.clone(), sel: snap.sel, mark: snap.mark, leaving: slash_leaving });
        let folder = self.current().map_or_else(
            || self.cwd.file_name().map_or_else(|| self.cwd.display().to_string(), |n| n.to_string_lossy().into_owned()),
            moe_proto::SessionRead::folder,
        );
        ComposerProps {
            input: self.composer.clone(),
            running,
            empty,
            multiline: typed.contains('\n'),
            wide: self.writing_in_group(),
            gutter,
            images: self.attachments.clone(),
            files: self.files.clone(),
            file_uploads: vec![],
            attach_hint: None,
            read_only: false,
            design_chips: self.ui.design_chips(&self.i18n, p, cx),
            slash,
            sleep: self.exits.sleep.shown().map(|(snap, leaving)| SleepBand { sid: snap.0, at: snap.1.clone(), leaving }),
            folder,
            branch: self.current().and_then(|s| s.branch_name().map(str::to_string)),
            machines: Some(self.machine_pick(cx)),
            can_pick_folder: self.current().is_none(),
            model: self.model_pick(),
            mode: self.current().map_or_else(|| self.new_perm_mode.clone(), |s| s.perm_mode().to_string()),
            ring: self.context_popover(),
            ring_open: self.pop_state(crate::app::exits::Pop::Ctx),
            dock: self.pending_card(p, cx),
        }
    }

    pub(crate) fn idle_compact_text(&self, s: &dyn SessionRead) -> Option<(String, String, bool)> {
        use moe_host::session::IdleCompactState;
        let i = &self.i18n;
        let now = std::time::SystemTime::now();
        let label = i.t("idle-compact-label");
        match s.idle_compact_state(self.idle_compaction_enabled, self.limits_for(Self::agent_of(s), s.profile_id()).is_some_and(|l| l.near_limit()), now) {
            IdleCompactState::Scheduled(at) => {
                let rem = at.duration_since(now).unwrap_or_default().as_secs();
                let val = if rem < 60 {
                    i.t("idle-compact-soon")
                } else {
                    let mins = (rem + 30) / 60;
                    i.ta("idle-compact-in", &[("t", format!("{mins}m").into())])
                };
                Some((label, val, true))
            }
            IdleCompactState::Running => Some((label, i.t("idle-compact-running"), true)),
            IdleCompactState::BelowThreshold { min_tokens } => {
                Some((label, i.ta("idle-compact-at", &[("tokens", tokens_text(min_tokens).into())]), false))
            }
            IdleCompactState::NearLimit => Some((label, i.t("idle-compact-near-limit"), false)),
            IdleCompactState::Done => Some((label, i.t("idle-compact-done"), false)),
            IdleCompactState::Disabled => Some((label, i.t("idle-compact-off"), false)),
            IdleCompactState::Inactive => None,
        }
    }

    pub(crate) fn limit_rows_of_current(&self) -> Option<Vec<LimitRow>> {
        let (agent, profile_id) = self.current().map_or((self.agent, None), |s| (Self::agent_of(s), s.profile_id()));
        let lim = self.limits_for(agent, profile_id)?;
        let i = &self.i18n;
        let now = moe_host::limits::now_secs();
        let make = |label: String, w: &moe_host::limits::LimitWindow| LimitRow {
            label,
            pct: w.utilization.clamp(0., 1.),
            reset: w
                .resets_at
                .and_then(|ts| moe_host::limits::format_reset_in(ts, now))
                .map(|t| i.ta("limits-resets-in", &[("t", t.into())])),
        };
        let mut rows = vec![];
        if let Some(w) = &lim.five_hour {
            rows.push(make(i.t("limits-5h"), w));
        }
        if let Some(w) = &lim.seven_day {
            rows.push(make(i.t("limits-7d"), w));
        }
        if let Some(w) = &lim.seven_day_opus
            && w.utilization > 0.0
        {
            rows.push(make(i.t("limits-7d-opus"), w));
        }
        if let Some(w) = &lim.seven_day_sonnet
            && w.utilization > 0.0
        {
            rows.push(make(i.t("limits-7d-sonnet"), w));
        }
        (!rows.is_empty()).then_some(rows)
    }

    /// What the context ring's popover shows: the percentage, the breakdown, the limits and the session's stats.
    fn context_popover(&self) -> ContextPopover {
        let i = &self.i18n;
        let (pct, ctx_used, ctx_size, ctx_detail, cost, tokens, turns, elapsed_secs) = match self.current() {
            Some(s) => {
                let u = &s.transcript().usage;
                let (used, size, pct) = session_context_usage(s);
                let cost = u.cost.as_ref().map(|(a, c)| if c == "USD" { format!("{}{a:.2}", '$') } else { format!("{a:.2} {c}") });
                let elapsed = u.agent_secs + s.turn_started().map_or(0, |t| t.elapsed().as_secs());
                (pct, used, size, s.transcript().context.clone(), cost, u.tokens, u.turns, elapsed)
            }
            None => (0., 0, 0, None, None, 0, 0, 0),
        };
        let categories: Vec<(String, u64, String, String)> = ctx_detail
            .as_ref()
            .map_or_default(|c| {
                c.categories
                    .iter()
                    .map(|(name, tok, kind)| {
                        let key = format!("ctx-{}", name.to_lowercase().replace([' ', '(', ')'], "-").trim_end_matches('-'));
                        (name.clone(), *tok, kind.clone(), i.t_or(&key, name))
                    })
                    .collect()
            });
        let idle_compact = self.current().and_then(|s| self.idle_compact_text(s));
        ContextPopover {
            pct,
            ctx_used,
            ctx_size,
            categories,
            idle_compact,
            limits: self.limit_rows_of_current().unwrap_or_default(),
            limits_title: i.t("limits-title"),
            cost,
            tokens,
            turns,
            elapsed_secs,
            title: i.t("ctx-window"),
            send_hint: i.t("ctx-send-hint"),
            used_label: i.ta("ctx-used", &[("pct", format!("{:.0}", pct * 100.).into())]),
            tokens_label: i.t("st-tokens"),
            turns_label: i.ta("st-turns", &[("n", turns.into())]),
        }
    }
}
