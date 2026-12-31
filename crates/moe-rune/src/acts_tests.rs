//! What can be done in the open conversation, over a made-up Host and a made-up disk: what is asked, about which item, and what is said when it
//! cannot be done. That the real Host takes it is in `moe-rune-app/tests/it/actions.rs`.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use moe_core::say::TranscriptView;
use moe_core::tiles::Pane;
use moe_proto::Command;
use rune::{Key, Mods, Tx};

use super::*;
use crate::bare::Bare;
use crate::fixture::{ITEMS, Scenario, TestHost, window};
use crate::model::PAGE;
use crate::talk::Mark;

type Asked = Arc<Mutex<Vec<Job>>>;

/// The session rests, on this computer or on another one, with a disk that writes down what it is asked for.
fn on(host: &TestHost, here: bool) -> (Bare, Asked) {
    let mut to = host.named("Exemplo");
    if !here {
        to.open_host = None;
    }
    let mut w = Bare::new(window(vec![to]));
    let asked = Asked::default();
    let jobs = asked.clone();
    w.disk.does = Arc::new(move |job| {
        jobs.lock().unwrap().push(job);
        Ok(())
    });
    w.send(Event::Open("s1".into()));
    w.wait(0.1);
    (w, asked)
}

fn local(scenario: Scenario) -> (Bare, TestHost, Asked) {
    let host = TestHost::new(scenario);
    let (w, asked) = on(&host, true);
    (w, host, asked)
}

/// Does the action as the button of this thing does.
fn press(w: &mut Bare, id: &str, thing: Thing) {
    let mut thing = Some(thing);
    w.runtime().update(|s, tx: &mut Tx| {
        if let Some(thing) = thing.take() {
            do_to(s, tx, id, thing);
        }
    });
    w.turn();
}

/// The disk has a thread of its own.
#[track_caller]
fn until(w: &mut Bare, so: impl Fn(&Bare) -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !so(w) {
        assert!(Instant::now() < end, "{:?}", w.model.notices);
        std::thread::yield_now();
        w.wait(0.01);
    }
}

fn why_not(w: &Bare, id: &str) -> Option<String> {
    actions::find(id).unwrap().blocked(w)
}

fn written(w: &Bare) -> &str {
    w.model.draft().map_or("", |d| &d.text.text)
}

const S: &str = "s1";
/// The last message of the person in a long conversation.
const LAST: usize = ITEMS - 5;

#[test]
fn an_action_is_about_the_message_of_its_button_or_else_the_last_one() {
    let (mut w, host, _) = local(Scenario::Ready);
    w.act("message-retry");
    press(&mut w, "message-fork", Thing::Item(LAST - 5));
    let session_id = || S.to_string();
    assert_eq!(
        host.wrote(),
        [
            Command::RetryMessage {
                session_id: session_id(),
                index: LAST
            },
            Command::ForkSessionAt {
                session_id: session_id(),
                index: LAST - 5
            }
        ]
    );
    // The copy is a session of its own, and it is open.
    assert_ne!(w.model.open.as_deref(), Some(S));
}

#[test]
fn an_edited_message_goes_before_what_was_being_written_and_nothing_is_asked() {
    let (mut w, host, _) = local(Scenario::Queue);
    w.write("já escrito");
    press(&mut w, "message-edit", Thing::Item(0));
    assert_eq!(w.surface, None);
    assert_eq!(
        host.wrote(),
        [Command::EditMessage {
            session_id: S.into(),
            index: 0
        }]
    );
    assert_eq!(written(&w), "Oi\n\njá escrito");
}

#[test]
fn going_back_always_asks_and_takes_the_files_only_when_told_to() {
    for files in [false, true] {
        let (mut w, host, _) = local(Scenario::Queue);
        w.act("message-rewind");
        assert_eq!(w.surface, Some(Surface::Rewind(3)));
        assert_eq!(host.wrote(), []);
        w.rewind(files);
        assert_eq!(w.surface, None);
        let back = Command::RewindSession {
            session_id: S.into(),
            index: 3,
            files,
        };
        assert_eq!(host.wrote(), [back]);
        assert_eq!(written(&w), "Arrume a loja");
    }
    // Another conversation is not what the question was about.
    let (mut w, host, _) = local(Scenario::Queue);
    w.act("message-rewind");
    w.wait(0.1);
    assert_eq!(w.model.copy_at(3), crate::model::FilesCopy::Kept);
    w.send(Event::Open("s2".into()));
    assert_eq!((w.surface, host.wrote().len()), (None, 0));
}

#[test]
fn a_refusal_says_why_and_leaves_the_box_as_it_was() {
    let (mut w, _, _) = local(Scenario::Refuses);
    w.write("fica");
    w.act("message-rewind");
    w.rewind(true);
    let why = w.i18n.t("why-no-checkpoint");
    assert_eq!(w.told(&why), 1);
    w.act("message-edit");
    let why = w.i18n.t("why-message-gone");
    assert_eq!(w.told(&why), 1);
    w.act("message-retry");
    let why = w.i18n.t("why-turn-running");
    assert_eq!(w.told(&why), 1);
    assert_eq!(written(&w), "fica");
}

#[test]
fn what_cannot_be_done_says_why() {
    let (mut w, _, _) = local(Scenario::ConversationEmpty);
    for (id, why) in [
        ("message-fork", "act-no-message"),
        ("message-rewind", "act-no-message"),
        ("run-cancel", "act-no-live-run"),
        ("run-output", "act-no-run"),
        ("artifact-open", "act-no-artifact"),
        ("file-save", "act-no-file"),
        ("picture-open", "act-no-picture"),
        ("watch-cancel", "act-no-watch"),
    ] {
        assert_eq!(why_not(&w, id), Some(w.i18n.t(why)), "{id}");
    }
    // The first session is at work.
    let host = TestHost::new(Scenario::Ready);
    (w, _) = on(&host, true);
    w.send(Event::Open("s0".into()));
    w.wait(0.1);
    assert!(why_not(&w, "message-retry").is_some());
    assert_eq!(why_not(&w, "message-edit"), None);
    // The messages of a chat with several participants have none of these.
    let host = TestHost::new(Scenario::Group);
    (w, _) = on(&host, true);
    w.send(Event::Open("s0".into()));
    w.wait(0.1);
    let why = w.i18n.t("act-no-message");
    assert_eq!(why_not(&w, "message-edit"), Some(why));
}

#[test]
fn a_run_is_cancelled_followed_in_the_terminal_and_read_while_it_is_open() {
    let (mut w, host, _) = local(Scenario::Cards);
    // The items: a message, two of the board, a note, and then the runs r1 to r5; r4 and r5 ended.
    let r1 = || Thing::Item(4);
    press(&mut w, "run-cancel", Thing::Item(7));
    assert_eq!(host.wrote(), [], "an ended one is not cancelled");
    press(&mut w, "run-cancel", r1());
    let cancel = Command::CancelTask {
        session_id: S.into(),
        task: "r1".into(),
    };
    assert_eq!(host.wrote(), [cancel]);
    // Its press follows it in the terminal beside the conversation.
    press(&mut w, "run-output", r1());
    let follow = Command::OpenTaskTerminal {
        session_id: S.into(),
        task: "r1".into(),
    };
    assert!(host.wrote().contains(&follow));
    assert!(crate::panel::is_visible(&w, Pane::Terminal));
    let tab = w.model.panes.tab().and_then(|t| t.task.clone());
    assert_eq!(tab.as_deref(), Some("r1"));
    // In the pane of the tasks the end of its log is read while it is open there.
    w.act("panel-tasks");
    w.log("r1");
    let read = |w: &Bare| {
        let (run, log) = w.model.output.as_ref()?;
        Some((run.clone(), log.load.shown()?.truncated))
    };
    assert_eq!(read(&w), Some(("r1".into(), true)));
    w.act("panel-tasks");
    assert!(w.model.output.is_none(), "nobody reads it");
}

#[test]
fn a_pull_request_is_awaited_until_the_person_says_no() {
    let (mut w, host, _) = local(Scenario::Cards);
    assert_eq!(w.model.watches().len(), 1);
    w.act("watch-cancel");
    let cancel = Command::CancelWatch {
        session_id: S.into(),
        watch: "w1".into(),
    };
    assert_eq!(host.wrote(), [cancel]);
    until(&mut w, |w| w.model.watches().is_empty());
}

#[test]
fn an_artifact_opens_in_its_version_and_only_on_this_computer() {
    let host = TestHost::new(Scenario::Things);
    let (mut w, _) = on(&host, true);
    w.act("artifact-open");
    let open = Command::OpenArtifact {
        session_id: S.into(),
        artifact: "painel".into(),
        version: Some(2),
    };
    assert_eq!(host.wrote(), [open]);
    let (w, _) = on(&host, false);
    assert!(why_not(&w, "artifact-open").is_some() && why_not(&w, "file-open").is_some());
    assert_eq!(why_not(&w, "file-save"), None);
}

fn delivered(name: &str) -> Thing {
    let path = format!("/exemplo/proj-a/{name}");
    let name = name.into();
    Thing::Files(vec![File { path, name }])
}

#[test]
fn a_delivered_file_is_opened_and_copied_by_the_disk_of_this_computer() {
    let (mut w, _, asked) = local(Scenario::Things);
    let root = PathBuf::from(&w.model.session(S).unwrap().cwd);
    press(&mut w, "file-open", delivered("nota.pdf"));
    until(&mut w, |_| asked.lock().unwrap().len() == 1);
    press(&mut w, "file-save", delivered("nota.pdf"));
    // Given up: nothing is written, and nothing is said.
    w.picked(None);
    press(&mut w, "file-save", delivered("nota.pdf"));
    w.picked(Some("/exemplo/baixados/minha.pdf"));
    until(&mut w, |w| w.told("Arquivo salvo") == 1);
    w.act("files-save");
    until(&mut w, |_| asked.lock().unwrap().len() == 3);
    let path = |name: &str| format!("/exemplo/proj-a/{name}");
    let down = |name: &str| (path(name), To::Downloads(name.into()));
    let to = To::At("/exemplo/baixados/minha.pdf".into());
    assert_eq!(
        *asked.lock().unwrap(),
        [
            Job::Open {
                root: root.clone(),
                path: path("nota.pdf")
            },
            Job::Copy {
                root: root.clone(),
                files: vec![(path("nota.pdf"), to)]
            },
            Job::Copy {
                root,
                files: ["tela.svg", "sumiu.png", "nota.pdf"].map(down).into()
            },
        ]
    );
}

#[test]
fn a_file_of_another_computer_comes_by_the_connection_first() {
    let host = TestHost::new(Scenario::Things);
    let (mut w, asked) = on(&host, false);
    press(&mut w, "file-save", delivered("nota.pdf"));
    w.picked(Some("/exemplo/nota.pdf"));
    until(&mut w, |w| w.told("Arquivo salvo") == 1);
    let jobs = asked.lock().unwrap().clone();
    let at = To::At("/exemplo/nota.pdf".into());
    assert!(
        matches!(&jobs[..], [Job::Write { bytes, to }] if !bytes.is_empty() && *to == at),
        "{jobs:?}"
    );
    // One that is gone is said to be, and writes nothing.
    press(&mut w, "file-save", delivered("sumiu.png"));
    w.picked(Some("/exemplo/sumiu.png"));
    until(&mut w, |w| w.told("O arquivo não foi salvo") == 1);
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert!(w.saving.is_empty());
}

#[test]
fn what_the_disk_refuses_is_said_with_its_reason() {
    let (mut w, _, _) = local(Scenario::Things);
    w.disk.does = Arc::new(|_| Err("fora da pasta da sessão".into()));
    press(&mut w, "file-open", delivered("nota.pdf"));
    until(&mut w, |w| w.told("fora da pasta da sessão") == 1);
}

#[test]
fn a_picture_is_large_and_the_ones_beside_it_are_a_step_away() {
    let (mut w, _, asked) = local(Scenario::Things);
    let all = gallery(&w);
    let named = |name: &str| all.iter().position(|(_, n)| n.as_deref() == Some(name));
    let at = named("tela.svg").unwrap();
    assert!(at > 0, "the pictures of the message come before");
    press(&mut w, "picture-open", Thing::Picture(all[at].0.clone()));
    assert_eq!(w.surface, Some(Surface::Picture));
    until(&mut w, |w| bytes(w).is_some());
    let turn = |w: &mut Bare, forward| {
        w.runtime().update(|s, tx| turn_picture(s, tx, forward));
        w.turn();
        place(w).unwrap().0
    };
    assert_eq!(turn(&mut w, false), at - 1);
    for _ in 0..at + 2 {
        turn(&mut w, false);
    }
    assert_eq!(place(&w).unwrap().0, 0, "it stops at the first one");
    assert_eq!(turn(&mut w, true), 1.min(place(&w).unwrap().1 - 1));
    // Opened outside and saved: over it, which stays open.
    until(&mut w, |w| bytes(w).is_some());
    w.runtime().update(open_picture);
    w.runtime().update(save_picture);
    w.turn();
    w.picked(Some("/exemplo/imagem.svg"));
    until(&mut w, |_| asked.lock().unwrap().len() == 2);
    assert_eq!(w.surface, Some(Surface::Picture));
    let jobs = asked.lock().unwrap();
    assert!(
        jobs.iter().any(|j| matches!(j, Job::Show { .. })),
        "{jobs:?}"
    );
    assert!(
        jobs.iter().any(|j| matches!(j, Job::Write { .. })),
        "{jobs:?}"
    );
}

#[test]
fn the_search_goes_from_one_message_to_the_next_and_around() {
    let (mut w, _, _) = local(Scenario::Ready);
    w.act("conversation-find");
    w.find_here("PEDIDO 499");
    let place = |w: &Bare| {
        let f = w.model.found.as_ref().unwrap();
        (f.place, f.all().to_vec())
    };
    assert_eq!(place(&w), (0, vec![ITEMS - 10, ITEMS - 5]));
    w.in_find(Key::Enter, Mods::default());
    assert_eq!(place(&w).0, 1);
    w.in_find(Key::Enter, Mods::default());
    assert_eq!(place(&w).0, 0);
    let shift = Mods {
        shift: true,
        ..Mods::default()
    };
    w.in_find(Key::Enter, shift);
    assert_eq!(place(&w).0, 1);
    w.find_here("nada disso");
    assert_eq!(place(&w), (0, vec![]));
    w.in_find(Key::Escape, Mods::default());
    assert!(w.finding.is_none() && w.model.found.is_none());
    // It belongs to its conversation.
    w.act("conversation-find");
    w.send(Event::Open("s2".into()));
    assert!(w.finding.is_none());
}

#[test]
fn a_message_found_above_what_is_here_brings_the_pages_down_to_it() {
    let (mut w, _, _) = local(Scenario::Ready);
    // As the Host sends it, not all at once.
    w.model.page = PAGE;
    w.send(Event::Open("s3".into()));
    w.wait(0.1);
    let first = |w: &Bare| open(w).unwrap().base;
    let far = ITEMS - 3 * PAGE;
    assert!(first(&w) > far);
    w.act("conversation-find");
    w.find_here(&format!("pedido {far}:"));
    until(&mut w, |w| first(w) <= far);
    let there = first(&w);
    for _ in 0..20 {
        w.wait(0.1);
    }
    assert_eq!(first(&w), there, "and no more than those");
}

#[test]
fn a_search_that_fails_says_so() {
    let (mut w, _, _) = local(Scenario::SearchFails);
    w.act("conversation-find");
    w.find_here("pedido");
    let found = w.model.found.as_ref().unwrap();
    assert!(found.hits.load.error().is_some());
}

#[test]
fn the_plan_has_the_chapters_and_goes_to_them() {
    let (mut w, _, _) = local(Scenario::Things);
    w.act("conversation-plan");
    assert_eq!(w.surface, Some(Surface::Plan));
    assert_eq!(chapters(&w), [(0, "Primeira parte")]);
    w.runtime().update(|s, tx| go_to(s, tx, 0));
    assert_eq!(w.surface, None);
}

#[test]
fn the_level_of_detail_opens_thoughts_and_then_steps() {
    let (mut w, _, _) = local(Scenario::Things);
    let thought = |w: &Bare| {
        let c = open(w).unwrap();
        let at = c
            .items
            .iter()
            .position(|i| matches!(i, Item::Thought { .. }));
        let at = at.unwrap();
        w.model.is_open(Mark::Item(at), c.items.get(at))
    };
    let steps = |w: &Bare| w.model.is_open(Mark::Group(0), None);
    for (id, view, open) in [
        ("detail-thinking", TranscriptView::Thinking, (true, false)),
        ("detail-verbose", TranscriptView::Verbose, (true, true)),
        ("detail-scripts", TranscriptView::Scripts, (false, false)),
        ("detail-normal", TranscriptView::Normal, (false, false)),
    ] {
        w.act(id);
        assert_eq!(w.model.view, view);
        assert_eq!((thought(&w), steps(&w)), open, "{id}");
    }
}

/// What Rune keeps on the graphics card when nobody sets a limit (`DEFAULT_MAX_RESIDENT_BYTES` in its `upload/worker.rs`). Over it, each
/// picture that is drawn takes the place of another one on screen, which is then an empty frame.
const CARD: usize = 96 * 1024 * 1024;

fn drawing_of(w: usize, h: usize) -> Img {
    crate::talk::drawing(&format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{w}' height='{h}'><rect width='{w}' height='{h}' fill='#369'/></svg>"
    ))
}

/// A PNG of one bit per pixel, not compressed.
fn png_of(w: u32, h: u32, ink: u8) -> Img {
    let row = w.div_ceil(8) as usize;
    let mut raw = Vec::new();
    for _ in 0..h {
        raw.push(0);
        raw.resize(raw.len() + row, ink);
    }
    let mut packed = vec![0x78, 0x01];
    let mut parts = raw.chunks(0xffff).peekable();
    while let Some(part) = parts.next() {
        let len = part.len() as u16;
        packed.push(u8::from(parts.peek().is_none()));
        packed.extend(len.to_le_bytes());
        packed.extend((!len).to_le_bytes());
        packed.extend(part);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), x| {
        let a = (a + u32::from(*x)) % 65521;
        (a, (b + a) % 65521)
    });
    packed.extend(((b << 16) | a).to_be_bytes());
    let mut head = [w.to_be_bytes(), h.to_be_bytes()].concat();
    head.extend([1, 0, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    for (kind, data) in [(b"IHDR", head), (b"IDAT", packed), (b"IEND", vec![])] {
        png.extend((data.len() as u32).to_be_bytes());
        let body = [&kind[..], &data].concat();
        let crc = body.iter().fold(!0u32, |crc, x| {
            (0..8).fold(crc ^ u32::from(*x), |c, _| {
                (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())
            })
        });
        png.extend(body);
        png.extend((!crc).to_be_bytes());
    }
    Img::new("image/png", png)
}

/// Pictures of 2400 x 4000 and 2400 x 1600, as the ones of a delivery. One is a drawing, which is decoded at twice its size.
fn screens() -> Vec<Img> {
    vec![
        png_of(2400, 4000, 0x0f),
        png_of(2400, 4000, 0x33),
        drawing_of(1200, 2000),
        png_of(2400, 1600, 0x55),
    ]
}

/// `s1` with pictures at its end, all of them on screen and decoded.
fn with_screens() -> (Bare, TestHost, Vec<Picture>) {
    let (mut w, host, _) = local(Scenario::Ready);
    let images = screens();
    let all = images.iter().map(Picture::of).collect::<Vec<_>>();
    let text = "Prontas.".to_string();
    host.emit(moe_proto::Event::ItemAppended {
        session_id: S.into(),
        index: ITEMS,
        item: Item::Agent { text, images },
    });
    w.wait(0.1);
    let last = open(&w).unwrap().rows().len();
    w.model.seen = last - 1..last;
    w.wait(0.1);
    until(&mut w, |w| all.iter().all(|p| is_there(w, p)));
    (w, host, all)
}

/// Ready to be drawn, and nothing about it is still on its way.
fn is_there(w: &Bare, picture: &Picture) -> bool {
    w.images.get(picture).is_some_and(|i| i.is_ready()) && !w.decoding.contains(picture)
}

#[test]
fn the_pictures_on_screen_fit_together_on_the_graphics_card() {
    let (w, _, all) = with_screens();
    let held: usize = all.iter().map(|p| w.images[p].decoded_bytes()).sum();
    assert!(held < CARD / 4, "{} MB", held >> 20);
    // Their place is the one of the whole picture.
    assert_eq!(w.images[&all[0]].intrinsic_size(), Some([2400.0, 4000.0]));
}

#[test]
fn a_picture_that_was_seen_stays_through_updates_and_scrolling() {
    let (mut w, host, all) = with_screens();
    let ids: Vec<_> = all.iter().map(|p| w.images[p].id()).collect();
    let last = open(&w).unwrap().rows().len();
    for n in 0..30 {
        host.emit(moe_proto::Event::ItemAppended {
            session_id: S.into(),
            index: ITEMS + 1 + n,
            item: Item::Agent {
                text: format!("Passo {n}"),
                images: vec![],
            },
        });
        // To the start of what is here, and back.
        w.model.seen = if n % 2 == 0 { 0..3 } else { last - 1..last };
        w.wait(0.1);
        for (p, id) in all.iter().zip(&ids) {
            assert!(is_there(&w, p), "{p:?} is empty after {n}");
            assert_eq!(w.images[p].id(), *id, "{p:?} was decoded again");
        }
    }
}

#[test]
fn the_large_picture_and_its_copy_are_the_original() {
    let (mut w, _, all) = with_screens();
    let clipboard = rune::clipboard::memory();
    w.runtime().use_clipboard(&clipboard);
    // Copied from its button, with nothing large.
    press(&mut w, "picture-copy", Thing::Picture(all[3].clone()));
    until(&mut w, |w| w.told("Imagem copiada") == 1);
    let size = |c: &rune::clipboard::MemoryClipboard| c.content().unwrap().image().unwrap().size();
    assert_eq!(size(&clipboard), (2400, 1600));
    press(&mut w, "picture-open", Thing::Picture(all[0].clone()));
    until(&mut w, |w| {
        w.shown_large(&all[0]).and_then(|i| i.size()) == Some([2400, 4000])
    });
    // Only while it is large.
    w.surface = None;
    w.wait(0.1);
    assert!(w.large.is_none());
    assert!(is_there(&w, &all[0]));
}
