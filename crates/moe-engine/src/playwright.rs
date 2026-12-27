//! `moe browser <anything>`: the project's own Playwright, with its arguments untouched, on the Chromium of Moe's version (MOE-1318).
//!
//! Tests run on `chrome-headless-shell`, what Playwright itself runs, and not on CEF: that one has no PDF and makes contexts far slower
//! (docs/plans/2026-12-26-playwright-on-moes-chromium.md). Playwright finds it by `PLAYWRIGHT_BROWSERS_PATH`: a folder of Moe that
//! answers for the revisions the project asks for and links to the real browsers for the rest.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

use crate::install::{Error, Pin, fetch, remove, sha256};

/// Writes a View of each test, where `VIEWS` says.
const REPORTER: &str = include_str!("playwright/reporter.js");
/// Set by who runs this and keeps the Views (`moe_host::saved_views::ENV`). Without it there are none.
const VIEWS: &str = "MOE_VIEWS";
/// What the last line has when there are some: it is looked for in the log of a run on another machine.
pub const KEPT: &str = "kept as Views";

const VERSION: &str = "158.0.8127.107";

/// The build for this computer and the folder inside its archive; `None`: there is none yet. Google publishes only an MD5: it was checked
/// once, when these were written.
const fn pin() -> Option<(Pin, &'static str)> {
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        let pin = Pin {
            version: VERSION,
            url: "https://storage.googleapis.com/chrome-for-testing-public/158.0.8127.107/mac-arm64/chrome-headless-shell-mac-arm64.zip",
            bytes: 105_065_585,
            sha256: "9ab7c86e4bee7ad5d0d6ae4eb7f23ebf82392cb404ed1e92664095bd152265e7",
            unpacked: 215_000_000,
        };
        Some((pin, "chrome-headless-shell-mac-arm64"))
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        let pin = Pin {
            version: VERSION,
            url: "https://storage.googleapis.com/chrome-for-testing-public/158.0.8127.107/linux64/chrome-headless-shell-linux64.zip",
            bytes: 132_004_236,
            sha256: "a471489f6d63a8bf235009d2a74f4465e9adff3c79eb8620602775a284b999af",
            unpacked: 295_000_000,
        };
        Some((pin, "chrome-headless-shell-linux64"))
    } else {
        None
    }
}

/// Runs the project's Playwright from `cwd` with `args` and says how it ended.
pub fn run(args: &[String], cwd: &Path, data: &Path) -> i32 {
    match start(args, cwd, &data.join("browser-tests")) {
        Ok(code) => code,
        Err(why) => {
            eprintln!("moe browser: {why}");
            1
        }
    }
}

fn start(args: &[String], cwd: &Path, root: &Path) -> Result<i32, String> {
    let Some(playwright) = find(cwd) else {
        return Err("this folder has no Playwright. Add it with: npm i -D @playwright/test".into());
    };
    let mut node = Command::new("node");
    node.arg(playwright.join("cli.js"))
        .args(args)
        .current_dir(cwd);
    // What installs or removes browsers is about the project's own, not Moe's.
    let own = matches!(
        args.first().map(String::as_str),
        Some("install" | "uninstall" | "install-deps")
    );
    if !own {
        let shell = shell(root).map_err(|e| e.to_string())?;
        let all = root.join("browsers");
        answer_for(&all, &playwright, &shell, &real()).map_err(|e| e.to_string())?;
        node.env("PLAYWRIGHT_BROWSERS_PATH", all);
    }
    let views = std::env::var_os(VIEWS).map(PathBuf::from);
    let views = views.filter(|_| args.first().is_some_and(|a| a == "test"));
    if views.is_some() {
        let reporter = root.join("reporter.js");
        put(&reporter, REPORTER).map_err(|e| e.to_string())?;
        if traces_itself(cwd) {
            eprintln!(
                "moe browser: this project starts traces of its own, so the Views have no pictures"
            );
        } else {
            node.args(traced(args));
        }
        node.env("PW_TEST_REPORTER", reporter);
    }
    let done = node.status();
    if let Some(n) = views.and_then(|to| fs::read_to_string(to.join("views.jsonl")).ok()) {
        eprintln!("moe browser: {} tests {KEPT}", n.lines().count());
    }
    match done {
        Ok(status) => Ok(status.code().unwrap_or(1)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {
            Err("Node is not on the PATH, and Playwright needs it".into())
        }
        Err(e) => Err(format!("Playwright did not start: {e}")),
    }
}

/// A test that starts a trace fails when one is on already, and Moe may not change how a test ends.
fn traces_itself(cwd: &Path) -> bool {
    let mut git = Command::new("git");
    // In a folder that is no repository too.
    git.args(["grep", "-q", "--no-index", "--exclude-standard"])
        .args([
            "-F",
            "tracing.start(",
            "--",
            ".",
            ":(exclude,glob)**/node_modules/**",
        ])
        .current_dir(cwd);
    git.output().is_ok_and(|o| o.status.success())
}

/// The pictures come from the trace; what the person asked of it stays.
fn traced(args: &[String]) -> Option<&'static str> {
    let asked = args.iter().any(|a| a.starts_with("--trace"));
    (!asked).then_some("--trace=on")
}

/// The `playwright` package that a file in `from` would load: `node_modules` of this folder or of one above it. pnpm keeps it beside
/// `@playwright/test`, out of the project's own list.
fn find(from: &Path) -> Option<PathBuf> {
    from.ancestors().find_map(|dir| {
        let modules = dir.join("node_modules");
        let beside = fs::canonicalize(modules.join("@playwright/test"))
            .ok()
            .and_then(|test| Some(test.parent()?.parent()?.join("playwright")));
        [Some(modules.join("playwright")), beside]
            .into_iter()
            .flatten()
            .find(|p| p.join("cli.js").is_file())
    })
}

/// Where Playwright keeps its own browsers.
fn real() -> PathBuf {
    let set = std::env::var_os("PLAYWRIGHT_BROWSERS_PATH").filter(|p| !p.is_empty() && p != "0");
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    set.map_or_else(
        || {
            home().join(if cfg!(target_os = "macos") {
                "Library/Caches/ms-playwright"
            } else {
                ".cache/ms-playwright"
            })
        },
        PathBuf::from,
    )
}

/// The headless Chromium of Moe's version; downloaded and checked the first time.
fn shell(root: &Path) -> Result<PathBuf, Error> {
    let (pin, folder) = pin().ok_or(Error::Unsupported)?;
    let whole = root.join(pin.version);
    let program = whole.join(folder).join("chrome-headless-shell");
    if program.is_file() {
        return Ok(program);
    }
    eprintln!(
        "moe browser: downloading Chromium {} for tests ({} MB), once",
        pin.version,
        pin.bytes / 1_000_000
    );
    // Its own folder: two first runs at once do not write over each other, and the last one stays.
    let partial = root.join(format!(".partial-{}", std::process::id()));
    remove(&partial)?;
    fs::create_dir_all(&partial)?;
    let made = unpack(&partial, &pin).and_then(|()| {
        if !partial.join(folder).join("chrome-headless-shell").is_file() {
            return Err(Error::Refused("it has no browser".into()));
        }
        match fs::rename(&partial, &whole) {
            Err(_) if program.is_file() => Ok(()),
            done => done.map_err(Error::from),
        }
    });
    remove(&partial)?;
    made.map(|()| program)
}

fn unpack(into: &Path, pin: &Pin) -> Result<(), Error> {
    let archive = into.join("archive.zip");
    fetch(pin, &archive, &AtomicBool::new(false), &|_| {})?;
    let actual = sha256(&fs::read(&archive)?);
    if actual != pin.sha256 {
        return Err(Error::Hash { actual });
    }
    // The very file that was looked at when its hash was written here: the system's own program may open it.
    let done = Command::new("/usr/bin/unzip")
        .arg("-q")
        .arg(&archive)
        .arg("-d")
        .arg(into)
        .output()
        .map_err(|e| {
            Error::Refused(format!(
                "/usr/bin/unzip did not start ({e}); install unzip and try again"
            ))
        })?;
    if !done.status.success() {
        return Err(Error::Refused(
            String::from_utf8_lossy(&done.stderr).trim().to_string(),
        ));
    }
    Ok(fs::remove_file(&archive)?)
}

/// Makes `all` answer for what this Playwright asks: Moe's Chromium for the headless one, and the real ones, where they are, for the rest.
/// Projects share it: each revision has its own folder.
fn answer_for(all: &Path, playwright: &Path, shell: &Path, real: &Path) -> io::Result<()> {
    for (name, revision) in revisions(playwright)? {
        let folder = format!("{}-{revision}", name.replace('-', "_"));
        if name == "chromium-headless-shell" {
            // Where it looks for it: since 1.57, and before.
            let os = if cfg!(target_os = "macos") {
                "mac"
            } else {
                "linux"
            };
            let now = if cfg!(target_os = "macos") {
                "chrome-headless-shell-mac-arm64"
            } else {
                "chrome-headless-shell-linux64"
            };
            let dir = all.join(&folder);
            script(&dir.join(now).join("chrome-headless-shell"), shell)?;
            script(
                &dir.join(format!("chrome-{os}")).join("headless_shell"),
                shell,
            )?;
        } else if real.join(&folder).is_dir() {
            link(&real.join(&folder), &all.join(&folder))?;
        }
    }
    Ok(())
}

/// The name and the revision of each browser this Playwright was made for.
fn revisions(playwright: &Path) -> io::Result<Vec<(String, String)>> {
    let near = fs::canonicalize(playwright)?;
    let list = near
        .ancestors()
        .map(|dir| dir.join("node_modules/playwright-core"))
        .chain(near.parent().map(|dir| dir.join("playwright-core")))
        .map(|core| core.join("browsers.json"))
        .find(|f| f.is_file())
        .ok_or_else(|| {
            io::Error::other("the project's Playwright has no list of browsers; install it again")
        })?;
    let list: serde_json::Value = serde_json::from_slice(&fs::read(list)?)?;
    let all = list["browsers"].as_array().into_iter().flatten();
    // They become names of folders.
    let plain = |v: &serde_json::Value| {
        let v = v.as_str()?;
        let fits = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        (!v.is_empty() && v.chars().all(fits)).then(|| v.to_string())
    };
    Ok(all
        .filter_map(|b| Some((plain(&b["name"])?, plain(&b["revision"])?)))
        .collect())
}

/// Writes at `to` a program that starts `program`. It is replaced whole: another run may be starting it now.
fn script(to: &Path, program: &Path) -> io::Result<()> {
    let program = program.display().to_string().replace('\'', "'\\''");
    put(to, &format!("#!/bin/sh\nexec '{program}' \"$@\"\n"))
}

/// Writes `body` at `to`, whole and only when it is another. A program of it may be started.
fn put(to: &Path, body: &str) -> io::Result<()> {
    if fs::read_to_string(to).is_ok_and(|now| now == body) {
        return Ok(());
    }
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = beside(to);
    fs::write(&new, body)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&new, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(new, to)
}

fn link(from: &Path, to: &Path) -> io::Result<()> {
    if fs::read_link(to).is_ok_and(|now| now == from) {
        return Ok(());
    }
    if let Some(dir) = to.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = beside(to);
    #[cfg(unix)]
    std::os::unix::fs::symlink(from, &new)?;
    #[cfg(not(unix))]
    return Err(io::Error::from(io::ErrorKind::Unsupported));
    #[cfg(unix)]
    fs::rename(new, to)
}

fn beside(to: &Path) -> PathBuf {
    let mut name = OsString::from(to);
    name.push(format!(".{}", std::process::id()));
    name.into()
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    /// A project with a Playwright that prints what it was given.
    fn project(pnpm: bool) -> moe_tmp::TempPath {
        let dir = moe_tmp::TempPath::dir("moe-playwright");
        let modules = dir.join("node_modules");
        let store = if pnpm {
            modules.join(".pnpm/x/node_modules")
        } else {
            modules.clone()
        };
        for p in ["@playwright/test", "playwright", "playwright-core"] {
            fs::create_dir_all(store.join(p)).unwrap();
        }
        fs::write(store.join("playwright/cli.js"), "").unwrap();
        let list = r#"{"browsers":[{"name":"chromium","revision":"1300"},{"name":"chromium-headless-shell","revision":"1300"},
            {"name":"ffmpeg","revision":"1011"},{"name":"webkit","revision":"../../x"}]}"#;
        fs::write(store.join("playwright-core/browsers.json"), list).unwrap();
        if pnpm {
            fs::create_dir_all(modules.join("@playwright")).unwrap();
            std::os::unix::fs::symlink(
                store.join("@playwright/test"),
                modules.join("@playwright/test"),
            )
            .unwrap();
        }
        fs::create_dir_all(dir.join("apps/site/tests")).unwrap();
        dir
    }

    #[test]
    fn the_playwright_of_the_project_is_found_from_a_folder_inside_it() {
        for pnpm in [false, true] {
            let dir = project(pnpm);
            let found = find(&dir.join("apps/site/tests")).unwrap();
            assert!(found.join("cli.js").is_file(), "pnpm: {pnpm}");
            assert_eq!(revisions(&found).unwrap().len(), 3, "pnpm: {pnpm}");
        }
        let none = moe_tmp::TempPath::dir("moe-playwright-none");
        let args = ["test".to_string()];
        let why = start(&args, &none, &none.join("data")).unwrap_err();
        assert!(why.contains("npm i -D @playwright/test"), "{why}");
    }

    #[test]
    fn a_project_that_starts_its_own_traces_is_known() {
        let dir = project(false);
        let own = "await context.tracing.start({ screenshots: true });";
        fs::write(dir.join("node_modules/playwright/index.js"), own).unwrap();
        assert!(!traces_itself(&dir), "the package itself does not count");
        fs::write(dir.join("apps/site/tests/a.spec.ts"), own).unwrap();
        assert!(traces_itself(&dir));
    }

    #[test]
    fn a_trace_is_asked_for_unless_the_person_said_how() {
        let of = |a: &[&str]| traced(&a.iter().map(ToString::to_string).collect::<Vec<_>>());
        assert_eq!(of(&["test", "a.spec.ts"]), Some("--trace=on"));
        assert_eq!(of(&["test", "--trace", "off"]), None);
        assert_eq!(of(&["test", "--trace=retain-on-failure"]), None);
    }

    #[test]
    fn its_headless_chromium_is_moes_and_the_others_are_the_real_ones() {
        let dir = project(false);
        let (all, real) = (dir.join("data/browsers"), dir.join("real"));
        fs::create_dir_all(real.join("ffmpeg-1011")).unwrap();
        let shell = dir.join("it's a shell");
        fs::write(&shell, "#!/bin/sh\necho \"started $*\"\n").unwrap();
        let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        fs::set_permissions(&shell, mode).unwrap();
        let playwright = find(&dir).unwrap();
        // Twice: a second project writes over nothing.
        for _ in 0..2 {
            answer_for(&all, &playwright, &shell, &real).unwrap();
        }
        let headless = all.join("chromium_headless_shell-1300");
        let programs: Vec<PathBuf> = fs::read_dir(&headless)
            .unwrap()
            .map(|d| fs::read_dir(d.unwrap().path()).unwrap().next().unwrap())
            .map(|p| p.unwrap().path())
            .collect();
        assert_eq!(programs.len(), 2, "both places Playwright looks at");
        for p in programs {
            let said = Command::new(p).args(["--a", "b c"]).output().unwrap();
            assert_eq!(String::from_utf8_lossy(&said.stdout), "started --a b c\n");
        }
        assert_eq!(
            fs::read_link(all.join("ffmpeg-1011")).unwrap(),
            real.join("ffmpeg-1011")
        );
        assert!(
            !all.join("chromium-1300").exists(),
            "not installed: Playwright says so itself"
        );
        assert_eq!(
            fs::read_dir(&all).unwrap().count(),
            2,
            "no folder of a name that leaves this one"
        );
    }
}
