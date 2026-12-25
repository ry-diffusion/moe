//! How the sidebar organises the projects (card #735): groups the user made, a "Pinned" group on top, the order inside each, and
//! which of them are folded. Pure data with no window in sight: the Host keeps it in its settings (the key `sidebar_layout`, ADR 0053)
//! so a remote client draws the same organisation, and the sidebar only reads [`SidebarLayout::sections`].
//!
//! Projects are named by the string of their folder, as the Host stores them. Every key is additive with a default: a layout
//! that was never touched is the flat list of today, one unnamed section with no header.

use serde::{Deserialize, Serialize};

/// A group the user created: a name, its projects in order, and whether it is folded.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProjectGroup {
    pub name: String,
    pub projects: Vec<String>,
    pub folded: bool,
}

/// Where a project can sit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slot {
    /// The "Pinned" group, always on top.
    Pinned,
    /// A group the user made, by its position.
    Group(usize),
    /// "No group": what is in no other.
    Ungrouped,
}

/// One block of the sidebar's project list, ready to draw.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Section {
    pub slot: Slot,
    /// The user's name for a group; `None` for Pinned and No group, which the view names.
    pub name: Option<String>,
    pub folded: bool,
    /// Draw a header line. False only for the flat list nobody organised.
    pub header: bool,
    pub projects: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SidebarLayout {
    pub pinned: Vec<String>,
    pub pinned_folded: bool,
    pub groups: Vec<ProjectGroup>,
    /// The order of the projects that belong to no group. Projects not listed follow, in the Host's order.
    pub ungrouped: Vec<String>,
    pub ungrouped_folded: bool,
    /// Projects with no recent session open by default; these are the ones the user opened by hand.
    pub opened: Vec<String>,
    /// The projects the user folded by hand, whatever is in them (card #1101). A window that keeps its own list of these does not read it.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub closed: Vec<String>,
}

impl SidebarLayout {
    /// Nothing was organised: the serialised form is left out of the settings file, as before this card.
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    /// The blocks to draw for the Host's `projects` (in the Host's order). A project in Pinned stays there even if a group also
    /// lists it; the first group that lists it wins over No group. Entries for projects the Host no longer has are left out.
    /// A group with no project is still drawn, so there is somewhere to drop one.
    pub fn sections(&self, all: &[String]) -> Vec<Section> {
        let known = |p: &&String| all.contains(p);
        let mut placed: Vec<String> = vec![];
        let mut take = |list: &[String]| -> Vec<String> {
            let mut out = vec![];
            for p in list.iter().filter(known) {
                if !placed.contains(p) {
                    placed.push(p.clone());
                    out.push(p.clone());
                }
            }
            out
        };
        let pinned = take(&self.pinned);
        let groups: Vec<Vec<String>> = self.groups.iter().map(|g| take(&g.projects)).collect();
        let mut loose = take(&self.ungrouped);
        let rest: Vec<String> = all.iter().filter(|p| !placed.contains(p) && !loose.contains(p)).cloned().collect();
        loose.extend(rest);
        let organised = !pinned.is_empty() || !self.groups.is_empty();
        let mut out = vec![];
        if !pinned.is_empty() {
            out.push(Section { slot: Slot::Pinned, name: None, folded: self.pinned_folded, header: true, projects: pinned });
        }
        for (i, (g, projects)) in self.groups.iter().zip(groups).enumerate() {
            out.push(Section { slot: Slot::Group(i), name: Some(g.name.clone()), folded: g.folded, header: true, projects });
        }
        if !loose.is_empty() || !organised {
            out.push(Section { slot: Slot::Ungrouped, name: None, folded: organised && self.ungrouped_folded, header: organised, projects: loose });
        }
        out
    }

    /// A new, empty group at the end. `None` for a blank name or one that is taken (compared without case).
    pub fn create_group(&mut self, name: &str) -> Option<usize> {
        let name = name.trim();
        if self.name_refusal(name, None).is_some() {
            return None;
        }
        self.groups.push(ProjectGroup { name: name.to_string(), ..ProjectGroup::default() });
        Some(self.groups.len() - 1)
    }

    pub fn rename_group(&mut self, i: usize, name: &str) -> bool {
        let name = name.trim();
        if self.group_refusal(i).or_else(|| self.name_refusal(name, Some(i))).is_some() || self.groups[i].name == name {
            return false;
        }
        self.groups[i].name = name.to_string();
        true
    }

    /// Takes the group away; its projects go back to No group, after the ones already there.
    pub fn delete_group(&mut self, i: usize) -> bool {
        if self.group_refusal(i).is_some() {
            return false;
        }
        let g = self.groups.remove(i);
        for p in g.projects {
            if !self.pinned.contains(&p) && !self.ungrouped.contains(&p) {
                self.ungrouped.push(p);
            }
        }
        true
    }

    /// One place up (`-1`) or down (`1`) among the groups.
    pub fn move_group(&mut self, i: usize, delta: isize) -> bool {
        let Some(to) = i.checked_add_signed(delta).filter(|t| *t < self.groups.len() && i < self.groups.len() && *t != i) else {
            return false;
        };
        self.groups.swap(i, to);
        true
    }

    /// Puts a project in `to`, before `before` when that one is there, else last. It leaves wherever it was. Dropping a project on
    /// itself changes nothing.
    pub fn move_project(&mut self, project: &str, to: Slot, before: Option<&str>) -> bool {
        if before == Some(project) || matches!(to, Slot::Group(i) if i >= self.groups.len()) {
            return false;
        }
        let was = self.clone();
        self.pinned.retain(|p| p != project);
        self.ungrouped.retain(|p| p != project);
        for g in &mut self.groups {
            g.projects.retain(|p| p != project);
        }
        let list = match to {
            Slot::Pinned => &mut self.pinned,
            Slot::Group(i) => &mut self.groups[i].projects,
            Slot::Ungrouped => &mut self.ungrouped,
        };
        let at = before.and_then(|b| list.iter().position(|p| p == b)).unwrap_or(list.len());
        list.insert(at, project.to_string());
        *self != was
    }

    /// Folds or opens a whole section.
    pub fn toggle_fold(&mut self, slot: Slot) -> bool {
        match slot {
            Slot::Pinned => self.pinned_folded = !self.pinned_folded,
            Slot::Ungrouped => self.ungrouped_folded = !self.ungrouped_folded,
            Slot::Group(i) => match self.groups.get_mut(i) {
                Some(g) => g.folded = !g.folded,
                None => return false,
            },
        }
        true
    }

    /// Records that the user opened (`true`) or folded (`false`) a project.
    pub fn set_opened(&mut self, project: &str, open: bool) {
        self.opened.retain(|p| p != project);
        self.closed.retain(|p| p != project);
        let list = if open { &mut self.opened } else { &mut self.closed };
        list.push(project.to_string());
    }

    /// Forgets the project in every list (it left the sidebar).
    pub fn forget(&mut self, project: &str) {
        self.pinned.retain(|p| p != project);
        self.ungrouped.retain(|p| p != project);
        self.opened.retain(|p| p != project);
        self.closed.retain(|p| p != project);
        for g in &mut self.groups {
            g.projects.retain(|p| p != project);
        }
    }

    pub fn is_opened(&self, project: &str) -> bool {
        self.opened.iter().any(|p| p == project)
    }

    pub fn is_closed(&self, project: &str) -> bool {
        self.closed.iter().any(|p| p == project)
    }

    /// Where a project sits now, for the "Move to group" menu's check mark.
    pub fn slot_of(&self, project: &str) -> Slot {
        if self.pinned.iter().any(|p| p == project) {
            Slot::Pinned
        } else if let Some(i) = self.groups.iter().position(|g| g.projects.iter().any(|p| p == project)) {
            Slot::Group(i)
        } else {
            Slot::Ungrouped
        }
    }

    /// Why `name` cannot name a group (`except`: the group being renamed).
    fn name_refusal(&self, name: &str, except: Option<usize>) -> Option<LayoutRefusal> {
        let name = name.trim();
        if name.is_empty() {
            Some(LayoutRefusal::EmptyName)
        } else {
            self.name_taken(name, except).then_some(LayoutRefusal::NameTaken)
        }
    }

    fn group_refusal(&self, i: usize) -> Option<LayoutRefusal> {
        (i >= self.groups.len()).then_some(LayoutRefusal::NoSuchGroup)
    }

    fn name_taken(&self, name: &str, except: Option<usize>) -> bool {
        self.groups.iter().enumerate().any(|(i, g)| Some(i) != except && g.name.to_lowercase() == name.to_lowercase())
    }
}

/// Why an edit of the layout is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutRefusal {
    EmptyName,
    NameTaken,
    NoSuchGroup,
}

/// One edit of the layout, as the sidebar asks for it: the shell applies it on the Host and saves the settings. Also the payload of the
/// protocol's `edit_sidebar` (card #1124), so its serialised form is a wire contract. A group is named by its position.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutOp {
    CreateGroup(String),
    RenameGroup(usize, String),
    DeleteGroup(usize),
    MoveGroup(usize, isize),
    MoveProject {
        project: String,
        to: Slot,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        before: Option<String>,
    },
    ToggleFold(Slot),
    SetOpened(String, bool),
}

impl LayoutOp {
    /// Why this edit cannot be made, by the checks [`Self::apply`] makes. `None` with `apply` false means it changes nothing.
    pub fn refusal(&self, l: &SidebarLayout) -> Option<LayoutRefusal> {
        match self {
            Self::CreateGroup(n) => l.name_refusal(n, None),
            Self::RenameGroup(i, n) => l.group_refusal(*i).or_else(|| l.name_refusal(n, Some(*i))),
            Self::DeleteGroup(i) | Self::MoveGroup(i, _) | Self::ToggleFold(Slot::Group(i)) | Self::MoveProject { to: Slot::Group(i), .. } => l.group_refusal(*i),
            Self::MoveProject { .. } | Self::ToggleFold(_) | Self::SetOpened(..) => None,
        }
    }

    /// The project the edit names, if it names one.
    pub fn project(&self) -> Option<&str> {
        match self {
            Self::MoveProject { project, .. } | Self::SetOpened(project, _) => Some(project),
            _ => None,
        }
    }

    /// Applies the edit; true when the layout changed (so it is worth saving).
    pub fn apply(&self, l: &mut SidebarLayout) -> bool {
        match self {
            Self::CreateGroup(n) => l.create_group(n).is_some(),
            Self::RenameGroup(i, n) => l.rename_group(*i, n),
            Self::DeleteGroup(i) => l.delete_group(*i),
            Self::MoveGroup(i, d) => l.move_group(*i, *d),
            Self::MoveProject { project, to, before } => l.move_project(project, *to, before.as_deref()),
            Self::ToggleFold(slot) => l.toggle_fold(*slot),
            Self::SetOpened(p, open) => {
                let said = if *open { l.is_opened(p) } else { l.is_closed(p) };
                l.set_opened(p, *open);
                !said
            }
        }
    }

    /// [`Self::apply`] for who knows `all` the projects of the Host. The ones nobody ordered follow the ones somebody did, so a project put
    /// among them would land before them all: the order they show in is written down first, as far as the place asked for (card #1101).
    pub fn apply_among(&self, l: &mut SidebarLayout, all: &[String]) -> bool {
        let Self::MoveProject { project, to: Slot::Ungrouped, before } = self else { return self.apply(l) };
        if before.as_ref() == Some(project) {
            return false;
        }
        let mut next = l.clone();
        for s in l.sections(all).into_iter().filter(|s| s.slot == Slot::Ungrouped) {
            for p in s.projects {
                let last = before.as_ref() == Some(&p);
                if !next.ungrouped.contains(&p) {
                    next.ungrouped.push(p);
                }
                if last {
                    break;
                }
            }
        }
        self.apply(&mut next);
        std::mem::replace(l, next) != *l
    }
}

/// What the sidebar lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GroupFilter {
    /// Everything, as with the column off.
    #[default]
    All,
    /// Only the Pinned section.
    Pinned,
    /// Only the group at this position (card #735 names groups by position).
    Group(usize),
}

impl GroupFilter {
    /// The filter that can be shown over `layout`: a group that is no longer there (deleted here or by another client) is All.
    pub fn resolve(self, layout: &SidebarLayout) -> Self {
        match self {
            Self::Group(i) if i >= layout.groups.len() => Self::All,
            other => other,
        }
    }

    /// Whether a section is listed. All keeps every section, No group included; a filter keeps only its own.
    pub fn keeps(self, slot: Slot) -> bool {
        match self {
            Self::All => true,
            Self::Pinned => slot == Slot::Pinned,
            Self::Group(i) => slot == Slot::Group(i),
        }
    }

    /// A click on an icon: it becomes the filter, and a click on the one in use goes back to All.
    pub fn clicked(self, icon: Self) -> Self {
        if self == icon { Self::All } else { icon }
    }

    /// The filter after an edit of the groups, so it stays on the same group: a rename keeps the position, a move follows the
    /// group, and deleting the filtered group goes back to All. `layout` is the layout before the edit.
    pub fn after(self, op: &LayoutOp, layout: &SidebarLayout) -> Self {
        let Self::Group(at) = self else { return self };
        let mut next = layout.clone();
        if !op.apply(&mut next) {
            return self;
        }
        match *op {
            LayoutOp::DeleteGroup(i) if i == at => Self::All,
            LayoutOp::DeleteGroup(i) if i < at => Self::Group(at - 1),
            LayoutOp::MoveGroup(i, d) => {
                let to = i.saturating_add_signed(d);
                if i == at {
                    Self::Group(to)
                } else if to == at {
                    Self::Group(i)
                } else {
                    self
                }
            }
            _ => self,
        }
    }

    /// The suffix of the icon's debug selector.
    pub fn code(self) -> String {
        match self {
            Self::All => "all".into(),
            Self::Pinned => "pinned".into(),
            Self::Group(i) => i.to_string(),
        }
    }
}

/// What a group's dot says. Waiting wins: it is the one that needs the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Activity {
    /// A session of the group is working.
    Working,
    /// A card of the group is in "needs you".
    Waiting,
}

impl Activity {
    /// From what the sidebar already knows of a group's sessions: `(working, its card waits for the user)` of each.
    pub fn of(sessions: impl IntoIterator<Item = (bool, bool)>) -> Option<Self> {
        let mut out = None;
        for (working, waiting) in sessions {
            if waiting {
                return Some(Self::Waiting);
            }
            if working {
                out = Some(Self::Working);
            }
        }
        out
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waiting",
        }
    }
}

/// The letter a group's icon shows: the first letter or digit of its name, in upper case ("?" when it has none).
pub fn initial(name: &str) -> String {
    name.chars()
        .find(|c| c.is_alphanumeric())
        .map_or_else(|| "?".to_string(), |c| c.to_uppercase().collect())
}

/// Whether a project's own list (its agents and chats) is folded. The user's last word wins: folded by hand stays folded, opened by
/// hand stays open; with neither, a project with no recent session starts folded.
pub fn project_folded(folded_by_user: bool, opened_by_user: bool, has_recent: bool) -> bool {
    folded_by_user || (!opened_by_user && !has_recent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<String> {
        ["proj-a", "proj-b", "proj-c", "proj-d"].map(String::from).to_vec()
    }

    fn flat(l: &SidebarLayout, slot: Slot) -> Vec<String> {
        l.sections(&all()).into_iter().find(|s| s.slot == slot).map_or_default(|s| s.projects)
    }

    #[test]
    fn an_untouched_layout_is_today_s_flat_list_with_no_header() {
        let s = SidebarLayout::default().sections(&all());
        assert_eq!(s.len(), 1);
        assert_eq!((s[0].slot, s[0].header, s[0].folded), (Slot::Ungrouped, false, false));
        assert_eq!(s[0].projects, all());
        assert!(SidebarLayout::default().is_default());
    }

    #[test]
    fn creating_a_group_adds_a_headed_section_and_refuses_blank_and_taken_names() {
        let mut l = SidebarLayout::default();
        assert_eq!(l.create_group("  Empresa "), Some(0));
        assert_eq!(l.create_group("empresa"), None);
        assert_eq!(l.create_group("   "), None);
        assert_eq!(l.create_group("Pessoal"), Some(1));
        let s = l.sections(&all());
        assert_eq!(s.iter().map(|s| (s.name.as_deref(), s.header)).collect::<Vec<_>>(), [(Some("Empresa"), true), (Some("Pessoal"), true), (None, true)]);
        assert_eq!(s[2].projects, all(), "everything not moved is in No group");
        assert!(!l.is_default());
    }

    #[test]
    fn moving_by_menu_puts_the_project_last_in_the_group_and_out_of_its_old_place() {
        let mut l = SidebarLayout::default();
        l.create_group("Empresa");
        assert!(l.move_project("proj-b", Slot::Group(0), None));
        assert!(l.move_project("proj-a", Slot::Group(0), None));
        assert_eq!(flat(&l, Slot::Group(0)), ["proj-b", "proj-a"]);
        assert_eq!(flat(&l, Slot::Ungrouped), ["proj-c", "proj-d"]);
        assert_eq!(l.slot_of("proj-a"), Slot::Group(0));
        assert!(!l.move_project("proj-a", Slot::Group(7), None), "a group that does not exist");
    }

    #[test]
    fn dragging_onto_a_row_lands_before_it_inside_a_group_and_across_groups() {
        let mut l = SidebarLayout::default();
        l.create_group("Empresa");
        l.create_group("Pessoal");
        for p in ["proj-a", "proj-b", "proj-c"] {
            l.move_project(p, Slot::Group(0), None);
        }
        // inside the group: c before a
        assert!(l.move_project("proj-c", Slot::Group(0), Some("proj-a")));
        assert_eq!(flat(&l, Slot::Group(0)), ["proj-c", "proj-a", "proj-b"]);
        // across: b onto an ungrouped row d
        assert!(l.move_project("proj-b", Slot::Ungrouped, Some("proj-d")));
        assert_eq!(flat(&l, Slot::Ungrouped), ["proj-b", "proj-d"]);
        assert_eq!(flat(&l, Slot::Group(0)), ["proj-c", "proj-a"]);
        // onto itself is nothing
        assert!(!l.move_project("proj-c", Slot::Group(0), Some("proj-c")));
        // an empty group takes a drop on its header (no `before`)
        assert!(l.move_project("proj-d", Slot::Group(1), None));
        assert_eq!(flat(&l, Slot::Group(1)), ["proj-d"]);
    }

    #[test]
    fn a_project_put_among_ones_nobody_ordered_lands_where_it_was_put() {
        let put = |l: &mut SidebarLayout, p: &str, before: Option<&str>| LayoutOp::MoveProject { project: p.into(), to: Slot::Ungrouped, before: before.map(Into::into) }.apply_among(l, &all());
        let mut l = SidebarLayout::default();
        assert!(put(&mut l, "proj-c", Some("proj-b")));
        assert_eq!(flat(&l, Slot::Ungrouped), ["proj-a", "proj-c", "proj-b", "proj-d"]);
        assert!(!l.ungrouped.contains(&"proj-d".to_string()), "what is after the place stays in the Host's order");
        assert!(put(&mut l, "proj-a", None));
        assert_eq!(flat(&l, Slot::Ungrouped), ["proj-c", "proj-b", "proj-d", "proj-a"]);
        assert!(!put(&mut l, "proj-a", Some("proj-a")) && !put(&mut l, "proj-a", None), "it is there already");
        assert!(!LayoutOp::ToggleFold(Slot::Group(3)).apply_among(&mut l, &all()));
    }

    #[test]
    fn pinned_comes_first_and_is_hidden_while_empty() {
        let mut l = SidebarLayout::default();
        l.create_group("Empresa");
        assert!(l.sections(&all()).iter().all(|s| s.slot != Slot::Pinned));
        l.move_project("proj-c", Slot::Pinned, None);
        let s = l.sections(&all());
        assert_eq!(s[0].slot, Slot::Pinned);
        assert_eq!(s[0].projects, ["proj-c"]);
    }

    #[test]
    fn reordering_groups_and_renaming_and_deleting() {
        let mut l = SidebarLayout::default();
        l.create_group("Empresa");
        l.create_group("Pessoal");
        l.move_project("proj-a", Slot::Group(0), None);
        assert!(l.move_group(0, 1));
        assert_eq!(l.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["Pessoal", "Empresa"]);
        assert!(!l.move_group(1, 1), "already last");
        assert!(!l.move_group(0, -1), "already first");
        assert!(l.rename_group(1, "Trabalho"));
        assert!(!l.rename_group(1, "pessoal"), "taken by the other");
        // deleting a group sends its projects to No group
        assert!(l.delete_group(1));
        assert_eq!(l.groups.len(), 1);
        assert_eq!(l.slot_of("proj-a"), Slot::Ungrouped);
        assert!(flat(&l, Slot::Ungrouped).contains(&"proj-a".to_string()));
        assert!(!l.delete_group(5));
    }

    #[test]
    fn folding_is_per_section_and_survives_the_json_round_trip() {
        let mut l = SidebarLayout::default();
        l.create_group("Empresa");
        l.move_project("proj-a", Slot::Group(0), None);
        assert!(l.toggle_fold(Slot::Group(0)));
        assert!(l.toggle_fold(Slot::Ungrouped));
        assert!(!l.toggle_fold(Slot::Group(3)));
        let back: SidebarLayout = serde_json::from_str(&serde_json::to_string(&l).unwrap()).unwrap();
        assert_eq!(back, l);
        let s = back.sections(&all());
        assert!(s[0].folded && s[1].folded);
        assert!(l.toggle_fold(Slot::Group(0)));
        assert!(!l.sections(&all())[0].folded);
    }

    #[test]
    fn missing_keys_mean_the_default_and_stale_projects_are_dropped() {
        let l: SidebarLayout = serde_json::from_str("{}").unwrap();
        assert!(l.is_default());
        let l: SidebarLayout = serde_json::from_str(r#"{"groups":[{"name":"Empresa","projects":["gone","proj-a"]}]}"#).unwrap();
        assert_eq!(flat(&l, Slot::Group(0)), ["proj-a"]);
        assert_eq!(flat(&l, Slot::Ungrouped), ["proj-b", "proj-c", "proj-d"]);
    }

    #[test]
    fn a_project_listed_twice_is_drawn_once() {
        let l: SidebarLayout = serde_json::from_str(r#"{"pinned":["proj-a"],"groups":[{"name":"E","projects":["proj-a","proj-b"]}]}"#).unwrap();
        let s = l.sections(&all());
        let total: usize = s.iter().map(|s| s.projects.len()).sum();
        assert_eq!(total, 4);
        assert_eq!(s[0].projects, ["proj-a"]);
        assert_eq!(s[1].projects, ["proj-b"]);
    }

    #[test]
    fn a_project_without_recent_sessions_starts_folded_unless_opened_and_the_user_wins() {
        assert!(project_folded(false, false, false));
        assert!(!project_folded(false, false, true));
        assert!(!project_folded(false, true, false), "opened by hand");
        assert!(project_folded(true, true, true), "folded by hand");
        let mut l = SidebarLayout::default();
        assert!(LayoutOp::SetOpened("proj-a".into(), false).apply(&mut l) && l.is_closed("proj-a"));
        assert!(!LayoutOp::SetOpened("proj-a".into(), false).apply(&mut l), "said already");
        l.set_opened("proj-a", true);
        assert!(l.is_opened("proj-a") && !l.is_closed("proj-a"));
        l.forget("proj-a");
        assert!(!l.is_opened("proj-a"));
    }
}
