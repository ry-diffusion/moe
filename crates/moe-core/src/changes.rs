//! The rules of the Changes panel (the current app's and the Host's, card MOE-1105): what `git status` says, which branch needs a second
//! yes, and the commands a commit, a push and a pull request run. No process here, so it compiles for `wasm32-unknown-unknown`.

use std::collections::HashSet;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GitStatusInfo {
    pub branch: String,
    pub has_upstream: bool,
    pub ahead: u64,
    pub behind: u64,
    pub remote_url: Option<String>,
    pub staged: HashSet<String>,
    pub untracked: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrCli {
    GitHub,
    GitLab,
}

pub fn is_base_branch(branch: &str, configured_base: Option<&str>) -> bool {
    if configured_base.is_some_and(|b| b == branch) {
        return true;
    }
    matches!(branch, "main" | "master" | "develop")
}

pub fn pr_cli_for_remote(remote_url: &str) -> Option<PrCli> {
    let lower = remote_url.to_ascii_lowercase();
    if lower.contains("gitlab") {
        Some(PrCli::GitLab)
    } else if lower.contains("github") {
        Some(PrCli::GitHub)
    } else {
        None
    }
}

/// Puts `paths` in the next commit; None is every change.
pub fn stage_args(paths: Option<&[String]>) -> Vec<String> {
    match paths {
        Some(p) => ["add", "--"].map(String::from).into_iter().chain(p.iter().cloned()).collect(),
        None => vec!["add".into(), "-A".into()],
    }
}

/// Takes them out of it; the files stay as they are.
pub fn unstage_args(paths: Option<&[String]>) -> Vec<String> {
    match paths {
        Some(p) => ["restore", "--staged", "--"].map(String::from).into_iter().chain(p.iter().cloned()).collect(),
        None => vec!["reset".into(), "HEAD".into()],
    }
}

pub fn commit_args(message: &str) -> Vec<String> {
    vec!["commit".into(), "-m".into(), message.to_string()]
}

/// Never force-pushes.
pub fn push_args(branch: &str, has_upstream: bool) -> Vec<String> {
    if has_upstream {
        vec!["push".into()]
    } else {
        vec!["push".into(), "-u".into(), "origin".into(), branch.to_string()]
    }
}

pub fn pr_command(remote_url: &str) -> Option<(&'static str, Vec<String>)> {
    match pr_cli_for_remote(remote_url)? {
        PrCli::GitHub => Some(("gh", vec!["pr".into(), "create".into(), "--fill".into(), "--web".into()])),
        PrCli::GitLab => Some(("glab", vec!["mr".into(), "create".into(), "--fill".into(), "--web".into()])),
    }
}

/// Why a commit click is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deny {
    NoStaged,
    NoMessage,
    /// On a base branch without a confirmation for *this* branch yet.
    ConfirmBase,
}

/// The commit rules, in order: staged files, a message, then a second click on a base branch.
/// `confirmed_branch` is the branch the pending warning was shown for; it only counts when it is
/// the branch we are on now.
pub fn commit_gate(has_staged: bool, msg: &str, on_base: bool, confirmed_branch: Option<&str>, branch: &str) -> Result<(), Deny> {
    if !has_staged {
        return Err(Deny::NoStaged);
    }
    if msg.trim().is_empty() {
        return Err(Deny::NoMessage);
    }
    if on_base && confirmed_branch != Some(branch) {
        return Err(Deny::ConfirmBase);
    }
    Ok(())
}

/// `git diff --numstat` lines as (file, added, removed); binary files ("-") count 0.
pub fn parse_numstat(out: &str) -> Vec<(String, u64, u64)> {
    out.lines()
        .filter_map(|l| {
            let mut it = l.split('\t');
            let (a, r, f) = (it.next()?, it.next()?, it.next()?);
            Some((f.to_string(), a.parse().unwrap_or(0), r.parse().unwrap_or(0)))
        })
        .collect()
}

/// Parses `git status --porcelain=v1 --branch` into branch, upstream, ahead/behind, staged set,
/// and untracked files.
pub fn parse_branch_status(out: &str) -> (String, bool, u64, u64, HashSet<String>, Vec<String>) {
    let (mut branch, mut has_upstream, mut ahead, mut behind) = (String::new(), false, 0, 0);
    let (mut staged, mut untracked) = (HashSet::new(), Vec::new());
    for line in out.lines() {
        if let Some(rest) = line.strip_prefix("## ") {
            let head = rest.split(" [").next().unwrap_or(rest);
            if head.starts_with("HEAD (no branch)") {
                // Detached HEAD: no branch, so push/PR stay disabled by the empty-branch guards.
                branch = String::new();
            } else if let Some((local, _)) = head.split_once("...") {
                branch = local.trim().to_string();
                has_upstream = true;
            } else {
                branch = head.trim_start_matches("No commits yet on ").trim().to_string();
            }
            if let Some(bracket) = rest.split_once(" [").map(|(_, b)| b.trim_end_matches(']')) {
                for part in bracket.split(',') {
                    let part = part.trim();
                    if let Some(n) = part.strip_prefix("ahead ") {
                        ahead = n.trim().parse().unwrap_or(0);
                    } else if let Some(n) = part.strip_prefix("behind ") {
                        behind = n.trim().parse().unwrap_or(0);
                    }
                }
            }
            continue;
        }
        if line.len() < 4 {
            continue;
        }
        let bytes = line.as_bytes();
        let (x, y) = (bytes[0] as char, bytes[1] as char);
        let raw_path = line[3..].trim();
        let path = raw_path.rsplit_once(" -> ").map_or(raw_path, |(_, to)| to).trim_matches('"').to_string();
        if x == '?' && y == '?' {
            untracked.push(path);
        } else if x != ' ' {
            staged.insert(path);
        }
    }
    (branch, has_upstream, ahead, behind, staged, untracked)
}

/// The page where the pull request of `branch` is opened, on the site of `remote_url`; None when the address is not one of a known site.
/// Never holds what a remote may carry before its `@` (a user, a token).
pub fn pr_page(remote_url: &str, base: Option<&str>, branch: &str) -> Option<String> {
    let site = pr_cli_for_remote(remote_url)?;
    let url = remote_url.trim();
    let (host, path) = match url.split_once("://") {
        Some((scheme, rest)) => {
            let (host, path) = rest.split_once('/')?;
            let host = host.rsplit('@').next()?;
            // A port of ssh says nothing of the web's.
            (if scheme.starts_with("http") { host } else { host.split(':').next()? }, path)
        }
        None => {
            let (host, path) = url.split_once(':')?;
            (host.rsplit('@').next()?, path)
        }
    };
    let path = path.trim_matches('/').trim_end_matches(".git");
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:~".contains(c));
    if !plain(host) || !plain(path) {
        return None;
    }
    let branch = encode(branch);
    Some(match site {
        PrCli::GitHub => {
            let base = base.map_or_default(|b| format!("{}...", encode(b)));
            format!("https://{host}/{path}/compare/{base}{branch}?expand=1")
        }
        PrCli::GitLab => {
            let base = base.map_or_default(|b| format!("&merge_request%5Btarget_branch%5D={}", encode(b)));
            format!("https://{host}/{path}/-/merge_requests/new?merge_request%5Bsource_branch%5D={branch}{base}")
        }
    })
}

/// What a repository is known by on every computer that has it, from the address of its `origin`: "github.com/owner/name" (MOE-1609). It says
/// nothing of who reads it (a user, a token), nor how (the scheme, the port). `None`: it is a folder, or no address.
pub fn repository(remote_url: &str) -> Option<String> {
    let url = remote_url.trim();
    let (host, path) = match url.split_once("://") {
        Some(("file", _)) => return None,
        Some((_, rest)) => rest.split_once('/')?,
        // `git@host:owner/name`. One letter before the colon is a disk of Windows.
        None => url.split_once(':').filter(|(host, _)| host.len() > 1 && !host.contains(['/', '\\']))?,
    };
    let host = host.rsplit('@').next()?.split(':').next()?.to_ascii_lowercase();
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let plain = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./~".contains(c));
    (plain(&host) && plain(path) && path.split('/').all(|p| !matches!(p, "" | "." | ".."))).then(|| format!("{host}/{path}"))
}

/// A branch name inside an address; its slashes stay.
fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_./~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_the_same_however_its_address_is_written_and_holds_no_secret() {
        for url in [
            "https://github.com/Ana/loja.git",
            "https://ana:ghp_s3cret@GitHub.com/Ana/loja",
            "https://x-token@github.com:443/Ana/loja.git/",
            "ssh://git@github.com:2222/Ana/loja.git",
            "git@github.com:Ana/loja.git",
            " github.com:Ana/loja ",
        ] {
            assert_eq!(repository(url).as_deref(), Some("github.com/Ana/loja"), "{url}");
        }
        assert_ne!(repository("git@gitlab.com:Ana/loja.git"), repository("git@github.com:Ana/loja.git"));
        assert_eq!(repository("git@git.example:a/b/c.git").as_deref(), Some("git.example/a/b/c"));
        for no in ["", "/home/ana/loja", "../loja", "file:///home/ana/loja", "C:\\loja", "C:/loja", "https://github.com", "https://github.com/", "https://github.com/a b", "https://github.com/../x", "git@github.com:"] {
            assert_eq!(repository(no), None, "{no}");
        }
    }

    #[test]
    fn git_and_pr_commands_never_force_push_and_match_remote() {
        assert_eq!(commit_args("feat: x"), vec!["commit", "-m", "feat: x"]);
        let p1 = push_args("feat/x", true);
        let p2 = push_args("feat/x", false);
        assert_eq!(p1, vec!["push"]);
        assert_eq!(p2, vec!["push", "-u", "origin", "feat/x"]);
        assert!(!p1.iter().any(|a| a.contains("force") || a == "-f"));
        assert!(!p2.iter().any(|a| a.contains("force") || a == "-f"));

        assert_eq!(pr_command("git@github.com:org/repo.git").map(|(b, _)| b), Some("gh"));
        assert_eq!(pr_command("https://gitlab.example.com/org/repo.git").map(|(b, _)| b), Some("glab"));
        assert_eq!(pr_command("https://git.internal.local/repo.git"), None);

        let f = [String::from("-x.rs")];
        assert_eq!(stage_args(Some(&f)), vec!["add", "--", "-x.rs"], "a name is never an option");
        assert_eq!(unstage_args(Some(&f)), vec!["restore", "--staged", "--", "-x.rs"]);

        assert!(is_base_branch("main", None));
        assert!(is_base_branch("develop", None));
        assert!(is_base_branch("trunk", Some("trunk")));
        assert!(!is_base_branch("feat/abc", Some("develop")));
    }

    #[test]
    fn commit_gate_needs_staged_then_message() {
        assert_eq!(commit_gate(false, "m", false, None, "feat/x"), Err(Deny::NoStaged));
        assert_eq!(commit_gate(true, "  ", false, None, "feat/x"), Err(Deny::NoMessage));
        assert_eq!(commit_gate(true, "m", false, None, "feat/x"), Ok(()));
    }

    #[test]
    fn commit_gate_base_branch_needs_a_second_click() {
        assert_eq!(commit_gate(true, "m", true, None, "main"), Err(Deny::ConfirmBase));
        assert_eq!(commit_gate(true, "m", true, Some("main"), "main"), Ok(()));
    }

    #[test]
    fn commit_gate_confirmation_is_for_one_branch() {
        // Warned on main, then a terminal switched to develop: the old confirmation must not count.
        assert_eq!(commit_gate(true, "m", true, Some("main"), "develop"), Err(Deny::ConfirmBase));
    }

    #[test]
    fn commit_gate_checks_staged_before_message_before_confirm() {
        assert_eq!(commit_gate(false, "", true, None, "main"), Err(Deny::NoStaged));
        assert_eq!(commit_gate(true, "", true, None, "main"), Err(Deny::NoMessage));
    }

    #[test]
    fn numstat_parses_counts_and_binaries() {
        assert_eq!(parse_numstat("3\t1\ta.rs\n-\t-\timg.png\nbad\n"), vec![("a.rs".into(), 3, 1), ("img.png".into(), 0, 0)]);
    }

    #[test]
    fn branch_status_parses_ahead_behind_staged_and_untracked() {
        let out = "## feat/x...origin/feat/x [ahead 2, behind 1]\nM  src/a.rs\n M src/b.rs\nA  src/c.rs\n?? notes.md\n";
        let (br, up, ahead, behind, staged, untracked) = parse_branch_status(out);
        assert_eq!((br.as_str(), up, ahead, behind), ("feat/x", true, 2, 1));
        assert!(staged.contains("src/a.rs") && staged.contains("src/c.rs") && !staged.contains("src/b.rs"));
        assert_eq!(untracked, vec!["notes.md"]);
    }

    #[test]
    fn detached_head_has_no_branch_so_push_and_pr_are_disabled() {
        let (br, up, ..) = parse_branch_status("## HEAD (no branch)\nM  a.rs\n");
        assert!(br.is_empty() && !up);
        // The panel disables Push and PR on `busy || branch.is_empty()`, and on_base needs a branch.
        let on_base = !br.is_empty() && is_base_branch(&br, None);
        assert!(!on_base);
    }

    #[test]
    fn the_page_of_a_pull_request_never_holds_a_secret_of_the_remote() {
        let page = |url: &str| pr_page(url, Some("main"), "feat/a b");
        let hub = Some("https://github.com/org/repo/compare/main...feat/a%20b?expand=1".to_string());
        for url in ["git@github.com:org/repo.git", "https://github.com/org/repo", "https://user:token@github.com/org/repo.git", "ssh://git@github.com:22/org/repo.git"] {
            assert_eq!(page(url), hub, "{url}");
        }
        assert_eq!(pr_page("https://gitlab.example.com:8443/a/b.git", None, "x").as_deref(), Some("https://gitlab.example.com:8443/a/b/-/merge_requests/new?merge_request%5Bsource_branch%5D=x"));
        for url in ["https://git.internal.local/repo.git", "/work/github/repo", "https://github.com/<script>/x"] {
            assert_eq!(page(url), None, "{url}");
        }
    }
}
