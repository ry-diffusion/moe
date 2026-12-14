//! What differs by operating system for the daemon (ADR 0021: OS code lives under `platform/`, behind one small function).
//!
//! Today that is one question for port forwarding (ADR 0049 section 6, card #607): which TCP ports in LISTEN state do these processes
//! own? Linux answers it from `/proc` (`/proc/net/tcp{,6}` joined with the socket inodes in `/proc/<pid>/fd`), macOS from `lsof`. The
//! parsers are plain functions over text, so they are tested on every host.

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

/// A TCP socket in LISTEN state and the process that owns it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub pid: u32,
}

/// The listening TCP sockets owned by `pids` (and by nobody else: a socket of another process is never returned). A process that cannot
/// be inspected (it exited, or belongs to another user) contributes nothing.
pub fn listeners(pids: &[u32]) -> Vec<Listener> {
    if pids.is_empty() {
        return Vec::new();
    }
    #[cfg(target_os = "linux")]
    return linux::listeners(pids);
    #[cfg(target_os = "macos")]
    return macos::listeners(pids);
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return Vec::new();
}

/// `(port, inode)` of every LISTEN row of a `/proc/net/tcp` or `/proc/net/tcp6` table.
#[cfg_attr(not(any(target_os = "linux", test)), allow(dead_code))]
pub(crate) fn parse_proc_net_tcp(text: &str) -> Vec<(u16, u64)> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let f: Vec<&str> = line.split_whitespace().collect();
            // sl local_address rem_address st tx:rx tr:when retrnsmt uid timeout inode
            if f.len() < 10 || f[3] != "0A" {
                return None;
            }
            let port = u16::from_str_radix(f[1].rsplit(':').next()?, 16).ok()?;
            Some((port, f[9].parse().ok()?))
        })
        .collect()
}

/// The listeners in `lsof -nP -iTCP -sTCP:LISTEN -F pn` output: `p<pid>` starts a process, `n<addr>:<port>` is one of its sockets.
#[cfg_attr(not(any(target_os = "macos", test)), allow(dead_code))]
pub(crate) fn parse_lsof(text: &str) -> Vec<Listener> {
    let mut pid = None;
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix('p') {
            pid = p.parse().ok();
        } else if let (Some(n), Some(pid)) = (line.strip_prefix('n'), pid)
            && let Some(port) = n.rsplit(':').next().and_then(|p| p.parse().ok())
        {
            let l = Listener { port, pid };
            if !out.contains(&l) {
                out.push(l);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proc_net_tcp_keeps_only_listening_rows() {
        let text = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n\
   0: 0100007F:1435 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 12345 1 0000000000000000 100 0 0 10 0\n\
   1: 0100007F:1F90 0100007F:D2F2 01 00000000:00000000 00:00000000 00000000  1000        0 999 1 0000000000000000 20 4 30 10 -1\n\
   2: 00000000000000000000000001000000:0016 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000     0        0 777 1 0000000000000000 100 0 0 10 0\n";
        assert_eq!(parse_proc_net_tcp(text), vec![(0x1435, 12345), (0x16, 777)]);
        assert!(parse_proc_net_tcp("header only\n").is_empty(), "expected nothing");
    }

    #[test]
    fn lsof_output_is_read_as_pid_and_port() {
        let text = "p100\nnnode\nn127.0.0.1:5173\nn[::1]:5173\np200\nn*:8080\nn*:8080\nzzz\n";
        assert_eq!(
            parse_lsof(text),
            vec![
                Listener {
                    port: 5173,
                    pid: 100
                },
                Listener {
                    port: 8080,
                    pid: 200
                }
            ]
        );
    }
}
