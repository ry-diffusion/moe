//! What holds a worker back (card MOE-1233): the limit of its project, or the one of the machine the project builds on. The scheduler asks
//! [`is_full`] before it starts one, and the page of the machines and the board say the same with the words made here, so that no screen has a
//! rule or a reason of its own.
//!
//! Two things are counted apart: agents at work at once (the workers), and builds and tests at once (the tasks).

use moe_i18n::I18n;
use serde::{Deserialize, Serialize};

use crate::tasks::record::Why;

/// What a new machine is known by to the tasks, from the name the person wrote (card MOE-1415): "Devbox SP" is `devbox-sp`. One that serves as it
/// is stays as it is.
pub fn place_of(name: &str) -> String {
    let each = name.trim().chars().map(|c| match c {
        'a'..='z' | 'A'..='Z' | '0'..='9' | '-' | '_' => c,
        // shortcut: the letters of Portuguese and Spanish; another one is a space, and the name itself is shown as it was written.
        'á' | 'à' | 'â' | 'ã' | 'Á' | 'À' | 'Â' | 'Ã' => 'a',
        'é' | 'ê' | 'É' | 'Ê' => 'e',
        'í' | 'Í' => 'i',
        'ó' | 'ô' | 'õ' | 'Ó' | 'Ô' | 'Õ' => 'o',
        'ú' | 'ü' | 'Ú' | 'Ü' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        _ => ' ',
    });
    let words: String = each.collect();
    let words = words.split_whitespace().collect::<Vec<_>>().join("-");
    if words == name.trim() { words } else { words.to_lowercase() }
}

/// Whether nobody else fits: `running` against `limit`; `None` is no limit. The one comparison every limit of workers goes through.
pub fn is_full(running: i64, limit: Option<i64>) -> bool {
    limit.is_some_and(|l| running >= l)
}

/// A project on the machine it runs on.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectLoad {
    /// Its folder.
    pub project: String,
    /// Its workers that build now: the ones that count for the machine.
    pub running: u32,
    /// The ones that count for its own limit: these, and the ones that wait for the person.
    pub taken: u32,
    pub limit: u32,
    /// Cards that start by themselves as soon as there is room.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub waiting: u32,
}

#[allow(clippy::trivially_copy_pass_by_ref)] // serde gives a reference
fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// How busy a machine is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Percent of the processor, 100 at most.
    pub cpu: u32,
    /// So busy that no heavy task starts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cpu_full: bool,
    /// Bytes.
    pub memory_free: u64,
    pub memory_total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disk_free: Option<u64>,
}

/// A machine as the rules look at it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Machine<'a> {
    pub running: u32,
    /// 0 is no limit.
    pub limit: u32,
    /// The projects that run on it; `None` when an older Host does not say.
    pub projects: Option<&'a [ProjectLoad]>,
    pub cpu_full: bool,
}

/// What a machine says of itself, the main thing first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    /// No project is on it.
    Unused,
    /// Some are, and nothing builds.
    Idle { limit: u32 },
    Full { running: u32, limit: u32 },
    CpuFull,
    /// It has room, and who waits is stopped by the limit of this project.
    ProjectFull(Hold),
    Room { running: u32, limit: u32 },
}

/// The limit a worker waits for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Hold {
    Project { project: String, taken: u32, limit: u32 },
    Machine { running: u32, limit: u32 },
}

/// What a change of a limit does at once.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Effect {
    Starts(u32),
    /// Nothing: no project is on the machine.
    Unused,
    /// Nothing: another limit still holds.
    Held(Hold),
    /// Nobody new starts, and nobody stops: there are this many already.
    Over { running: u32, limit: u32 },
    /// Nothing: nobody waits.
    NobodyWaits,
}

fn some(limit: u32) -> Option<i64> {
    (limit > 0).then_some(i64::from(limit))
}

impl ProjectLoad {
    pub fn is_full(&self) -> bool {
        is_full(self.taken.into(), some(self.limit))
    }

    fn hold(&self) -> Hold {
        Hold::Project { project: self.project.clone(), taken: self.taken, limit: self.limit }
    }

    /// How many of its waiting cards its own limit lets start.
    fn could(&self) -> u32 {
        if self.limit == 0 { self.waiting } else { self.waiting.min(self.limit.saturating_sub(self.taken)) }
    }

    /// Something of it is going on, or wants to.
    pub fn is_active(&self) -> bool {
        self.taken > 0 || self.waiting > 0
    }
}

impl Machine<'_> {
    pub fn is_full(&self) -> bool {
        is_full(self.running.into(), some(self.limit))
    }

    fn all(&self) -> &[ProjectLoad] {
        self.projects.unwrap_or_default()
    }

    fn is_unused(&self) -> bool {
        self.projects.is_some_and(<[_]>::is_empty) && self.running == 0
    }

    /// What stops a card of this project from starting. Its own limit is looked at first, as the scheduler does.
    pub fn hold(&self, project: &str) -> Option<Hold> {
        let own = self.all().iter().find(|p| p.project == project && p.is_full());
        own.map(ProjectLoad::hold).or_else(|| self.own_hold())
    }

    fn own_hold(&self) -> Option<Hold> {
        self.is_full().then_some(Hold::Machine { running: self.running, limit: self.limit })
    }

    /// How many start with these limits.
    fn starts(&self) -> u32 {
        let could = self.all().iter().map(ProjectLoad::could).sum::<u32>();
        if self.limit == 0 { could } else { could.min(self.limit.saturating_sub(self.running)) }
    }

    /// The project whose own limit holds who waits; with nobody waiting, one that is at its limit.
    fn held(&self) -> Option<&ProjectLoad> {
        let full = || self.all().iter().filter(|p| p.is_full());
        full().find(|p| p.waiting > 0).or_else(|| full().next().filter(|_| self.waiting() == 0))
    }

    /// Cards that wait for room here.
    pub fn waiting(&self) -> u32 {
        self.all().iter().map(|p| p.waiting).sum()
    }

    /// The state of the machine: one thing, and the processor besides it when it is at its most.
    pub fn states(&self) -> Vec<State> {
        let (running, limit) = (self.running, self.limit);
        let held = self.held().filter(|p| p.waiting > 0 && self.starts() == 0);
        let main = if self.is_unused() {
            State::Unused
        } else if self.is_full() {
            State::Full { running, limit }
        } else if self.cpu_full {
            State::CpuFull
        } else if let Some(p) = held {
            State::ProjectFull(p.hold())
        } else if running == 0 {
            State::Idle { limit }
        } else {
            State::Room { running, limit }
        };
        let cpu = (self.cpu_full && main != State::CpuFull).then_some(State::CpuFull);
        std::iter::once(main).chain(cpu).collect()
    }

    /// Whether the person could do something about it: only then it is drawn as a warning.
    pub fn asks(&self) -> bool {
        (self.cpu_full && !self.is_unused()) || self.waiting() > self.starts()
    }

    /// What this limit of the machine would do.
    pub fn with_limit(&self, limit: u32) -> Effect {
        if self.is_unused() {
            return Effect::Unused;
        }
        let then = Self { limit, ..*self };
        self.turned(&then, || Effect::Over { running: self.running, limit }, then.is_full())
    }

    /// What this limit of one of its projects would do.
    pub fn with_project_limit(&self, project: &str, limit: u32) -> Effect {
        let mut all = self.all().to_vec();
        let Some(p) = all.iter_mut().find(|p| p.project == project) else { return Effect::NobodyWaits };
        p.limit = limit;
        let (running, full, waits) = (p.taken, p.is_full(), p.waiting > 0);
        let then = Machine { projects: Some(&all), running: self.running, limit: self.limit, cpu_full: self.cpu_full };
        match self.own_hold() {
            Some(hold) if !full && waits => Effect::Held(hold),
            _ if !full && !waits => Effect::NobodyWaits,
            _ => self.turned(&then, || Effect::Over { running, limit }, full),
        }
    }

    fn turned(&self, then: &Machine, over: impl Fn() -> Effect, full: bool) -> Effect {
        let more = then.starts().saturating_sub(self.starts());
        if more > 0 {
            Effect::Starts(more)
        } else if full {
            over()
        } else if let Some(p) = then.held() {
            Effect::Held(p.hold())
        } else {
            Effect::NobodyWaits
        }
    }
}

/// What the page of the machines and the board call things by.
pub struct Names<'a> {
    pub i18n: &'a I18n,
    /// The machine, as the person knows it.
    pub machine: &'a str,
    /// What the project in this folder is called.
    pub project: &'a dyn Fn(&str) -> String,
}

impl Names<'_> {
    fn say(&self, id: &str, args: &[(&str, u32)], project: Option<&str>) -> String {
        let mut all = vec![("machine", self.machine.into())];
        all.extend(args.iter().map(|(k, n)| (*k, (*n).into())));
        all.extend(project.map(|p| ("project", (self.project)(p).into())));
        self.i18n.ta(id, &all)
    }

    pub fn state(&self, is: &State) -> String {
        match is {
            State::Unused => self.say("machine-state-unused", &[], None),
            State::Idle { limit } => self.say("machine-state-idle", &[("limit", *limit)], None),
            State::Full { running, limit } => self.say("machine-state-full", &[("n", *running), ("limit", *limit)], None),
            State::CpuFull => self.say("machine-state-cpu", &[], None),
            State::ProjectFull(hold) => self.i18n.ta("machine-state-project", &[("why", self.hold(hold).into())]),
            State::Room { running, limit } => self.say("machine-state-room", &[("n", *running), ("limit", *limit), ("left", limit.saturating_sub(*running))], None),
        }
    }

    /// Which limit holds, and its two numbers.
    pub fn hold(&self, is: &Hold) -> String {
        match is {
            Hold::Project { project, taken, limit } => self.say("machine-hold-project", &[("n", *taken), ("limit", *limit)], Some(project)),
            Hold::Machine { running, limit } => self.say("machine-hold-machine", &[("n", *running), ("limit", *limit)], None),
        }
    }

    pub fn effect(&self, is: &Effect) -> String {
        let why = match is {
            Effect::Starts(n) => return self.say("machine-effect-starts", &[("n", *n)], None),
            Effect::Over { running, limit } => return self.say("machine-effect-over", &[("n", *running), ("limit", *limit)], None),
            Effect::Unused => self.say("machine-effect-unused", &[], None),
            Effect::Held(hold) => self.hold(hold),
            Effect::NobodyWaits => self.say("machine-effect-nobody", &[], None),
        };
        self.i18n.ta("machine-effect-none", &[("why", why.into())])
    }
}

/// What a task that waits is waiting for, as the protocol names it. One this list does not know is only said to wait.
pub fn task_wait(why: Option<&Why>) -> &'static str {
    match why {
        None | Some(Why::Behind { .. } | Why::Full { .. } | Why::Jobserver) => "tasks",
        Some(Why::GateSlot { .. } | Why::DiskSerial) => "checks",
        Some(Why::Cpu { .. }) => "processor",
        Some(Why::Ram { .. }) => "memory",
        Some(Why::Disk { .. }) => "disk",
        Some(Why::SameCard { .. }) => "card",
        Some(Why::Approval) => "approval",
    }
}

/// `4 running, 13 in line`, and what the ones in line wait for, by the names of [`task_wait`], when it is one thing.
pub fn tasks_line(i: &I18n, running: u32, waits: &[&str]) -> (String, Option<String>) {
    let n = u32::try_from(waits.len()).unwrap_or(u32::MAX);
    let line = i.ta("machine-tasks-line", &[("n", running.into()), ("waiting", n.into())]);
    let one = waits.first().filter(|w| waits.iter().all(|x| x == *w));
    (line, one.and_then(|w| wait_words(i, w)))
}

/// What another limit of builds and tests does at once, with this many waiting for it. Who waits for a limit found it full, so `now` run.
pub fn tasks_effect(i: &I18n, waiting: u32, now: u32, limit: u32) -> String {
    let more = waiting.min(limit.saturating_sub(now));
    if more > 0 {
        i.ta("machine-tasks-starts", &[("n", more.into())])
    } else if limit < now {
        i.t("machine-tasks-fewer")
    } else {
        i.ta("machine-effect-none", &[("why", i.t("machine-tasks-nobody").into())])
    }
}

/// What a task in line waits for; `None` for a reason from a newer Host.
pub fn wait_words(i: &I18n, wait: &str) -> Option<String> {
    let known = ["tasks", "checks", "processor", "memory", "disk", "card", "approval"].contains(&wait);
    known.then(|| i.t(&format!("machine-wait-{wait}")))
}

#[cfg(test)]
mod tests {
    use moe_i18n::Lang;

    use super::*;

    #[test]
    fn a_name_becomes_what_the_tasks_know_the_machine_by() {
        let of = [("devbox", "devbox"), ("Vps_1", "Vps_1"), ("  Devbox SP ", "devbox-sp"), ("Máquina do João", "maquina-do-joao"), ("-x", "-x"), ("", "")];
        assert_eq!(of.map(|(name, _)| place_of(name)), of.map(|(_, place)| place.to_string()));
    }

    fn on(project: &str, running: u32, limit: u32, waiting: u32) -> ProjectLoad {
        ProjectLoad { project: project.into(), running, taken: running, limit, waiting }
    }

    fn machine(running: u32, limit: u32, projects: &[ProjectLoad]) -> Machine<'_> {
        Machine { running, limit, projects: Some(projects), cpu_full: false }
    }

    fn words(lang: Lang, say: impl Fn(&Names) -> String) -> String {
        let i18n = I18n::new(lang);
        say(&Names { i18n: &i18n, machine: "este Mac", project: &|p| p.trim_start_matches('/').to_string() })
    }

    fn says(m: &Machine) -> Vec<String> {
        m.states().iter().map(|s| words(Lang::PtBr, |n| n.state(s))).collect()
    }

    fn does(e: &Effect) -> String {
        words(Lang::PtBr, |n| n.effect(e))
    }

    #[test]
    fn the_day_the_limit_went_up_and_nothing_changed() {
        // This computer: 0 of 4, and every project on the other one, with 7 of 6 and the processor at its most.
        let here = machine(0, 4, &[]);
        assert_eq!(says(&here), ["Livre: nenhum projeto usa este Mac."]);
        assert!(!here.asks());
        assert_eq!(does(&here.with_limit(8)), "Não muda nada agora: nenhum projeto usa este Mac.");
        let all = [on("/Vitrine", 4, 4, 2), on("/Loja", 3, 5, 3)];
        let there = Machine {
            cpu_full: true,
            ..machine(7, 6, &all)
        };
        assert_eq!(
            says(&there),
            [
                "Cheia: 7 agentes, o limite é 6. Nenhum novo começa.",
                "Processador no máximo: mais agentes só aumentam a fila."
            ]
        );
        assert!(there.asks());
        assert_eq!(does(&there.with_limit(8)), "Começa mais 1 agente.");
        assert_eq!(does(&there.with_limit(20)), "Começam mais 2 agentes.");
        assert_eq!(
            does(&there.with_limit(0)),
            "Começam mais 2 agentes.",
            "0 is no limit"
        );
    }

    #[test]
    fn a_card_waits_for_its_project_first_and_then_for_the_machine() {
        let all = [on("/a", 2, 2, 1), on("/b", 1, 3, 1)];
        let full = machine(3, 3, &all);
        assert_eq!(full.hold("/a"), Some(Hold::Project { project: "/a".into(), taken: 2, limit: 2 }));
        assert_eq!(full.hold("/b"), Some(Hold::Machine { running: 3, limit: 3 }));
        assert_eq!(machine(3, 0, &all).hold("/b"), None, "no limit");
        let said = |hold: Option<Hold>| words(Lang::PtBr, |n| n.hold(hold.as_ref().unwrap()));
        assert_eq!(said(full.hold("/a")), "o a está no limite dele, 2 de 2");
        assert_eq!(said(full.hold("/b")), "este Mac está no limite, 3 de 3");
        // A worker that waits for the person keeps its place in the project, not in the machine.
        let parked = [ProjectLoad { taken: 2, ..on("/a", 0, 2, 1) }];
        let idle = machine(0, 4, &parked);
        assert!(matches!(idle.hold("/a"), Some(Hold::Project { .. })));
        assert_eq!(says(&idle), ["Tem vaga, mas o a está no limite dele, 2 de 2."]);
    }

    #[test]
    fn a_limit_says_what_it_does_before_it_is_saved() {
        let shop = [on("/Vitrine", 4, 4, 2)];
        let m = machine(4, 4, &shop);
        assert_eq!(
            does(&m.with_limit(8)),
            "Não muda nada agora: o Vitrine está no limite dele, 4 de 4."
        );
        assert_eq!(
            does(&m.with_limit(2)),
            "Nenhum novo começa: já são 4 agentes, e o limite fica em 2. Os que rodam continuam."
        );
        assert_eq!(
            does(&m.with_project_limit("/Vitrine", 6)),
            "Não muda nada agora: este Mac está no limite, 4 de 4."
        );
        let roomy = machine(4, 8, &shop);
        assert_eq!(
            does(&roomy.with_project_limit("/Vitrine", 5)),
            "Começa mais 1 agente."
        );
        assert!(matches!(
            roomy.with_project_limit("/Vitrine", 3),
            Effect::Over {
                running: 4,
                limit: 3
            }
        ));
        let quiet = [on("/a", 1, 3, 0)];
        assert_eq!(
            does(&machine(1, 4, &quiet).with_limit(6)),
            "Não muda nada agora: nenhuma issue espera vaga."
        );
        assert_eq!(
            machine(1, 4, &quiet).with_project_limit("/a", 5),
            Effect::NobodyWaits
        );
        // The one that waits is held by its project, whatever another one does.
        let two = [on("/a", 2, 2, 1), on("/b", 1, 3, 0)];
        assert!(matches!(machine(3, 4, &two).with_limit(9), Effect::Held(Hold::Project { .. })));
    }

    #[test]
    fn a_machine_with_room_says_how_much_and_warns_of_nothing() {
        let quiet = [on("/a", 2, 3, 0)];
        assert_eq!(
            says(&machine(2, 4, &quiet)),
            ["Com vaga: 2 agentes, o limite é 4."]
        );
        assert_eq!(
            says(&machine(2, 0, &quiet)),
            ["Com vaga: 2 agentes, sem limite."]
        );
        assert_eq!(
            says(&machine(0, 4, &[on("/a", 0, 3, 0)])),
            ["Livre: nenhum agente agora, o limite é 4."]
        );
        assert_eq!(
            says(&Machine {
                cpu_full: true,
                ..machine(2, 4, &quiet)
            }),
            ["Processador no máximo: mais agentes só aumentam a fila."]
        );
        assert!(!machine(2, 4, &quiet).asks());
        assert!(!machine(4, 4, &[on("/a", 4, 4, 0)]).asks(), "full, and nobody waits");
        // An older Host does not say which projects there are: nothing is made up of it.
        let old = Machine {
            projects: None,
            ..machine(0, 4, &[])
        };
        assert_eq!(says(&old), ["Livre: nenhum agente agora, o limite é 4."]);
    }

    #[test]
    fn tasks_in_line_say_what_they_wait_for() {
        let i = I18n::new(Lang::PtBr);
        let why = "Esperam o limite de compilações e testes.";
        assert_eq!(tasks_line(&i, 4, &["tasks"; 13]), ("4 rodando, 13 na fila".into(), Some(why.into())));
        assert_eq!(tasks_line(&i, 1, &["tasks", "disk"]), ("1 rodando, 2 na fila".into(), None));
        assert_eq!(tasks_line(&i, 1, &["from tomorrow"]), ("1 rodando, 1 na fila".into(), None));
        assert_eq!(tasks_line(&i, 0, &[]), ("Nada rodando".into(), None));
        assert_eq!(tasks_effect(&i, 13, 4, 6), "Começam mais 2 agora.");
        assert_eq!(tasks_effect(&i, 1, 4, 6), "Começa mais 1 agora.");
        assert_eq!(tasks_effect(&i, 13, 4, 2), "O que roda continua; o limite vale para as próximas.");
        assert_eq!(tasks_effect(&i, 0, 4, 6), "Não muda nada agora: nada espera por este limite.");
        let full = Why::Full { queue: "test".into(), held: 1, cap: 1 };
        let cpu = Why::Cpu { load: 30.0, max: 15.0 };
        let disk = Why::Disk { free: 1, need: 2 };
        let gate = Why::GateSlot { running: 1, cap: 1 };
        assert_eq!([Some(&full), Some(&cpu), Some(&disk), Some(&gate), None].map(task_wait), ["tasks", "processor", "disk", "checks", "tasks"]);
    }

    /// A message that is missing is shown by its name.
    #[test]
    fn every_reason_has_words_in_both_languages() {
        let hold = Hold::Machine { running: 1, limit: 1 };
        for lang in [Lang::PtBr, Lang::En] {
            let states = [State::Unused, State::Idle { limit: 0 }, State::Full { running: 1, limit: 1 }, State::CpuFull, State::ProjectFull(hold.clone()), State::Room { running: 1, limit: 0 }];
            let effects = [Effect::Starts(1), Effect::Unused, Effect::Held(hold.clone()), Effect::Over { running: 2, limit: 1 }, Effect::NobodyWaits];
            let all = states.iter().map(|s| words(lang, |n| n.state(s))).chain(effects.iter().map(|e| words(lang, |n| n.effect(e))));
            let i = I18n::new(lang);
            let waits = ["tasks", "checks", "processor", "memory", "disk", "card", "approval"].map(|w| wait_words(&i, w).unwrap());
            for said in all.chain(waits) {
                assert!(!said.contains("machine-") && !said.is_empty(), "{said}");
            }
        }
    }
}
