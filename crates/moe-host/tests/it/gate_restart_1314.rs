//! MOE-1314: the gate of a card outlives Moe. The first Host starts it and is dropped as a dead Moe would leave it (the gate shell goes
//! on); the next one follows that gate. The gate is a fake script that waits for a file. Each test runs in its own process (nextest).
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use moe_host::actor::{HostActor, HostHandle};
use moe_host::host::Host;

struct Case {
    dir: moe_tmp::TempPath,
    id: i64,
}

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"]).args(args).current_dir(dir).status().unwrap();
    assert!(ok.success(), "git {args:?}");
}

/// Waits for what another process or thread does.
fn until(what: &str, mut ready: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !ready() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

impl Case {
    fn new(tag: &str) -> Self {
        let dir = moe_tmp::TempPath::new(&format!("moe-1314-{tag}"), "");
        let _ = std::fs::remove_dir_all(&dir);
        let project = dir.join("project");
        std::fs::create_dir_all(project.join(".moe")).unwrap();
        std::fs::write(project.join(".moe/worktree.toml"), "gates = 'sh gate.sh'\nfast_lane = true\n").unwrap();
        std::fs::write(project.join("gate.sh"), format!("echo $$ >> '{d}/ran'\nwhile [ -d '{d}' ] && [ ! -f '{d}/go' ]; do sleep 0.05; done\n", d = dir.display())).unwrap();
        git(&project, &["init", "-q", "-b", "main"]);
        git(&project, &["add", "."]);
        git(&project, &["commit", "-qm", "a"]);
        let key = project.display().to_string();
        let id = moe_host::store::with("test: add card", |db| db.add_card(&moe_db::NewCard { project: key, title: tag.into(), ..Default::default() })).unwrap();
        let case = Self { dir, id };
        git(&project, &["worktree", "add", "-q", "-b", "card", &case.worktree().display().to_string()]);
        case.commit("work");
        let wt = case.worktree().display().to_string();
        moe_host::store::with("test: lease", |db| db.lease(id, "w", Some("card"), Some(&wt), Duration::from_secs(600))).unwrap();
        moe_host::store::with("test: lane", |db| db.move_card(id, "validating", None, None)).unwrap();
        case
    }

    /// Not `card-N`: that name puts the card number in the gate's marker, and tests of other processes, whose cards have the same
    /// small numbers, kill gates by it.
    fn worktree(&self) -> PathBuf {
        self.dir.join("wt")
    }

    fn commit(&self, name: &str) {
        std::fs::write(self.worktree().join(name), name).unwrap();
        git(&self.worktree(), &["add", "."]);
        git(&self.worktree(), &["commit", "-qm", name]);
    }

    /// The pids of the gates that started.
    fn runs(&self) -> Vec<i32> {
        std::fs::read_to_string(self.dir.join("ran")).unwrap_or_default().lines().filter_map(|l| l.parse().ok()).collect()
    }

    fn finish_gate(&self) {
        std::fs::write(self.dir.join("go"), "").unwrap();
    }

    fn card(&self) -> moe_db::Card {
        let id = self.id;
        moe_host::store::with("test: card", |db| db.card(id)).unwrap()
    }

    fn log(&self) -> String {
        moe_host::store::flush();
        let id = self.id;
        moe_host::store::with("test: events", |db| db.events(id)).unwrap().into_iter().map(|e| e.text + "\n").collect()
    }

    fn host(&self) -> (HostActor, HostHandle) {
        let actor = HostActor::start(Host::new());
        let h = actor.handle();
        let card = self.card();
        h.test_call("cache", move |host| host.put_card_in_cache(&card)).unwrap();
        (actor, h)
    }

    /// The first Moe: it starts the gate and dies.
    fn start_and_die(&self) {
        let (actor, h) = self.host();
        let card = self.card();
        h.test_call("gates", move |host| host.run_card_gates(card)).unwrap();
        until("the gate started", || self.runs().len() == 1);
        self.die(actor, &h);
    }

    /// Nothing the dead Moe still follows may count, and its gate goes on.
    fn die(&self, actor: HostActor, h: &HostHandle) {
        let id = self.id;
        h.test_call("die", move |_| {
            moe_host::orchestra::gate_guard::bump(id);
            moe_host::orchestra::cards::gates_in_flight().lock().unwrap().remove(&id);
        })
        .unwrap();
        drop(actor);
    }

    fn restart(&self) -> (HostActor, HostHandle) {
        let (actor, h) = self.host();
        h.post_named("resume", Host::resume_on_launch);
        (actor, h)
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        moe_host::orchestra::gate_holder::forget(self.id);
    }
}

fn alive(pid: i32) -> bool {
    std::process::Command::new("kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().is_ok_and(|s| s.success())
}

#[test]
fn a_running_gate_is_taken_up_again_and_passes() {
    let c = Case::new("running");
    c.start_and_die();
    let (_actor, _h) = c.restart();
    until("taken up", || c.log().contains("taking up the gate"));
    c.finish_gate();
    until("ready", || c.card().lane == "ready");
    assert_eq!(c.runs().len(), 1, "{}", c.log());
    assert!(c.log().contains("gates passed at "), "{}", c.log());
}

#[test]
fn a_gate_that_ended_while_moe_was_closed_is_read_not_run_again() {
    let c = Case::new("ended");
    c.start_and_die();
    c.finish_gate();
    until("the gate ended", || !alive(c.runs()[0]));
    let (_actor, _h) = c.restart();
    until("ready", || c.card().lane == "ready");
    assert_eq!(c.runs().len(), 1, "{}", c.log());
}

#[test]
fn a_gate_of_another_commit_is_stopped_and_a_new_one_starts() {
    let c = Case::new("commit");
    c.start_and_die();
    c.commit("more");
    let (_actor, _h) = c.restart();
    until("a new gate", || c.runs().len() == 2);
    until("the old gate stopped", || !alive(c.runs()[0]));
    c.finish_gate();
    until("ready", || c.card().lane == "ready");
}

#[test]
fn restarts_with_a_gate_going_on_do_not_send_the_card_to_needs_you() {
    let c = Case::new("twice");
    c.start_and_die();
    for n in 1..=3 {
        let (actor, h) = c.restart();
        until("taken up", || c.log().matches("taking up the gate").count() == n);
        c.die(actor, &h);
    }
    let (_actor, _h) = c.restart();
    until("taken up", || c.log().matches("taking up the gate").count() == 4);
    assert_eq!(c.card().lane, "validating", "{}", c.log());
    c.finish_gate();
    until("ready", || c.card().lane == "ready");
    assert_eq!(c.runs().len(), 1, "{}", c.log());
}

#[test]
fn moving_the_card_after_a_restart_stops_the_gate_taken_up() {
    let c = Case::new("cancel");
    c.start_and_die();
    let (_actor, h) = c.restart();
    until("taken up", || c.log().contains("taking up the gate"));
    let id = c.id;
    h.test_call("move", move |host| host.move_card_planned(id, "inbox", None)).unwrap().unwrap();
    until("the gate stopped", || !alive(c.runs()[0]));
    assert_eq!(c.runs().len(), 1, "{}", c.log());
}

#[test]
fn a_broken_record_is_ignored_and_the_gate_runs_again() {
    let c = Case::new("broken");
    c.start_and_die();
    let record = moe_host::settings::data_dir().join(format!("gates/card-{}/record.json", c.id));
    let first = c.runs()[0];
    std::fs::write(record, "{").unwrap();
    // The dead Host's thread still counts the first gate, which nothing can name now: in a real restart that count is gone.
    moe_host::orchestra::set_gate_slots(2);
    let (_actor, _h) = c.restart();
    until("a new gate", || c.runs().len() == 2);
    c.finish_gate();
    until("ready", || c.card().lane == "ready");
    until("the first gate ended", || !alive(first));
}

/// The card left between the look that found its gate and the one that would follow it: seen once in a full run (2026-12-28).
#[test]
fn a_run_of_a_card_that_left_starts_nothing() {
    use moe_host::orchestra::{gate_guard, gate_holder};
    let card = 9_131_401;
    let keep = gate_holder::Keep { card, epoch: 1, head: "a".into(), generation: gate_guard::generation(card) };
    gate_guard::bump(card);
    let ran = gate_holder::run(&keep, "", "true", "", |_| panic!("it started"), Duration::from_secs(5), &|_| {});
    assert!(ran.unwrap_err().contains("left validating"));
}
