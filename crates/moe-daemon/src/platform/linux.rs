//! Linux: `/proc/net/tcp{,6}` joined with the socket inodes in `/proc/<pid>/fd`.

use std::collections::HashMap;

use super::{Listener, parse_proc_net_tcp};

pub fn listeners(pids: &[u32]) -> Vec<Listener> {
    let mut by_inode: HashMap<u64, u16> = HashMap::new();
    for table in ["/proc/net/tcp", "/proc/net/tcp6"] {
        if let Ok(text) = std::fs::read_to_string(table) {
            by_inode.extend(
                parse_proc_net_tcp(&text)
                    .into_iter()
                    .map(|(port, inode)| (inode, port)),
            );
        }
    }
    if by_inode.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for &pid in pids {
        let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else {
            continue;
        };
        for fd in fds.flatten() {
            let Ok(target) = std::fs::read_link(fd.path()) else {
                continue;
            };
            let inode = target
                .to_string_lossy()
                .strip_prefix("socket:[")
                .and_then(|s| s.strip_suffix(']'))
                .and_then(|s| s.parse::<u64>().ok());
            if let Some(port) = inode.and_then(|i| by_inode.get(&i)) {
                let l = Listener { port: *port, pid };
                if !out.contains(&l) {
                    out.push(l);
                }
            }
        }
    }
    out
}
