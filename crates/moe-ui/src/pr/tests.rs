//! What the log of an issue says of its integration, which is all the screen has of it.

use moe_proto::CardLogEntry;

use super::{Merge, merge};

fn log(all: &[(&str, &str)]) -> Vec<CardLogEntry> {
    let of = |(kind, text): &(&str, &str)| CardLogEntry {
        at: 0,
        kind: (*kind).into(),
        text: (*text).into(),
        ..CardLogEntry::default()
    };
    all.iter().map(of).collect()
}

#[test]
fn an_integration_runs_until_it_is_noted_as_finished() {
    let started = ("gate", "integrate started base=a head=b");
    assert!(matches!(merge(&log(&[])), Merge::None));
    assert!(matches!(merge(&log(&[started])), Merge::Runs("")));
    let noted = log(&[started, ("gate", "testing")]);
    assert!(matches!(merge(&noted), Merge::Runs("testing")));
    let failed = [
        started,
        ("gate", "integration failed: a test"),
        ("gate", "integrate finished"),
    ];
    assert!(matches!(merge(&log(&failed)), Merge::Failed("a test")));
    // Who made it took it back: it is not standing as failed any more.
    let mut taken = failed.to_vec();
    taken.push(("move", "ready → building"));
    assert!(matches!(merge(&log(&taken)), Merge::None));
    let went_in = [started, ("gate", "integrate finished")];
    assert!(matches!(merge(&log(&went_in)), Merge::None));
}
