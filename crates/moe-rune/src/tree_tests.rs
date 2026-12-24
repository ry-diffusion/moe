use super::*;
use crate::fixture;

struct Seen {
    projects: ProjectsReply,
    sessions: Vec<SessionInfo>,
    cards: Cards,
    folds: HashMap<String, bool>,
    finished: HashSet<String>,
}

fn seen() -> Seen {
    Seen {
        projects: fixture::projects(),
        sessions: (0..fixture::SESSIONS).map(fixture::session).collect(),
        cards: Cards::new(
            fixture::cards()
                .into_iter()
                .map(|c| (c.id, c.into()))
                .collect(),
        ),
        folds: HashMap::new(),
        finished: HashSet::new(),
    }
}

impl Seen {
    fn rows(&self, filter: Filter, tab: Tab) -> Vec<Row> {
        build(&Look {
            projects: Some(&self.projects),
            sessions: &self.sessions,
            cards: Some(&self.cards),
            filter,
            tab,
            folds: &self.folds,
            finished: &self.finished,
        })
    }

    fn all(&self) -> Vec<Row> {
        self.rows(Filter::All, Tab::Code)
    }

    /// Does it and gives the sections and the projects, in order.
    fn after(&mut self, cmd: &Command) -> Vec<String> {
        assert!(
            crate::writes::apply(cmd, &mut self.projects, &mut self.sessions),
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
    // Neither the archived one nor the chat; the board's workers are one row.
    assert_eq!(ids(&rows)[..4], ["s0", "s1", "s2", "s5"]);
    let workers = find(&rows, "workers-/exemplo/proj-a");
    assert!(matches!(
        workers,
        Row::Workers {
            count: 1,
            folded: true,
            ..
        }
    ));
    // Nothing goes on in the last one, so it is closed.
    assert_eq!(find(&rows, D).folded(), Some(true));
    let Row::Project { name, .. } = find(&rows, C) else {
        panic!()
    };
    assert_eq!(name, "Pessoal");
}

#[test]
fn a_worker_has_its_cards_code_and_a_session_of_no_project_is_elsewhere() {
    let mut s = seen();
    s.folds.insert("workers-/exemplo/proj-b".into(), false);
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
    assert_eq!(ids(&s.rows(Filter::Archived, Tab::Code)), ["s3"]);
    let rows = s.rows(Filter::Waiting, Tab::Code);
    assert_eq!(ids(&rows), ["s2"]);
    assert_eq!(order(&rows), ["section-pinned", "project-proj-a"]);
    let running = s.rows(Filter::Running, Tab::Code);
    assert!(ids(&running).contains(&"s0") && !ids(&running).contains(&"s1"));
    assert_eq!(ids(&s.rows(Filter::All, Tab::Chats)), ["s4"]);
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
        tab: Tab::Code,
        folds: &s.folds,
        finished: &s.finished,
    });
    let folders = ["project-proj-a", "project-proj-b", "project-proj-c"];
    assert_eq!(order(&rows), folders);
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
        ("workers-/exemplo/proj-a", D, true),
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
    assert_eq!(ids(&s.all())[..4], ["s1", "s2", "s0", "s5"]);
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
    assert_eq!(ids(&s.all())[..2], ["s1", "s0"]);
    assert_eq!(step_to(&s.all(), &s.sessions, "session-s1", false), None);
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
