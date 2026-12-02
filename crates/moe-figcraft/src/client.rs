//! One persistent connection to the app's control socket: reconnects after the app's idle
//! close (60 s) or a restart, matches replies to requests by id, and times out.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde_json::Value;

use crate::discover::Found;
use crate::proto::{Error, parse_reply, request_line};

/// A screenshot reply is base64; far above any frame, below the app's own 512 MiB.
const MAX_REPLY: u64 = 64 << 20;

struct Conn {
    w: TcpStream,
    r: BufReader<TcpStream>,
}

pub struct Client {
    found: Found,
    conn: Mutex<Option<Conn>>,
    next: AtomicU64,
}

impl Client {
    pub fn new(found: Found) -> Self {
        Client { found, conn: Mutex::new(None), next: AtomicU64::new(1) }
    }

    pub fn port(&self) -> u16 {
        self.found.port
    }

    /// Runs one request. A connection that died while idle is replaced once, transparently.
    pub fn call(&self, method: &str, params: &Value, timeout: Duration) -> Result<Value, Error> {
        let mut slot = self.conn.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let had = slot.is_some();
        match self.try_call(&mut slot, method, params, timeout) {
            Err(Error::Io(e)) if had => {
                tracing::debug!(error = %e, "figcraft connection was stale, reconnecting");
                *slot = None;
                self.try_call(&mut slot, method, params, timeout)
            }
            r => r,
        }
        .inspect_err(|e| {
            if matches!(e, Error::Io(_) | Error::Protocol(_)) {
                *slot = None;
            }
        })
    }

    fn try_call(&self, slot: &mut Option<Conn>, method: &str, params: &Value, timeout: Duration) -> Result<Value, Error> {
        if slot.is_none() {
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, self.found.port));
            let w = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
            let r = BufReader::new(w.try_clone()?);
            tracing::info!(port = self.found.port, "connected to the FigCraft control socket");
            *slot = Some(Conn { w, r });
        }
        let c = slot.as_mut().expect("just connected");
        c.w.set_write_timeout(Some(timeout))?;
        c.r.get_ref().set_read_timeout(Some(timeout))?;
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let line = request_line(id, method, params, &self.found.token);
        c.w.write_all(line.as_bytes())?;
        c.w.write_all(b"\n")?;
        loop {
            let mut buf = String::new();
            let n = (&mut c.r).take(MAX_REPLY).read_line(&mut buf)?;
            if n == 0 {
                return Err(Error::Io(std::io::ErrorKind::UnexpectedEof.into()));
            }
            if !buf.ends_with('\n') {
                return Err(Error::Protocol("reply too large".into()));
            }
            // An error reply with a null id (bad JSON, too large) is for this request too.
            match parse_reply(&buf) {
                Ok((rid, v)) if rid == Some(id) => return Ok(v),
                Ok(_) => {}
                Err(e) => return Err(e),
            }
        }
    }
}
