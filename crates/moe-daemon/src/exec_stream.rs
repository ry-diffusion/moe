//! The `exec` stream kind (ADR 0206, card MOE-1385): a command of the person's own Moe on another computer of theirs, with its input, its
//! output and its errors apart, as `ssh host command` has them. It needs the control scope, like a terminal, and starts as a session of `ssh`
//! does: in the person's home, with an environment of its own and nothing of this process's.
//!
//! Whatever ends the stream (its client, a revoke, the line, this process) ends the command: its input is closed first, which is how the script
//! of a task knows (`moe_host::run_task::remote`), and what is still there after [`GRACE`] is killed with its group.

use std::collections::VecDeque;
use std::io::Write as _;
use std::os::unix::process::CommandExt as _;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use moe_proto::exec::{EXEC_WINDOW, HEAD, Part, Parts};

use crate::streams::{Backend, Read};

/// How long a command has to end by itself once its input was closed.
const GRACE: Duration = Duration::from_secs(5);
const PIECE: usize = 16 * 1024;
/// Where `git`, `rsync` and a shell are, before the person's own profile says more.
const PATH: &str = "/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin";

/// What the command said and was not sent yet. It never has much more than a window: then the command waits, as at a full pipe.
#[derive(Default)]
struct Said {
    now: Mutex<Words>,
    room: Condvar,
}

#[derive(Default)]
struct Words {
    bytes: VecDeque<u8>,
    /// The last part is there.
    all: bool,
    /// Nobody reads any more: what is said goes nowhere, and who says it can end.
    shut: bool,
}

impl Said {
    fn hold(&self) -> MutexGuard<'_, Words> {
        self.now.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn say(&self, part: &Part) {
        let mut now = self.hold();
        while now.bytes.len() >= EXEC_WINDOW as usize && !now.shut {
            now = self.room.wait(now).unwrap_or_else(PoisonError::into_inner);
        }
        if !now.shut {
            now.bytes.extend(part.encode());
            now.all = matches!(part, Part::Ends(_));
        }
    }
}

struct Running {
    pid: u32,
    /// `None` once there is no more input.
    input: Option<Sender<Vec<u8>>>,
    /// The sizes of what the command took.
    took: Receiver<usize>,
    over: Arc<Mutex<bool>>,
}

/// One command. What it runs is the first thing its client says.
#[derive(Default)]
pub struct Exec {
    came: Parts,
    said: Arc<Said>,
    runs: Option<Running>,
    took: usize,
    bad: bool,
}

impl Exec {
    fn start(&mut self, line: &str) -> std::io::Result<()> {
        let var = |name: &str| std::env::var_os(name).unwrap_or_default();
        let home = std::env::home_dir().unwrap_or_else(|| "/".into());
        let mut child = Command::new("/bin/sh")
            .args(["-c", line])
            .env_clear()
            .env("HOME", &home)
            .env("USER", var("USER"))
            .env("LOGNAME", var("USER"))
            .env("SHELL", var("SHELL"))
            .env("LANG", std::env::var_os("LANG").unwrap_or_else(|| "C.UTF-8".into()))
            .env("TMPDIR", std::env::temp_dir())
            .env("PATH", PATH)
            .current_dir(home)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let pid = child.id();
        let (input, feeds) = channel::<Vec<u8>>();
        let (tells, took) = channel();
        let over = Arc::new(Mutex::new(false));
        if let Some(mut stdin) = child.stdin.take() {
            thread("moe-exec-in", move || {
                for piece in feeds {
                    // A command that reads no more is not one that failed.
                    let _ = stdin.write_all(&piece);
                    let _ = tells.send(piece.len());
                }
            })?;
        }
        let out = child.stdout.take().map(|p| pours(p, self.said.clone(), Part::Out)).transpose()?;
        let err = child.stderr.take().map(|p| pours(p, self.said.clone(), Part::Err)).transpose()?;
        let (said, ended) = (self.said.clone(), over.clone());
        thread("moe-exec-end", move || {
            for pour in [out, err].into_iter().flatten() {
                let _ = pour.join();
            }
            let code = ends(&mut child);
            *ended.lock().unwrap_or_else(PoisonError::into_inner) = true;
            said.say(&Part::Ends(code));
            tracing::info!(pid, code, "a command of another computer of the account ended");
        })?;
        tracing::info!(pid, "a command of another computer of the account started");
        self.runs = Some(Running { pid, input: Some(input), took, over });
        Ok(())
    }

    fn heard(&mut self) {
        loop {
            let part = match self.came.next() {
                Ok(Some(part)) => part,
                Ok(None) => return,
                Err(_) => return self.bad = true,
            };
            self.took += HEAD;
            match (part, &mut self.runs) {
                (Part::Run(line), None) => {
                    self.took += line.len();
                    if let Err(e) = self.start(&line) {
                        tracing::warn!(error = %e, "a command of another computer did not start");
                        self.said.say(&Part::Err(format!("moe: it did not start: {e}\n").into_bytes()));
                        self.said.say(&Part::Ends(255));
                    }
                }
                (Part::In(bytes), Some(Running { input, .. })) => {
                    let n = bytes.len();
                    if input.as_ref().is_none_or(|input| input.send(bytes).is_err()) {
                        self.took += n;
                    }
                }
                (Part::InEnds, Some(runs)) => runs.input = None,
                _ => return self.bad = true,
            }
        }
    }
}

fn thread(name: &str, does: impl FnOnce() + Send + 'static) -> std::io::Result<std::thread::JoinHandle<()>> {
    std::thread::Builder::new().name(name.into()).spawn(does)
}

fn pours(mut from: impl std::io::Read + Send + 'static, to: Arc<Said>, part: fn(Vec<u8>) -> Part) -> std::io::Result<std::thread::JoinHandle<()>> {
    thread("moe-exec-out", move || {
        let mut piece = [0; PIECE];
        while let Ok(n @ 1..) = from.read(&mut piece) {
            to.say(&part(piece[..n].to_vec()));
        }
    })
}

/// Its exit code, or 128 and the signal, as a shell says it.
fn ends(child: &mut Child) -> i32 {
    use std::os::unix::process::ExitStatusExt as _;
    child.wait().map_or(255, |s| s.code().or_else(|| s.signal().map(|n| 128 + n)).unwrap_or(255))
}

impl Backend for Exec {
    fn write(&mut self, data: &[u8]) {
        self.came.push(data);
        self.heard();
    }

    fn read(&mut self, max: usize) -> Read {
        if self.bad {
            return Read::Done(Some("not an exec stream".into()));
        }
        let mut now = self.said.hold();
        let n = max.min(now.bytes.len());
        if n == 0 {
            return if now.all { Read::Done(None) } else { Read::Idle };
        }
        let data = now.bytes.drain(..n).collect();
        self.said.room.notify_all();
        Read::Data(data)
    }

    fn consumed(&mut self) -> usize {
        let took: usize = self.runs.iter().flat_map(|r| r.took.try_iter()).sum();
        took + std::mem::take(&mut self.took)
    }
}

impl Drop for Exec {
    fn drop(&mut self) {
        self.said.hold().shut = true;
        self.said.room.notify_all();
        let Some(Running { pid, input, over, .. }) = self.runs.take() else { return };
        drop(input);
        let _ = thread("moe-exec-stop", move || {
            let end = Instant::now() + GRACE;
            while Instant::now() < end {
                if *over.lock().unwrap_or_else(PoisonError::into_inner) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            tracing::warn!(pid, "a command of another computer did not end by itself");
            let _ = Command::new("/bin/kill").args(["-KILL", "--", &format!("-{pid}")]).status();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything it says after it was told this, until it is over.
    fn says(exec: &mut Exec, parts: &[Part]) -> (Vec<u8>, Vec<u8>, i32) {
        for part in parts {
            exec.write(&part.encode());
        }
        let (mut came, mut out, mut err, mut code) = (Parts::default(), Vec::new(), Vec::new(), None);
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            assert!(Instant::now() < end, "it did not end: {code:?}");
            match exec.read(PIECE) {
                Read::Data(d) => came.push(&d),
                Read::Idle => std::thread::sleep(Duration::from_millis(2)),
                Read::Done(why) => {
                    assert_eq!(why, None);
                    return (out, err, code.unwrap());
                }
            }
            while let Some(part) = came.next().unwrap() {
                match part {
                    Part::Out(b) => out.extend(b),
                    Part::Err(b) => err.extend(b),
                    Part::Ends(n) => code = Some(n),
                    other => panic!("{other:?}"),
                }
            }
        }
    }

    #[test]
    fn a_command_has_its_input_and_says_its_output_its_errors_and_its_code_apart() {
        let all: Vec<u8> = (0..=255).cycle().take(3 * EXEC_WINDOW as usize).collect();
        let mut parts = vec![Part::Run("cat; echo said >&2; exit 7".into())];
        parts.extend(all.chunks(PIECE).map(|c| Part::In(c.to_vec())));
        parts.push(Part::InEnds);
        let mut exec = Exec::default();
        let (out, err, code) = says(&mut exec, &parts);
        assert!(out == all, "{} of {}", out.len(), all.len());
        assert_eq!((err.as_slice(), code), (&b"said\n"[..], 7));
        let sent: usize = parts.iter().map(|p| p.encode().len()).sum();
        assert_eq!(exec.consumed(), sent, "all of it is given back as credit");
    }

    #[test]
    fn it_starts_at_home_with_nothing_of_this_process_in_its_environment() {
        let (out, _, code) = says(&mut Exec::default(), &[Part::Run("pwd; env".into()), Part::InEnds]);
        let out = String::from_utf8(out).unwrap();
        assert_eq!(code, 0);
        assert!(out.starts_with(&format!("{}\n", std::env::home_dir().unwrap().canonicalize().unwrap().display())), "{out}");
        assert!(!out.contains("CARGO"), "{out}");
    }

    #[test]
    fn what_is_not_a_command_ends_the_stream_and_runs_nothing() {
        for bad in [Part::InEnds.encode(), Part::Out(vec![1]).encode(), b"?\0\0\0\0".to_vec()] {
            let mut exec = Exec::default();
            exec.write(&bad);
            assert!(matches!(exec.read(PIECE), Read::Done(Some(_))) && exec.runs.is_none());
        }
    }

    /// The way the script of a task ends when its run is cancelled: its input closes, and it ends what it started.
    #[test]
    fn when_the_stream_ends_the_command_does_too_and_says_nothing_to_nobody() {
        let left = moe_tmp::TempPath::dir("exec-1385");
        let mark = left.path().join("mark");
        let mut exec = Exec::default();
        exec.write(&Part::Run(format!("exec 3<&0; (cat <&3 >/dev/null; echo ended > '{}'; kill $$) & yes", mark.display())).encode());
        while !matches!(exec.read(PIECE), Read::Data(_)) {}
        let (pid, over) = exec.runs.as_ref().map(|r| (r.pid, r.over.clone())).unwrap();
        drop(exec);
        let end = Instant::now() + GRACE + Duration::from_secs(5);
        while !*over.lock().unwrap() {
            assert!(Instant::now() < end, "{pid} is still there");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(std::fs::read_to_string(&mark).unwrap(), "ended\n");
    }
}
