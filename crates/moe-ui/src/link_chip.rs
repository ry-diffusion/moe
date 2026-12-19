//! A card's external link as a chip (card #732). A card mirrored by a plugin keeps `external_id` as `<plugin>:<id>`
//! ("backboard:665"); on screen that is the owner's icon and the number ("665"), never the raw prefix. The icon is the one the
//! plugin's manifest declares, else the icon of the project with the plugin's name, else a neutral link. A click opens the item in
//! the owner's app when the plugin can open it, and copies the id otherwise.

use std::path::PathBuf;

use gpui::component::h_flex;
use gpui::{AnyElement, ClipboardItem, Context, IntoElement, SharedString, Stateful, div, img, prelude::*};
use moe_core::ph;

use crate::scale::{RAD_SM, SP_1, SP_2, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};

/// The icon's side, in design units.
pub const ICON: f32 = 11.;

/// `<plugin>:<id>` taken apart. An id with no owner ("EXT-1") has an empty plugin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalLink {
    pub plugin: String,
    pub id: String,
}

pub fn parse(external_id: &str) -> Option<ExternalLink> {
    let ext = external_id.trim();
    if ext.is_empty() {
        return None;
    }
    Some(match ext.split_once(':') {
        Some((plugin, id)) if !plugin.trim().is_empty() && !id.trim().is_empty() => ExternalLink { plugin: plugin.trim().to_string(), id: id.trim().to_string() },
        _ => ExternalLink { plugin: String::new(), id: ext.to_string() },
    })
}

/// Where the chip's icon comes from, in the order it is looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkIcon {
    /// The icon the plugin's manifest declares (a bundled icon).
    Plugin(&'static str),
    /// The icon file of the project that has the plugin's name.
    Project(PathBuf),
    /// Neither: a neutral link.
    Neutral,
}

/// The neutral link icon.
pub const NEUTRAL_ICON: &str = ph!("arrow-square-out");

/// Picks the icon: the manifest's, else the namesake project's, else the neutral one.
pub fn icon_of(manifest_icon: Option<&str>, project_icon: Option<PathBuf>) -> LinkIcon {
    match (manifest_icon.map(str::trim).filter(|n| !n.is_empty()), project_icon) {
        (Some(name), _) => LinkIcon::Plugin(crate::plugin::plugin_icon_path(Some(name))),
        (None, Some(file)) => LinkIcon::Project(file),
        (None, None) => LinkIcon::Neutral,
    }
}

/// The chip as plain data: what it shows and what a click does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkChip {
    pub plugin: String,
    pub id: String,
    /// What is written on the chip: the id alone ("665").
    pub label: String,
    pub icon: LinkIcon,
    /// The owner in words, for the tooltip ("Backboard").
    pub owner: Option<String>,
    /// The plugin can open the item in its app; otherwise a click copies the id.
    pub opens: bool,
}

/// What the shell knows about the owner of a link: its manifest's icon, whether it can open things, the namesake project's icon.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnerFacts {
    pub manifest_icon: Option<String>,
    pub opens: bool,
    pub project_icon: Option<PathBuf>,
}

/// The chip of `external_id`, from the owner's facts. `owner` is the owner's human name.
pub fn chip_of(external_id: &str, facts: OwnerFacts, owner: Option<String>) -> Option<LinkChip> {
    let link = parse(external_id)?;
    Some(LinkChip { label: link.id.clone(), icon: icon_of(facts.manifest_icon.as_deref(), facts.project_icon), owner, opens: facts.opens && !link.plugin.is_empty(), plugin: link.plugin, id: link.id })
}

/// The chip of `external_id` as the shell sees it: the plugin's manifest (enabled, with an `open:` permission it can open
/// things) and the project named like the plugin.
pub fn resolve<S: ShellReads>(reads: &S, external_id: &str) -> Option<LinkChip> {
    let link = parse(external_id)?;
    let card = reads.settings_plugins().into_iter().find(|c| c.name == link.plugin);
    let project_icon = (!link.plugin.is_empty())
        .then(|| reads.code_projects().into_iter().find(|p| reads.project_name(p).eq_ignore_ascii_case(&link.plugin)).and_then(|p| reads.project_icon_file(&p)))
        .flatten();
    let facts = OwnerFacts {
        manifest_icon: card.as_ref().and_then(|c| c.icon.clone()),
        opens: card.as_ref().is_some_and(|c| c.enabled && c.error.is_none() && c.permissions.iter().any(|p| p.starts_with("open:"))),
        project_icon,
    };
    let owner = crate::owner::owner_of(&link.plugin, reads.i18n()).map(|o| o.name);
    chip_of(external_id, facts, owner)
}

impl LinkChip {
    /// What the tooltip says: the owner and the id in words ("Backboard 665").
    pub fn tip(&self) -> String {
        match &self.owner {
            Some(o) => format!("{o} {}", self.label),
            None => self.label.clone(),
        }
    }

    /// The chip, drawn: the icon and the number on a quiet fill. No press of its own (a popover only shows it).
    pub fn element(&self, p: Pal) -> Stateful<gpui::Div> {
        let id = self.id.clone();
        let (sel, icon_sel, kind) = (format!("link-chip-{id}"), format!("link-chip-icon-{id}"), self.icon.clone());
        let icon: AnyElement = match &self.icon {
            LinkIcon::Plugin(path) => crate::kit::icon(path, ICON, p.muted).into_any_element(),
            LinkIcon::Project(file) => img(file.clone()).size(z(ICON)).flex_none().rounded(z(2.)).into_any_element(),
            LinkIcon::Neutral => crate::kit::icon(NEUTRAL_ICON, ICON, p.subtle).into_any_element(),
        };
        let _ = kind;
        h_flex()
            .id(SharedString::from(sel.clone()))
            .debug_selector(move || sel.clone())
            .flex_none()
            .px(z(SP_2))
            .py(z(SP_1))
            .gap(z(SP_1))
            .items_center()
            .rounded(z(RAD_SM))
            .bg(p.fill)
            .child(div().debug_selector(move || icon_sel.clone()).flex_none().child(icon))
            .child(div().text_size(z(TXT_SM)).text_color(p.muted).child(self.label.clone()))
    }
}

/// The chip with its press: it opens the item in the owner's app when the plugin can, and copies the id otherwise.
pub fn link_chip<V: ShellActions + ShellReads>(chip: &LinkChip, p: Pal, cx: &mut Context<V>) -> AnyElement {
    let (plugin, id, opens, tip) = (chip.plugin.clone(), chip.id.clone(), chip.opens, chip.tip());
    chip.element(p)
        .cursor_pointer()
        .hover(move |st| st.bg(p.hover))
        .active(move |st| st.bg(p.sel))
        .tooltip(move |w, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(w, cx))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if opens {
                tracing::debug!(plugin, id, "external link: opened by its plugin");
                this.plugin_action(&plugin, "open".to_string());
            } else {
                tracing::debug!(plugin, id, "external link: id copied");
                cx.write_to_clipboard(ClipboardItem::new_string(id.clone()));
            }
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_external_id_comes_apart_into_its_owner_and_its_number() {
        assert_eq!(parse("backboard:665"), Some(ExternalLink { plugin: "backboard".into(), id: "665".into() }));
        assert_eq!(parse(" scm : pr/12 "), Some(ExternalLink { plugin: "scm".into(), id: "pr/12".into() }));
        assert_eq!(parse("EXT-1"), Some(ExternalLink { plugin: String::new(), id: "EXT-1".into() }));
        assert_eq!(parse(":7"), Some(ExternalLink { plugin: String::new(), id: ":7".into() }));
        assert_eq!(parse("  "), None);
    }

    /// Card #732: the chip shows the plugin's icon and "665", never "backboard:".
    #[test]
    fn the_chip_shows_the_owners_icon_and_the_number_without_the_prefix() {
        let facts = OwnerFacts { manifest_icon: Some("columns".into()), opens: true, project_icon: Some(PathBuf::from("proj-a/icon.png")) };
        let chip = chip_of("backboard:665", facts, Some("Backboard".into())).unwrap();
        assert_eq!(chip.label, "665");
        assert!(!chip.label.contains("backboard") && !chip.label.contains(':'));
        assert_eq!(chip.icon, LinkIcon::Plugin(ph!("columns")), "the manifest's icon comes first");
        assert_eq!(chip.tip(), "Backboard 665");
        assert!(chip.opens, "a plugin that can open things opens the item");
    }

    #[test]
    fn without_a_manifest_icon_the_namesake_project_gives_it_then_a_neutral_link() {
        let project = OwnerFacts { manifest_icon: None, opens: false, project_icon: Some(PathBuf::from("loja/icon.png")) };
        let chip = chip_of("loja:12", project, None).unwrap();
        assert_eq!(chip.icon, LinkIcon::Project(PathBuf::from("loja/icon.png")));
        assert!(!chip.opens, "no plugin to open it: a click copies the id");
        let bare = chip_of("loja:12", OwnerFacts::default(), None).unwrap();
        assert_eq!((bare.icon.clone(), bare.label.as_str()), (LinkIcon::Neutral, "12"));
        assert_eq!(icon_of(Some("  "), None), LinkIcon::Neutral, "an empty name is no icon");
        // An id with no owner cannot be opened by anyone, whatever the facts say.
        assert!(!chip_of("EXT-1", OwnerFacts { opens: true, ..OwnerFacts::default() }, None).unwrap().opens);
    }

    #[gpui::test]
    fn the_chip_draws_its_icon_and_its_number(cx: &mut gpui::TestAppContext) {
        struct Host(LinkChip);
        impl gpui::Render for Host {
            fn render(&mut self, _: &mut gpui::Window, cx: &mut Context<Self>) -> impl IntoElement {
                div().flex().child(self.0.element(Pal::of(cx)))
            }
        }
        cx.update(gpui::component::init);
        let chip = chip_of("backboard:665", OwnerFacts { manifest_icon: Some("columns".into()), ..OwnerFacts::default() }, None).unwrap();
        let (_, vcx) = cx.add_window_view(|_, _| Host(chip));
        vcx.run_until_parked();
        let (whole, icon) = (vcx.debug_bounds("link-chip-665").expect("the chip"), vcx.debug_bounds("link-chip-icon-665").expect("its icon"));
        assert!(icon.left() >= whole.left() && icon.right() < whole.right() && icon.size.width >= z(ICON) - gpui::px(1.), "the icon is inside, at the left: {icon:?} in {whole:?}");
        assert!(whole.size.width < z(80.), "an icon and a number, not the raw id: {:?}", whole.size.width);
    }
}
