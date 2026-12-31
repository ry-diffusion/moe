use super::*;

fn sorted(f: &Form) -> Vec<&'static str> {
    let mut all = [("beta", 5.0), ("Alpha", 9.0), ("gamma", 5.0)];
    all.sort_by(|a, b| f.order(*a, *b));
    all.map(|r| r.0).to_vec()
}

#[test]
fn a_column_sorts_and_a_second_press_turns_it_round() {
    let mut f = Form::default();
    assert_eq!(sorted(&f), ["Alpha", "gamma", "beta"]);
    f.sort(Some(Column::Cpu));
    assert_eq!(sorted(&f), ["beta", "gamma", "Alpha"]);
    f.sort(None);
    assert_eq!(sorted(&f), ["Alpha", "beta", "gamma"], "names go A to Z");
    f.sort(None);
    assert_eq!(sorted(&f), ["gamma", "beta", "Alpha"]);
    f.sort(Some(Column::Mem));
    assert!(f.is_down(), "another column starts its own way");
}

fn process(depth: u32) -> ProcessUse {
    ProcessUse {
        pid: 1,
        depth,
        name: "a".into(),
        label: String::new(),
        cpu: 0.0,
        mem: 0,
        can_end: true,
    }
}

#[test]
fn a_process_ends_with_what_is_below_it_and_no_more() {
    let all = [0, 1, 2, 2, 1].map(process);
    assert_eq!(count(&all, 1), 3);
    assert_eq!(count(&all, 4), 1);
    assert_eq!(count(&all, 0), 5);
    assert_eq!(count(&all, 9), 0);
}

#[test]
fn a_streak_ends_with_the_first_calm_sample() {
    let used = |cpu| MachineUse {
        owners: vec![OwnerUse {
            kind: OwnerKind::Moe,
            name: String::new(),
            session_id: None,
            tab: None,
            project: None,
            cpu,
            mem: 0,
            processes: vec![process(0)],
        }],
        worktrees: Vec::new(),
    };
    let one = streaks(&HashMap::new(), &used(HOT_CPU));
    let two = streaks(&one, &used(HOT_CPU));
    assert_eq!(two["moe"], 2);
    assert!(streaks(&two, &used(0.0)).is_empty());
}
