//! A command on another computer of the account, over Moe's own line (ADR 0206): [`Line`] is one `exec` stream as whoever has a client of a Moe
//! sees it, and [`main`] is a program that is called as `ssh` is, for the script of a task, `git` and `rsync`.

use std::collections::VecDeque;
use std::io::{Read as _, Write as _};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::time::{Duration, Instant};

use moe_proto::client::{Client as _, Link};
use moe_proto::exec::{EXEC_ON, EXEC_WINDOW, Part, Parts};
use moe_proto::mux::{ClientMux, Out};
use moe_proto::{Command, Event, Reply, RequestId};

use crate::ws_client::{WsClient, WsConfig};

/// How long the other computer has to answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(20);
const PIECE: usize = 16 * 1024;
/// What `ssh` ends with when it is `ssh` that failed.
const FAILED: i32 = 255;

pub enum Came {
    Data(Vec<u8>),
    Nothing,
    /// It is over, and why when it is not that the other side ended it.
    Over(Option<String>),
}

/// An `exec` stream on the Moe this client is of. Nothing here waits.
// shortcut: a run ends when this Moe starts again, for the line is of its process; a direct way of the runner's own when that is a nuisance.
pub struct Line {
    client: WsClient,
    mux: ClientMux,
    asked: RequestId,
    stream: Option<u32>,
    since: Instant,
    waits: VecDeque<u8>,
    took: usize,
    why: Option<String>,
}

impl Line {
    /// `kind`: `exec`, or the one of another computer.
    pub fn open(to: WsConfig, kind: &str) -> Self {
        let mut client = WsClient::connect(to, None);
        let asked = client.send(Command::OpenStream { port: 0, kind: Some(kind.into()) });
        Self { client, mux: ClientMux::new(EXEC_WINDOW), asked, stream: None, since: Instant::now(), waits: VecDeque::new(), took: 0, why: None }
    }

    pub fn write(&mut self, bytes: &[u8]) {
        self.waits.extend(bytes);
        self.turn();
    }

    /// How much of what was written has left since the last time.
    pub fn took(&mut self) -> usize {
        std::mem::take(&mut self.took)
    }

    pub fn read(&mut self, most: usize) -> Came {
        self.turn();
        if let Some(stream) = self.stream {
            let data = self.mux.read(stream, most);
            if !data.is_empty() {
                return Came::Data(data);
            }
            if let Some(why) = self.mux.closed_reason(stream) {
                return Came::Over(why.map(str::to_string));
            }
        }
        self.why.clone().map_or(Came::Nothing, |why| Came::Over(Some(why)))
    }

    fn turn(&mut self) {
        // What is said of a stream came after its frames, and is told after them.
        let events = self.client.poll();
        for frame in self.client.frames() {
            if let Err(e) = self.mux.on_frame(frame) {
                self.why = Some(e.to_string());
            }
        }
        for env in events {
            match env.event {
                Event::Reply { id, reply: Reply::StreamOpened(opened) } if id == self.asked => {
                    self.mux.opened(opened.stream, opened.window);
                    self.stream = Some(opened.stream);
                }
                Event::Error { id: Some(id), error } if id == self.asked => self.why = Some(error.message),
                event => self.mux.on_event(&event),
            }
        }
        match (self.client.link(), self.stream) {
            (Link::Refused(why), _) => self.why = Some(format!("{why:?}")),
            // It connects again by itself, and the command is not there any more.
            (Link::Reconnecting { reason, .. }, Some(_)) => self.why = Some(format!("the line fell: {reason}")),
            (_, None) if self.since.elapsed() > ANSWERS_WITHIN => self.why = Some("that computer does not answer".into()),
            _ => {}
        }
        if let Some(stream) = self.stream {
            while !self.waits.is_empty() {
                let n = self.mux.write(stream, self.waits.as_slices().0).unwrap_or(0);
                if n == 0 {
                    break;
                }
                self.waits.drain(..n);
                self.took += n;
            }
        }
        for out in self.mux.take_out() {
            match out {
                Out::Frame(frame) => self.client.send_frame(frame),
                Out::Command(command) => {
                    self.client.send(command);
                }
            }
        }
    }
}

/// Runs a command on the other computer with this program's own input and outputs, and gives its exit code. `args` are as for `ssh`: options,
/// the target ([`super::remote::target_of`]) and the command.
pub fn main(args: &[String]) -> i32 {
    let mut rest = args.iter();
    let target = loop {
        match rest.next().map(String::as_str) {
            // The ones that say something more.
            Some("-o" | "-l" | "-p" | "-i" | "-F") => drop(rest.next()),
            Some(option) if option.starts_with('-') => {}
            other => break other,
        }
    };
    let line = rest.map(String::as_str).collect::<Vec<_>>().join(" ");
    let Some(id) = target.and_then(super::remote::id_of).filter(|_| !line.is_empty()) else {
        eprintln!("moe: a computer of the account and a command are needed");
        return FAILED;
    };
    run(crate::local::my_socket(), &format!("{EXEC_ON}{id}"), line)
}

/// [`main`], at the Moe that answers on `socket`.
pub fn run(socket: PathBuf, kind: &str, line: String) -> i32 {
    let mut there = Line::open(WsConfig::local(socket), kind);
    there.write(&Part::Run(line).encode());
    let (input, mut came, mut waits) = (reads(), Parts::default(), 0usize);
    let mut input = Some(input);
    loop {
        waits = waits.saturating_sub(there.took());
        // No more than a window waits here: the rest stays in whoever writes it.
        while let Some(from) = input.as_ref().filter(|_| waits < EXEC_WINDOW as usize) {
            let part = match from.try_recv() {
                Ok(bytes) => Part::In(bytes),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    input = None;
                    Part::InEnds
                }
            };
            let bytes = part.encode();
            waits += bytes.len();
            there.write(&bytes);
        }
        match there.read(PIECE) {
            Came::Data(bytes) => came.push(&bytes),
            Came::Nothing => std::thread::sleep(Duration::from_millis(5)),
            Came::Over(why) => {
                eprintln!("moe: {}", why.as_deref().unwrap_or("the command ended with no exit code"));
                return FAILED;
            }
        }
        loop {
            // Whoever reads this may be gone, as a pipe that broke: then there is nothing left to do here.
            let written = match came.next() {
                Ok(Some(Part::Out(bytes))) => std::io::stdout().write_all(&bytes).and_then(|()| std::io::stdout().flush()),
                Ok(Some(Part::Err(bytes))) => std::io::stderr().write_all(&bytes),
                Ok(Some(Part::Ends(code))) => return code,
                Ok(None) => break,
                Ok(Some(_)) | Err(_) => {
                    eprintln!("moe: what came is not of a command");
                    return FAILED;
                }
            };
            if written.is_err() {
                return FAILED;
            }
        }
    }
}

/// This program's input, a few pieces ahead.
fn reads() -> Receiver<Vec<u8>> {
    let (to, from) = sync_channel(4);
    let _ = std::thread::Builder::new().name("moe-line-in".into()).spawn(move || {
        let (mut stdin, mut piece) = (std::io::stdin().lock(), [0; PIECE]);
        while let Ok(n @ 1..) = stdin.read(&mut piece) {
            if to.send(piece[..n].to_vec()).is_err() {
                return;
            }
        }
    });
    from
}
