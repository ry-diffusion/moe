//! Terminal backend for Moe's side panel. No UI: the app renders [`Grid`].

mod raw;

pub use raw::RawPty;

pub use moe_core::term_keys::{key_bytes, key_bytes_mode};

use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, Msg, Notifier};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line, Point};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Term as AlacTerm, TermMode};
use alacritty_terminal::tty::{self, Options, Shell};
use alacritty_terminal::vte::ansi::{Color, NamedColor};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not open the pty: {0}")]
    Pty(#[from] std::io::Error),
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

/// The colour of a cell with none of its own.
pub const DEFAULT_FG: Rgb = Rgb { r: 0xe6, g: 0xe6, b: 0xe6 };

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub ch: char,
    pub fg: Rgb,
    /// `None` is the default background (transparent).
    pub bg: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    /// Not applied to fg/bg: the renderer swaps them.
    pub inverse: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Grid {
    pub rows: Vec<Vec<Cell>>,
    /// (row, col)
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
}

impl Grid {
    /// The screen as text, one line per row, trailing blanks trimmed.
    pub fn text(&self) -> String {
        let lines: Vec<String> = self
            .rows
            .iter()
            .map(|r| r.iter().map(|c| c.ch).collect::<String>().trim_end().to_owned())
            .collect();
        lines.join("\n")
    }
}

#[derive(Clone)]
struct Listener {
    changed: Arc<AtomicBool>,
    revision: Arc<AtomicU64>,
    exited: Arc<AtomicBool>,
    title: Arc<Mutex<Option<String>>>,
}

impl Listener {
    fn touch(&self) {
        self.revision.fetch_add(1, Ordering::AcqRel);
        self.changed.store(true, Ordering::Release);
    }
}

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        match event {
            Event::Wakeup | Event::Bell => self.touch(),
            Event::Title(t) => {
                *self.title.lock().unwrap() = Some(t);
                self.touch();
            }
            Event::ResetTitle => *self.title.lock().unwrap() = None,
            Event::Exit | Event::ChildExit(_) => {
                tracing::debug!("terminal child exited");
                self.exited.store(true, Ordering::Release);
                self.touch();
            }
            _ => {}
        }
    }
}

struct Size {
    rows: u16,
    cols: u16,
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows as usize
    }
    fn screen_lines(&self) -> usize {
        self.rows as usize
    }
    fn columns(&self) -> usize {
        self.cols as usize
    }
}

fn window_size(rows: u16, cols: u16) -> WindowSize {
    // Pixel size is unknown here; programs that ask get 0.
    WindowSize { num_lines: rows, num_cols: cols, cell_width: 0, cell_height: 0 }
}

pub struct Term {
    term: Arc<FairMutex<AlacTerm<Listener>>>,
    notifier: Notifier,
    listener: Listener,
    /// The shell's pid (Unix only: the `ConPTY` backend doesn't expose it), for resource accounting.
    pid: Option<u32>,
}

#[cfg(windows)]
fn default_shell() -> Shell {
    let on_path = |bin: &str| {
        std::env::var_os("PATH")
            .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(bin).is_file()))
    };
    for candidate in ["pwsh.exe", "powershell.exe"] {
        if on_path(candidate) {
            return Shell::new(candidate.into(), vec![]);
        }
    }
    let comspec = std::env::var("COMSPEC").unwrap_or_else(|_| "cmd.exe".into());
    Shell::new(comspec, vec![])
}

impl Term {
    /// Starts the user's login shell (`$SHELL -l`, falling back to /bin/zsh on Unix;
    /// PowerShell or `COMSPEC` on Windows) in `cwd`.
    pub fn spawn(cwd: &Path, rows: u16, cols: u16) -> Result<Term> {
        #[cfg(unix)]
        let shell = {
            let bin = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
            Shell::new(bin, vec!["-l".into()])
        };
        #[cfg(windows)]
        let shell = default_shell();
        Self::spawn_cmd(cwd, rows, cols, shell)
    }

    fn spawn_cmd(cwd: &Path, rows: u16, cols: u16, shell: Shell) -> Result<Term> {
        let (rows, cols) = (rows.max(1), cols.max(1));
        let listener = Listener {
            changed: Arc::default(),
            revision: Arc::default(),
            exited: Arc::default(),
            title: Arc::default(),
        };
        let mut env = std::collections::HashMap::new();
        env.insert("TERM".to_owned(), "xterm-256color".to_owned());
        env.insert("COLORTERM".to_owned(), "truecolor".to_owned());
        let opts = Options {
            shell: Some(shell),
            working_directory: Some(cwd.to_path_buf()),
            env,
            ..Options::default()
        };
        tracing::debug!(?cwd, rows, cols, "spawning terminal");
        let pty = tty::new(&opts, window_size(rows, cols), 0)?;
        #[cfg(unix)]
        let pid = Some(pty.child().id());
        #[cfg(not(unix))]
        let pid = None;
        let term = Arc::new(FairMutex::new(AlacTerm::new(
            Config::default(),
            &Size { rows, cols },
            listener.clone(),
        )));
        // drain_on_exit: on Linux the exit can be seen before the last output is read, which would be lost.
        let event_loop = EventLoop::new(term.clone(), listener.clone(), pty, true, false)?;
        let notifier = Notifier(event_loop.channel());
        event_loop.spawn();
        Ok(Term { term, notifier, listener, pid })
    }

    pub fn pid(&self) -> Option<u32> {
        self.pid
    }

    pub fn write(&self, bytes: &[u8]) {
        if self.notifier.0.send(Msg::Input(Cow::Owned(bytes.to_vec()))).is_err() {
            tracing::debug!("terminal write after the pty loop ended");
        }
    }

    pub fn resize(&self, rows: u16, cols: u16) {
        let (rows, cols) = (rows.max(1), cols.max(1));
        self.term.lock().resize(Size { rows, cols });
        let _ = self.notifier.0.send(Msg::Resize(window_size(rows, cols)));
        self.listener.touch();
    }

    /// True once if the screen may differ since the last call.
    pub fn changed(&self) -> bool {
        self.listener.changed.swap(false, Ordering::AcqRel)
    }

    /// Grows whenever the screen may differ: for readers that each keep their own place, unlike [`Self::changed`].
    pub fn revision(&self) -> u64 {
        self.listener.revision.load(Ordering::Acquire)
    }

    pub fn title(&self) -> Option<String> {
        self.listener.title.lock().unwrap().clone()
    }

    pub fn exited(&self) -> bool {
        self.listener.exited.load(Ordering::Acquire)
    }

    /// Whether the app asked for application cursor keys (feed to [`key_bytes_mode`]).
    pub fn app_cursor(&self) -> bool {
        self.term.lock().mode().contains(TermMode::APP_CURSOR)
    }

    /// The visible screen (scrollback is not included).
    pub fn snapshot(&self) -> Grid {
        let term = self.term.lock();
        let g = term.grid();
        let rows = (0..g.screen_lines())
            .map(|r| {
                (0..g.columns())
                    .map(|c| convert(&g[Point::new(Line(r as i32), Column(c))]))
                    .collect()
            })
            .collect();
        let cur = g.cursor.point;
        Grid {
            rows,
            cursor: (cur.line.0.max(0) as u16, cur.column.0 as u16),
            cursor_visible: term.mode().contains(TermMode::SHOW_CURSOR),
        }
    }
}

impl Term {
    /// The last `n` lines of scrollback plus screen, as text, trailing blank lines dropped.
    pub fn tail(&self, n: usize) -> String {
        let term = self.term.lock();
        let g = term.grid();
        let top = -(g.history_size() as i32);
        let mut lines: Vec<String> = (top..g.screen_lines() as i32)
            .map(|l| (0..g.columns()).map(|c| convert(&g[Point::new(Line(l), Column(c))]).ch).collect::<String>().trim_end().to_owned())
            .collect();
        while lines.last().is_some_and(String::is_empty) {
            lines.pop();
        }
        lines[lines.len().saturating_sub(n)..].join("\n")
    }
}

impl Drop for Term {
    fn drop(&mut self) {
        // Card #640: the loop's `Pty` drop waits for the shell, and a shell with unread tty output cannot exit. So SIGKILL first, and
        // stop the loop only once the shell is gone: until then the loop keeps draining the master.
        #[cfg(unix)]
        if let Some(pid) = self.pid {
            let pid = pid as i32;
            raw::freeze(pid, -1);
            raw::kill_tree(pid);
            let tx = self.notifier.0.clone();
            let spawned = std::thread::Builder::new().name("moe-term-stop".into()).spawn(move || {
                let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
                while !raw::gone(pid) && std::time::Instant::now() < end {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                }
                let _ = tx.send(Msg::Shutdown);
            });
            if spawned.is_ok() {
                return;
            }
        }
        let _ = self.notifier.0.send(Msg::Shutdown);
    }
}

fn convert(cell: &alacritty_terminal::term::cell::Cell) -> Cell {
    let f = cell.flags;
    Cell {
        ch: if f.contains(Flags::WIDE_CHAR_SPACER) { ' ' } else { cell.c },
        fg: color(cell.fg).unwrap_or(DEFAULT_FG),
        bg: color(cell.bg),
        bold: f.intersects(Flags::BOLD),
        italic: f.contains(Flags::ITALIC),
        underline: f.intersects(Flags::ALL_UNDERLINES),
        inverse: f.contains(Flags::INVERSE),
    }
}

/// `None` means "the default" (fg or bg, the caller decides).
fn color(c: Color) -> Option<Rgb> {
    match c {
        Color::Spec(r) => Some(Rgb { r: r.r, g: r.g, b: r.b }),
        Color::Indexed(i) => Some(indexed(i)),
        Color::Named(n) => {
            let i = match n {
                NamedColor::Foreground | NamedColor::Background | NamedColor::Cursor
                | NamedColor::BrightForeground | NamedColor::DimForeground => return None,
                _ => n as usize,
            };
            // Named: 0..=15 normal+bright, 259.. are Dim* (same order as the first eight).
            Some(indexed(if i < 16 { i as u8 } else { (i - NamedColor::DimBlack as usize) as u8 }))
        }
    }
}

/// Oxocarbon (card MOE-1261).
const ANSI: [u32; 16] = [
    0x262626, 0xee5396, 0x42be65, 0xffe97b, 0x78a9ff, 0xbe95ff, 0x3ddbd9, 0xdde1e6,
    0x6f6f6f, 0xff7eb6, 0x6fdc8c, 0xfff0a8, 0x82cfff, 0xd4bbff, 0x9ef0f0, 0xffffff,
];

fn indexed(i: u8) -> Rgb {
    let rgb = |v: u32| Rgb { r: (v >> 16) as u8, g: (v >> 8) as u8, b: v as u8 };
    match i {
        0..=15 => rgb(ANSI[i as usize]),
        16..=231 => {
            let n = i - 16;
            let lvl = |x: u8| if x == 0 { 0 } else { 55 + x * 40 };
            Rgb { r: lvl(n / 36), g: lvl(n / 6 % 6), b: lvl(n % 6) }
        }
        _ => {
            let v = 8 + (i - 232) * 10;
            Rgb { r: v, g: v, b: v }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn run(script: &str) -> Term {
        #[cfg(unix)]
        let shell = Shell::new("/bin/sh".into(), vec!["-c".into(), script.into()]);
        #[cfg(windows)]
        let shell = Shell::new("powershell.exe".into(), vec!["-NoProfile".into(), "-Command".into(), script.into()]);
        let t = Term::spawn_cmd(&std::env::temp_dir(), 10, 40, shell).unwrap();
        let end = Instant::now() + Duration::from_secs(5);
        while !t.exited() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        t
    }

    #[test]
    fn prints_into_the_grid() {
        #[cfg(unix)]
        let t = run("printf hello");
        #[cfg(windows)]
        let t = run("[Console]::Write('hello')");
        assert!(t.exited());
        assert!(t.changed());
        let seen = t.revision();
        assert!(seen > 0 && !t.changed());
        assert_eq!(t.revision(), seen, "nothing more was written");
        assert!(t.snapshot().text().contains("hello"), "{:?}", t.snapshot().text());
    }

    #[test]
    fn colors_and_title() {
        #[cfg(unix)]
        let t = run("printf '\\033]0;mytitle\\007\\033[1;31mR\\033[0m\\033[38;2;1;2;3mT'");
        #[cfg(windows)]
        let t = run("$e=[char]27; [Console]::Title='mytitle'; [Console]::Write($e+'[1;31mR'+$e+'[0m'+$e+'[38;2;1;2;3mT'); Start-Sleep -Milliseconds 150");
        let g = t.snapshot();
        assert_eq!(t.title().as_deref(), Some("mytitle"));
        assert!(g.rows[0][0].bold);
        assert_eq!(g.rows[0][0].fg, indexed(1));
        assert_eq!(g.rows[0][1].fg, Rgb { r: 1, g: 2, b: 3 });
        assert_eq!(g.rows[0][0].bg, None);
    }

    #[test]
    fn tail_reads_past_the_screen() {
        #[cfg(unix)]
        let t = run("for i in 1 2 3 4 5 6 7 8 9 10 11 12 13 14 15; do echo line$i; done");
        #[cfg(windows)]
        let t = run("1..15 | ForEach-Object { [Console]::WriteLine('line' + $_) }");
        let tail = t.tail(3);
        assert_eq!(tail, "line13\nline14\nline15", "{tail:?}");
        assert!(t.tail(1000).contains("line1\n"), "the 10-row screen scrolled; history keeps the start");
    }

    #[test]
    fn resize_updates_grid_dimensions() {
        #[cfg(unix)]
        let shell = Shell::new("/bin/sh".into(), vec!["-c".into(), "sleep 0.3".into()]);
        #[cfg(windows)]
        let shell = Shell::new("cmd.exe".into(), vec!["/C".into(), "ping -n 2 127.0.0.1 >NUL".into()]);
        let t = Term::spawn_cmd(&std::env::temp_dir(), 10, 40, shell).unwrap();
        t.resize(20, 80);
        let g = t.snapshot();
        assert_eq!(g.rows.len(), 20);
        assert_eq!(g.rows[0].len(), 80);
    }

    #[test]
    fn palette() {
        assert_eq!(indexed(16), Rgb { r: 0, g: 0, b: 0 });
        assert_eq!(indexed(231), Rgb { r: 255, g: 255, b: 255 });
        assert_eq!(indexed(232), Rgb { r: 8, g: 8, b: 8 });
    }

    /// Card #640: a shell that floods the tty and ignores SIGHUP used to hang the loop thread's `Pty` drop forever.
    #[cfg(unix)]
    #[test]
    #[allow(unsafe_code)] // a signal-0 probe
    fn dropping_a_term_whose_shell_floods_the_tty_ends_the_shell() {
        let shell = Shell::new("/bin/sh".into(), vec!["-c".into(), "trap '' HUP; yes".into()]);
        let t = Term::spawn_cmd(&std::env::temp_dir(), 10, 40, shell).unwrap();
        let pid = t.pid().unwrap() as i32;
        std::thread::sleep(Duration::from_millis(300));
        drop(t);
        let end = Instant::now() + Duration::from_secs(5);
        // SAFETY: signal 0 only probes.
        while unsafe { libc::kill(pid, 0) } == 0 {
            assert!(Instant::now() < end, "shell {pid} outlived the terminal");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    /// Card #1250: nothing is left to a thread, which would not live to do it when Moe quits right then.
    #[cfg(unix)]
    #[allow(unsafe_code)] // a signal-0 probe
    #[test]
    fn the_shell_and_its_background_jobs_are_killed_before_the_wait() {
        let shell = Shell::new("/bin/bash".into(), vec!["-c".into(), "set -m; (sleep 600 & sleep 600) & echo job-$!; wait".into()]);
        let t = Term::spawn_cmd(&std::env::temp_dir(), 10, 40, shell).unwrap();
        let pid = t.pid().unwrap() as i32;
        let end = Instant::now() + Duration::from_secs(10);
        let job: i32 = loop {
            let text = t.snapshot().text();
            if let Some(n) = text.split("job-").nth(1).and_then(|r| r.split_whitespace().next()?.parse().ok()) {
                break n;
            }
            assert!(Instant::now() < end, "no job: {text}");
            std::thread::sleep(Duration::from_millis(20));
        };
        raw::freeze(pid, -1);
        raw::kill_tree(pid);
        // SAFETY: signal 0 only probes.
        while !raw::gone(pid) || unsafe { libc::kill(job, 0) } == 0 {
            assert!(Instant::now() < end + Duration::from_secs(5), "{pid} or its job {job} is left");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}
