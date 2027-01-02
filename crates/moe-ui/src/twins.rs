//! The same project on more than one machine (MOE-1609, ADR 0237). It has one row, in the list of the machine where its new conversations start,
//! with the conversations of all of them. What the person asks for while that machine is off waits for it here, and never goes to another one by
//! itself. The states are in docs/state-machines/project-place.md.

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use moe_proto::{Command, ProjectsReply};
use rune::{TextEdit, Tx};
use serde_json::{Value, json};

use crate::app::{State, Surface};
use crate::connection;
use crate::held::Health;
use crate::model::{Event, Model};
use crate::tree::{Mark, Twin, Twinned, unix_now};

/// What the end of a wait is told by.
const WAITED: &str = "write-waited";

/// One project, by its folder on each machine that has it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Group {
    repository: String,
    at: Vec<(usize, String)>,
    /// Which of them new conversations start on.
    home: usize,
}

/// A conversation that starts when its machine is there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Wait {
    /// What it is known by in this window: its place changes when another one leaves.
    pub(crate) id: u64,
    /// The id of the machine in the account of the person.
    machine: String,
    /// What that machine was called, for when it is in the account no more.
    name: String,
    pub(crate) project: String,
    pub(crate) words: String,
    /// It left: the number of the machine and of the write there. Nobody answered yet.
    sent: Option<(usize, u64)>,
    /// It did not start, and does not try again by itself: the person looks at it.
    pub(crate) failed: bool,
}

/// What the person writes for a machine that is off.
#[derive(Default)]
pub(crate) struct Form {
    pub(crate) n: usize,
    pub(crate) project: String,
    pub(crate) words: TextEdit,
    /// The one that waits already, when it is that one that is looked at.
    pub(crate) of: Option<u64>,
}

/// The newest choice the window ever saw for a repository, of a machine with an id. It holds while that machine is off and says nothing: a
/// conversation never starts somewhere else because Moe was opened without it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Known {
    machine: String,
    project: String,
    at: i64,
}

#[derive(Default)]
pub(crate) struct Twins {
    known: BTreeMap<String, Known>,
    all: Vec<Group>,
    /// What they were made from.
    seen: u64,
    pub(crate) waits: Vec<Wait>,
    /// How many there were.
    count: u64,
    pub(crate) form: Option<Form>,
}

impl Wait {
    /// It left, and nobody answered yet.
    pub(crate) fn is_going(&self) -> bool {
        self.sent.is_some()
    }
}

impl Twins {
    pub(crate) fn wait(&self, id: u64) -> Option<&Wait> {
        self.waits.iter().find(|w| w.id == id)
    }

    fn wait_mut(&mut self, id: u64) -> Option<&mut Wait> {
        self.waits.iter_mut().find(|w| w.id == id)
    }

    fn drop_wait(&mut self, id: u64) {
        self.waits.retain(|w| w.id != id);
    }

    /// What is being written. Only what draws the form asks for it.
    pub(crate) fn words(&mut self) -> &mut Form {
        self.form.get_or_insert_default()
    }
}

/// The projects that more than one of these machines has. They are the same by the address of their repository only: with none, or listed twice
/// on one machine, a project is on its own. `known`: what is known of the machines that did not say what they have, by repository.
fn same(all: &[(usize, &ProjectsReply)], known: &[(&str, usize, &Known)]) -> Vec<Group> {
    let mut by: BTreeMap<&str, Vec<(usize, &str, Option<i64>)>> = BTreeMap::new();
    for (n, reply) in all {
        for (path, of) in &reply.repositories {
            let chosen = reply.chosen.get(path).copied();
            by.entry(of).or_default().push((*n, path, chosen));
        }
    }
    for (of, n, k) in known {
        by.entry(of).or_default().push((*n, &k.project, Some(k.at)));
    }
    let twice = |at: &[(usize, &str, Option<i64>)]| {
        let mut numbers = at.iter().map(|a| a.0);
        let first = numbers.next();
        // They come by machine, so the same one is beside itself.
        numbers.try_fold(first, |was, n| (was != Some(n)).then_some(Some(n)))
    };
    let all = by.into_iter();
    let all = all.filter(|(_, at)| at.len() > 1 && twice(at).is_some());
    all.map(|(of, at)| {
        // The newest choice. With none, the computer of this window, which is the first.
        let newest = at.iter().enumerate().rev().max_by_key(|(_, a)| a.2);
        Group {
            repository: of.into(),
            home: newest.map_or(0, |(i, _)| i),
            at: at.iter().map(|a| (a.0, a.1.to_string())).collect(),
        }
    })
    .collect()
}

fn group<'a>(s: &'a State, n: usize, project: &str) -> Option<&'a Group> {
    let has = |g: &&Group| g.at.iter().any(|a| a.0 == n && a.1 == project);
    s.twins.all.iter().find(has)
}

/// The machines that have this project, each with its folder there, and whether its new conversations start on it. Empty: only one has it.
pub(crate) fn places(s: &State, n: usize, project: &str) -> Vec<(usize, String, bool)> {
    let of = group(s, n, project).into_iter();
    of.flat_map(|g| {
        let all = g.at.iter().enumerate();
        all.map(|(i, a)| (a.0, a.1.clone(), i == g.home))
    })
    .collect()
}

/// Where the new conversations of this project start.
pub(crate) fn home(s: &State, n: usize, project: &str) -> (usize, String) {
    let of = group(s, n, project).map(|g| g.at[g.home].clone());
    of.unwrap_or_else(|| (n, project.into()))
}

/// How many things wait for the person in this project and how many agents work on it, on every machine that has it.
pub(crate) fn counts(s: &State, n: usize, project: &str) -> (usize, usize) {
    let count = |n: usize, project: &str| {
        let now = s.machine(n).map(|m| m.glance(project));
        now.map_or((0, 0), |g| (g.waits.len(), g.works.len()))
    };
    let Some(g) = group(s, n, project) else {
        return count(n, project);
    };
    let all = g.at.iter().map(|(n, path)| count(*n, path));
    all.fold((0, 0), |sum, one| (sum.0 + one.0, sum.1 + one.1))
}

/// Another machine, whose row is asked for, has the project that the list is narrowed to.
pub(crate) fn is_focused(s: &State, n: usize, project: &str) -> bool {
    let here = s.in_use();
    let focus = s.model.focused();
    (n == here && focus == Some(project))
        || group(s, n, project)
            .is_some_and(|g| g.at.iter().any(|a| a.0 == here && focus == Some(&a.1)))
}

/// New conversations of this project start on this machine from now on. The ones there are stay where they are.
pub(crate) fn choose(s: &mut State, now: f64, n: usize, project: String) {
    let of = group(s, n, &project);
    let chosen = |a: &(usize, String)| {
        let all = s.machine(a.0)?.grouped()?;
        all.chosen.get(&a.1).copied()
    };
    let known = of
        .and_then(|g| s.twins.known.get(&g.repository))
        .map(|k| k.at);
    let last = of.and_then(|g| g.at.iter().filter_map(chosen).max());
    // The clocks of two computers are not the same, and this is the newest choice.
    let at = known.max(last).map_or(0, |at| at.saturating_add(1));
    let at = at.max(unix_now());
    s.send_to(
        now,
        n,
        Event::Write(Command::RunProjectHere { project, at }),
    );
}

/// Asks on which machine.
pub(crate) fn ask(s: &mut State, project: String) {
    s.asked = crate::project::Asked {
        project: Some(project),
        ..Default::default()
    };
    s.surface = Some(Surface::RunsOn);
}

fn id(s: &State, n: usize) -> Option<&str> {
    connection::peer(s, n).map(|p| p.id.as_str())
}

/// The number this machine has in the window now.
fn number(s: &State, machine: &str) -> Option<usize> {
    (0..s.connections.len()).find(|n| id(s, *n) == Some(machine))
}

/// Nothing can start there now. The computer of the window, and a machine with no account, say it themselves.
pub(crate) fn is_off(s: &State, n: usize) -> bool {
    id(s, n).is_some() && s.health(n) != Health::On
}

fn new_in(project: String, words: Option<String>) -> Command {
    Command::NewSession {
        title: None,
        prompt: words,
        agent: None,
        cwd: project,
        model: None,
        effort: None,
        perm_mode: None,
    }
}

/// Starts a conversation in this project, where it starts them. While that machine is off it asks what for, which then waits.
pub(crate) fn start(s: &mut State, tx: &Tx, project: &str) {
    let (n, project) = home(s, s.in_use(), project);
    if is_off(s, n) {
        // What was being written for it when something else opened over it is still there.
        let same = |f: &Form| f.of.is_none() && f.n == n && f.project == project;
        if !s.twins.form.as_ref().is_some_and(same) {
            s.twins.form = Some(Form {
                n,
                project,
                ..Form::default()
            });
        }
        s.surface = Some(Surface::Waits);
        return;
    }
    s.take_up(tx.clock(), n);
    s.send(tx.clock(), Event::Write(new_in(project, None)));
}

/// Looks at one that waits. One that left is not changed any more: in a moment it is a conversation, or it says that it is not.
pub(crate) fn look(s: &mut State, id: u64) {
    let Some(w) = s.twins.wait(id).filter(|w| w.sent.is_none()) else {
        return;
    };
    s.twins.form = Some(Form {
        // One that is in the account no more has no number, and nothing can start on it.
        n: number(s, &w.machine).unwrap_or(usize::MAX),
        project: w.project.clone(),
        words: TextEdit::new(w.words.clone()),
        of: Some(id),
    });
    s.surface = Some(Surface::Waits);
}

/// Closes the form, and gives what was written in it.
fn take(s: &mut State) -> Option<(Form, String)> {
    let form = s.twins.form.take()?;
    s.surface.take_if(|o| *o == Surface::Waits);
    let words = form.words.text.trim().to_string();
    Some((form, words))
}

/// It waits for its machine.
pub(crate) fn wait(s: &mut State) {
    let empty = |f: &Form| f.words.text.trim().is_empty();
    if s.twins.form.as_ref().is_none_or(empty) {
        return;
    }
    let Some((form, words)) = take(s) else { return };
    if let Some(was) = form.of.and_then(|of| s.twins.wait_mut(of)) {
        (was.words, was.failed) = (words, false);
        return;
    }
    let Some(machine) = id(s, form.n).map(String::from) else {
        return;
    };
    tracing::info!(n = form.n, "a conversation waits for its machine");
    let wait = Wait {
        id: s.twins.count,
        machine,
        name: connection::names(s).swap_remove(form.n),
        project: form.project,
        words,
        sent: None,
        failed: false,
    };
    s.twins.count += 1;
    s.twins.waits.push(wait);
}

/// The machines that are there now and have the project too: what waits can start on one of them, when the person says so.
pub(crate) fn instead(s: &State, form: &Form) -> Vec<(usize, String)> {
    let all = places(s, form.n, &form.project).into_iter();
    let there = all.filter(|(n, ..)| *n != form.n && s.health(*n) == Health::On);
    there.map(|(n, path, _)| (n, path)).collect()
}

/// It starts on this machine now, and where the project runs stays as it is.
pub(crate) fn start_on(s: &mut State, tx: &Tx, n: usize, project: String) {
    let Some((form, words)) = take(s) else { return };
    if let Some(of) = form.of {
        s.twins.drop_wait(of);
    }
    s.take_up(tx.clock(), n);
    let words = (!words.is_empty()).then_some(words);
    s.send(tx.clock(), Event::Write(new_in(project, words)));
}

pub(crate) fn forget(s: &mut State) {
    if let Some(of) = take(s).and_then(|(form, _)| form.of) {
        s.twins.drop_wait(of);
    }
}

/// The ones that wait to start in this project, on any machine that has it.
pub(crate) fn waits_in(s: &State, n: usize, project: &str) -> Vec<u64> {
    if s.twins.waits.is_empty() {
        return Vec::new();
    }
    let is = |w: &Wait| {
        let Some(at) = number(s, &w.machine) else {
            return false;
        };
        (at == n && w.project == project)
            || group(s, n, project)
                .is_some_and(|g| g.at.iter().any(|a| a.0 == at && a.1 == w.project))
    };
    let all = s.twins.waits.iter();
    all.filter(|w| is(w)).map(|w| w.id).collect()
}

/// The ones whose project no list has: their machine is off since before Moe was opened, or is in the account no more. They are at the end of the
/// list of the machine of the window.
pub(crate) fn waits_alone(s: &State) -> Vec<u64> {
    let alone = |w: &&Wait| {
        number(s, &w.machine).is_none_or(|n| {
            group(s, n, &w.project).is_none() && !s.machine(n).is_some_and(|m| m.lists(&w.project))
        })
    };
    s.twins.waits.iter().filter(alone).map(|w| w.id).collect()
}

/// What its machine is called.
pub(crate) fn machine_of(s: &State, w: &Wait) -> String {
    let n = number(s, &w.machine);
    let name = n.and_then(|n| connection::names(s).get(n).cloned());
    name.unwrap_or_else(|| w.name.clone())
}

/// Before each frame: the groups, when a list of a machine changed, and what waits for a machine that came back. True when the screen changed.
pub(crate) fn follow(s: &mut State, now: f64) -> bool {
    group_them(s) | leave(s, now)
}

fn group_them(s: &mut State) -> bool {
    if !s.many() && s.twins.all.is_empty() {
        return false;
    }
    let mut seen = DefaultHasher::new();
    for (n, m) in s.machines() {
        (n, m.turns).hash(&mut seen);
    }
    s.connections.len().hash(&mut seen);
    let seen = seen.finish();
    if std::mem::replace(&mut s.twins.seen, seen) == seen {
        return false;
    }
    let lists = s.machines().into_iter();
    let lists: Vec<_> = lists.filter_map(|(n, m)| Some((n, m.grouped()?))).collect();
    let mut seen = Vec::new();
    for (n, reply) in &lists {
        for (project, at) in &reply.chosen {
            if let (Some(of), Some(id)) = (reply.repositories.get(project), id(s, *n)) {
                let (machine, project, at) = (id.to_string(), project.clone(), *at);
                let is = Known {
                    machine,
                    project,
                    at,
                };
                seen.push((of.clone(), is));
            }
        }
    }
    let silent = |k: &Known| {
        let n = number(s, &k.machine)?;
        lists.iter().all(|l| l.0 != n).then_some(n)
    };
    let known = s.twins.known.iter();
    let known: Vec<_> = known
        .filter_map(|(of, k)| Some((of.as_str(), silent(k)?, k)))
        .collect();
    let all = same(&lists, &known);
    let gone: Vec<(String, Vec<String>)> = lists
        .iter()
        .filter_map(|(n, reply)| Some((id(s, *n)?.to_string(), reply.projects.clone())))
        .collect();
    let names = connection::names(s);
    let mut each: BTreeMap<usize, Twinned> = BTreeMap::new();
    for (n, _) in s.machines() {
        let name = names.get(n).cloned().unwrap_or_default();
        each.entry(n).or_default().name = name;
    }
    let up = |m: &Model, path: &str| -> Option<Mark> { Some(m.talks.get(path)?.0) };
    for g in &all {
        // The row is where it runs, once that machine has one.
        let (of, path) = &g.at[g.home];
        let drawn = s.machine(*of).is_some_and(|m| m.lists(path));
        for (i, (n, path)) in g.at.iter().enumerate() {
            let others = g.at.iter().filter(|o| o.0 != *n);
            let twin = Twin {
                away: drawn && i != g.home,
                up: others
                    .filter_map(|(n, path)| up(s.machine(*n)?, path))
                    .max(),
            };
            let of = &mut each.entry(*n).or_default().of;
            of.insert(path.clone(), twin);
        }
    }
    let mut changed = s.twins.all != all;
    s.twins.all = all;
    // One that was taken out of the machine it was chosen for is not waited for there.
    s.twins.known.retain(|_, k| {
        let of = gone.iter().find(|g| g.0 == k.machine);
        of.is_none_or(|g| g.1.contains(&k.project))
    });
    for (of, is) in seen {
        let known = &mut s.twins.known;
        if known.get(&of).is_none_or(|k| k.at < is.at) {
            known.insert(of, is);
        }
    }
    for (n, mut twinned) in each {
        if twinned.of.is_empty() {
            twinned = Twinned::default();
        }
        changed |= s.machine_mut(n).is_some_and(|m| m.twinned(twinned));
    }
    changed
}

/// Sends what waited for a machine that is there, and looks at how the ones that left ended.
fn leave(s: &mut State, now: f64) -> bool {
    let mut changed = false;
    let form = s.twins.form.as_ref();
    let looked_at = form.filter(|_| s.surface == Some(Surface::Waits));
    let looked_at = looked_at.and_then(|f| f.of);
    for w in s.twins.waits.clone() {
        let n = number(s, &w.machine);
        let m = n.and_then(|n| Some((n, s.machine(n)?)));
        if let Some((to, write)) = w.sent {
            // Nothing that was asked for is lost: what is not known to have started stays, and a notice says why.
            let started = match m {
                Some((n, m)) if n == to => {
                    if m.pending.iter().any(|p| p.id == write) {
                        continue;
                    }
                    !m.did_not(write)
                }
                _ => false,
            };
            if started {
                s.twins.drop_wait(w.id);
                s.send_to(now, to, Event::Did(WAITED));
            } else if let Some(w) = s.twins.wait_mut(w.id) {
                (w.sent, w.failed) = (None, true);
            }
            changed = true;
            continue;
        }
        let Some((n, m)) = m else { continue };
        let there = s.health(n) == Health::On && m.lists(&w.project);
        if w.failed || looked_at == Some(w.id) || !there {
            continue;
        }
        tracing::info!(n, "the machine is back, and what waited for it starts");
        s.send_to(now, n, Event::Write(new_in(w.project, Some(w.words))));
        let write = s.machine_mut(n).map(Model::starts_aside);
        if let Some(w) = s.twins.wait_mut(w.id) {
            w.sent = write.map(|write| (n, write));
        }
        changed = true;
    }
    changed
}

/// The same as [`write`] gives, for who keeps nothing else of the window: a browser. `None` while there was nothing.
pub(crate) fn kept(s: &State) -> Option<String> {
    (s.twins.count > 0 || !s.twins.known.is_empty()).then(|| write(s).to_string())
}

/// Puts back what [`kept`] gave.
pub fn back(s: &mut State, kept: &str) {
    if let Ok(v) = serde_json::from_str(kept) {
        read(s, &v);
    }
}

/// For what the window keeps.
pub(crate) fn write(s: &State) -> Value {
    let all = s.twins.waits.iter();
    let one = |w: &Wait| json!({"machine": w.machine, "name": w.name, "project": w.project, "words": w.words, "failed": w.failed || w.sent.is_some()});
    let waits: Value = all.map(one).collect();
    let known = s.twins.known.iter();
    let known: serde_json::Map<String, Value> = known
        .map(|(of, k)| {
            let k = json!({"machine": k.machine, "project": k.project, "at": k.at});
            (of.clone(), k)
        })
        .collect();
    json!({"waits": waits, "chosen": known})
}

/// One that had left when the window closed may have started: the person says whether it goes again.
pub(crate) fn read(s: &mut State, v: &Value) {
    let word = |v: &Value, of: &str| v[of].as_str().map(String::from);
    let known = v["chosen"].as_object().into_iter().flatten();
    let known = known.filter_map(|(of, v)| {
        let k = Known {
            machine: word(v, "machine")?,
            project: word(v, "project")?,
            at: v["at"].as_i64()?,
        };
        Some((of.clone(), k))
    });
    s.twins.known = known.collect();
    let all = v["waits"].as_array().into_iter().flatten();
    let one = |(id, v): (u64, &Value)| {
        Some(Wait {
            id,
            machine: word(v, "machine")?,
            name: word(v, "name").unwrap_or_default(),
            project: word(v, "project")?,
            words: word(v, "words")?,
            sent: None,
            failed: v["failed"] == true,
        })
    };
    s.twins.waits = (0..).zip(all).filter_map(one).collect();
    s.twins.count = s.twins.waits.last().map_or(0, |w| w.id + 1);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn has(all: &[(&str, &str, Option<i64>)]) -> ProjectsReply {
        ProjectsReply {
            projects: all.iter().map(|a| a.0.to_string()).collect(),
            repositories: all
                .iter()
                .filter(|a| !a.1.is_empty())
                .map(|a| (a.0.to_string(), a.1.to_string()))
                .collect(),
            chosen: all
                .iter()
                .filter_map(|a| Some((a.0.to_string(), a.2?)))
                .collect(),
            ..ProjectsReply::default()
        }
    }

    #[test]
    fn a_project_is_the_same_by_its_repository_only_and_runs_where_it_was_chosen_last() {
        const SHOP: &str = "exemplo.test/ana/loja";
        let at = |all: &[Group]| -> Vec<(usize, String)> {
            all.iter().map(|g| g.at[g.home].clone()).collect()
        };
        let one = has(&[("/a/loja", SHOP, None), ("/a/solta", "", None)]);
        let two = has(&[
            ("/b/loja-nova", SHOP, None),
            ("/a/solta", "", None),
            ("/b/outra", "exemplo.test/ana/outra", None),
        ]);
        let all = same(&[(0, &one), (1, &two)], &[]);
        // The folders have other names, and the one with the same folder has no repository.
        assert_eq!(at(&all), [(0, "/a/loja".to_string())]);
        // The other one is off since before the window opened, and the project was put there.
        let known = Known {
            machine: "d-1".into(),
            project: "/b/loja-nova".into(),
            at: 50,
        };
        let all = same(&[(0, &one)], &[(SHOP, 1, &known)]);
        assert_eq!(at(&all), [(1, "/b/loja-nova".to_string())]);

        let two = has(&[("/b/loja-nova", SHOP, Some(50))]);
        assert_eq!(at(&same(&[(0, &one), (1, &two)], &[]))[0].0, 1);
        let one = has(&[("/a/loja", SHOP, Some(51))]);
        assert_eq!(at(&same(&[(0, &one), (1, &two)], &[]))[0].0, 0);

        // Two copies on one machine: nobody knows which is the one of the other.
        let copies = has(&[("/b/loja", SHOP, None), ("/b/loja-2", SHOP, None)]);
        assert!(same(&[(0, &one), (1, &copies)], &[]).is_empty());
        assert!(same(&[(0, &one)], &[]).is_empty());
    }
}
