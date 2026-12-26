//! On Linux no frame crosses as it is painted: a window of this system has no surface to take it in, and pictures of a page are
//! asked of `DevTools`. Here is also why an engine did not start.

use std::ffi::CStr;
use std::io;
use std::path::Path;
use std::process::Command;

/// There is none on Linux.
pub enum Surface {}

pub(super) struct Receiver;

impl Receiver {
    // The shape of `mach.rs`, which can fail.
    #[allow(clippy::unnecessary_wraps)]
    pub fn new(_name: &CStr) -> io::Result<Self> {
        Ok(Self)
    }

    pub fn next(&self, _from: u32) -> Option<(u64, Surface)> {
        std::thread::sleep(std::time::Duration::from_millis(200));
        None
    }
}

/// The libraries of the system CEF links to: the file, the package on Debian 12 and the one on Ubuntu 24.04.
const PACKAGES: [(&str, &str, &str); 26] = [
    ("libglib-2.0.so", "libglib2.0-0", "libglib2.0-0t64"),
    ("libgobject-2.0.so", "libglib2.0-0", "libglib2.0-0t64"),
    ("libgio-2.0.so", "libglib2.0-0", "libglib2.0-0t64"),
    ("libnspr4.so", "libnspr4", "libnspr4"),
    ("libnss3.so", "libnss3", "libnss3"),
    ("libnssutil3.so", "libnss3", "libnss3"),
    ("libsmime3.so", "libnss3", "libnss3"),
    ("libatk-1.0.so", "libatk1.0-0", "libatk1.0-0t64"),
    (
        "libatk-bridge-2.0.so",
        "libatk-bridge2.0-0",
        "libatk-bridge2.0-0t64",
    ),
    ("libatspi.so", "libatspi2.0-0", "libatspi2.0-0t64"),
    ("libdbus-1.so", "libdbus-1-3", "libdbus-1-3"),
    ("libcups.so", "libcups2", "libcups2t64"),
    ("libX11.so", "libx11-6", "libx11-6"),
    ("libXcomposite.so", "libxcomposite1", "libxcomposite1"),
    ("libXdamage.so", "libxdamage1", "libxdamage1"),
    ("libXext.so", "libxext6", "libxext6"),
    ("libXfixes.so", "libxfixes3", "libxfixes3"),
    ("libXrandr.so", "libxrandr2", "libxrandr2"),
    ("libgbm.so", "libgbm1", "libgbm1"),
    ("libxcb.so", "libxcb1", "libxcb1"),
    ("libxkbcommon.so", "libxkbcommon0", "libxkbcommon0"),
    ("libcairo.so", "libcairo2", "libcairo2"),
    ("libpango-1.0.so", "libpango-1.0-0", "libpango-1.0-0"),
    ("libasound.so", "libasound2", "libasound2t64"),
    ("libexpat.so", "libexpat1", "libexpat1"),
    ("libudev.so", "libudev1", "libudev1"),
];

/// Why an engine did not start, with what the owner of the machine can do about it.
pub(super) fn why(program: &Path) -> String {
    let loads = Command::new("/usr/bin/ldd").arg(program).output();
    let loads = loads.map_or_else(
        |_| String::new(),
        |o| String::from_utf8_lossy(&o.stdout).into(),
    );
    if let Some(said) = missing(&loads) {
        return said;
    }
    let is = |file: &str, value: &str| {
        std::fs::read_to_string(file).is_ok_and(|said| said.trim() == value)
    };
    if is(
        "/proc/sys/kernel/apparmor_restrict_unprivileged_userns",
        "1",
    ) {
        return format!(
            "the engine did not start: AppArmor keeps its sandbox from making user namespaces. As root, write \
             `abi <abi/4.0>, profile moe-engine \"{}/moe-engine*\" flags=(unconfined) {{ userns, }}` to \
             /etc/apparmor.d/moe-engine and run `apparmor_parser -r /etc/apparmor.d/moe-engine`",
            program.parent().unwrap_or(program).display()
        );
    }
    if is("/proc/sys/user/max_user_namespaces", "0")
        || is("/proc/sys/kernel/unprivileged_userns_clone", "0")
    {
        return "the engine did not start: its sandbox needs user namespaces, which this system refuses to ordinary users".into();
    }
    "the engine did not start".into()
}

/// What `ldd` did not find, and the commands that bring it.
fn missing(ldd: &str) -> Option<String> {
    let files: Vec<&str> = ldd
        .lines()
        .filter(|l| l.ends_with("=> not found"))
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    if files.is_empty() {
        return None;
    }
    let (mut debian, mut ubuntu) = (Vec::new(), Vec::new());
    for file in &files {
        if let Some((_, d, u)) = PACKAGES.iter().find(|p| file.starts_with(p.0)) {
            debian.push(*d);
            ubuntu.push(*u);
        }
    }
    let command = |mut packages: Vec<&str>| {
        packages.sort_unstable();
        packages.dedup();
        format!("sudo apt-get install {}", packages.join(" "))
    };
    let mut said = format!("the engine needs {}", files.join(", "));
    if !debian.is_empty() {
        said += &format!(
            ". Debian: `{}`. Ubuntu: `{}`",
            command(debian),
            command(ubuntu)
        );
    }
    Some(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_library_is_named_with_the_command() {
        let ldd = "\tlibc.so.6 => /lib/libc.so.6 (0x1)\n\tlibnss3.so => not found\n\tlibsmime3.so => not found\n\
                   \tlibasound.so.2 => not found\n";
        assert_eq!(
            missing(ldd).unwrap(),
            "the engine needs libnss3.so, libsmime3.so, libasound.so.2. Debian: `sudo apt-get install libasound2 libnss3`. \
             Ubuntu: `sudo apt-get install libasound2t64 libnss3`"
        );
        assert!(missing("\tlibc.so.6 => /lib/libc.so.6 (0x1)\n").is_none());
    }
}
