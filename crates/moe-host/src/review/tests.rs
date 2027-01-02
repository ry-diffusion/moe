//! Each end of a round, with reviewers that are only sessions: no agent runs here.

use moe_acp::AgentKind;
use moe_core::consequences::Report;
use moe_core::{Level, MEMBER};
use moe_db::review::CANCELLED;

use super::*;
use crate::edit::{Assign, SessionEdit};
use crate::orchestra::set_base_branch;

struct Rig {
    h: Host,
    wt: PathBuf,
    card: i64,
    boss: u64,
    worker: u64,
    _dir: moe_tmp::TempPath,
}

fn run(d: &Path, args: &[&str]) {
    let all = ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"];
    let out = std::process::Command::new("git").current_dir(d).args(all).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn place_of(c: &Comment) -> String {
    super::place(c)
}

/// A project with an issue a worker made, in validating with its tests passed. `more`: the council and the adversary review there.
fn rig(more: bool) -> Rig {
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = moe_tmp::TempPath::dir(&format!("moe-review-{n}"));
    let p = dir.canonicalize().unwrap().join("project");
    std::fs::create_dir_all(p.join(".moe")).unwrap();
    run(&p, &["init", "-q", "-b", "main"]);
    std::fs::write(p.join("a.txt"), "one\n").unwrap();
    std::fs::write(p.join(".moe/worktree.toml"), if more { "review_council = true\n" } else { "" }).unwrap();
    run(&p, &["add", "."]);
    run(&p, &["commit", "-qm", "a"]);
    set_base_branch(&p, "main");
    let wt = dir.canonicalize().unwrap().join("copy");
    run(&p, &["worktree", "add", "-q", "-b", "moe/x", wt.to_str().unwrap(), "main"]);
    let mut h = Host::new();
    h.projects = vec![p.clone()].into();
    let new = moe_db::NewCard { project: crate::orchestra::project_key(&p), title: "Botão de salvar".into(), spec: "Um botão no fim.".into(), ..Default::default() };
    let card = store::with("test: add card", |db| db.add_card(&new)).unwrap();
    let boss = h.insert_session(AgentKind::Claude, p.clone(), None, None, Level::Off, "acceptEdits");
    h.edit(boss, SessionEdit::Assign(Assign { role: Some("coordinator"), ..Assign::default() }));
    let worker = h.insert_session(AgentKind::Claude, wt.clone(), Some(boss), None, Level::Off, "acceptEdits");
    h.edit(worker, SessionEdit::Assign(Assign { role: Some("worker"), card_id: Some(card), ..Assign::default() }));
    let (key, tree) = (h.session(worker).unwrap().key.clone(), wt.display().to_string());
    store::with("test: lease", move |db| db.lease(card, &key, Some("moe/x"), Some(&tree), std::time::Duration::from_secs(600))).unwrap();
    let mut r = Rig { h, wt, card, boss, worker, _dir: dir };
    r.commit("two");
    r.validate();
    r
}

impl Rig {
    fn commit(&mut self, text: &str) -> String {
        std::fs::write(self.wt.join("a.txt"), format!("one\n{text}\n")).unwrap();
        run(&self.wt, &["commit", "-qam", text]);
        self.head()
    }

    fn head(&self) -> String {
        crate::orchestra::cards::head_of(&self.wt).unwrap()
    }

    fn card(&mut self) -> Card {
        store::flush();
        let c = store::with("test: card", |db| db.card(self.card)).unwrap();
        self.h.put_card_in_cache(&c);
        c
    }

    fn lane(&mut self) -> String {
        self.card().lane
    }

    /// The work is handed over, and its tests pass.
    fn validate(&mut self) {
        let id = self.card;
        store::flush();
        let moved = store::with("test: validating", move |db| Ok(db.move_card(id, "validating", None, Some("Feito. Sem decisão.")).map(|c| c.lane).map_err(|e| e.to_string()))).unwrap();
        assert_eq!(moved.as_deref(), Ok("validating"));
        let card = self.card();
        self.h.spawn_reviewer(&card);
    }

    /// Who the open round waits for, by what they are.
    fn seat(&self, who: &str) -> u64 {
        let (_, all) = open_of(self.card).expect("a round is open");
        let r = all.iter().rfind(|r| r.who == who && r.verdict.is_empty()).unwrap_or_else(|| panic!("{who} was called: {all:?}"));
        self.h.sessions.iter().find(|s| s.key == r.session).expect("its session").id
    }

    /// What `board_review` does.
    fn says(&mut self, sid: u64, args: Value) -> Result<String, String> {
        let mut g = given(&args)?;
        let (dir, _) = self.h.seat_of(sid, self.card)?;
        g.commit = commit_of(&dir, &g.commit).ok_or("no such commit")?;
        quote_lines(&dir, &g.commit, &mut g.comments);
        let head = self.head();
        self.h.review_given(sid, self.card, g, Some(&head))
    }

    fn verdict(&mut self, who: &str, verdict: &str, comments: Value) -> String {
        let (sid, commit) = (self.seat(who), self.head());
        self.says(sid, json!({"commit": commit[..10], "verdict": verdict, "say": format!("{who}: {verdict}."), "comments": comments})).unwrap()
    }

    fn answer(&mut self, all: Value) -> Result<String, String> {
        let (worker, card) = (self.worker, self.card);
        self.h.review_answered(worker, card, answers(&json!({"answers": all}))?)
    }

    fn rounds(&self) -> Vec<String> {
        store::with("test: rounds", |db| db.rounds(self.card)).unwrap().into_iter().map(|r| r.outcome).collect()
    }

    fn open_comments(&self) -> Vec<Comment> {
        comments_of(self.card).into_iter().filter(waits).collect()
    }

    fn read_by(&self, sid: u64) -> String {
        let s = self.h.session(sid).unwrap();
        let sent = s.queue.iter().flatten().filter_map(|b| b["text"].as_str());
        sent.chain(s.queued.iter().map(|q| q.text.as_str())).collect::<Vec<_>>().join("\n")
    }

    /// The turn of a reviewer ends, with nothing of it that goes on.
    fn turn_ends(&mut self, sid: u64) {
        let s = self.h.session_mut(sid).unwrap();
        (s.running, s.connecting) = (false, false);
        s.queued.clear();
        self.h.reviewer_turn_done(sid);
    }

    fn lacks(&mut self) -> Vec<&'static str> {
        let card = self.card();
        self.h.integrate_missing(&card).iter().map(|m| m.what).collect()
    }

    fn mark(&self, who: &'static str) {
        let id = self.card;
        store::with("test: mark", move |db| db.mark_card(id, who, true)).unwrap();
    }

    /// The member gives its verdict, or none, and its turn ends.
    fn member_ends(&mut self, sid: u64) {
        let s = self.h.session_mut(sid).unwrap();
        s.t.apply(&json!({"update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "É o que vi."}}}));
        (s.running, s.connecting) = (false, false);
        s.queued.clear();
        self.h.member_turn_done(sid);
    }
}

const ONE: &str = "O botão some na janela estreita.";

fn one() -> Value {
    json!([{"file": "a.txt", "line": 2, "text": ONE}])
}

#[test]
fn approved_goes_to_ready_and_closes_every_comment() {
    let mut r = rig(false);
    assert!(r.read_by(r.seat(REVIEWER)).contains(&r.head()), "it is told which commit to read");
    let said = r.verdict(REVIEWER, APPROVED, json!([{"file": "a.txt", "line": 1, "text": "Um nome melhor ajudaria."}]));
    assert!(said.contains("is now in ready"), "{said}");
    assert_eq!((r.lane().as_str(), r.rounds()), ("ready", vec![APPROVED.to_string()]));
    assert!(r.open_comments().is_empty(), "what comes with a yes is a remark");
    assert!(r.h.review_lacks(r.card).is_empty());
    assert!(r.card().answer.is_none(), "no yes of the person's was made up");
}

#[test]
fn what_is_said_on_an_issue_does_not_put_back_the_lane_it_left() {
    let mut r = rig(false);
    // As a move whose write still waits its turn: only the memory has it.
    let moved = Card { lane: "ready".into(), ..r.card() };
    r.h.put_card_in_cache(&moved);
    r.h.talk_changed(r.card);
    assert_eq!(r.h.cached_card(r.card).unwrap().lane, "ready");
}

#[test]
fn changes_give_who_made_it_every_comment_at_once_and_the_next_round_begins_by_them() {
    let mut r = rig(false);
    r.verdict(REVIEWER, CHANGES, json!([{"file": "a.txt", "line": 2, "text": ONE}, {"text": "Falta um teste."}]));
    assert_eq!((r.lane().as_str(), r.rounds()), ("building", vec![CHANGES.to_string()]));
    let open = r.open_comments();
    assert_eq!(open.iter().map(|c| (c.file.as_str(), c.line, c.quote.as_str())).collect::<Vec<_>>(), [("a.txt", Some(2), "two"), ("", None, "")]);
    let heard = r.read_by(r.worker);
    assert!(heard.contains(&format!("#{} a.txt:2", open[0].id)) && heard.contains(ONE) && heard.contains("Falta um teste.") && heard.contains("board_review_answer"), "{heard}");
    assert!(r.card().note.unwrap().contains(ONE), "the note of the issue says it too, as it always did");
    assert!(r.lacks().ends_with(&["review", "comments"]), "{:?}", r.lacks());
    let commit = r.commit("three");
    assert!(r.answer(json!([{"comment": open[0].id, "fixed": commit}])).unwrap().contains(&format!("with no answer yet: {}", open[1].id)));
    assert!(r.answer(json!([{"comment": open[1].id, "fixed": commit}])).unwrap().contains("every comment has an answer"));
    r.validate();
    let next = r.read_by(r.seat(REVIEWER));
    assert!(next.contains("Begin by them") && next.contains(ONE) && next.contains(&commit), "{next}");
    r.verdict(REVIEWER, APPROVED, json!([]));
    assert_eq!((r.lane().as_str(), r.open_comments().len()), ("ready", 0));
}

#[test]
fn refused_is_a_draft_again_with_the_reason_and_without_the_old_yes() {
    let mut r = rig(false);
    let epoch = r.card().lease_epoch;
    let said = r.verdict(REVIEWER, REFUSED, one());
    assert!(said.contains("is now in inbox"), "{said}");
    let card = r.card();
    assert!(card.draft && card.answer.is_none() && card.session_key.is_none() && card.lease_epoch > epoch, "{card:?}");
    assert!(card.note.unwrap().contains("reviewer: refused."));
    assert!(moe_db::draft_refusal(&r.card(), "building").is_some(), "only the person starts it");
    assert!(r.open_comments().is_empty(), "another way is another work");
    let told = format!("{:?} {}", r.h.coord_queue.get(&r.boss), r.read_by(r.boss));
    assert!(told.contains("was refused in its review"), "{told}");
}

#[test]
fn a_reviewer_that_fails_is_asked_again_then_replaced_then_the_person_hears() {
    let mut r = rig(false);
    let first = r.seat(REVIEWER);
    r.turn_ends(first);
    assert!(r.read_by(first).contains("Your turn ended with no verdict"));
    assert_eq!(r.seat(REVIEWER), first, "once more, the same one");
    r.turn_ends(first);
    let second = r.seat(REVIEWER);
    assert!(second != first && r.lane() == "validating");
    r.turn_ends(second);
    r.turn_ends(second);
    assert_eq!((r.lane().as_str(), r.rounds()), ("needs_you", vec![FAILED.to_string()]));
}

#[test]
fn a_disagreement_is_heard_and_three_rounds_of_it_go_to_the_person_with_both_sides() {
    let mut r = rig(false);
    for n in 1..=3 {
        r.verdict(REVIEWER, CHANGES, if n == 1 { one() } else { json!([]) });
        if n == 3 {
            break;
        }
        let of = r.open_comments()[0].id;
        r.answer(json!([{"comment": of, "disagree": "A janela tem largura mínima. Não acontece."}])).unwrap();
        r.validate();
        let next = r.read_by(r.seat(REVIEWER));
        assert!(next.contains("disagrees") && next.contains("largura mínima"), "{next}");
    }
    assert_eq!((r.lane().as_str(), r.rounds()), ("needs_you", vec![CHANGES.to_string(), CHANGES.into(), PERSON.into()]));
    let note = r.card().note.unwrap();
    assert!(note.contains("reviewer: changes.") && note.contains("A janela tem largura mínima.") && !note.contains("Não acontece."), "{note}");
    // No agent takes it from there: the orchestrator's ready does not open the door, and the person's does.
    let id = r.card;
    let before = r.card();
    store::flush();
    store::with("test: ready", move |db| db.move_card(id, "ready", None, None)).unwrap();
    let card = r.card();
    r.h.card_landed(&before, &card, None, "coordinator");
    assert!(r.h.readied_by_hand(id).iter().any(|l| l.contains("did not approve it")));
    r.h.readied_by_person(id);
    assert!(r.h.review_lacks(id).is_empty());
}

/// What was asked is settled each time and another thing is found: the work goes on by itself, and only after many the person looks.
#[test]
fn rounds_that_settle_what_was_asked_are_no_disagreement() {
    let mut r = rig(false);
    for n in 1..=MOST {
        let (sid, head) = (r.seat(REVIEWER), r.head());
        let closes: Vec<i64> = r.open_comments().iter().map(|c| c.id).collect();
        r.says(sid, json!({"commit": head, "verdict": "changes", "say": format!("Falta o {n}."), "closes": closes})).unwrap();
        assert_eq!(r.lane(), if n < MOST { "building" } else { "needs_you" }, "round {n}");
        if n < MOST {
            let commit = r.commit(&format!("conserto {n}"));
            r.answer(json!([{"comment": r.open_comments()[0].id, "fixed": commit}])).unwrap();
            r.validate();
        }
    }
    assert!(r.card().note.unwrap().contains(&MOST.to_string()));
}

#[test]
fn who_opened_a_comment_closes_it_and_what_they_leave_is_open_again() {
    let mut r = rig(false);
    r.verdict(REVIEWER, CHANGES, json!([{"text": ONE}, {"text": "Falta um teste."}]));
    let open = r.open_comments();
    let commit = r.commit("three");
    r.answer(json!([{"comment": open[0].id, "fixed": commit}, {"comment": open[1].id, "disagree": "Já tem."}])).unwrap();
    r.validate();
    let (sid, head) = (r.seat(REVIEWER), r.head());
    assert!(r.says(sid, json!({"commit": head, "verdict": "changes", "say": "Ainda não.", "closes": [999_999]})).is_err());
    r.says(sid, json!({"commit": head, "verdict": "changes", "say": "Ainda falta o teste.", "closes": [open[0].id]})).unwrap();
    let now = r.open_comments();
    assert_eq!(now.iter().map(|c| (c.text.as_str(), c.mark.as_str())).collect::<Vec<_>>(), [("Falta um teste.", OPEN), ("Ainda falta o teste.", OPEN)]);
    assert!(r.answer(json!([{"comment": open[0].id, "fixed": commit}])).is_err(), "it is closed");
}

#[test]
fn a_verdict_about_another_commit_is_not_kept() {
    let mut r = rig(false);
    let (sid, old) = (r.seat(REVIEWER), crate::orchestra::git(&r.wt, &["rev-parse", "HEAD~1"]).unwrap());
    assert!(r.says(sid, json!({"commit": old, "verdict": "approved", "say": "Bom."})).unwrap_err().contains("you read another one"));
    let read = r.head();
    r.commit("moved");
    assert!(r.says(sid, json!({"commit": read, "verdict": "approved", "say": "Bom."})).unwrap_err().contains("the code changed"));
    assert_eq!((r.lane().as_str(), r.rounds()), ("validating", vec![MOVED.to_string()]));
    assert!(r.says(sid, json!({"commit": read, "verdict": "approved", "say": "Bom."})).is_err(), "no round waits for it any more");
}

#[test]
fn two_reviewers_at_once_do_not_hear_each_other_and_one_is_enough_to_hold() {
    let mut r = rig(true);
    r.verdict(REVIEWER, APPROVED, json!([]));
    r.validate_marked("ux");
    let (ux, common) = (r.seat(MEMBER_WHO), r.seat(REVIEWER));
    assert_eq!(r.h.session(ux).unwrap().role, MEMBER);
    let asked = r.read_by(ux);
    assert!(asked.contains("+three") && asked.contains("board_review"), "the change goes with the request: {asked}");
    let said = r.verdict(MEMBER_WHO, CHANGES, one());
    assert!(said.contains("waits for 1 more"), "{said}");
    assert_eq!(r.lane(), "validating");
    let shown = for_agents(r.card).unwrap().to_string();
    assert!(!shown.contains(ONE) && shown.contains("\"open\":true"), "nobody hears it before the end: {shown}");
    assert!(!r.read_by(common).contains(ONE));
    r.member_ends(ux);
    r.verdict(REVIEWER, APPROVED, json!([]));
    assert_eq!((r.lane().as_str(), r.rounds()), ("building", vec![APPROVED.to_string(), CHANGES.into()]));
    assert!(for_agents(r.card).unwrap().to_string().contains(ONE));
}

impl Rig {
    /// Another round of it, with a member the person marked.
    fn validate_marked(&mut self, who: &'static str) {
        self.mark(who);
        let id = self.card;
        store::flush();
        store::with("test: building", move |db| db.move_card(id, "building", None, None));
        self.commit("three");
        self.validate();
    }
}

#[test]
fn who_is_called_after_another_answered_hears_nothing_of_it() {
    const FILE: &str = "src/so-dele.rs";
    let said = || json!([{"file": FILE, "line": 2, "text": ONE}]);
    let mut r = rig(true);
    r.verdict(REVIEWER, CHANGES, json!([{"text": "Falta um teste."}]));
    r.mark("risk");
    r.validate_marked("ux");
    let (_, all) = open_of(r.card).unwrap();
    let seat = |name: &str| all.iter().find(|v| v.name == name).unwrap().session.clone();
    let id_of = |r: &Rig, key: &str| r.h.sessions.iter().find(|s| s.key == key).unwrap().id;
    let (ux, risk) = (id_of(&r, &seat("ux")), id_of(&r, &seat("risk")));
    let head = r.head();
    r.says(ux, json!({"commit": head, "verdict": "changes", "say": "Não cabe na tela.", "comments": said()})).unwrap();
    // Its last message is a comment too, of no round by its number.
    r.member_ends(ux);
    let words = [ONE, FILE, "Não cabe na tela.", "É o que vi."];

    // A common one that fails is replaced: the new one is told what the round before left, and only that.
    let first = r.seat(REVIEWER);
    r.turn_ends(first);
    r.turn_ends(first);
    let second = r.seat(REVIEWER);
    assert!(second != first);
    let read = r.read_by(second);
    assert!(read.contains("Falta um teste."), "{read}");
    assert!(words.iter().all(|w| !read.contains(w)), "{read}");

    // After a restart the member that did not answer starts again, as late.
    r.h.sessions.retain(|s| s.id != risk);
    let card = r.card();
    r.h.spawn_reviewer(&card);
    let late = r.seat(MEMBER_WHO);
    assert!(late != risk && late != ux);
    let read = r.read_by(late);
    assert!(read.contains("Falta um teste."), "{read}");
    assert!(words.iter().all(|w| !read.contains(w)), "{read}");
}

#[test]
fn a_member_that_says_nothing_does_not_hold_and_its_word_alone_does_not_approve() {
    let mut r = rig(true);
    r.verdict(REVIEWER, APPROVED, json!([]));
    r.validate_marked("risk");
    let risk = r.seat(MEMBER_WHO);
    r.member_ends(risk);
    assert_eq!(r.lane(), "validating", "the common reviewer is still at it");
    r.verdict(REVIEWER, APPROVED, json!([]));
    assert_eq!(r.lane(), "ready");
    let of = |who: &str, verdict: &str, proof: &str| Review { who: who.into(), verdict: verdict.into(), proof: proof.into(), ..Review::default() };
    assert_eq!(outcome(&[of(REVIEWER, FAILED, ""), of(MEMBER_WHO, APPROVED, ""), of(ADVERSARY, APPROVED, "")]), Some(FAILED));
    assert_eq!(outcome(&[of(REVIEWER, FAILED, ""), of(REVIEWER, APPROVED, "")]), Some(APPROVED));
    assert_eq!(outcome(&[of(REVIEWER, APPROVED, ""), of(ADVERSARY, CHANGES, "")]), Some(APPROVED), "without proof it holds nothing");
    assert_eq!(outcome(&[of(REVIEWER, APPROVED, ""), of(ADVERSARY, CHANGES, "o teste caiu")]), Some(CHANGES));
    assert_eq!(outcome(&[of(REVIEWER, REFUSED, ""), of(MEMBER_WHO, CHANGES, "")]), Some(REFUSED));
    assert_eq!(outcome(&[of(REVIEWER, CHANGES, ""), of(MEMBER_WHO, "", "")]), None);
    assert_eq!(outcome(&[]), None);
}

#[test]
fn the_adversary_comes_when_it_weighs_or_is_asked_and_holds_only_with_proof() {
    let mut r = rig(true);
    r.verdict(REVIEWER, APPROVED, json!([]));
    let (card, id) = (r.card(), r.card);
    assert!(!r.h.more_asked(&card));
    let mut weighs = Report::default();
    weighs.axes[0].score = 4;
    let (rev, text) = (crate::orchestra::consequences::spec_key(&card), serde_json::to_string(&weighs).unwrap());
    store::with("test: report", move |db| db.set_consequences(id, "spec", &rev, &text)).unwrap();
    store::flush();
    assert!(r.h.more_asked(&card));
    r.validate_marked(ADVERSARY);
    let it = r.seat(ADVERSARY);
    let head = r.head();
    assert!(r.read_by(it).contains("make this change fail"));
    assert!(r.says(it, json!({"commit": head, "verdict": "refused", "say": "Não."})).is_err());
    let unproved = json!({"commit": head, "verdict": "changes", "say": "Cai.", "comments": [{"text": "Prova: teste vazio: panic"}]});
    assert!(r.says(it, unproved).unwrap_err().contains("in proof"));
    assert!(r.open_comments().is_empty() && r.seat(ADVERSARY) == it, "it still has its say");
    r.says(it, json!({"commit": head, "verdict": "changes", "say": "Cai com o arquivo vazio.", "proof": "teste vazio: panic"})).unwrap();
    r.verdict(REVIEWER, APPROVED, json!([]));
    assert_eq!(r.lane(), "building");
    assert!(r.card().note.unwrap().contains("Cai com o arquivo vazio."));
}

#[test]
fn with_the_council_off_only_the_common_reviewer_reads() {
    let mut r = rig(false);
    r.verdict(REVIEWER, APPROVED, json!([]));
    r.validate_marked("ux");
    r.mark(ADVERSARY);
    assert_eq!(open_of(r.card).unwrap().1.len(), 1);
    let (boss, card) = (r.boss, r.card);
    assert!(r.h.ask_review(boss, &json!({"card": card, "who": "ux", "why": "a tela mudou"})).unwrap_err().contains("review_council"));
}

#[test]
fn the_orchestrator_asks_the_person_for_a_member_and_nobody_marks_it_for_them() {
    let mut r = rig(true);
    let (boss, worker, card) = (r.boss, r.worker, r.card);
    let ux = json!({"card": card, "who": "ux", "why": "a tela mudou"});
    assert!(r.h.ask_review(worker, &ux).is_err());
    assert!(r.h.ask_review(boss, &ux).unwrap().contains("Do not wait"));
    assert!(r.h.ask_review(boss, &ux).unwrap().contains("did not answer"), "asked once");
    let marks = || store::with("marks", |db| db.card_members(card)).unwrap();
    assert!(marks().is_empty());
    let asked = comments_of(card).into_iter().find(|c| asks(c).is_some()).unwrap();
    assert!(asked.text.contains("a tela mudou") && asks(&asked) == Some(("ux", None)));
    // With no answer, the common review ends by itself.
    r.verdict(REVIEWER, APPROVED, json!([]));
    assert_eq!(r.lane(), "ready");
    r.h.mark_card_member(card, "ux", false).unwrap();
    assert!(r.h.ask_review(boss, &ux).unwrap().contains("said no"));
    r.h.mark_card_member(card, "ux", true).unwrap();
    assert_eq!(asks(&comments_of(card).into_iter().find(|c| c.id == asked.id).unwrap()), Some(("ux", Some(true))));
    assert!(r.h.ask_review(worker, &json!({"card": card, "who": "adversary"})).is_ok());
    assert_eq!(marks().len(), 2);
    assert_eq!(r.h.card_talk(card).unwrap().members, ["ux"], "the adversary is no member");
}

#[test]
fn after_a_restart_only_who_did_not_answer_is_called_again() {
    let mut r = rig(true);
    r.verdict(REVIEWER, APPROVED, json!([]));
    r.validate_marked(ADVERSARY);
    let gone = r.seat(ADVERSARY);
    r.verdict(REVIEWER, APPROVED, json!([]));
    for s in r.h.sessions.iter_mut() {
        (s.running, s.connecting, s.client) = (false, false, None);
        s.queued.clear();
        s.queue.clear();
    }
    assert_eq!(r.h.round_goes(r.card), Some(false));
    let card = r.card();
    r.h.spawn_reviewer(&card);
    let now = r.seat(ADVERSARY);
    assert!(now != gone, "another one takes its place");
    let (_, all) = open_of(r.card).unwrap();
    assert_eq!(all.iter().map(|v| (v.who.as_str(), v.verdict.as_str())).collect::<Vec<_>>(), [(REVIEWER, APPROVED), (ADVERSARY, "")]);
    // A conversation deleted in the middle does not hold the round either.
    r.h.sessions.retain(|s| s.id != now);
    r.h.rounds_ensure();
    assert_eq!(r.lane(), "ready");
}

#[test]
fn the_orchestrator_sends_it_back_as_a_round_and_settles_only_its_own() {
    let mut r = rig(false);
    r.verdict(REVIEWER, APPROVED, json!([]));
    let (id, before) = (r.card, r.card());
    let back = |r: &mut Rig, lane: &'static str, note: Option<&'static str>| {
        let before = r.card();
        store::flush();
        store::with("test: move", move |db| db.move_card(id, lane, None, note)).unwrap();
        let card = r.card();
        r.h.card_landed(&before, &card, note, "coordinator");
    };
    assert_eq!(before.lane, "ready");
    back(&mut r, "building", Some("Falta o texto em inglês."));
    assert_eq!(r.rounds(), [APPROVED, CHANGES]);
    assert!(r.read_by(r.worker).contains("Falta o texto em inglês."));
    assert!(r.lacks().ends_with(&["review", "comments"]));
    back(&mut r, "ready", None);
    assert!(r.h.readied_by_hand(id).is_empty(), "it asked for it, and it takes it as settled");
    assert!(r.h.review_lacks(id).is_empty());
}

#[test]
fn the_account_gives_all_that_is_missing_and_no_lock_is_weaker() {
    let mut r = rig(false);
    let said = r.lacks();
    assert!(said.starts_with(&["lane"]) && said.contains(&"impact") && said.contains(&"read"), "{said:?}");
    r.verdict(REVIEWER, CHANGES, one());
    let id = r.card;
    store::flush();
    store::with("test: ready", move |db| db.move_card(id, "ready", None, None)).unwrap();
    // No report, not read, not approved and a comment open: each holds by itself, and the first is what is said.
    assert_eq!(r.lacks(), ["impact", "read", "review", "comments"]);
    assert!(matches!(r.h.integrate_check(id), Err(crate::orchestra::integrate::IntegrateRefusal::NeedsReport(..))));
    r.h.integrating = Some(id + 1);
    let all = r.lacks();
    assert_eq!(all[..2], ["busy", "impact"]);
    r.h.integrating = None;
    // An approval of the review takes out only what is of the review.
    r.validate();
    r.verdict(REVIEWER, APPROVED, json!([]));
    assert_eq!(r.lacks(), ["impact", "read"]);
    // An issue from before the rounds has none, and what held it still does.
    let old = store::with("test: old", |db| db.add_card(&moe_db::NewCard { project: "/tmp/old".into(), title: "old".into(), ..Default::default() })).unwrap();
    let old = store::with("test: old card", |db| db.move_card(old, "ready", None, Some("Revisado: está bom."))).unwrap();
    assert_eq!(r.h.integrate_missing(&old).iter().map(|m| m.what).collect::<Vec<_>>(), ["branch", "read"]);
    assert_eq!(old.note.as_deref(), Some("Revisado: está bom."), "what was kept in the note is still there");
}

/// Through the tools themselves: the verdict, the answer, and the `board_move` an older reviewer knows.
#[cfg(feature = "test-support")]
#[test]
fn the_tools_hold_a_reviewer_and_who_made_it_to_the_same_rules() {
    use crate::actor::{HostActor, HostHandle};
    let mut r = rig(false);
    // No agent runs: what one is sent stays with this.
    r.h.agent_command = Some(crate::host::AgentCommand { bin: "/bin/cat".into(), args: vec![] });
    let (id, worker, boss, epoch) = (r.card, r.worker, r.boss, r.card().lease_epoch);
    let (reviewer, head, wt) = (r.seat(REVIEWER), r.head(), r.wt.clone());
    let actor = HostActor::start(std::mem::replace(&mut r.h, Host::new()));
    let h = actor.handle();
    let call = |h: &HostHandle, sid: u64, role: &str, tool: &str, args: Value| {
        let (role, name, a) = (role.to_string(), tool.to_string(), args.clone());
        let prep = h.test_call("prepare", move |host| {
            let mut prep = host.mcp_prepare(&name, &a, None, None);
            (prep.auth.session, prep.auth.role) = (Some(sid), role.clone());
            prep.refused = crate::orchestra::cards::tool_allowed(&role, &name, Some("validating"), a["lane"].as_str());
            prep
        });
        smol::block_on(crate::mcp_serve::serve_prepared(h.clone(), tool.into(), args, prep.unwrap())).unwrap().text
    };
    for (sid, role) in [(worker, "worker"), (boss, "coordinator"), (boss, "untrusted")] {
        assert!(call(&h, sid, role, "board_review", json!({"card": id, "commit": head, "verdict": "approved", "say": "Bom."})).is_err(), "{role}");
    }
    assert!(call(&h, reviewer, "reviewer", "board_move", json!({"card": id, "lane": "ready", "epoch": epoch + 1, "note": "Bom."})).unwrap_err().contains("stale lease"));
    assert!(call(&h, reviewer, "reviewer", "board_review", json!({"card": id, "commit": "fffffff", "verdict": "approved", "say": "Bom."})).unwrap_err().contains("no commit of this branch"));
    let said = call(&h, reviewer, "reviewer", "board_move", json!({"card": id, "lane": "building", "epoch": epoch, "note": "a.txt:2: falta um teste."})).unwrap();
    assert!(said.contains("is now in building"), "{said}");
    store::flush();
    let (rounds, comments) = (r.rounds(), r.open_comments());
    assert_eq!((rounds.as_slice(), comments[0].text.as_str()), ([CHANGES.to_string()].as_slice(), "a.txt:2: falta um teste."));
    let of = comments[0].id;
    let other = crate::orchestra::git(&wt, &["commit-tree", "-m", "x", "HEAD^{tree}"]);
    if let Ok(other) = other {
        assert!(call(&h, worker, "worker", "board_review_answer", json!({"card": id, "answers": [{"comment": of, "fixed": other}]})).unwrap_err().contains("not in this branch"));
    }
    assert!(call(&h, worker, "worker", "board_review_answer", json!({"card": id, "answers": [{"comment": of, "fixed": head[..9]}]})).is_ok());
    assert_eq!(r.open_comments()[0].answer, head, "the whole commit is kept");
    let read = smol::block_on(crate::client_board::board_command(&h, &moe_proto::Command::GetCardReviews { card: id })).unwrap();
    let moe_proto::Reply::CardReviews(read) = read else { panic!("{read:?}") };
    assert_eq!(read.rounds.iter().map(|r| (r.round, r.outcome.as_str(), r.reviews.len())).collect::<Vec<_>>(), [(1, CHANGES, 1)]);
    assert_eq!(read.missing.iter().map(|m| m.what.as_str()).collect::<Vec<_>>(), ["lane", "impact", "read", "tests", "review", "comments"]);
    assert!(!read.council && !read.adversary);
}

#[test]
fn a_test_shows_as_it_ends_while_the_gate_still_runs() {
    let test = |name: &str| RoundTest { name: name.into(), state: QUEUED.into(), commit: "c".into(), ..RoundTest::default() };
    let mut all = [test("wasm"), test("linux"), test("test"), RoundTest { commit: "old".into(), ..test("wasm") }];
    let groups = [vec!["wasm".to_string(), "linux".into()], vec!["test".into()]];
    tests_now(&mut all, "c", &groups, "[moe-gate-step] wasm 12 0\nbuilding\n");
    assert_eq!(all.iter().map(|t| t.state.as_str()).collect::<Vec<_>>(), [PASSED, RUNNING, QUEUED, QUEUED]);
    tests_now(&mut all, "c", &groups, "[moe-gate-step] wasm 12 0\n[moe-gate-step] linux 3 1\n");
    assert_eq!(all.iter().map(|t| t.state.as_str()).collect::<Vec<_>>(), [PASSED, FAILED, RUNNING, QUEUED]);
}

#[test]
fn what_the_person_asks_to_change_is_a_round_with_what_they_wrote_on_the_lines() {
    let mut r = rig(false);
    r.verdict(REVIEWER, APPROVED, json!([]));
    assert_eq!(r.lane(), "ready");
    let card = r.card();
    let place = read::place(&card, "./a.txt", Some(2), None).unwrap();
    assert_eq!(place, ("a.txt".to_string(), Some(2), "two".to_string()));
    assert!(read::place(&card, "../a.txt", Some(2), None).is_err());
    // What the person saw is what is kept, also when the branch moved on, and no longer than a line that is quoted.
    let seen = read::place(&card, "a.txt", Some(2), Some("as it was".into())).unwrap();
    assert_eq!(seen.2, "as it was");
    let long = read::place(&card, "a.txt", Some(2), Some("x".repeat(super::QUOTE_MAX * 2))).unwrap();
    assert!(long.2.chars().count() <= super::QUOTE_MAX + 1, "{}", long.2.len());
    r.h.comment_card(r.card, "Isto é três.", None, Some(place)).unwrap();
    assert!(r.open_comments().is_empty() && r.lacks().iter().all(|l| *l != "comments"), "a remark holds nothing");

    r.h.sent_back_by_hand(&card, "Arruma a conta.", crate::comment::PERSON);
    let asked: Vec<String> = r.open_comments().into_iter().map(|c| format!("{}{}", place_of(&c), c.text)).collect();
    assert_eq!(asked, ["a.txt:2: Isto é três.", "Arruma a conta."]);
    let maker = r.h.asked_of_maker(&card).unwrap();
    assert!(maker.contains("Isto é três.") && maker.contains("Arruma a conta."), "{maker}");
    assert_eq!(r.rounds(), [APPROVED, CHANGES]);
}

/// The issue is in needs_you, its last round having come to `outcome`, and the person sends it back with this note.
fn sent_back_from_needs_you(r: &mut Rig, outcome: &'static str, note: &str) {
    let id = r.card;
    store::with("test: end", move |db| db.end_round(id, outcome));
    let moved = store::with("test: needs you", move |db| Ok(db.move_card(id, "needs_you", None, Some("?")).map(|c| c.lane).map_err(|e| e.to_string()))).unwrap();
    assert_eq!(moved.as_deref(), Ok("needs_you"));
    r.card();
    r.h.agent_command = Some(crate::host::AgentCommand { bin: "/bin/cat".into(), args: vec![] });
    let command = moe_proto::Command::MoveCard { card: id, lane: moe_proto::Lane::Building, note: Some(note.into()), depends_on: None, project: None };
    let _ = r.h.headless_write(&crate::hub::Hub::default(), &command);
    assert_eq!(r.lane(), "building");
}

#[test]
fn a_change_asked_of_an_issue_the_review_gave_to_the_person_is_a_round_that_its_maker_reads_once() {
    let mut r = rig(false);
    sent_back_from_needs_you(&mut r, PERSON, "Arruma a conta.");
    assert_eq!(r.rounds(), [PERSON, CHANGES]);
    assert_eq!(r.open_comments().into_iter().map(|c| c.text).collect::<Vec<_>>(), ["Arruma a conta."]);
    let read = r.read_by(r.worker);
    assert_eq!(read.matches("Arruma a conta.").count(), 1, "{read}");
}

#[test]
fn an_answer_to_a_question_of_who_makes_it_is_no_round() {
    let mut r = rig(false);
    sent_back_from_needs_you(&mut r, STOPPED, "A segunda opção.");
    assert_eq!(r.rounds(), [STOPPED]);
    assert!(r.open_comments().is_empty());
    // It goes on as any answer does, with nothing of a review.
    assert!(!r.read_by(r.worker).contains("asks for changes"));
}

#[test]
fn lines_left_commented_go_with_the_note_from_needs_you() {
    let mut r = rig(false);
    let card = r.card();
    let place = read::place(&card, "a.txt", Some(2), None).unwrap();
    r.h.comment_card(r.card, "Isto é três.", None, Some(place)).unwrap();
    sent_back_from_needs_you(&mut r, STOPPED, "Vê a linha.");
    assert_eq!(r.rounds(), [STOPPED, CHANGES]);
    // The comment itself already told them: what comes after it is the round, once, with the line.
    let read = r.read_by(r.worker);
    assert_eq!(read.matches("asks for changes").count(), 1, "{read}");
    assert_eq!(read.matches("Vê a linha.").count(), 1, "{read}");
    assert!(read.split("asks for changes").nth(1).is_some_and(|round| round.contains("Isto é três.")), "{read}");
}

#[test]
fn the_person_refuses_an_issue_and_it_is_a_draft_with_their_reason() {
    let mut r = rig(false);
    assert!(r.h.refuse_by_person(r.card, "  ").is_err(), "with no reason nobody knows what to do next");
    r.h.refuse_by_person(r.card, "Sem tela nova.").unwrap();
    let card = r.card();
    assert_eq!((card.lane.as_str(), card.draft, card.session_key), ("inbox", true, None));
    assert_eq!(r.rounds(), [STOPPED], "the round judged nothing: the person did");
    assert!(comments_of(r.card).iter().any(|c| c.who == crate::comment::PERSON && c.text == "Sem tela nova."));
    assert!(r.h.refuse_by_person(r.card, "De novo.").is_err(), "there is nothing at work to refuse");
}

#[test]
fn the_code_of_an_issue_is_read_from_its_branch_and_how_it_came_in_after() {
    use moe_proto::{Command, Reply};
    let mut r = rig(false);
    std::fs::write(r.wt.join("novo com espaço.txt"), "um\n").unwrap();
    run(&r.wt, &["add", "."]);
    r.commit("three");
    let (id, head) = (r.card, r.head());
    let root = PathBuf::from(&r.card().project);
    // The base goes on meanwhile: what it got is not of the issue.
    std::fs::write(root.join("b.txt"), "base\n").unwrap();
    run(&root, &["add", "b.txt"]);
    run(&root, &["commit", "-qm", "b"]);
    let actor = crate::actor::HostActor::start(std::mem::replace(&mut r.h, Host::new()));
    let h = actor.handle();
    let ask = |c: Command| smol::block_on(crate::client_board::board_command(&h, &c));
    let Ok(Reply::CardChanges(c)) = ask(Command::GetCardChanges { card: id }) else { panic!() };
    let files: Vec<_> = c.files.iter().map(|f| (f.path.as_str(), f.added, f.removed)).collect();
    assert_eq!(files, [("a.txt", 1, 0), ("novo com espaço.txt", 1, 0)]);
    assert_eq!((c.base.as_str(), c.commit.as_str(), c.landed), ("main", head.as_str(), None));
    let Ok(Reply::FileDiff(d)) = ask(Command::GetCardDiff { card: id, path: "a.txt".into() }) else { panic!() };
    assert!(d.text.contains("+three") && !d.text.contains("b.txt"), "{}", d.text);
    assert!(ask(Command::GetCardDiff { card: id, path: "b.txt".into() }).is_err(), "the branch does not change it");

    // It comes in, with a version after it, and its branch goes.
    run(&root, &["merge", "-q", "--no-ff", "-m", "traz", "moe/x"]);
    let brought = crate::orchestra::cards::head_of(&root).unwrap();
    std::fs::write(root.join("VERSION"), "1.2.0\n").unwrap();
    run(&root, &["add", "VERSION"]);
    run(&root, &["commit", "-qm", "versão"]);
    store::with("test: done", move |db| db.move_card(id, "done", None, None)).unwrap();
    let card = store::with("test: card", |db| db.card(id)).unwrap();
    h.test_call("done", move |host| host.put_card_in_cache(&card)).unwrap();
    let Ok(Reply::CardChanges(c)) = ask(Command::GetCardChanges { card: id }) else { panic!() };
    let landed = c.landed.expect("it is in the base");
    assert_eq!((landed.commit, landed.version.as_str()), (brought, "1.2.0"));
    assert_eq!(c.files.len(), 2, "what it brought, and not what the base had");
}

#[test]
fn each_test_has_its_own_part_of_the_log_and_the_first_lines_that_say_why() {
    let out = "building\n[moe-gate-step] clippy 3 0\nrunning\nerror[E0308]: mismatched types\n  --> src/a.rs:3:5\n[moe-gate-step] test 9 101\nlast\n";
    assert_eq!(read::part(out, "clippy"), "building\n");
    assert!(read::part(out, "test").starts_with("running\nerror") && !read::part(out, "test").contains("clippy"));
    assert_eq!(read::part("no steps\n", "make"), "no steps\n");
    let dir = moe_tmp::TempPath::dir("moe-1592-log");
    let log = dir.join("gate.log");
    std::fs::write(&log, out).unwrap();
    let why = read::why(log.to_str().unwrap(), "test");
    assert!(why[0].contains("mismatched types"), "{why:?}");
    assert!(read::why("/nowhere", "test").is_empty());
}

#[test]
fn a_branch_that_conflicts_with_the_base_is_told() {
    let mut r = rig(false);
    let root = PathBuf::from(r.card().project);
    assert!(!conflicts(&root, "main", "moe/x"));
    std::fs::write(root.join("a.txt"), "other\nthing\n").unwrap();
    run(&root, &["commit", "-qam", "other"]);
    assert!(conflicts(&root, "main", "moe/x"));
}

#[test]
fn the_tests_of_a_round_are_read_from_their_log() {
    let mut r = rig(false);
    let id = r.card;
    store::with("test: end", move |db| db.end_round(id, STOPPED));
    let (root, wt, head) = (r.wt.clone(), r.wt.clone(), r.head());
    std::fs::create_dir_all(wt.join(".moe")).unwrap();
    std::fs::write(wt.join(".moe/worktree.toml"), "gate_steps_on = true\ngate_steps = [[\"wasm: true\", \"linux@l: true\"], [\"test: true\"], [\"bins: true\"]]\n").unwrap();
    begin(id, &root, &wt, "Feito.");
    let states = || store::with("tests", |db| db.round_tests(id)).unwrap().into_iter().map(|t| (t.name, t.state, t.secs)).collect::<Vec<_>>();
    assert_eq!(states().iter().map(|t| (t.0.as_str(), t.1.as_str())).collect::<Vec<_>>(), [("wasm", QUEUED), ("linux", QUEUED), ("test", QUEUED), ("bins", QUEUED)]);
    let names = tests_of(&GateConfig::read(&root, &wt));
    let log = r._dir.join("gate.log");
    std::fs::write(&log, "[moe-gate-step] wasm 12 0\n[moe-gate-step] linux 9 0\nboom\n[moe-gate-step] test 40 1\n").unwrap();
    tests_ended(id, &head, &names, false, &format!("FAIL\nlog: {}", log.display()), 61);
    let now = states();
    assert_eq!(now.iter().map(|t| t.1.as_str()).collect::<Vec<_>>(), [PASSED, PASSED, FAILED, CANCELLED]);
    assert_eq!(now[2].2, Some(40));
    let card = r.card();
    r.h.round_left(card.id);
    assert_eq!(r.rounds().last().map(String::as_str), Some(TESTS));
}
