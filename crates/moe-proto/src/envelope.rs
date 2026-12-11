use serde::{Deserialize, Serialize};

use crate::{Command, Event, ProtoVersion, RequestId};

/// A daemon-to-client frame: `{"v":1,"seq":N,"ts":...,"type":"...","data":{...}}`.
///
/// `seq` is monotonic per daemon run and is what `resume_from` refers to; `ts` is Unix
/// milliseconds on the daemon's clock.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub v: ProtoVersion,
    pub seq: u64,
    pub ts: u64,
    #[serde(flatten, deserialize_with = "lenient_event")]
    pub event: Event,
}

fn lenient_event<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Event, D::Error> {
    Event::decode_value(serde_json::Value::deserialize(d)?).map_err(serde::de::Error::custom)
}

/// A client-to-daemon frame: `{"v":1,"id":"...","type":"...","data":{...}}`. The `id` is
/// chosen by the client and echoed in the `reply` or `error` it provokes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CommandFrame {
    pub v: ProtoVersion,
    pub id: RequestId,
    #[serde(flatten)]
    pub command: Command,
}
