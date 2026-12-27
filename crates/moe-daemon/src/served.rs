//! The pages that programs under Moe serve are views (card MOE-1352, `docs/specs/2026-12-27-views-are-made-by-what-runs.md`): `vitest --ui`,
//! Vite, Storybook. Nobody asks for one: it is there while its program listens, and it is drawn only when somebody looks.

use std::collections::HashMap;
use std::io::{Read as _, Write as _};
use std::net::{TcpStream, ToSocketAddrs as _};
use std::sync::Arc;
use std::time::{Duration, Instant};

use moe_core::web::agent_address;

use crate::ports::{Offer, Ports};
use crate::views::Views;

const TURN: Duration = Duration::from_secs(1);
/// A server listens before it has a page: it is asked this many times.
const TRIES: u32 = 8;
const CONNECT: Duration = Duration::from_millis(500);
const ANSWER: Duration = Duration::from_secs(3);
/// Enough of a page for its title.
const HEAD: u64 = 64 * 1024;
/// Where a program has its page, when it is not at the root of its server.
const PLACES: [&str; 2] = ["/", "/__vitest__/"];
const TITLE: usize = 80;

/// What a server answered with a page.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Page {
    place: &'static str,
    title: String,
}

/// Looks for them on a thread of its own, until the views are let go.
pub fn watch(views: &Arc<Views>, ports: Arc<Ports>) {
    let views = Arc::downgrade(views);
    let work = move || {
        let mut seen = Seen::default();
        while let Some(views) = views.upgrade() {
            seen.turn(&ports.refresh(false).0, &views, page_of);
            drop(views);
            std::thread::sleep(TURN);
        }
    };
    if let Err(e) = std::thread::Builder::new().name("moe-served".into()).spawn(work) {
        tracing::error!(error = %e, "no thread to look for the pages of programs");
    }
}

/// The servers there are, by port and process: how many times one was asked, or that it has nothing more to say.
#[derive(Default)]
struct Seen(HashMap<(u16, u32), Option<u32>>);

impl Seen {
    fn turn(&mut self, offers: &[Offer], views: &Views, page_of: impl Fn(u16) -> Option<Page>) {
        self.0.retain(|(port, pid), _| {
            let stays = offers.iter().any(|o| (o.port, o.pid) == (*port, *pid));
            if !stays {
                views.unserve(*port);
            }
            stays
        });
        for o in offers {
            let asked = self.0.entry((o.port, o.pid)).or_insert(Some(0));
            let Some(times) = asked else { continue };
            *times += 1;
            let done = *times >= TRIES;
            if let Some(page) = page_of(o.port) {
                let title = if page.title.is_empty() { o.process.clone() } else { page.title };
                views.serve(o.port, &format!("http://localhost:{}{}", o.port, page.place), title, o.session.clone());
                *asked = None;
            } else if done {
                // A database, or an API: not something to look at.
                *asked = None;
            }
        }
    }
}

fn page_of(port: u16) -> Option<Page> {
    // Not a debugger's.
    agent_address(&format!("localhost:{port}")).ok()?;
    PLACES.into_iter().find_map(|place| {
        let title = ask(port, place)?;
        Some(Page { place, title })
    })
}

/// The title of the page there, which may be empty. `None`: there is no page.
fn ask(port: u16, place: &str) -> Option<String> {
    // By its name: a server may be on one of the two addresses only.
    let mut all = ("localhost", port).to_socket_addrs().ok()?;
    let mut tcp = all.find_map(|a| TcpStream::connect_timeout(&a, CONNECT).ok())?;
    let end = Instant::now() + ANSWER;
    tcp.set_read_timeout(Some(CONNECT)).ok()?;
    tcp.set_write_timeout(Some(CONNECT)).ok()?;
    // In one piece: a small server may read only once.
    let asks = format!("GET {place} HTTP/1.1\r\nHost: localhost:{port}\r\nAccept: text/html\r\nConnection: close\r\n\r\n");
    tcp.write_all(asks.as_bytes()).ok()?;
    let (mut got, mut piece) = (Vec::new(), [0; 4096]);
    while Instant::now() < end && (got.len() as u64) < HEAD {
        match tcp.read(&mut piece) {
            Ok(0) | Err(_) if !got.is_empty() => break,
            Ok(0) => return None,
            Ok(n) => got.extend_from_slice(&piece[..n]),
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) => {}
            Err(_) => return None,
        }
    }
    title_in(&String::from_utf8_lossy(&got))
}

/// Of an answer with a page, its title. One that sends elsewhere is a page too: the browser goes there.
fn title_in(answer: &str) -> Option<String> {
    let (head, body) = answer.split_once("\r\n\r\n")?;
    let mut lines = head.lines();
    let status: u16 = lines.next()?.split(' ').nth(1)?.parse().ok()?;
    let html = lines.any(|l| {
        let (name, value) = l.split_once(':').unwrap_or_default();
        name.eq_ignore_ascii_case("content-type") && value.trim_start().starts_with("text/html")
    });
    if !((200..300).contains(&status) && html || (300..400).contains(&status)) {
        return None;
    }
    let lower = body.to_ascii_lowercase();
    let from = lower.find("<title").and_then(|at| Some(at + lower[at..].find('>')? + 1));
    let title = from.and_then(|from| Some(&body[from..from + lower[from..].find("</title")?]));
    let words = title.unwrap_or_default().split_whitespace().collect::<Vec<_>>().join(" ");
    Some(words.chars().filter(|c| !c.is_control()).take(TITLE).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::views::{Engine, Source};

    struct NoEngine;

    impl Source for NoEngine {
        fn ready(&self) -> bool {
            false
        }
        fn start(&self) -> Result<Arc<dyn Engine>, String> {
            Err("no engine".into())
        }
    }

    fn offer(port: u16, pid: u32) -> Offer {
        Offer { port, pid, process: "node".into(), session: Some("s1".into()) }
    }

    #[test]
    fn a_program_that_serves_a_page_is_a_view_while_it_runs() {
        let views = Views::new(Box::new(NoEngine));
        let mut seen = Seen::default();
        let page = |title: &str, place| Page { place, title: title.into() };
        let of = |port| match port {
            51204 => Some(page("Vitest", "/__vitest__/")),
            3000 => Some(page("", "/")),
            _ => None,
        };
        let offers = [offer(51204, 7), offer(3000, 8), offer(5432, 9)];
        for _ in 0..TRIES + 2 {
            seen.turn(&offers, &views, of);
        }
        let all = views.list();
        let said: Vec<_> = all.iter().map(|v| (v.title.as_str(), v.url.as_str(), v.session_id.as_deref(), v.blocked)).collect();
        // It is there with no engine too, and says that it cannot be opened.
        assert_eq!(said, [("Vitest", "http://localhost:51204/__vitest__/", Some("s1"), true), ("node", "http://localhost:3000/", Some("s1"), true)]);
        // The person closes one: it does not come back until its program starts again.
        assert!(views.close(all[1].view));
        seen.turn(&offers, &views, of);
        assert_eq!(views.list().len(), 1);
        seen.turn(&[offer(51204, 7), offer(3000, 10)], &views, of);
        assert_eq!(views.list().len(), 2);
        seen.turn(&[], &views, of);
        assert!(views.list().is_empty(), "they went with their programs");
    }

    #[test]
    fn a_server_is_asked_again_until_its_page_is_there_and_then_no_more() {
        let views = Views::new(Box::new(NoEngine));
        let (mut seen, asked) = (Seen::default(), std::cell::Cell::new(0));
        let late = |_| {
            asked.set(asked.get() + 1);
            (asked.get() == 3).then(|| Page { place: "/", title: "Loja".into() })
        };
        for _ in 0..6 {
            seen.turn(&[offer(3000, 1)], &views, late);
        }
        assert_eq!((asked.get(), views.list().len()), (3, 1));
        asked.set(10);
        for _ in 0..40 {
            seen.turn(&[offer(5432, 2)], &views, late);
        }
        assert_eq!(asked.get(), 10 + TRIES as i32);
    }

    #[test]
    fn only_an_answer_with_a_page_has_a_title() {
        let html = "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n\r\n";
        assert_eq!(title_in(&format!("{html}<html><head><TITLE data-x>\n  Minha\tloja </title>")).as_deref(), Some("Minha loja"));
        assert_eq!(title_in(&format!("{html}<p>oi")).as_deref(), Some(""));
        assert_eq!(title_in("HTTP/1.1 302 Found\r\nLocation: /app\r\n\r\n").as_deref(), Some(""));
        for no in ["HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n\r\n{}", "HTTP/1.1 404 Not Found\r\nContent-Type: text/html\r\n\r\n<title>x</title>", "+PONG\r\n", ""] {
            assert_eq!(title_in(no), None, "{no:?}");
        }
    }

    #[test]
    fn a_real_server_is_asked() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        let answers = std::thread::spawn(move || {
            // The first has nothing at the root.
            for answer in ["HTTP/1.1 404 Not Found\r\n\r\n", "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<title>Vitest</title>"] {
                let (mut tcp, _) = server.accept().unwrap();
                let mut asked = [0; 512];
                let n = tcp.read(&mut asked).unwrap();
                assert!(asked[..n].starts_with(b"GET /"));
                tcp.write_all(answer.as_bytes()).unwrap();
            }
        });
        assert_eq!(page_of(port), Some(Page { place: "/__vitest__/", title: "Vitest".into() }));
        answers.join().unwrap();
        assert_eq!(page_of(port), None, "nobody listens");
        assert_eq!(page_of(9229), None, "a debugger's port is not asked");
    }
}
