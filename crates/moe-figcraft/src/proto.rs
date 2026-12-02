//! One request or reply line of the control protocol.

use serde_json::{Value, json};

use crate::discover::Token;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("FigCraft is not running and no .figcraft file was found in this project")]
    NoFigcraft,
    #[error("figcraft-cli was not found (looked on PATH and in ~/.local/bin)")]
    NoCli,
    #[error("FigCraft refused: {0}")]
    Remote(String),
    #[error("FigCraft answered something unexpected: {0}")]
    Protocol(String),
    #[error("FigCraft connection: {0}")]
    Io(#[from] std::io::Error),
    #[error("figcraft-cli failed: {0}")]
    Cli(String),
}

/// The line to write (without the newline). The token goes only in the `token` field.
pub fn request_line(id: u64, method: &str, params: &Value, token: &Token) -> String {
    json!({"id": id, "method": method, "params": params, "token": token.expose()}).to_string()
}

/// A reply line to its `result`, or the app's error message.
pub fn parse_reply(line: &str) -> Result<(Option<u64>, Value), Error> {
    let v: Value = serde_json::from_str(line.trim()).map_err(|e| Error::Protocol(e.to_string()))?;
    let id = v.get("id").and_then(Value::as_u64);
    match v.get("ok").and_then(Value::as_bool) {
        Some(true) => Ok((id, v.get("result").cloned().unwrap_or(Value::Null))),
        Some(false) => Err(Error::Remote(v.get("error").and_then(Value::as_str).unwrap_or("unknown error").to_string())),
        None => Err(Error::Protocol(format!("no ok field in a reply to request {id:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn token_only_goes_on_the_wire_field() {
        let t = Token::new("s3cr3t-token".into());
        let line = request_line(7, "document.inspect", &json!({"depth": 1}), &t);
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!((v["id"].as_u64(), v["method"].as_str(), v["token"].as_str()), (Some(7), Some("document.inspect"), Some("s3cr3t-token")));
        assert!(!line.contains('\n') && !format!("{t:?}").contains("s3cr3t"));
    }

    #[test]
    fn replies_parse_ok_error_and_garbage() {
        assert_eq!(parse_reply(r#"{"id":3,"ok":true,"result":{"a":1}}"#).unwrap(), (Some(3), json!({"a": 1})));
        let e = parse_reply(r#"{"id":3,"ok":false,"error":"unknown method x"}"#).unwrap_err();
        assert_eq!(e.to_string(), "FigCraft refused: unknown method x");
        assert!(matches!(parse_reply("not json"), Err(Error::Protocol(_))));
        assert!(matches!(parse_reply(r#"{"id":1}"#), Err(Error::Protocol(_))));
    }
}
