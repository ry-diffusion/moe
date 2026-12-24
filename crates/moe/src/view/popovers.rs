use crate::app::Moe;
use moe_ui::popovers::CardPopover;

pub(super) use moe_ui::context_ring::{ContextPopover, LimitRow, session_context_usage};

impl Moe {
    /// The popover of a card as the `Ui`'s markdown asks for it: built later, in the app context.
    pub(crate) fn card_tooltip_for(&self, id: i64) -> Option<Box<dyn FnOnce(&mut gpui::App) -> gpui::AnyView>> {
        use gpui::AppContext as _;
        let pop = self.card_popover_for(id)?;
        Some(Box::new(move |cx| cx.new(|_| pop).into()))
    }

    pub(crate) fn card_popover_for(&self, id: i64) -> Option<CardPopover> {
        let card = &self.door_card(id)?;
        let i = &self.i18n;
        let lane_label = i.t(&format!("lane-{}", card.lane));
        let project = std::path::Path::new(&card.project)
            .file_name()
            .map_or_else(|| card.project.clone(), |n| n.to_string_lossy().into_owned());
        let worker = card
            .session_key
            .as_ref()
            .and_then(|k| self.sessions().by_key(k))
            .or_else(|| self.sessions().all().find(|s| s.card_id() == Some(id) && !s.archived()))
            .map(|w| {
                let st = if w.connecting() {
                    i.t("worker-starting")
                } else if w.running() {
                    i.t("worker-working")
                } else {
                    i.t("worker-idle")
                };
                (w.agent_code().to_string(), st, w.working())
            });
        Some(CardPopover {
            id: card.id,
            code: card.code(),
            title: card.title.clone(),
            lane: card.lane.clone(),
            lane_label,
            urgent: card.urgent,
            urgent_label: i.t("card-urgent"),
            project,
            note: card.note.clone().filter(|n| !n.trim().is_empty()),
            spec: (!card.spec.trim().is_empty()).then(|| card.spec.trim().to_string()),
            branch: card.branch.clone().filter(|b| !b.is_empty()),
            link: card.external_id.as_deref().and_then(|e| moe_ui::link_chip::resolve(self, e)),
            worker,
            persona: self.door_persona(id).map(|pv| i.ta("persona-tip", &[("name", pv.name.clone().into()), ("character", pv.character.clone().into()), ("n", pv.lessons.into())])),
            click_hint: i.t("card-click-open"),
        })
    }
}
