//! The made-up review of one issue (MOE-1592): its rounds, the files of its branch and the words on its lines, for the scenes of the page
//! in parts. The names and the code are invented.

use moe_proto::{
    CardChanges, CardComment, CardFile, CardLanded, CardLog, CardLogEntry, CardMissing,
    CardReviews, CardTalk, CardView, Command, FileDiff, Lane, Reason, Reply, ReviewRound,
    ReviewTest, ReviewVerdict, TestLog,
};

use super::ago;

/// The issue of the board these are of.
pub const CARD: i64 = 12;

const HEAD: &str = "7be02d1aa4c9";
pub(crate) const FILE: &str = "carrinho/cupom.ts";
/// The lines of the large difference.
pub const LARGE: usize = 5_000;

const DIFF: &str = "diff --git a/carrinho/cupom.ts b/carrinho/cupom.ts
--- a/carrinho/cupom.ts
+++ b/carrinho/cupom.ts
@@ -11,5 +11,7 @@ export function aplicaCupom
 export function aplicaCupom(carrinho, cupom) {
   if (cupom.codigo !== \"FRETE\") return carrinho
-  const total = soma(carrinho.itens)
+  const total = soma(carrinho.itens) + carrinho.frete
+  if (total < 150) return carrinho
+  if (carrinho.entrega === \"expressa\") return carrinho
   return { ...carrinho, frete: 0 }
 }
";

/// What the Host of a scene answers about the issue.
#[derive(Clone)]
pub(crate) struct Made {
    pub reviews: CardReviews,
    pub changes: CardChanges,
    pub talk: CardTalk,
    /// What the log of the card has besides its usual lines.
    pub log: Vec<CardLogEntry>,
    pub diff: String,
    pub card: fn(&mut CardView),
}

impl Made {
    pub(crate) fn answer(&self, cmd: &Command) -> Option<Reply> {
        match cmd {
            Command::GetCardReviews { card: CARD } => Some(self.reviews.clone().into()),
            Command::GetCardChanges { card: CARD } => Some(self.changes.clone().into()),
            Command::GetCardLog { card: CARD } => {
                let moved = CardLogEntry {
                    at: ago(90),
                    kind: "move".into(),
                    text: "inbox → building".into(),
                    who: "orchestrator".into(),
                    name: String::new(),
                };
                let words = "O cupom entra no carrinho e some quando o total cai.\n\n- Testes: 2 de 2.\n- Não vi no telefone.";
                let gave = CardLogEntry {
                    at: ago(41),
                    kind: "move".into(),
                    text: format!("building → validating: {words}"),
                    who: "agent".into(),
                    name: "Lia".into(),
                };
                let entries = [moved, gave]
                    .into_iter()
                    .chain(self.log.iter().cloned())
                    .collect();
                Some(
                    CardLog {
                        card: CARD,
                        entries,
                    }
                    .into(),
                )
            }
            Command::GetCardDiff { card: CARD, path } => Some(
                FileDiff {
                    path: path.clone(),
                    text: self.diff.clone(),
                    truncated: false,
                }
                .into(),
            ),
            Command::GetTestLog {
                card: CARD, test, ..
            } => Some(
                TestLog {
                    text: format!("rodando {test}\nesperava R$ 0,00, veio R$ 15,00\nfalhou"),
                    truncated: false,
                }
                .into(),
            ),
            _ => None,
        }
    }
}

fn verdict(who: &str, name: &str, verdict: &str, line: &str) -> ReviewVerdict {
    ReviewVerdict {
        who: who.into(),
        name: name.into(),
        verdict: verdict.into(),
        line: line.into(),
        ..ReviewVerdict::default()
    }
}

fn test(name: &str, state: &str, secs: i64, why: &[&str]) -> ReviewTest {
    ReviewTest {
        name: name.into(),
        state: state.into(),
        secs: (state != "queued").then_some(secs),
        commit: HEAD.into(),
        log: "x".into(),
        why: why.iter().map(|w| w.to_string()).collect(),
    }
}

fn passed() -> Vec<ReviewTest> {
    vec![
        test("clippy", "passed", 41, &[]),
        test("test", "passed", 128, &[]),
    ]
}

fn missing(what: &str, reason: Reason) -> CardMissing {
    CardMissing {
        what: what.into(),
        reason,
        text: what.into(),
    }
}

fn round(
    n: i64,
    commit: &str,
    outcome: &str,
    reviews: Vec<ReviewVerdict>,
    tests: Vec<ReviewTest>,
) -> ReviewRound {
    ReviewRound {
        round: n,
        commit: commit.into(),
        said: String::new(),
        started_at: ago(70 - 30 * n),
        ended_at: (!outcome.is_empty()).then(|| ago(60 - 30 * n)),
        outcome: outcome.into(),
        reviews,
        tests,
    }
}

fn comment(
    id: i64,
    who: &str,
    text: &str,
    line: Option<i64>,
    quote: &str,
    mark: &str,
) -> CardComment {
    CardComment {
        id,
        at: ago(20 - id),
        who: who.into(),
        text: text.into(),
        state: "said".into(),
        round: Some(1),
        file: if line.is_some() {
            FILE.into()
        } else {
            String::new()
        },
        line,
        quote: quote.into(),
        mark: mark.into(),
        ..CardComment::default()
    }
}

fn talk() -> CardTalk {
    let mut open = comment(
        2,
        "reviewer",
        "O mínimo é sobre os produtos. Somando o frete, R$ 140 já ganha o cupom.",
        Some(13),
        "  const total = soma(carrinho.itens) + carrinho.frete",
        "open",
    );
    open.answer = String::new();
    let mut reply = comment(
        3,
        "agent",
        "Certo. Estou tirando o frete da conta.",
        None,
        "",
        "",
    );
    (reply.name, reply.reply_to) = ("Lia".into(), Some(2));
    let mut fixed = comment(
        4,
        "reviewer",
        "O carrinho vazio não pode ganhar o cupom.",
        None,
        "",
        "fixed",
    );
    fixed.answer = HEAD.into();
    let mut disagreed = comment(
        5,
        "reviewer",
        "Confira o mínimo também no pagamento.",
        None,
        "",
        "disagreed",
    );
    disagreed.answer = "O pagamento já confere. Repetir daria dois avisos.".into();
    let mut moved = comment(
        6,
        "reviewer",
        "Falta conferir o carrinho vazio.",
        Some(9),
        "  if (!carrinho) return",
        "open",
    );
    moved.round = Some(1);
    let person = comment(
        1,
        "person",
        "Vale só para entrega comum. A expressa continua paga.",
        None,
        "",
        "",
    );
    CardTalk {
        card: CARD,
        comments: vec![person, open, reply, fixed, disagreed, moved],
        members: vec![],
        impact: None,
    }
}

/// The issue as a worker left it: asked for a change, and with it again.
fn base() -> Made {
    let first = round(
        1,
        "a1f3c9e0b2",
        "changes",
        vec![verdict(
            "reviewer",
            "",
            "changes",
            "o cupom vale até com o carrinho vazio",
        )],
        passed(),
    );
    let second = round(
        2,
        HEAD,
        "",
        vec![
            verdict("reviewer", "", "changes", "2 comentários"),
            verdict("member", "risk", "refused", "aceita cupom vencido"),
            verdict("member", "engineering", "approved", ""),
            verdict("member", "ux", "", ""),
            verdict("adversary", "", "failed", "parou sem responder"),
        ],
        vec![
            test(
                "test",
                "failed",
                12,
                &[
                    "carrinho vazio não ganha cupom",
                    "esperava R$ 0,00, veio R$ 15,00",
                ],
            ),
            test("clippy", "passed", 41, &[]),
        ],
    );
    Made {
        reviews: CardReviews {
            card: CARD,
            rounds: vec![first, second],
            missing: vec![
                missing("tests", Reason::TestsMissing),
                missing("review", Reason::ReviewMissing),
                missing("comments", Reason::CommentsOpen),
                missing("read", Reason::NeedsRead),
            ],
            council: true,
            adversary: true,
        },
        changes: CardChanges {
            card: CARD,
            base: "main".into(),
            commit: HEAD.into(),
            files: vec![
                CardFile {
                    path: FILE.into(),
                    added: 3,
                    removed: 1,
                },
                CardFile {
                    path: "carrinho/cupom.test.ts".into(),
                    added: 12,
                    removed: 0,
                },
            ],
            truncated: false,
            landed: None,
        },
        talk: talk(),
        log: Vec::new(),
        diff: DIFF.into(),
        card: |c| {
            c.lane = Lane::Building;
            c.branch = Some("cards/exa-12".into());
        },
    }
}

fn all_approved(m: &mut Made) {
    let r = &mut m.reviews;
    let third = round(
        3,
        HEAD,
        "approved",
        vec![
            verdict("reviewer", "", "approved", ""),
            verdict("member", "engineering", "approved", ""),
        ],
        passed(),
    );
    r.rounds[1].outcome = "tests".into();
    r.rounds.push(third);
    r.missing.clear();
    for c in &mut m.talk.comments {
        if c.mark == "open" {
            c.mark = "closed".into();
        }
    }
    m.card = |c| {
        c.lane = Lane::Ready;
        c.branch = Some("cards/exa-12".into());
        c.worker = None;
    };
}

fn gate(minutes: i64, text: &str) -> CardLogEntry {
    CardLogEntry {
        at: ago(minutes),
        kind: "gate".into(),
        text: text.into(),
        ..CardLogEntry::default()
    }
}

/// The scene of this state.
pub(crate) fn made(state: &str) -> Made {
    let mut m = base();
    match state {
        "reviewing" => {
            let r = &mut m.reviews.rounds[1];
            r.reviews = vec![
                verdict("reviewer", "", "approved", ""),
                verdict("member", "ux", "", ""),
            ];
            r.tests = vec![
                test("clippy", "passed", 41, &[]),
                test("test", "running", 30, &[]),
            ];
            m.reviews.missing = vec![
                missing("lane", Reason::CardWrongLane),
                missing("tests", Reason::TestsMissing),
                missing("review", Reason::ReviewMissing),
            ];
            m.talk.comments.truncate(1);
            m.card = |c| {
                c.lane = Lane::Validating;
                c.branch = Some("cards/exa-12".into());
            };
        }
        "ready" | "conflict" | "merging" | "merge-failed" | "remote" => {
            all_approved(&mut m);
            match state {
                "conflict" => m.reviews.missing = vec![missing("conflict", Reason::MergeConflict)],
                "merging" => {
                    m.reviews.missing = vec![missing("busy", Reason::IntegrateBusy)];
                    m.log = vec![
                        gate(3, "integrate started base=a1b2c3 head=7be02d1"),
                        gate(
                            1,
                            "trilha rápida: a gate do integrate roda só o que o diff pode quebrar",
                        ),
                    ];
                }
                "merge-failed" => {
                    m.log = vec![
                        gate(9, "integrate started base=a1b2c3 head=7be02d1"),
                        gate(4, "integration failed: o teste do carrinho falhou na base"),
                        gate(4, "integrate finished"),
                    ];
                }
                _ => {}
            }
        }
        "landed" => {
            all_approved(&mut m);
            m.changes.landed = Some(CardLanded {
                commit: "9d4e2aa17c".into(),
                at: ago(30),
                version: "3.8.0".into(),
            });
            m.card = |c| {
                c.lane = Lane::Done;
                c.branch = Some("cards/exa-12".into());
                c.worker = None;
            };
        }
        "no-tests" => {
            for r in &mut m.reviews.rounds {
                r.tests.clear();
            }
            m.reviews.missing.retain(|m| m.what != "tests");
        }
        "disagreement" => {
            let r = &mut m.reviews.rounds[1];
            r.outcome = "person".into();
            m.card = |c| {
                c.lane = Lane::NeedsYou;
                c.branch = Some("cards/exa-12".into());
                c.worker = None;
            };
        }
        "refused" => {
            let r = &mut m.reviews.rounds[1];
            r.outcome = "refused".into();
            m.reviews.missing = vec![missing("lane", Reason::CardWrongLane)];
            m.card = |c| {
                c.lane = Lane::Inbox;
                c.draft = true;
                c.worker = None;
            };
        }
        "no-code" => {
            m.changes.files.clear();
            m.changes.commit = String::new();
            m.talk.comments.truncate(1);
        }
        "large" => {
            let mut text = format!("diff --git a/{FILE} b/{FILE}\n@@ -1,{LARGE} +1,{LARGE} @@\n");
            for n in 0..LARGE {
                let sign = if n % 7 == 0 { '+' } else { ' ' };
                text.push_str(&format!(
                    "{sign}  const item{n} = soma(carrinho.itens) // linha {n}\n"
                ));
            }
            m.diff = text;
            m.changes.files[0].added = 715;
        }
        _ => {}
    }
    m
}

/// The words of the card these are of.
pub(crate) fn dress(c: &mut CardView, made: &Made) {
    c.title = "Cupom de frete grátis no carrinho".into();
    c.spec = "Frete grátis com o cupom FRETE em compras acima de R$ 150. Não soma com outro cupom."
        .into();
    c.note = String::new();
    c.frames.clear();
    (made.card)(c);
}
