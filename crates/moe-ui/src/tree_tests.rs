use super::*;
use crate::fixture;

struct Seen {
    projects: ProjectsReply,
    sessions: Vec<SessionInfo>,
    cards: Cards,
    folds: HashMap<String, bool>,
    finished: HashSet<String>,
    focus: Option<String>,
    live: Vec<ViewInfo>,
    saved: Vec<SavedView>,
    twins: Twinned,
    goings: Goings,
}

fn seen() -> Seen {
    Seen {
        projects: fixture::projects(),
        sessions: (0..fixture::SESSIONS).map(fixture::session).collect(),
        cards: Cards::new(fixture::cards().into_iter().map(|c| (c.id, c)).collect()),
        folds: HashMap::new(),
        finished: HashSet::new(),
        focus: None,
        live: Vec::new(),
        saved: Vec::new(),
        twins: Twinned::default(),
        goings: Goings::new(),
    }
}

impl Seen {
    fn rows(&self, filter: Filter) -> Vec<Row> {
        build(&self.look(filter))
    }

    fn look(&self, filter: Filter) -> Look<'_> {
        Look {
            projects: Some(&self.projects),
            sessions: &self.sessions,
            cards: Some(&self.cards),
            filter,
            folds: &self.folds,
            finished: &self.finished,
            focus: self.focus.as_deref(),
            waits: 0,
            overview: true,
            live: &self.live,
            saved: &self.saved,
            twins: &self.twins,
            goings: &self.goings,
        }
    }

    fn all(&self) -> Vec<Row> {
        self.rows(Filter::All)
    }

    /// Does it and gives the sections and the projects, in order.
    fn after(&mut self, cmd: &Command) -> Vec<String> {
        assert!(
            crate::writes::apply(cmd, "", &mut self.projects, &mut self.sessions),
            "{cmd:?} changes nothing"
        );
        order(&self.all())
    }
}

/// The sections and the projects, in order.
fn order(rows: &[Row]) -> Vec<String> {
    let top = |r: &&Row| matches!(r, Row::Section { .. } | Row::Project { .. });
    let short = |k: String| k.replace("/exemplo/", "");
    rows.iter().filter(top).map(|r| short(r.key())).collect()
}

fn ids(rows: &[Row]) -> Vec<&str> {
    rows.iter()
        .filter_map(|r| match r {
            Row::Session { id, .. } => Some(id.as_str()),
            _ => None,
        })
        .collect()
}

fn find<'a>(rows: &'a [Row], key: &str) -> &'a Row {
    rows.iter().find(|r| r.key() == key).unwrap()
}

const A: &str = "project-/exemplo/proj-a";
const B: &str = "project-/exemplo/proj-b";
const C: &str = "project-/exemplo/proj-c";
const D: &str = "project-/exemplo/proj-d";

#[test]
fn an_agent_is_under_the_one_that_started_it_with_its_name_and_the_card_of_that_one() {
    let mut s = seen();
    let boss = s
        .sessions
        .iter()
        .position(|s| s.session_id == "s6")
        .unwrap();
    s.sessions[boss].title = "EXA-12 Medir a rolagem".into();
    let mut cards = HashMap::clone(&s.cards);
    cards.get_mut(&12).unwrap().persona = Some(moe_proto::PersonaRef {
        name: "Lia".into(),
        character: String::new(),
        lessons: 0,
    });
    s.cards = Cards::new(cards);
    let of = |s: &Seen, id: &str, parent: &str, title: &str| {
        let mut one = s.sessions[boss].clone();
        (one.session_id, one.parent, one.title) = (id.into(), Some(parent.into()), title.into());
        let place = one.place.as_mut().unwrap();
        (place.role, place.card) = (moe_core::HELPER.into(), None);
        place.project = Some("/exemplo/proj-a".into());
        one
    };
    let (ada, bia) = (
        of(&s, "ada", "s6", "Lê os docs"),
        of(&s, "bia", "s0", "Conta os testes"),
    );
    s.sessions.splice(0..0, [ada, bia]);
    let rows = s.all();
    assert_eq!(ids(&rows)[..3], ["bia", "s6", "ada"]);
    let said = |id: &str| match find(&rows, &session_key(id)) {
        Row::Session {
            title,
            card,
            worker,
            ..
        } => (title.clone(), card.as_ref().map(|c| c.0.clone()), *worker),
        _ => panic!(),
    };
    assert_eq!(
        said("ada"),
        ("Lê os docs".into(), Some("EXA-12".into()), true)
    );
    // The worker of the card has a name too, and the code is written once.
    assert_eq!(
        said("s6"),
        ("Lia · Medir a rolagem".into(), Some("EXA-12".into()), true)
    );
}

#[test]
fn the_tree_has_the_sections_the_projects_and_their_sessions_in_the_hosts_order() {
    let rows = seen().all();
    assert_eq!(
        order(&rows),
        [
            "section-pinned",
            "project-proj-a",
            "section-0",
            "project-proj-b",
            "section-ungrouped",
            "project-proj-c",
            "project-proj-d",
        ]
    );
    // The board's worker is right under the project; neither the archived one nor the chat is there.
    assert_eq!(ids(&rows)[..5], ["s6", "s0", "s1", "s2", "s5"]);
    // Nothing goes on in the last one, so it is closed.
    assert_eq!(find(&rows, D).folded(), Some(true));
    let Row::Project { name, .. } = find(&rows, C) else {
        panic!()
    };
    assert_eq!(name, "Pessoal");
}

#[test]
fn of_many_workers_the_ones_at_work_come_first_and_the_others_wait_behind_a_row() {
    let mut s = seen();
    // Six of them: 0 and 5 are at work, and 7 waits for the person.
    for i in (0..8).filter(|i| *i != 3 && *i != 4) {
        s.sessions[i].place.as_mut().unwrap().role = "worker".into();
        s.sessions[i].place.as_mut().unwrap().project = Some("/exemplo/proj-a".into());
    }
    for i in [1, 2] {
        s.sessions[i].place.as_mut().unwrap().waiting = false;
    }
    s.sessions[7].place.as_mut().unwrap().waiting = true;
    let more = "workers-/exemplo/proj-a";
    let rows = s.all();
    assert_eq!(ids(&rows)[..5], ["s0", "s5", "s1", "s2", "s6"]);
    let left_out = |rows: &[Row]| match find(rows, more) {
        Row::Workers {
            count,
            folded,
            mark,
            ..
        } => (*count, *folded, *mark),
        other => panic!("{other:?}"),
    };
    assert_eq!(left_out(&rows), (1, true, Mark::Waiting));
    s.folds.insert(more.into(), false);
    let rows = s.all();
    assert_eq!(ids(&rows)[..6], ["s0", "s5", "s1", "s2", "s6", "s7"]);
    assert!(!left_out(&rows).1);
    // What a filter found is all there.
    s.folds.clear();
    let rows = s.rows(Filter::Idle);
    assert!(rows.iter().all(|r| !matches!(r, Row::Workers { .. })));
}

#[test]
fn a_worker_has_its_cards_code_and_a_session_of_no_project_is_elsewhere() {
    let mut s = seen();
    s.sessions[8].cwd = "/outra/pasta".into();
    let rows = s.all();
    let Row::Session { card, worker, .. } = find(&rows, "session-s7") else {
        panic!()
    };
    assert_eq!(card.as_ref().unwrap().0, "PRB-31");
    assert!(*worker);
    let last = order(&rows).split_off(7);
    assert_eq!(last, ["section-elsewhere", "project-/outra/pasta"]);
}

#[test]
fn each_filter_shows_what_it_says_open_and_nothing_empty() {
    let mut s = seen();
    s.folds.insert(A.into(), true);
    assert_eq!(ids(&s.rows(Filter::Archived)), ["s3"]);
    let rows = s.rows(Filter::Waiting);
    assert_eq!(ids(&rows), ["s2"]);
    assert_eq!(order(&rows), ["section-pinned", "project-proj-a"]);
    let running = s.rows(Filter::Running);
    assert!(ids(&running).contains(&"s0") && !ids(&running).contains(&"s1"));
    assert!(
        !ids(&s.all()).contains(&"s4"),
        "a conversation about no project is not in the list"
    );
    // Closed, it still says that something in it waits.
    let Row::Project { mark, .. } = find(&s.all(), A).clone() else {
        panic!()
    };
    assert_eq!(mark, Mark::Waiting);
}

#[test]
fn without_the_projects_the_sessions_are_under_their_folders() {
    let s = seen();
    let rows = build(&Look {
        projects: None,
        sessions: &s.sessions,
        cards: None,
        filter: Filter::All,
        folds: &s.folds,
        finished: &s.finished,
        focus: None,
        waits: 0,
        overview: true,
        live: &[],
        saved: &[],
        twins: &Twinned::default(),
        goings: &Goings::new(),
    });
    let folders = ["project-proj-a", "project-proj-b", "project-proj-c"];
    assert_eq!(order(&rows), folders);
}

#[test]
fn a_project_whose_row_is_of_another_machine_leaves_only_its_conversations() {
    let mut s = seen();
    let path = s.projects.projects[0].clone();
    let here = |s: &Seen| order(&s.all()).contains(&"project-proj-a".to_string());
    assert!(here(&s));
    assert!(talks(&s.look(Filter::All)).is_empty(), "no other has it");
    s.twins.name = "Dois".into();
    let away = Twin {
        away: true,
        up: None,
    };
    s.twins.of.insert(path.clone(), away);
    assert!(!here(&s));
    // It was the only one in its part of the list, which goes with it.
    assert!(!order(&s.all()).contains(&"section-pinned".to_string()));
    let all = talks(&s.look(Filter::All));
    let (_, rows) = &all[&path];
    assert!(!rows.is_empty());
    for row in rows {
        if let Row::Session { on, .. } = row {
            assert_eq!(on.as_ref().map(|e| e.machine.as_str()), Some("Dois"));
        }
    }
    // And where its row is, what waits on the other machine shows in it.
    let up = Some(Mark::Waiting);
    s.twins.of.insert(path, Twin { away: false, up });
    assert!(here(&s));
    let rows = s.all();
    let Row::Project { mark, .. } = find(&rows, "project-/exemplo/proj-a") else {
        panic!()
    };
    assert_eq!(*mark, Mark::Waiting);
}

#[test]
fn what_is_dropped_on_a_row_goes_where_the_line_shows() {
    let drop = |from: &str, onto: &str, after: bool| {
        let mut s = seen();
        let cmd = drop_on(&s.all(), &s.sessions, from, onto, after)?;
        Some(s.after(&cmd))
    };
    let moved = drop(D, C, false).unwrap();
    assert_eq!(moved[5..], ["project-proj-d", "project-proj-c"]);
    let moved = drop(C, B, true).unwrap();
    assert_eq!(
        moved[2..5],
        ["section-0", "project-proj-b", "project-proj-c"]
    );
    let pinned = ["section-pinned", "project-proj-a", "project-proj-d"];
    assert_eq!(drop(D, "section-pinned", false).unwrap()[..3], pinned);
    // Over a session is after its project.
    assert_eq!(drop(D, "session-s0", false).unwrap()[..3], pinned);
    for (from, onto, after) in [
        (D, C, true),
        (C, D, false),
        (C, C, true),
        // A session stays in its project, and a worker with its card.
        ("session-s0", "session-s8", true),
        ("session-s0", A, true),
        ("session-s6", D, true),
    ] {
        assert_eq!(drop(from, onto, after), None, "{from} on {onto}");
    }
}

#[test]
fn a_session_moves_inside_its_project_and_can_be_put_back() {
    let mut s = seen();
    let before = ids(&s.all()).join(" ");
    let cmd = drop_on(&s.all(), &s.sessions, "session-s0", "session-s2", true).unwrap();
    let back = crate::writes::undo(&cmd, &s.projects, &s.sessions).unwrap();
    s.after(&cmd);
    assert_eq!(ids(&s.all())[1..5], ["s1", "s2", "s0", "s5"]);
    s.after(&back);
    assert_eq!(ids(&s.all()).join(" "), before);
    let still = drop_on(&s.all(), &s.sessions, "session-s0", "session-s1", false);
    assert_eq!(still, None);
}

#[test]
fn the_keyboard_takes_a_project_through_every_section_and_back() {
    let mut s = seen();
    for down in [false, true] {
        let mut steps = 0;
        while let Some(cmd) = step_to(&s.all(), &s.sessions, C, down) {
            s.after(&cmd);
            steps += 1;
            assert!(steps < 20, "it never ends");
        }
        let now = order(&s.all());
        let at = now.iter().position(|k| k == "project-proj-c").unwrap();
        assert_eq!(at, if down { now.len() - 1 } else { 1 }, "{now:?}");
    }
    let up = step_to(&s.all(), &s.sessions, "session-s1", false).unwrap();
    s.after(&up);
    assert_eq!(ids(&s.all())[1..3], ["s1", "s0"]);
    assert_eq!(step_to(&s.all(), &s.sessions, "session-s1", false), None);
}

#[test]
fn a_group_goes_up_and_down_with_all_that_is_in_it() {
    let mut s = seen();
    let create = LayoutOp::CreateGroup("Casa".into());
    s.after(&Command::EditSidebar { edit: create });
    let start = order(&s.all());
    let down = step_to(&s.all(), &s.sessions, "section-0", true).unwrap();
    let back = crate::writes::undo(&down, &s.projects, &s.sessions).unwrap();
    let now = s.after(&down);
    let at = |k: &str| now.iter().position(|r| r == k).unwrap();
    assert!(at("section-1") < at("project-proj-b"), "{now:?}");
    assert_eq!(step_to(&s.all(), &s.sessions, "section-1", true), None);
    assert_eq!(s.after(&back), start);
    // Neither the pinned ones nor the rest are a group.
    assert_eq!(step_to(&s.all(), &s.sessions, "section-pinned", true), None);
}

#[test]
fn the_orchestrator_of_a_listed_project_is_the_row_of_the_project() {
    let mut s = seen();
    s.sessions[1].place.as_mut().unwrap().role = "coordinator".into();
    let rows = s.all();
    assert!(!ids(&rows).contains(&"s1"));
    let of = |rows: &[Row]| match find(rows, A) {
        Row::Project { orchestrator, .. } => orchestrator.clone(),
        other => panic!("{other:?}"),
    };
    assert_eq!(of(&rows).as_deref(), Some("s1"));
    // Out of the list, or archived, it is a session as any other.
    s.sessions[1].place.as_mut().unwrap().archived = true;
    assert_eq!(of(&s.all()), None);
    assert!(ids(&s.rows(Filter::Archived)).contains(&"s1"));
    s.sessions[1].place.as_mut().unwrap().archived = false;
    s.projects.projects.retain(|p| p != "/exemplo/proj-a");
    assert!(ids(&s.all()).contains(&"s1"));
}

#[test]
fn what_undoes_a_move_of_a_project_puts_it_back_where_it_was() {
    let mut s = seen();
    let start = order(&s.all());
    let cmd = drop_on(&s.all(), &s.sessions, C, B, false).unwrap();
    let back = crate::writes::undo(&cmd, &s.projects, &s.sessions).unwrap();
    assert_ne!(s.after(&cmd), start);
    assert_eq!(s.after(&back), start);
}

/// Card MOE-1259: the list of one project says first what waits, then its orchestrator with the ones at work for it, the places and the conversations.
#[test]
fn one_project_has_its_parts_in_order_and_nothing_of_another() {
    let mut s = seen();
    s.focus = Some("/exemplo/proj-a".into());
    let shut = s.all().iter().any(|r| r.key() == "go-decisions");
    assert!(!shut, "the documents open when asked for");
    s.folds.insert("part-docs".into(), false);
    let keys: Vec<String> = s.all().iter().map(Row::key).collect();
    let at = |key: &str| {
        let at = keys.iter().position(|k| k == key);
        at.unwrap_or_else(|| panic!("no {key} in {keys:?}"))
    };
    let order = [
        "project-/exemplo/proj-a",
        "go-overview",
        "go-inbox",
        "session-s2",
        "part-code",
        "go-board",
        "part-docs",
        "go-decisions",
        "part-talks",
        "session-s6",
        "session-s0",
    ]
    .map(at);
    assert!(order.is_sorted(), "{keys:?}");
    let once: HashSet<&String> = keys.iter().collect();
    assert_eq!(once.len(), keys.len(), "a session is in two parts");
    assert!(!keys.contains(&"session-s7".into()), "of another project");
    // A filter that finds nothing says so, instead of names of parts with nothing under them.
    s.focus = Some("/exemplo/proj-d".into());
    assert!(s.rows(Filter::Waiting).is_empty());
    assert_eq!(s.all()[0].key(), "project-/exemplo/proj-d");
    assert_eq!(s.all()[0].folded(), None);
}

/// Card MOE-1352: the Views of a project are the tabs that are open now, and nothing that was kept.
#[test]
fn a_project_has_its_open_tabs_and_what_was_kept_is_apart() {
    let mut s = seen();
    s.focus = Some("/exemplo/proj-a".into());
    let under = |s: &Seen, part: &str| -> Vec<Row> {
        let all = s.all().into_iter();
        let all = all.skip_while(|r| r.key() != part).skip(1);
        all.take_while(|r| !matches!(r, Row::Part { .. })).collect()
    };
    let has = |s: &Seen, part: &str| s.all().iter().any(|r| r.key() == part);
    assert!(has(&s, PART_VIEWS) && under(&s, PART_VIEWS).is_empty());
    assert!(
        !has(&s, "part-results"),
        "with nothing kept there is no part for it"
    );
    s.folds.insert(PART_VIEWS.into(), false);
    let none = Row::Nothing {
        of: PART_VIEWS.into(),
    };
    assert_eq!(under(&s, PART_VIEWS), [none]);
    s.folds.clear();
    let live = |view, of: Option<&str>, title: &str| ViewInfo {
        view,
        url: "http://localhost:3000/".into(),
        title: title.into(),
        session_id: of.map(Into::into),
        driver: ViewDriver::Agent,
        ..ViewInfo::default()
    };
    // The second is of another project, the third of a conversation that is gone, and the fourth of none: a tab of the person's.
    s.live = vec![
        live(1, Some("s0"), ""),
        live(2, Some("s8"), "Outra"),
        live(3, Some("x"), "Nada"),
        live(4, None, "Minha"),
    ];
    s.saved = fixture::board::saved_views();
    let keys = |s: &Seen, part| -> Vec<String> { under(s, part).iter().map(Row::key).collect() };
    assert_eq!(keys(&s, PART_VIEWS), ["view-live-1", "view-live-4"]);
    let Row::View { title, works, .. } = &under(&s, PART_VIEWS)[0] else {
        panic!("a tab")
    };
    assert_eq!((title.as_str(), *works), ("http://localhost:3000/", true));
    // A tab that closes is gone at once.
    s.live.clear();
    assert!(under(&s, PART_VIEWS).is_empty());

    assert!(
        under(&s, "part-results").is_empty(),
        "it opens when asked for"
    );
    s.folds.insert("part-results".into(), false);
    assert_eq!(keys(&s, "part-results"), ["view-saved-1", "view-saved-2"]);
    let Row::View { title, failed, .. } = &under(&s, "part-results")[0] else {
        panic!("a result")
    };
    assert_eq!((title.as_str(), *failed), ("Compra com cupom", true));
    // Many tests: the ones that failed are in sight, and one line goes to all of them.
    let of = |id, failed| SavedView {
        id,
        failed,
        ..SavedView::default()
    };
    s.saved = (0..40).map(|id| of(id, u32::from(id == 39))).collect();
    let all = under(&s, "part-results");
    assert_eq!(all.len(), RESULTS_SHOWN + 1);
    assert_eq!(all[0].key(), "view-saved-39");
    let more = Row::AllResults {
        project: "/exemplo/proj-a".into(),
        count: 40,
    };
    assert_eq!(all.last(), Some(&more));
}
