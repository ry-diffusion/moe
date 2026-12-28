//! The Views of a project (cards MOE-1351 and MOE-1318): what its agents saved, and the tests Moe ran with `moe browser`.
//!
//! A test is Moe's word only when Moe ran it: `run_task` names a folder in `MOE_VIEWS`, `moe browser` leaves a View of each test there, and
//! what is in it when the run ends is kept. The test's own code writes that folder, so it is as true as the test is.

use std::io::{BufRead as _, BufReader, Read as _};
use std::path::{Path, PathBuf};

use moe_db::ViewRow;
use moe_proto::{SavedStep, SavedView};

/// Of the list of a project.
pub const MOST: usize = 300;
/// Of one run, and of its list on the disk.
const TESTS: usize = 1000;
const LIST: u64 = 16 << 20;
/// Tells `moe browser` where to leave the Views.
pub const ENV: &str = "MOE_VIEWS";
/// What its last line has when it left some (`moe_engine::playwright::KEPT`).
pub const KEPT: &str = "kept as Views";

/// Where the tests of a run leave theirs, beside its log.
pub fn folder(log: &Path, run: &str) -> PathBuf {
    log.with_file_name(format!("{run}-views"))
}

pub fn steps(v: &ViewRow) -> Vec<SavedStep> {
    serde_json::from_str(&v.steps).unwrap_or_default()
}

pub fn listed(v: ViewRow) -> SavedView {
    let steps = steps(&v);
    let failed = steps.iter().filter(|s| s.ok == Some(false));
    let says = failed.clone().chain(steps.iter().rev()).find_map(|s| s.picture.clone());
    SavedView {
        id: v.id,
        session_id: v.session_key,
        title: v.title,
        by: v.author,
        at: v.at.unsigned_abs(),
        ran: v.ran,
        commit: v.commit,
        steps: u32::try_from(steps.len()).unwrap_or(u32::MAX),
        failed: u32::try_from(failed.count()).unwrap_or(u32::MAX),
        picture: says,
    }
}

pub fn row(session: &str, by: &str, view: &moe_core::view::Recorded) -> ViewRow {
    let step = |s: &moe_core::ViewStep| SavedStep {
        label: s.label.clone(),
        picture: s.picture.as_ref().map(|p| p.sha256().into()),
        ok: s.ok,
        why: s.why.clone(),
        at: s.at.clone(),
        ms: s.ms,
    };
    let steps: Vec<_> = view.steps.iter().map(step).collect();
    ViewRow {
        session_key: session.into(),
        title: view.title.clone(),
        author: by.into(),
        at: moe_db::now(),
        steps: serde_json::to_string(&steps).unwrap_or_default(),
        ..ViewRow::default()
    }
}

/// Keeps the Views a run left in `folder`, and removes it. How many there were. It reads pictures: not on the actor.
pub fn keep(folder: &Path, project: &str, session: &str, cwd: &Path) -> u32 {
    let Ok(list) = std::fs::File::open(folder.join("views.jsonl")) else { return 0 };
    let head = std::process::Command::new("git").args(["rev-parse", "--short", "HEAD"]).current_dir(cwd).output();
    let commit = head.ok().filter(|o| o.status.success()).map_or_else(String::new, |o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    let mut kept = 0;
    for line in BufReader::new(list.take(LIST)).lines().map_while(Result::ok).take(TESTS) {
        let Ok(said) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        let view = match moe_core::view::read(folder, &said) {
            Ok(view) => view,
            Err(e) => {
                tracing::warn!(error = %e, "a View of a test was not kept");
                continue;
            }
        };
        let row = ViewRow { ran: true, commit: commit.clone(), ..row(session, "Moe", &view) };
        let project = project.to_string();
        let put = crate::store::call("save test view", move |db| {
            for p in view.steps.iter().filter_map(|s| s.picture.as_ref()) {
                db.put_blob(p.sha256(), &p.mime, &p.bytes)?;
            }
            db.view_put(&project, &row)
        });
        kept += u32::from(futures::executor::block_on(put).is_some());
    }
    if let Err(e) = std::fs::remove_dir_all(folder) {
        tracing::warn!(error = %e, "the Views of a run were left on the disk");
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Card MOE-1318: what a run left is kept once for each test, with its pictures, and the folder goes.
    #[test]
    fn the_tests_of_a_run_are_kept_as_views_and_a_later_run_takes_their_place() {
        let dir = moe_tmp::TempPath::dir("moe-test-views");
        let run = |lines: &str| {
            let to = folder(&dir.path().join("r1-nextest.txt"), "r1");
            std::fs::create_dir_all(&to).unwrap();
            std::fs::write(to.join("a.jpeg"), b"a picture").unwrap();
            std::fs::write(to.join("views.jsonl"), lines).unwrap();
            let kept = keep(&to, "/views-1318", "s1", dir.path());
            assert!(!to.exists(), "nothing stays on the disk");
            kept
        };
        let all = || crate::store::with("test", |db| db.views_of("/views-1318", MOST)).unwrap();
        let failed = r#"{"title":"buys","steps":[{"label":"open","picture":"a.jpeg"},{"label":"pay","ok":false}]}"#;
        // A line that is broken, or a picture from outside, takes nothing else with it.
        let outside = r#"{"title":"x","steps":[{"label":"a","picture":"/etc/hosts"}]}"#;
        assert_eq!(run(&format!("{failed}\n{{\n{outside}\n")), 1);
        let of = |v: ViewRow| listed(v);
        let one = of(all().remove(0));
        assert_eq!((one.title.as_str(), one.ran, one.steps, one.failed, one.session_id.as_str()), ("buys", true, 2, 1, "s1"));
        let picture = one.picture.expect("the check that failed has none: the last one there is");
        assert_eq!(crate::store::with("test", |db| db.get_blob(&picture)).flatten().as_deref(), Some(&b"a picture"[..]));

        assert_eq!(run(r#"{"title":"buys","steps":[{"label":"pay","ok":true}]}"#), 1);
        let now = all();
        assert_eq!((now.len(), of(now[0].clone()).failed), (1, 0));
        assert_eq!(keep(&dir.path().join("none"), "/views-1318", "s1", dir.path()), 0);
    }
}
