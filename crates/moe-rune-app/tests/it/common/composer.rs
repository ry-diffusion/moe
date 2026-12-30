//! What the box of a conversation asks of the Host, once each, over the real one (part of `actions.rs`).

use moe_core::group_chat::{Quote, participant_id};
use moe_core::{Item, Permission};
use moe_host::host::Host;
use moe_i18n::Lang;
use moe_proto::{Command, QueuedAction, Reason, Remember};
use moe_rune::app::State;
use moe_rune::ask::Reply;
use moe_rune::bare::Bare;
use moe_rune::fixture::{asks_a_form, wants_to_run};
use moe_rune::model::Event;

use super::{HashSet, Moe, Person, folder};
use crate::common;

#[test]
fn what_is_written_and_answered_is_taken_by_the_real_host() {
    common::alone(
        "actions::composer::what_is_written_and_answered_is_taken_by_the_real_host",
        scenario,
    );
}

fn scenario() {
    let moe = Moe::new(&[&folder("um", false)]);
    let mut p = Person {
        w: Bare::new(State::new(Lang::PtBr, vec![moe.connection()])),
        did: HashSet::new(),
    };
    p.until("the list", |w| w.model.listed().len() == 2);
    let one = moe.sessions()[0].0.clone();
    // At work, so that nothing here starts an agent: a message waits.
    let key = one.clone();
    let change = |act: fn(&mut moe_host::session::Session)| {
        let key = key.clone();
        let work = move |h: &mut Host| act(h.sessions.iter_mut().find(|s| s.key == key).unwrap());
        moe.actor.handle().test_call("change", work).unwrap();
        moe.actor.handle().wake();
        moe.host(|h| {
            h.sessions
                .iter()
                .map(|s| (s.key.clone(), s.queued.len()))
                .collect::<Vec<_>>()
        })
    };
    change(|s| {
        s.running = true;
        s.transcript_loaded = true;
        s.t.items = vec![wants_to_run(), asks_a_form(), wants_to_run()].into();
    });
    p.w.send(Event::Open(one.clone()));
    p.until("the conversation at work", |w| {
        w.model.running() && w.model.asks().is_some()
    });
    let waits = || {
        let all = change(|_| ());
        all.iter().find(|s| s.0 == one).unwrap().1
    };

    // Answers, the oldest first.
    p.w.send(Event::Reply(Reply::Option(0)));
    p.taken("a permission");
    p.until("the form", |w| {
        w.model.asks().is_some_and(|(at, _)| at == 1)
    });
    p.w.send(Event::Reply(Reply::Pick(1)));
    p.w.send(Event::Reply(Reply::Next));
    p.w.send(Event::Reply(Reply::Skip));
    p.taken("a form");
    p.until("the last", |w| {
        w.model.asks().is_some_and(|(at, _)| at == 2)
    });
    p.w.send(Event::Reply(Reply::Remember(Remember::Never)));
    p.taken("a rule");
    p.until("nothing asked", |w| w.model.asks().is_none());
    let answers = {
        let (_, c) = p.w.model.conversation().unwrap();
        let all = c.load.shown().unwrap().items.iter();
        all.filter_map(|i| match i {
            Item::Permission(Permission { answer, .. }) => answer.clone(),
            _ => None,
        })
        .collect::<Vec<_>>()
    };
    assert_eq!(answers.len(), 3, "{answers:?}");
    assert_eq!(answers[0], "Permitir uma vez");
    // The Host tells them by the name of the question.
    assert!(answers[1].ends_with(" · Verde"), "{answers:?}");

    // A message waits, comes back to be changed, and the stop takes it back too.
    p.w.write("olá, à ação");
    p.w.send(Event::Submit(true));
    p.taken("a message");
    assert_eq!(waits(), 1);
    let queued = |w: &Bare| w.model.queue.shown().and_then(|q| q.first()).map(|m| m.id);
    p.until("the queue", |w| queued(w).is_some());
    p.w.send(Event::Write(Command::ActOnQueued {
        session_id: one.clone(),
        message: queued(&p.w).unwrap(),
        action: QueuedAction::Edit,
    }));
    p.taken("a message taken back");
    let written = |w: &Bare| w.model.draft().map(|d| d.text.text.clone());
    assert_eq!(written(&p.w).as_deref(), Some("olá, à ação"));
    assert_eq!(waits(), 0);
    p.w.send(Event::Submit(true));
    p.taken("the message again");
    p.until("the queue again", |w| queued(w).is_some());
    p.w.send(Event::Halt);
    p.taken("the stop, with a message that waits");
    assert_eq!(written(&p.w).as_deref(), Some("olá, à ação"));
    p.until("no queue", |w| queued(w).is_none());
    p.w.send(Event::Halt);
    p.taken("the stop");

    // A picture and a file from the disk: the Host takes both, and gives them back whole, to be sent again.
    let at = moe.host(|h| h.sessions[0].cwd.clone());
    let png = moe_core::Img::unavailable().bytes;
    std::fs::write(at.join("foto.png"), &png).unwrap();
    std::fs::write(at.join("nota.txt"), "olá").unwrap();
    p.w.model
        .draft_mut()
        .unwrap()
        .text
        .replace_text("com anexos");
    p.w.act("attach");
    let picked = ["foto.png", "nota.txt"].map(|n| at.join(n)).into();
    p.w.runtime()
        .resolve_file_dialog_files(Some(picked))
        .unwrap();
    let pieces = |w: &Bare| {
        let d = w.model.draft().unwrap();
        (d.images.len(), d.files.len(), d.reading.len())
    };
    p.until("the attachments", |w| pieces(w) == (1, 1, 0));
    for _ in 0..2 {
        p.w.send(Event::Submit(true));
        p.taken("a message with attachments");
        assert_eq!((waits(), pieces(&p.w)), (1, (0, 0, 0)));
        p.until("it in the queue", |w| queued(w).is_some());
        p.w.send(Event::Halt);
        p.taken("it taken back");
        assert_eq!(pieces(&p.w), (1, 1, 0));
        // Only the Host has the picture now: it is read from there.
        let sha256 = p.w.model.draft().unwrap().images[0].sha256.clone();
        p.until("the picture", |w| w.model.boxes.has(&sha256));
        p.until("no queue", |w| queued(w).is_none());
    }
    let draft = p.w.model.draft_mut().unwrap();
    (draft.images, draft.files) = (vec![], vec![]);

    // "@" finds a file, `/map` the symbols, and `/remember` writes a rule.
    std::fs::write(at.join("lanterna.rs"), "pub fn acende() {}\n").unwrap();
    p.w.write("veja @lant");
    p.until("a file", |w| {
        w.model.offered().is_some_and(|o| !o.rows.is_empty())
    });
    p.w.model.pick(0);
    assert_eq!(written(&p.w).as_deref(), Some("veja @lanterna.rs "));
    p.w.write("/map");
    p.w.send(Event::Submit(false));
    let map = |w: &Bare| {
        let map = w.model.boxes.map().and_then(|f| f.load.shown());
        map.is_some_and(|m| m.contains("acende"))
    };
    p.until("the symbols", map);
    p.w.write("/remember Use abas");
    p.w.send(Event::Submit(false));
    p.taken("a rule");
    let memory = std::fs::read_to_string(at.join(".moe/memory.md")).unwrap();
    assert!(memory.contains("Use abas"));
    p.w.write("/remember use abas");
    p.w.send(Event::Submit(false));
    assert_eq!(p.refused("the same rule"), Some(Reason::RuleExists));
    assert_eq!(written(&p.w).as_deref(), Some("/remember use abas"));

    // What runs it, and where.
    p.until("what it offers", |w| w.model.about.is_some());
    let about = p.w.model.about.clone().unwrap();
    let engine = about.engines.iter().find(|e| e.agent == about.agent);
    let model = engine.and_then(|e| e.models.last()).map(|m| m.id.clone());
    let session_id = one.clone();
    let mode = "plan".to_string();
    p.w.send(Event::Write(Command::SetPermMode { session_id, mode }));
    p.w.send(Event::Write(Command::SetSessionModel {
        session_id: one.clone(),
        agent: None,
        model: model.clone(),
        effort: None,
        script: None,
        stop: false,
    }));
    p.taken("a mode and a model");
    let key = one.clone();
    let set = moe.host(move |h| {
        let s = h.sessions.iter().find(|s| s.key == key).unwrap();
        (s.perm_mode.clone(), s.model.clone())
    });
    assert_eq!(set, ("plan".into(), model));
    let project = moe.host(|h| h.projects[0].display().to_string());
    let place = |machine: Option<&str>| {
        Event::Write(Command::SetTaskPlace {
            project: project.clone(),
            machine: machine.map(Into::into),
        })
    };
    p.w.send(place(None));
    p.taken("where the tasks run");
    p.w.send(place(Some("nenhuma")));
    assert_eq!(p.refused("no machine"), Some(Reason::MachineNotFound));
    let session_id = one.clone();
    p.w.send(Event::Write(Command::WakeSession { session_id }));
    assert_eq!(p.refused("awake"), Some(Reason::NotAsleep));
    let to = |agent: String| {
        Event::Write(Command::MigrateSession {
            session_id: one.clone(),
            agent,
            account: None,
            model: None,
        })
    };
    p.w.send(to(about.agent.clone()));
    assert_eq!(p.refused("the same engine"), Some(Reason::NothingToChange));

    // Last, for nothing of the conversation stays.
    p.w.write("/clear");
    p.w.send(Event::Submit(false));
    p.taken("the end of the conversation");
    p.until("an empty conversation", |w| {
        let c = w.model.conversation().and_then(|(_, f)| f.load.shown());
        c.is_some_and(|c| c.end() == 0)
    });
}

#[test]
fn a_message_of_a_group_chat_goes_to_who_it_calls_or_answers() {
    common::alone(
        "actions::composer::a_message_of_a_group_chat_goes_to_who_it_calls_or_answers",
        group,
    );
}

fn group() {
    let project = folder("um", false);
    let moe = Moe::new(&[&project]);
    let mut p = Person {
        w: Bare::new(State::new(Lang::PtBr, vec![moe.connection()])),
        did: HashSet::new(),
    };
    p.until("the list", |w| w.model.listed().len() == 2);
    let chat = moe.sessions()[0].0.clone();
    let key = chat.clone();
    let name = moe.host(|h| h.project_name(&h.projects[0]));
    let said = Item::BotReply {
        bot: participant_id(&project),
        name: name.clone(),
        avatar: None,
        text: "Fui eu".into(),
        at: 1,
        tools: 0,
        post: None,
    };
    let work = move |h: &mut Host| {
        // An agent that ends at once: who is asked is what is looked at.
        h.agent_command = Some(moe_host::host::AgentCommand {
            bin: "/bin/sh".into(),
            args: vec!["-c".into(), "exit 0".into()],
        });
        let s = h.sessions.iter_mut().find(|s| s.key == key).unwrap();
        s.cwd = moe_host::settings::data_dir().join("chats");
        s.role = "chat".into();
        s.transcript_loaded = true;
        s.t.items = vec![said].into();
    };
    moe.actor.handle().test_call("a chat", work).unwrap();
    moe.actor.handle().wake();
    p.w.send(Event::Open(chat.clone()));
    p.until("the chat", |w| {
        let c = w.model.conversation().and_then(|(_, f)| f.load.shown());
        c.is_some_and(|c| c.end() == 1)
    });
    // The messages of the person, the orchestrators and the helpers.
    let seen = || {
        let key = chat.clone();
        moe.host(move |h| {
            let s = h.sessions.iter().find(|s| s.key == key).unwrap();
            let said = s.t.items.iter().filter_map(|i| match i {
                Item::User { text, .. } => Some(text.clone()),
                _ => None,
            });
            let orchestrators = h.sessions.iter().filter(|s| s.role == "coordinator");
            (
                said.collect::<Vec<_>>(),
                orchestrators.count(),
                h.bot_helpers.len(),
            )
        })
    };
    p.w.model.draft_mut().unwrap().quote = Some(Quote {
        name: name.clone(),
        snippet: "Fui eu".into(),
    });
    p.w.write("pode manter");
    p.w.send(Event::Submit(false));
    p.taken("an answer to the project");
    let answer = format!("> ↪ {name}: Fui eu\npode manter");
    assert_eq!(seen(), (vec![answer], 1, 0));
    p.w.write("@Ninguém oi");
    p.w.send(Event::Submit(false));
    p.taken("a call to nobody");
    let (said, orchestrators, helpers) = seen();
    assert_eq!((said.len(), orchestrators, helpers), (2, 1, 0));
    p.w.write("oi");
    p.w.send(Event::Submit(false));
    p.taken("a message to the Fujoshi");
    let (said, orchestrators, helpers) = seen();
    assert_eq!((said.len(), orchestrators, helpers), (3, 1, 1));
}

#[test]
fn a_message_is_seen_once_from_enter_on() {
    common::alone(
        "actions::composer::a_message_is_seen_once_from_enter_on",
        once,
    );
}

/// How many times these words of the person are on the screen: on their way, in the queue and in the conversation.
fn times(w: &Bare, words: &str) -> usize {
    let (key, read) = w.model.conversation().unwrap();
    let said = read.shown().map_or(&[][..], |c| &c.items).iter();
    let said = said.filter(|i| matches!(i, moe_proto::Item::User { text, .. } if text == words));
    let queued = w.model.queue.shown().map_or(&[][..], Vec::as_slice);
    let on_its_way = w.model.leaving(key).filter(|(_, said, ..)| *said == words);
    said.count() + queued.iter().filter(|m| m.text == words).count() + on_its_way.count()
}

fn once() {
    let moe = Moe::new(&[&folder("um", false)]);
    let mut p = Person {
        w: Bare::new(State::new(Lang::PtBr, vec![moe.connection()])),
        did: HashSet::new(),
    };
    p.until("the list", |w| w.model.listed().len() == 2);
    let one = moe.sessions()[0].0.clone();
    for (running, words) in [(false, "parado"), (true, "ocupado")] {
        let key = one.clone();
        let work = move |h: &mut Host| {
            h.agent_command = Some(moe_host::host::AgentCommand {
                bin: "/bin/sh".into(),
                args: vec!["-c".into(), "sleep 3".into()],
            });
            let s = h.sessions.iter_mut().find(|s| s.key == key).unwrap();
            (s.running, s.transcript_loaded) = (running, true);
        };
        moe.actor.handle().test_call("a chat", work).unwrap();
        moe.actor.handle().wake();
        p.w.send(Event::Open(one.clone()));
        p.until("the conversation", |w| {
            let read = w.model.conversation().and_then(|(_, f)| f.shown());
            read.is_some() && w.model.running() == running
        });
        p.w.write(words);
        p.w.send(Event::Submit(false));
        let (mut seen, mut quiet) = (vec![times(&p.w, words)], 0);
        while quiet < 100 {
            p.w.runtime().frame(0.001);
            let n = times(&p.w, words);
            if seen.last() != Some(&n) {
                seen.push(n);
            }
            quiet = if p.w.model.pending.is_empty() {
                quiet + 1
            } else {
                0
            };
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(seen, [1], "{words}");
    }
}
