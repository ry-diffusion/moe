//! The person's first name, as the foot of the sidebar shows it (card #732; the Host sends it to its clients since MOE-1179).

/// The first name of the system's full user name, else the login with a capital; `None` when neither says who.
pub fn first_name(full: Option<&str>, login: Option<&str>) -> Option<String> {
    let first = full.and_then(|f| f.split_whitespace().next()).filter(|f| !f.is_empty());
    if let Some(f) = first {
        return Some(f.to_string());
    }
    let l = login.map(str::trim).filter(|l| !l.is_empty() && *l != "root")?;
    let mut c = l.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect())
}

/// The full name in a passwd line (`login:x:uid:gid:GECOS:home:shell`): the GECOS field up to its first comma.
pub fn gecos_name(line: &str) -> Option<String> {
    let g = line.trim().split(':').nth(4)?.split(',').next()?.trim();
    (!g.is_empty()).then(|| g.to_string())
}

/// The system's full name for the current user, asked once: `id -F` on macOS (what `NSFullUserName` returns), the passwd GECOS on Linux.
pub fn system_full_name(login: Option<&str>) -> Option<String> {
    static NAME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    NAME.get_or_init(|| {
        let run = |cmd: &str, args: &[&str]| std::process::Command::new(cmd).args(args).output().ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
        if cfg!(target_os = "macos") {
            run("id", &["-F"]).filter(|n| !n.is_empty())
        } else {
            run("getent", &["passwd", login?]).and_then(|l| gecos_name(&l))
        }
    })
    .clone()
}

/// [`first_name`] of the user this program runs as.
pub fn of_this_computer() -> Option<String> {
    let login = std::env::var("USER").ok();
    first_name(system_full_name(login.as_deref()).as_deref(), login.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_is_the_first_name_then_the_login() {
        assert_eq!(first_name(Some("Ada Lovelace"), Some("ada99")).as_deref(), Some("Ada"));
        assert_eq!(first_name(None, Some("ada")).as_deref(), Some("Ada"));
        assert_eq!(first_name(Some("  "), Some("  ")), None);
        assert_eq!(first_name(None, Some("root")), None);
        assert_eq!(gecos_name("ada:x:1000:1000:Ada Lovelace,,,:/home/ada:/bin/sh").as_deref(), Some("Ada Lovelace"));
    }
}
