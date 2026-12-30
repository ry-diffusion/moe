//! OS-specific helpers for opening files/apps, process groups, symlinks/junctions,
//! keep-awake, and relaunching Moe.

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;
#[cfg(unix)]
pub use unix::*;
#[cfg(windows)]
pub use windows::*;

#[cfg(windows)]
fn feed_stdin(stdin: Option<std::process::ChildStdin>, input: Option<String>) {
    use std::io::Write as _;

    if let (Some(mut stdin), Some(input)) = (stdin, input) {
        std::thread::Builder::new().name("moe-feed-stdin".into()).spawn(move || {
            let _ = stdin.write_all(input.as_bytes());
        }).expect("thread spawn");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn process_group_passes_input_and_closes_stdin() {
        #[cfg(unix)]
        let command = shell_command("cat", false);
        #[cfg(windows)]
        let command = {
            let mut command = std::process::Command::new("powershell.exe");
            command.args(["-NoProfile", "-NonInteractive", "-Command", "[Console]::Write([Console]::In.ReadToEnd())"]);
            command
        };
        let input = "risk report prompt\nsecond line";
        let (status, stdout, _) = run_in_process_group_with_input(command, "echo stdin", std::time::Duration::from_secs(10), Some(input.into())).unwrap();
        assert!(status.success());
        assert_eq!(stdout, input);
    }

    /// Where a window can be opened this would open one.
    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn with_no_window_the_command_of_the_sign_in_is_told() {
        if ["DISPLAY", "WAYLAND_DISPLAY"].iter().any(|v| std::env::var_os(v).is_some_and(|v| !v.is_empty())) {
            return;
        }
        let e = run_in_terminal("/bin/claude", &["auth", "login"], "CLAUDE_CONFIG_DIR", "/home/ana/dois").unwrap_err().to_string();
        assert!(e.contains("`CLAUDE_CONFIG_DIR='/home/ana/dois' /bin/claude auth login`"), "{e}");
    }

    /// A grandchild that leaves the process group keeps stdout open; a timeout must still return.
    #[cfg(unix)]
    #[test]
    fn timeout_returns_even_if_an_escaped_grandchild_holds_the_pipe() {
        let command = shell_command("perl -e 'setpgrp(0,0); sleep 20' & sleep 20", false);
        let started = std::time::Instant::now();
        let r = run_in_process_group_with_input(command, "escape", std::time::Duration::from_secs(1), None);
        assert!(r.is_err_and(|e| e.contains("timed out")));
        assert!(started.elapsed() < std::time::Duration::from_secs(8), "waited {:?}", started.elapsed());
    }
}
