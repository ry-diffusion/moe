use gpui::{Context, Window};
use gpui::component::menu::{PopupMenu, PopupMenuItem};
use moe_acp::AgentKind;

use crate::app::Moe;
use crate::board_shell::{EngineModel, ModelClick, PickSpec, pick_menu};
use crate::theme::z;
use super::*;

type MigrateOpt = (AgentKind, Option<String>, String, Vec<moe_host::session::ModelOpt>);

/// Engine/account/model choices of the migrate submenu, read when the menu opens (not on every render).
fn migrate_options(moe: &Moe) -> Vec<MigrateOpt> {
    let default_lbl = moe.i18n.t("set-account-default");
    let mut out: Vec<MigrateOpt> = vec![];
    for a in AgentKind::ALL {
        let models = moe.models_for(a);
        let extras: Vec<&moe_ui::mirror::ProfileInfo> = moe.agent_profiles().iter().filter(|p| AgentKind::from_code(&p.agent) == Some(a)).collect();
        let def_header = if extras.is_empty() { a.name().to_string() } else { format!("{} ({default_lbl})", a.name()) };
        out.push((a, None, def_header, models.clone()));
        for prof in extras {
            out.push((a, Some(prof.id.clone()), format!("{} · {}", a.name(), prof.label), models.clone()));
        }
    }
    out
}

impl Moe {
    /// Right-click menu of a session row (single, or bulk archive/delete when several are selected).
    pub(crate) fn session_menu(&self, s: &dyn SessionRead, bulk_ids: Option<Vec<u64>>, cx: &Context<Self>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static + use<> {
        let id = s.id();
    let entity = cx.entity();
    let archived = s.archived();
    let can_promote = s.role() == "chat" && !moe_host::orchestra::is_worker_worktree(s.cwd());
    let (cur_agent, cur_profile, cur_model) = (moe_acp::AgentKind::from_code(s.agent_code()), s.profile_id().map(str::to_string), s.model().map(str::to_string));
    move |menu, window, cx| {
        // Labels are read when the menu opens, not on every render of every session row.
        let tr = {
            let i = &entity.read(cx).i18n;
            [i.t("m-rename"), i.t("m-fork"), i.t("m-share"), i.t(if archived { "m-unarchive" } else { "m-archive" }), i.t("m-delete"), i.t("m-migrate"), i.t("m-make-orch")]
        };
        if let Some(ids) = &bulk_ids {
            let n = ids.len();
            let (e1, ids1) = (entity.clone(), ids.clone());
            let (e2, ids2) = (entity.clone(), ids.clone());
            return menu
                .item(PopupMenuItem::new(format!("{} ({n})", tr[3])).on_click(move |_, _, cx| {
                    let ids = ids1.clone();
                    e1.update(cx, |m, cx| m.archive_via_client(ids, cx));
                }))
                .item(PopupMenuItem::new(format!("{} ({n})", tr[4])).on_click(move |_, _, cx| {
                    let ids = ids2.clone();
                    e2.update(cx, |m, cx| m.delete_sessions(ids, cx));
                }));
        }
        let act = |f: fn(&mut Moe, &mut Window, &mut Context<Moe>)| {
            let e = entity.clone();
            move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut gpui::App| {
                e.update(cx, |m, cx| {
                    m.select(id, cx);
                    f(m, window, cx);
                });
            }
        };
        let mopts = migrate_options(entity.read(cx));
        let (em, cp, cm) = (entity.clone(), cur_profile.clone(), cur_model.clone());
        let msub = PopupMenu::build(window, cx, move |mut m, _, _| {
            for (idx, (a, pid, header, models)) in mopts.iter().enumerate() {
                if idx > 0 {
                    m = m.separator();
                }
                m = m.label(header.clone());
                for md in models {
                    let (e, a, pid_c, mid) = (em.clone(), *a, pid.clone(), md.id.clone());
                    let on = Some(a) == cur_agent && cp == *pid && cm.as_deref() == Some(md.id.as_str());
                    m = m.item(PopupMenuItem::new(md.name.clone()).checked(on).disabled(on).on_click(move |_, _, cx| {
                        e.update(cx, |me, cx| me.migrate_session_to_profile(id, a, pid_c.clone(), Some(mid.clone()), cx));
                    }));
                }
            }
            m.max_h(z(420.)).scrollable(true)
        });
        menu.item(PopupMenuItem::new(tr[0].clone()).on_click(act(crate::app::Moe::start_rename)))
            .item(PopupMenuItem::new(tr[1].clone()).on_click(act(|m, _, cx| m.fork(cx))))
            .item(PopupMenuItem::new(tr[2].clone()).on_click(act(|m, _, cx| m.share(cx))))
            .item(PopupMenuItem::submenu(tr[5].clone(), msub))
            .when(can_promote, |m| { let e = entity.clone(); m.item(PopupMenuItem::new(tr[6].clone()).on_click(move |_, _, cx| e.update(cx, |me, cx| me.promote_to_orchestrator(id, cx)))) })
            .separator()
            .item(PopupMenuItem::new(tr[3].clone()).on_click(act(|m, _, cx| m.archive(cx))))
            .item(PopupMenuItem::new(tr[4].clone()).on_click(act(|m, _, cx| m.delete_current(cx))))
    }
    }

    /// The orchestrator items appended to the project row's menu. Nothing is read from `Moe` at render:
    /// the closure reads the entity when the menu opens (card #352), so a closed menu costs nothing.
    pub(super) fn orch_menu(entity: gpui::Entity<Moe>, proj: &std::path::Path, has_coord: bool) -> impl Fn(PopupMenu, &mut Window, &mut gpui::App) -> PopupMenu + 'static + use<> {
    let proj = proj.to_path_buf();
    move |menu: PopupMenu, window: &mut Window, cx: &mut gpui::App| {
        let OrchMenuData { limit, tr, tr2, tr_mig, presets, mig_models, first_by_agent, orch_agent, orch_model, worker_agent, worker_same_agent, worker_model, orch_models, worker_models, rev_agent, rev_model, rev_cur, rev_models, rev_t, rev_auto, base, running } = entity.read(cx).orch_menu_data(&proj, has_coord);
        let (e1, p1) = (entity.clone(), proj.clone());
        let sub = PopupMenu::build(window, cx, move |mut m, _, _| {
            for n in 1..=6_i64 {
                let (e, p) = (e1.clone(), p1.clone());
                m = m.item(PopupMenuItem::new(n.to_string()).checked(n == limit).on_click(move |_, _, cx| {
                    moe_host::orchestra::set_wip_limit(&p, n);
                    e.update(cx, crate::app::Moe::board_changed);
                }));
            }
            m
        });
        let (e2, p2, e3, p3) = (entity.clone(), proj.clone(), entity.clone(), proj.clone());
        let (e6, p6, base6) = (entity.clone(), proj.clone(), base.clone());
        let p6b = p6.clone();
        let bsub = lazy_branch_submenu(window, cx, p6b, move |b, _| {
            let (e, p, b2) = (e6.clone(), p6.clone(), b.clone());
            PopupMenuItem::new(b.clone()).checked(base6.as_deref() == Some(b.as_str())).on_click(move |_, _, cx| {
                moe_host::orchestra::set_base_branch(&p, &b2);
                e.update(cx, crate::app::Moe::board_changed);
            })
        });
        // The project's main agent & model (applies when the orchestrator next starts).
        let (e7, p7, tr7, omodels7, om7) = (entity.clone(), proj.clone(), tr2.3.clone(), orch_models.clone(), orch_model.clone());
        let asub = PopupMenu::build(window, cx, move |m, _, _| {
            let spec = PickSpec::new("orch", &AgentKind::ALL, Some(orch_agent), (orch_agent, om7.clone()), omodels7.clone());
            pick_menu(m, &e7, &p7, spec).separator().item(PopupMenuItem::new(tr7.clone()).disabled(true))
        });
        // Workers: agent (or the orchestrator's choice) and that agent's model.
        let (e8, p8, def8, models8, wm8, fba8) = (entity.clone(), proj.clone(), tr2.2.clone(), worker_models.clone(), worker_model.clone(), first_by_agent.clone());
        let wsub = PopupMenu::build(window, cx, move |m, _, _| {
            let click = if worker_same_agent { ModelClick::ToggleOff } else { ModelClick::ModelOnly };
            let spec = PickSpec::new("worker", &AgentKind::ALL, worker_agent, (orch_agent, wm8.clone()), models8.clone())
                .auto(def8.clone())
                .engine_model(EngineModel::WorkerDefault(orch_agent, fba8.clone()))
                .click(click);
            pick_menu(m, &e8, &p8, spec).max_h(z(420.)).scrollable(true)
        });
        let rsub = {
            let (e, p, models, rm, auto) = (entity.clone(), proj.clone(), rev_models.clone(), rev_model.clone(), rev_auto.clone());
            PopupMenu::build(window, cx, move |m, _, _| crate::board_shell::reviewer_menu(m.max_h(z(420.)).scrollable(true), &e, &p, rev_cur, (rev_agent, rm.clone()), models.clone(), auto.clone()))
        };
        let build_batch_sub = |scope: moe_core::migrate::BatchScope, window: &mut Window, cx: &mut gpui::App| {
            let (em, mopts) = (entity.clone(), mig_models.clone());
            PopupMenu::build(window, cx, move |mut m, _, _| {
                for (idx, (a, models)) in mopts.iter().enumerate() {
                    if idx > 0 {
                        m = m.separator();
                    }
                    m = m.label(a.name());
                    for md in models {
                        let (e, a, mid, sc) = (em.clone(), *a, md.id.clone(), scope.clone());
                        m = m.item(PopupMenuItem::new(md.name.clone()).on_click(move |_, _, cx| {
                            e.update(cx, |me, cx| me.migrate_batch(sc.clone(), a, Some(mid.clone()), cx));
                        }));
                    }
                }
                m.max_h(z(420.)).scrollable(true)
            })
        };
        let proj_key = proj.display().to_string();
        let mig_orch = build_batch_sub(moe_core::migrate::BatchScope::OrchestratorOnly { project: proj_key.clone() }, window, cx);
        let mig_workers = build_batch_sub(moe_core::migrate::BatchScope::ActiveWorkers { project: proj_key.clone() }, window, cx);
        let mig_all = build_batch_sub(moe_core::migrate::BatchScope::ProjectSessions { project: proj_key }, window, cx);
        let (mo_l, mw_l, ma_l) = (tr_mig.1.clone(), tr_mig.2.clone(), tr_mig.3.clone());
        let (pc_l, px_l) = (tr_mig.4.clone(), tr_mig.5.clone());
        let (ep, pp) = (entity.clone(), proj.display().to_string());
        let presets = presets.clone();
        let mig_sub = PopupMenu::build(window, cx, move |mut m, _, _| {
            for (agent, om, wm) in &presets {
                let (e, p, a, om, wm) = (ep.clone(), pp.clone(), *agent, om.clone(), wm.clone());
                let l = if *agent == AgentKind::Claude { pc_l.clone() } else { px_l.clone() };
                m = m.item(PopupMenuItem::new(l).on_click(move |_, _, cx| e.update(cx, |me, cx| me.migrate_preset(p.clone(), a, om.clone(), wm.clone(), cx))));
            }
            m = m.separator();
            m.item(PopupMenuItem::submenu(mo_l.clone(), mig_orch.clone()))
                .item(PopupMenuItem::submenu(mw_l.clone(), mig_workers.clone()))
                .item(PopupMenuItem::submenu(ma_l.clone(), mig_all.clone()))
        });
        menu.item(PopupMenuItem::new(tr.1.clone()).disabled(!running).on_click(move |_, _, cx| {
                e2.update(cx, |m, cx| {
                    m.start_orchestrator(p2.clone(), cx);
                });
            }))
            .item(PopupMenuItem::submenu(tr_mig.0.clone(), mig_sub))
            .item(PopupMenuItem::submenu(tr2.0.clone(), asub))
            .item(PopupMenuItem::submenu(tr2.1.clone(), wsub))
            .item(PopupMenuItem::submenu(rev_t.clone(), rsub))
            .item(PopupMenuItem::submenu(tr.0.clone(), sub))
            .item(PopupMenuItem::submenu(tr.4.clone(), bsub))
            .separator()
            .item(PopupMenuItem::new(tr.2.clone()).on_click(move |_, _, cx| {
                e3.update(cx, |m, cx| {
                    if running {
                        m.stop_orchestrator(&p3, cx);
                    } else {
                        m.start_orchestrator(p3.clone(), cx);
                    }
                });
            }))
    }
    }

    /// Right-click menu of a project row: project items, then the orchestrator's, then Remove.
    pub(crate) fn project_menu(entity: gpui::Entity<Moe>, proj: &std::path::Path, has_coord: bool) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static + use<> {
    let proj = proj.to_path_buf();
    let orch_menu = Self::orch_menu(entity.clone(), &proj, has_coord);
    move |menu, window, cx| {
        let tr = {
            let i = &entity.read(cx).i18n;
            (i.t("proj-branch"), i.t("finder"), i.t("proj-remove"), i.t("m-board"), i.t("proj-edit-menu"))
        };
        // Branches are read in the background when the menu opens (so the list is current) and fill the submenu once read.
        let (e1, p1) = (entity.clone(), proj.clone());
        let sub = lazy_branch_submenu(window, cx, proj.clone(), move |b, current| {
            let (e, p, b) = (e1.clone(), p1.clone(), b.clone());
            PopupMenuItem::new(b.clone()).checked(current).on_click(move |_, window, cx| {
                let (p, b) = (p.clone(), b.clone());
                e.update(cx, |m, cx| m.switch_branch(p, b, window, cx));
            })
        });
        let (e2, p2, e3, p3, e4, p4) = (entity.clone(), proj.clone(), entity.clone(), proj.clone(), entity.clone(), proj.clone());
        let (e5, p5) = (entity.clone(), proj.clone());
        let groups_sub = move_to_group_submenu(&entity, &proj, window, cx);
        let move_t = entity.read(cx).i18n.t("grp-move-to");
        let menu = menu.item(PopupMenuItem::submenu(move_t, groups_sub)).item(PopupMenuItem::new(tr.4.clone()).on_click(move |_, window, cx| e5.update(cx, |m, cx| moe_ui::dialogs::edit_project(m, p5.clone(), window, cx))))
            .item(PopupMenuItem::submenu(tr.0.clone(), sub))
            .item(PopupMenuItem::new(tr.3.clone()).on_click(move |_, _, cx| e4.update(cx, |m, cx| m.open_board(p4.clone(), cx))))
            .item(PopupMenuItem::new(tr.1.clone()).on_click(move |_, _, cx| {
                let _ = moe_ui::platform::platform(cx).open_in_app(&p2, None);
                let _ = &e2;
            }))
            .separator();
        orch_menu(menu, window, cx)
            .separator()
            .item(PopupMenuItem::new(tr.2.clone()).on_click(move |_, _, cx| e3.update(cx, |m, cx| m.remove_project(&p3, cx))))
    }
    }
}

/// Everything the orchestrator submenus show, read from `Moe` when the menu opens.
#[derive(Debug, Clone)]
pub(super) struct OrchMenuData {
    pub limit: i64,
    pub tr: (String, String, String, String, String),
    pub tr2: (String, String, String, String),
    pub tr_mig: (String, String, String, String, String, String),
    pub presets: Vec<(AgentKind, Option<String>, Option<String>)>,
    pub mig_models: Vec<(AgentKind, Vec<moe_host::session::ModelOpt>)>,
    pub first_by_agent: std::collections::HashMap<AgentKind, String>,
    pub orch_agent: AgentKind,
    pub orch_model: Option<String>,
    pub worker_agent: Option<AgentKind>,
    pub worker_same_agent: bool,
    pub worker_model: Option<String>,
    pub orch_models: Vec<moe_host::session::ModelOpt>,
    pub worker_models: Vec<moe_host::session::ModelOpt>,
    pub rev_agent: AgentKind,
    pub rev_model: Option<String>,
    pub rev_cur: Option<AgentKind>,
    pub rev_models: Vec<moe_host::session::ModelOpt>,
    pub rev_t: String,
    pub rev_auto: String,
    pub base: Option<String>,
    pub running: bool,
}

impl Moe {
    pub(super) fn orch_menu_data(&self, proj: &std::path::Path, has_coord: bool) -> OrchMenuData {
        let i = &self.i18n;
        let prefs = self.board_prefs(proj);
        let limit = prefs.wip_max;
        let tr = (i.t("orch-wip"), i.t("orch-open"), i.t(if has_coord { "orch-stop" } else { "orch-start" }), i.t("m-board"), i.t("orch-base"));
        let tr2 = (i.t("orch-agent"), i.t("orch-workers"), i.t("orch-workers-auto"), i.t("orch-agent-next"));
        let tr_mig = (i.t("m-migrate"), i.t("m-migrate-orch"), i.t("m-migrate-workers"), i.t("m-migrate-all"), i.t("m-migrate-preset-claude"), i.t("m-migrate-preset-codex"));
        // (engine, orchestrator model, worker model): Claude uses Opus/Sonnet, Codex its first model.
        let pick = |a: AgentKind, k: &str| self.models_for(a).into_iter().find(|m| m.id.contains(k)).map(|m| m.id);
        let first = |a: AgentKind| self.models_for(a).into_iter().next().map(|m| m.id);
        let presets = vec![
            (AgentKind::Claude, pick(AgentKind::Claude, "opus"), pick(AgentKind::Claude, "sonnet")),
            (AgentKind::Codex, first(AgentKind::Codex), first(AgentKind::Codex)),
        ];
        let mig_models: Vec<(AgentKind, Vec<moe_host::session::ModelOpt>)> = AgentKind::ALL.into_iter().map(|a| (a, self.models_for(a))).collect();
        let first_by_agent = self.first_model_by_agent();
        let moe_host::orchestra::picks::RoleState { orch_agent, orch_model, worker_agent, worker_same_agent, worker_model } = moe_host::orchestra::picks::role_pick_state(
            moe_host::orchestra::picks::RawPicks {
                orch_agent: prefs.orch_agent.as_deref(),
                orch_model: prefs.orch_model.as_deref(),
                worker_agent: prefs.worker_agent.as_deref(),
                worker_model: prefs.worker_model.as_deref(),
            },
            self.agent,
            &first_by_agent,
        );
        let orch_models = self.models_for(orch_agent);
        let worker_models = worker_agent.map_or_default(|a| self.models_for(a));
        let (rev_agent, rev_model) = moe_host::orchestra::cards::reviewer_pick(prefs.reviewer_agent.as_deref(), prefs.reviewer_model.clone(), orch_agent);
        let rev_cur = prefs.reviewer_agent.as_deref().and_then(AgentKind::from_code);
        let rev_models = self.models_for(rev_agent);
        let (rev_t, rev_auto) = (i.t("orch-reviewers"), i.t("orch-reviewers-auto"));
        OrchMenuData { limit, tr, tr2, tr_mig, presets, mig_models, first_by_agent, orch_agent, orch_model, worker_agent, worker_same_agent, worker_model, orch_models, worker_models, rev_agent, rev_model, rev_cur, rev_models, rev_t, rev_auto, base: prefs.base.clone(), running: has_coord }
    }
}

/// A submenu of `dir`'s local branches. It opens at once with a placeholder; `git branch` runs on the
/// background executor and fills the items when it returns. `item(branch, is_current)` makes each entry.
/// "Move to group ▸" (card #735): Pinned, each group and No group, the current one checked; read from the layout when the menu opens.
fn move_to_group_submenu(entity: &gpui::Entity<Moe>, proj: &std::path::Path, window: &mut Window, cx: &mut gpui::App) -> gpui::Entity<PopupMenu> {
    use moe_core::sidebar_layout::{LayoutOp, Slot};
    use moe_ui::shell::ShellReads as _;
    let (layout, pinned, none) = {
        let m = entity.read(cx);
        (m.sidebar_layout(), m.i18n.t("grp-pinned"), m.i18n.t("grp-none"))
    };
    let key = proj.display().to_string();
    let here = layout.slot_of(&key);
    let mut targets: Vec<(Slot, String)> = vec![(Slot::Pinned, pinned)];
    targets.extend(layout.groups.iter().enumerate().map(|(i, g)| (Slot::Group(i), g.name.clone())));
    targets.push((Slot::Ungrouped, none));
    PopupMenu::build(window, cx, move |m, _, _| {
        targets.iter().fold(m, |m, (slot, name)| {
            let (e, key, slot) = (entity.clone(), key.clone(), *slot);
            m.item(PopupMenuItem::new(name.clone()).checked(slot == here).on_click(move |_, _, cx| {
                let op = LayoutOp::MoveProject { project: key.clone(), to: slot, before: None };
                e.update(cx, |m, cx| moe_ui::shell::ShellActions::edit_layout(m, op, cx));
            }))
        })
    })
}

fn lazy_branch_submenu(window: &mut Window, cx: &mut gpui::App, dir: std::path::PathBuf, item: impl Fn(String, bool) -> PopupMenuItem + 'static) -> gpui::Entity<PopupMenu> {
    let sub = PopupMenu::build(window, cx, |m, _, _| m.item(PopupMenuItem::new("…").disabled(true)));
    let weak = sub.downgrade();
    window
        .spawn(cx, async move |cx| {
            let branches = cx.background_executor().spawn(async move { moe_host::projects::local_branches(&dir) }).await;
            let _ = weak.update_in(cx, |menu, window, cx| {
                menu.rebuild(window, cx, |m, _, _| branches.into_iter().fold(m, |m, (b, cur)| m.item(item(b, cur))).max_h(z(420.)).scrollable(true));
            });
        })
        .detach();
    sub
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::MODELS_FOR_CALLS;
    use crate::app::characterization::moe;

    fn calls() -> usize {
        MODELS_FOR_CALLS.with(std::cell::Cell::get)
    }

    /// Card #352: a closed project menu costs nothing. A render's `models_for` calls (the composer makes
    /// one) must not grow with the number of project rows, and building the menu closures makes none;
    /// opening the menu (reading its data) does.
    #[gpui::test]
    fn rendering_the_sidebar_does_not_compute_menu_models(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = moe(cx);
        let render = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| {
            let before = calls();
            m.update(vcx, |_, cx| cx.notify());
            vcx.run_until_parked();
            calls() - before
        };
        // A late reply from a std thread adds a frame to one render only; a per-row cost is in every render, so the minimum of 5 keeps it.
        let steady = |m: &gpui::Entity<Moe>, vcx: &mut gpui::VisualTestContext| (0..5).map(|_| render(m, vcx)).min().unwrap_or_default();
        m.update(vcx, |m, _| m.set_projects_for_test(vec![]));
        // The first frames after startup can schedule a follow-up frame (settings and board loads landing under load),
        // which counts an extra composer `models_for`. Settle them first so both measured renders are steady-state.
        for _ in 0..3 {
            render(&m, vcx);
        }
        let none = steady(&m, vcx);
        m.update(vcx, |m, _| m.set_projects_for_test((0..5).map(|n| format!("/tmp/p352-{n}").into()).collect()));
        let five = steady(&m, vcx);
        assert_eq!(five, none, "five project rows must cost no more models_for calls than none");
        let before = calls();
        let _ = Moe::orch_menu(m.clone(), std::path::Path::new("/tmp/p352-0"), false);
        let _ = Moe::project_menu(m.clone(), std::path::Path::new("/tmp/p352-0"), true);
        assert_eq!(calls(), before, "building the menu closures reads nothing");
        m.read_with(vcx, |m, _| m.orch_menu_data(std::path::Path::new("/tmp/p352-0"), false));
        assert!(calls() > before, "opening the menu reads the models");
    }

    /// The data the submenus show, pinned against values worked out from the sources (not from the builder).
    #[gpui::test]
    fn orchestrator_menu_contents_are_pinned(cx: &mut gpui::TestAppContext) {
        let (m, vcx) = moe(cx);
        let proj = std::path::Path::new("/tmp/p352-pin");
        let d = m.read_with(vcx, |m, _| (m.orch_menu_data(proj, true), m.orch_menu_data(proj, false)));
        let (running, stopped) = d;
        assert!(running.running && !stopped.running);
        assert_eq!(running.tr.2, m.read_with(vcx, |m, _| m.i18n.t("orch-stop")));
        assert_eq!(stopped.tr.2, m.read_with(vcx, |m, _| m.i18n.t("orch-start")));
        assert_eq!(running.mig_models.iter().map(|(a, _)| *a).collect::<Vec<_>>(), AgentKind::ALL.to_vec());
        for (a, models) in &running.mig_models {
            assert_eq!(models, &m.read_with(vcx, |m, _| m.models_for(*a)));
        }
        assert_eq!(running.presets.len(), 2);
        assert_eq!(running.presets[0].0, AgentKind::Claude);
        let claude = moe_host::session::default_models(AgentKind::Claude);
        assert_eq!(running.presets[0].1, claude.iter().find(|x| x.id.contains("opus")).map(|x| x.id.clone()));
        assert_eq!(running.presets[0].2, claude.iter().find(|x| x.id.contains("sonnet")).map(|x| x.id.clone()));
        assert_eq!(running.orch_models, m.read_with(vcx, |m, _| m.models_for(running.orch_agent)));
        assert_eq!(running.rev_models, m.read_with(vcx, |m, _| m.models_for(running.rev_agent)));
        assert!((1..=6).contains(&running.limit));
    }
}
