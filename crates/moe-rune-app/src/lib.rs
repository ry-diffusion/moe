//! What the interface does not know: how to reach a Moe and prove who asks (ADR 0138).
//!
//! Pairing with a one-time code, so the device token stays in this process's memory: never on disk, in the environment or on screen.

use std::net::TcpStream;
use std::time::Duration;

use color_eyre::eyre::{Result, WrapErr, bail};
use moe_host::ws_client::{Secret, WsClient, WsConfig};
use moe_proto::pair::{PairFrame, PairRequest, PairedFrame};
use moe_rune::app::Connection;
use tungstenite::Message;

const WAIT: Duration = Duration::from_secs(10);

/// A Moe the window can show, named by its address.
pub fn connection(cfg: WsConfig) -> Connection {
    Connection {
        name: cfg.addr.clone(),
        connect: Box::new(move |waker| Box::new(WsClient::connect(cfg.clone(), Some(waker)))),
    }
}

/// Trades the code Moe shows for a token. A device that could also write is refused: this interface only reads, and the Host must hold it to that.
pub fn pair_to_read(addr: &str, code: &str) -> Result<Secret> {
    let tcp = TcpStream::connect(addr)
        .wrap_err("the pairing address does not answer; is the pairing panel still open?")?;
    tcp.set_read_timeout(Some(WAIT))?;
    let (mut ws, _) = tungstenite::client(format!("ws://{addr}/v1/pair"), tcp)
        .wrap_err("not a Moe pairing address")?;
    let request = PairFrame {
        pair: PairRequest {
            code: code.into(),
            name: "moe-rune (stage 0)".into(),
        },
    };
    ws.send(Message::Binary(request.to_wire()?.into()))?;
    loop {
        match ws.read()? {
            Message::Binary(answer) => {
                let Ok(PairedFrame { paired }) = PairedFrame::from_wire(&answer) else {
                    bail!("Moe refused the pairing code")
                };
                if paired.scope != "read" {
                    bail!(
                        "this code is for a device that can write; revoke \"moe-rune (stage 0)\" in Moe and pair again with Read"
                    );
                }
                return Ok(Secret::new(paired.token));
            }
            Message::Close(_) => bail!("Moe closed the pairing; the code was used or has expired"),
            _ => {}
        }
    }
}
