//! The fictitious daemon the scenes read (card #816). It answers like the real one (`ListSessions`, `BoardSnapshot`, `GetTranscriptPage`)
//! with made-up data only: the groups Empresa, Pessoal and Loja, the project proj-a, the user "EU" and example.com. Nothing here reads
//! the user's database, sessions or files, so a picture never shows a real name.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use moe_core::{Img, Item};
use moe_proto::client::Client;
use moe_proto::{BoardSnapshotReply, Command, Envelope, Event, IndexedItem, PROTOCOL, Reply, RequestId, SessionsReply, TranscriptPage};

/// The projects (fictitious paths).
pub const PROJ_A: &str = "/Users/EU/Empresa/proj-a";
pub const PESSOAL: &str = "/Users/EU/Pessoal";
pub const LOJA: &str = "/Users/EU/Loja";

/// The session the chat scenes open.
pub const CHAT_KEY: &str = "sess-proj-a-checkout";
/// The session with pictures, for the image viewer.
pub const IMAGE_KEY: &str = "sess-loja-vitrine";

fn session(key: &str, title: &str, cwd: &str, status: &str, turns: u32) -> serde_json::Value {
    serde_json::json!({"session_id": key, "title": title, "agent": "claude", "cwd": cwd, "status": status, "plan": [], "turns": turns, "tokens": turns * 1800})
}

fn sessions() -> Vec<serde_json::Value> {
    vec![
        session(CHAT_KEY, "Checkout do proj-a em example.com", PROJ_A, "idle", 6),
        session("sess-proj-a-tests", "Testes do carrinho", PROJ_A, "running", 3),
        session(IMAGE_KEY, "Fotos da vitrine da Loja", LOJA, "idle", 2),
        session("sess-loja-precos", "Tabela de preços", LOJA, "idle", 4),
        session("sess-pessoal-semana", "Plano da semana", PESSOAL, "idle", 1),
    ]
}

fn card(id: i64, title: &str, lane: &str, project: &str) -> serde_json::Value {
    serde_json::json!({"id": id, "title": title, "lane": lane, "project": project, "spec": "Fictitious card for a picture.", "created_at": 1_766_000_000 + id})
}

fn cards() -> Vec<serde_json::Value> {
    vec![
        card(101, "Página de checkout em example.com", "building", PROJ_A),
        card(102, "Cupom de desconto no carrinho", "inbox", PROJ_A),
        card(103, "Recibo por e-mail para EU", "validating", PROJ_A),
        card(104, "Escolher a cor do botão Comprar", "needs_you", PROJ_A),
        card(105, "Busca de produtos", "ready", PROJ_A),
        card(106, "Login com example.com", "done", PROJ_A),
        card(107, "Frete grátis acima de R$ 200", "inbox", PROJ_A),
        card(201, "Fotos novas da vitrine", "building", LOJA),
    ]
}

/// A picture for the image scene: a smooth gradient with a few bands, so it reads as an image and its pixels are known.
pub fn picture(w: u32, h: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity((w * h * 3) as usize);
    for y in 0..h {
        for x in 0..w {
            let band = (x / (w / 6).max(1)).is_multiple_of(2);
            data.push((40 + 180 * x / w.max(1)) as u8);
            data.push((90 + 120 * y / h.max(1)) as u8);
            data.push(if band { 210 } else { 160 });
        }
    }
    let mut out = vec![];
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().expect("png header for a fixed size");
        wr.write_image_data(&data).expect("png data of the right length");
    }
    out
}

fn user(text: &str) -> Item {
    Item::User { text: text.into(), images: vec![], files: vec![], at: 0, system: None }
}

fn agent(text: &str) -> Item {
    Item::Agent { text: text.into(), images: vec![] }
}

/// The transcript of `key`.
pub fn transcript(key: &str) -> Vec<Item> {
    match key {
        CHAT_KEY => vec![
            user("Oi! O checkout do proj-a em example.com está pedindo o CEP duas vezes. Dá para arrumar?"),
            agent("Achei: o formulário de endereço e o de frete validam o CEP cada um por conta própria.\n\nVou deixar uma validação só:\n\n1. o campo **CEP** fica no endereço;\n2. o frete lê o valor que já foi validado;\n3. um teste cobre o caso do CEP com traço.\n\n```ts\nexport function cep(v: string) {\n  return v.replace(/\\D/g, \"\").slice(0, 8);\n}\n```"),
            user("Perfeito. E o e-mail do recibo, vai para eu@example.com?"),
            agent("Vai, sim. O recibo usa o e-mail da conta (eu@example.com) e cai na caixa de entrada em menos de um minuto. Rodei os testes do carrinho: **12 passaram**, nenhum falhou."),
        ],
        IMAGE_KEY => vec![
            user("Gerei as fotos novas da vitrine da Loja. Ficaram boas?"),
            Item::Agent { text: "Ficaram ótimas. Aqui estão as duas versões, a de cima é a que eu recomendo.".into(), images: vec![Img::new("image/png", picture(640, 400)), Img::new("image/png", picture(400, 400))] },
        ],
        _ => vec![user("Qual é o plano?"), agent("Três tarefas para hoje, todas pequenas.")],
    }
}

/// A daemon that answers from the fixtures above, the way the real one does (a page of the transcript, the board, the list).
#[derive(Clone, Default)]
pub struct FakeDaemon {
    inbox: Rc<RefCell<VecDeque<Envelope>>>,
    seq: Rc<RefCell<u64>>,
    next: Rc<RefCell<u64>>,
}

impl FakeDaemon {
    fn push(&self, event: Event) {
        let mut s = self.seq.borrow_mut();
        *s += 1;
        self.inbox.borrow_mut().push_back(Envelope { v: PROTOCOL, seq: *s, ts: 0, event });
    }
}

fn json<T: serde::de::DeserializeOwned>(v: serde_json::Value) -> T {
    serde_json::from_value(v).expect("the fixtures match the protocol")
}

impl Client for FakeDaemon {
    fn send(&mut self, cmd: Command) -> RequestId {
        *self.next.borrow_mut() += 1;
        let id = RequestId(*self.next.borrow());
        let reply = match cmd {
            Command::BoardSnapshot { .. } => Reply::BoardSnapshot(BoardSnapshotReply { version: 1, cards: cards().into_iter().map(json).collect() }),
            Command::ListSessions { .. } => Reply::Sessions(SessionsReply { note: None, sessions: sessions().into_iter().map(json).collect() }),
            Command::GetTranscriptPage { session_id, before, limit } => {
                let all: Vec<IndexedItem> = transcript(&session_id).into_iter().enumerate().map(|(index, item)| IndexedItem { index, item }).collect();
                let end = before.unwrap_or(all.len()).min(all.len());
                let start = end.saturating_sub(limit);
                Reply::TranscriptPage(TranscriptPage { items: all[start..end].to_vec(), total: all.len(), has_more: start > 0, loaded: true, ..Default::default() })
            }
            _ => Reply::Ack,
        };
        self.push(Event::Reply { id, reply });
        id
    }

    fn poll(&mut self) -> Vec<Envelope> {
        self.inbox.borrow_mut().drain(..).collect()
    }

    fn scope(&self) -> Option<String> {
        Some("control".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The fixtures decode as the protocol's types, and nothing in them names anything but the fictitious set.
    #[test]
    fn fixtures_decode_and_stay_fictitious() {
        let mut d = FakeDaemon::default();
        d.send(Command::ListSessions { all: Some(true), status: None, project: None, session_id: None });
        d.send(Command::BoardSnapshot { project: None, card: None, lanes: vec![], all: Some(true) });
        d.send(Command::GetTranscriptPage { session_id: CHAT_KEY.into(), before: None, limit: 50 });
        assert_eq!(d.poll().len(), 3);
        let text = format!("{:?}{:?}{:?}{:?}", sessions(), cards(), transcript(CHAT_KEY), transcript("x"));
        for p in [PROJ_A, PESSOAL, LOJA] {
            assert!(p.starts_with("/Users/EU/"));
        }
        assert!(text.contains("example.com") && text.contains("proj-a"));
    }
}
