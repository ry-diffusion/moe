use gpui::{Context, Window};
use gpui_component::menu::{PopupMenu, PopupMenuItem};
use moe_acp::AgentKind;

use crate::app::Moe;
use crate::session::Session;
use crate::theme::z;
use super::*;

type MigrateOpt = (AgentKind, Option<String>, String, Vec<crate::session::ModelOpt>);

/// Engine/account/model choices of the migrate submenu, read when the menu opens (not on every render).
fn migrate_options(moe: &Moe) -> Vec<MigrateOpt> {
    let default_lbl = moe.i18n.t("set-account-default");
    let mut out: Vec<MigrateOpt> = vec![];
    for a in AgentKind::ALL {
        let models = moe.models_for(a);
        let extras: Vec<&crate::accounts::AgentProfile> = moe.agent_profiles.iter().filter(|p| p.agent_kind() == Some(a)).collect();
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
    pub(super) fn session_menu(&self, s: &Session, bulk_ids: Option<Vec<u64>>, cx: &Context<Self>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static + use<> {
        let id = s.id;
    let entity = cx.entity();
    let tr = [self.i18n.t("m-rename"), self.i18n.t("m-fork"), self.i18n.t("m-share"), self.i18n.t(if s.archived { "m-unarchive" } else { "m-archive" }), self.i18n.t("m-delete"), self.i18n.t("m-migrate"), self.i18n.t("m-make-orch")];
    let can_promote = s.role == "chat" && !crate::orchestra::is_worker_worktree(&s.cwd);
    let (cur_agent, cur_profile, cur_model) = (s.agent, s.profile_id.clone(), s.model.clone());
    move |menu, window, cx| {
        if let Some(ids) = &bulk_ids {
            let n = ids.len();
            let (e1, ids1) = (entity.clone(), ids.clone());
            let (e2, ids2) = (entity.clone(), ids.clone());
            return menu
                .item(PopupMenuItem::new(format!("{} ({n})", tr[3])).on_click(move |_, _, cx| {
                    let ids = ids1.clone();
                    e1.update(cx, |m, cx| m.archive_sessions(ids, cx));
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
                    let on = a == cur_agent && cp == *pid && cm.as_deref() == Some(md.id.as_str());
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

    /// The orchestrator items appended to the project row's menu.
    pub(super) fn orch_menu(&self, proj: &std::path::Path, has_coord: bool, cx: &Context<Self>) -> impl Fn(PopupMenu, &mut Window, &mut gpui::App) -> PopupMenu + 'static + use<> {
        let i = &self.i18n;
    let (entity, proj) = (cx.entity(), proj.to_path_buf());
    let prefs = self.board_prefs(&proj);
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
    let mig_models: Vec<(AgentKind, Vec<crate::session::ModelOpt>)> = AgentKind::ALL.into_iter().map(|a| (a, self.models_for(a))).collect();
    let orch_agent = prefs.orch_agent.as_deref().and_then(AgentKind::from_code).unwrap_or(self.agent);
    let orch_model = prefs.orch_model.clone();
    let worker_agent = prefs.worker_agent.as_deref().and_then(AgentKind::from_code);
    let worker_same_agent = crate::session::allow_orch_choice_for_worker_model(orch_agent, worker_agent);
    let orch_models = self.models_for(orch_agent);
    let worker_models = worker_agent.map(|a| self.models_for(a)).unwrap_or_default();
    let worker_model = prefs.worker_model.clone().or_else(|| (!worker_same_agent).then(|| worker_models.first().map(|m| m.id.clone())).flatten());
    let first_by_agent: std::collections::HashMap<AgentKind, String> = AgentKind::ALL
        .into_iter()
        .filter_map(|a| self.models_for(a).into_iter().next().map(|m| (a, m.id)))
        .collect();
    let (rev_agent, rev_model) = crate::orchestra::reviewer_pick(prefs.reviewer_agent.as_deref(), prefs.reviewer_model.clone(), orch_agent);
    let rev_cur = prefs.reviewer_agent.as_deref().and_then(AgentKind::from_code);
    let rev_models = self.models_for(rev_agent);
    let (rev_t, rev_auto) = (i.t("orch-reviewers"), i.t("orch-reviewers-auto"));
    let base = prefs.base.clone();
    let running = has_coord;
    move |menu: PopupMenu, window: &mut Window, cx: &mut gpui::App| {
        let (e1, p1) = (entity.clone(), proj.clone());
        let sub = PopupMenu::build(window, cx, move |mut m, _, _| {
            for n in 1..=6_i64 {
                let (e, p) = (e1.clone(), p1.clone());
                m = m.item(PopupMenuItem::new(n.to_string()).checked(n == limit).on_click(move |_, _, cx| {
                    crate::orchestra::set_wip_limit(&p, n);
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
                crate::orchestra::set_base_branch(&p, &b2);
                e.update(cx, crate::app::Moe::board_changed);
            })
        });
        // The project's main agent & model (applies when the orchestrator next starts).
        let (e7, p7, tr7, omodels7, om7) = (entity.clone(), proj.clone(), tr2.3.clone(), orch_models.clone(), orch_model.clone());
        let asub = PopupMenu::build(window, cx, move |mut m, _, _| {
            for a in AgentKind::ALL {
                let (e, p) = (e7.clone(), p7.clone());
                m = m.item(PopupMenuItem::new(a.name()).checked(a == orch_agent).on_click(move |_, _, cx| {
                    crate::orchestra::set_project_pick(&p, "orch_agent", Some(a.code()));
                    crate::orchestra::set_project_pick(&p, "orch_model", None);
                    e.update(cx, crate::app::Moe::board_changed);
                }));
            }
            if !omodels7.is_empty() {
                m = m.separator();
                for md in &omodels7 {
                    let (e, p, id) = (e7.clone(), p7.clone(), md.id.clone());
                    let on = om7.as_deref() == Some(md.id.as_str());
                    m = m.item(PopupMenuItem::new(md.name.clone()).checked(on).on_click(move |_, _, cx| {
                        crate::orchestra::set_project_pick(&p, "orch_model", if on { None } else { Some(&id) });
                        e.update(cx, crate::app::Moe::board_changed);
                    }));
                }
            }
            m.separator().item(PopupMenuItem::new(tr7.clone()).disabled(true))
        });
        // Workers: agent (or the orchestrator's choice) and that agent's model.
        let (e8, p8, def8, models8, wm8, fba8) = (entity.clone(), proj.clone(), tr2.2.clone(), worker_models.clone(), worker_model.clone(), first_by_agent.clone());
        let wsub = PopupMenu::build(window, cx, move |mut m, _, _| {
            let (e, p) = (e8.clone(), p8.clone());
            m = m.item(PopupMenuItem::new(def8.clone()).checked(worker_agent.is_none()).on_click(move |_, _, cx| {
                crate::orchestra::set_project_pick(&p, "worker_agent", None);
                crate::orchestra::set_project_pick(&p, "worker_model", None);
                e.update(cx, crate::app::Moe::board_changed);
            }));
            for a in AgentKind::ALL {
                let (e, p) = (e8.clone(), p8.clone());
                let def_m = (a != orch_agent).then(|| fba8.get(&a).cloned()).flatten();
                m = m.item(PopupMenuItem::new(a.name()).checked(worker_agent == Some(a)).on_click(move |_, _, cx| {
                    crate::orchestra::set_project_pick(&p, "worker_agent", Some(a.code()));
                    crate::orchestra::set_project_pick(&p, "worker_model", def_m.as_deref());
                    e.update(cx, crate::app::Moe::board_changed);
                }));
            }
            if !models8.is_empty() {
                m = m.separator();
                for md in &models8 {
                    let (e, p, id) = (e8.clone(), p8.clone(), md.id.clone());
                    let on = wm8.as_deref() == Some(md.id.as_str());
                    m = m.item(PopupMenuItem::new(md.name.clone()).checked(on).on_click(move |_, _, cx| {
                        let next = if on && worker_same_agent { None } else { Some(id.as_str()) };
                        crate::orchestra::set_project_pick(&p, "worker_model", next);
                        e.update(cx, crate::app::Moe::board_changed);
                    }));
                }
            }
            m.max_h(z(420.)).scrollable(true)
        });
        let rsub = {
            let (e, p, models, rm, auto) = (entity.clone(), proj.clone(), rev_models.clone(), rev_model.clone(), rev_auto.clone());
            PopupMenu::build(window, cx, move |m, _, _| crate::board_view::reviewer_menu(m.max_h(z(420.)).scrollable(true), &e, &p, rev_cur, (rev_agent, rm.clone()), models.clone(), auto.clone()))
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
    pub(super) fn project_menu(&self, proj: &std::path::Path, has_coord: bool, cx: &Context<Self>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static + use<> {
    let (entity, proj) = (cx.entity(), proj.to_path_buf());
    let orch_menu = self.orch_menu(&proj, has_coord, cx);
    let i = &self.i18n;
    let tr = (i.t("proj-branch"), i.t("finder"), i.t("proj-remove"), i.t("m-board"), i.t("proj-edit-menu"));
    move |menu, window, cx| {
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
        let menu = menu.item(PopupMenuItem::new(tr.4.clone()).on_click(move |_, window, cx| e5.update(cx, |m, cx| m.edit_project(p5.clone(), window, cx))))
            .item(PopupMenuItem::submenu(tr.0.clone(), sub))
            .item(PopupMenuItem::new(tr.3.clone()).on_click(move |_, _, cx| e4.update(cx, |m, cx| m.open_board(p4.clone(), cx))))
            .item(PopupMenuItem::new(tr.1.clone()).on_click(move |_, _, _| {
                let _ = crate::platform::open_in_app(&p2, None);
                let _ = &e2;
            }))
            .separator();
        orch_menu(menu, window, cx)
            .separator()
            .item(PopupMenuItem::new(tr.2.clone()).on_click(move |_, _, cx| e3.update(cx, |m, cx| m.remove_project(&p3, cx))))
    }
    }
}

/// A submenu of `dir`'s local branches. It opens at once with a placeholder; `git branch` runs on the
/// background executor and fills the items when it returns. `item(branch, is_current)` makes each entry.
fn lazy_branch_submenu(window: &mut Window, cx: &mut gpui::App, dir: std::path::PathBuf, item: impl Fn(String, bool) -> PopupMenuItem + 'static) -> gpui::Entity<PopupMenu> {
    let sub = PopupMenu::build(window, cx, |m, _, _| m.item(PopupMenuItem::new("…").disabled(true)));
    let weak = sub.downgrade();
    window
        .spawn(cx, async move |cx| {
            let branches = cx.background_executor().spawn(async move { crate::app::local_branches(&dir) }).await;
            let _ = weak.update_in(cx, |menu, window, cx| {
                menu.rebuild(window, cx, |m, _, _| branches.into_iter().fold(m, |m, (b, cur)| m.item(item(b, cur))).max_h(z(420.)).scrollable(true));
            });
        })
        .detach();
    sub
}
