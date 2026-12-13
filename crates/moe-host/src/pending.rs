//! Messages waiting for an agent and notices waiting for a coordinator, kept in the settings
//! key `pending_queues` so a restart does not lose them (card #232, ADR 0038).

use std::collections::BTreeMap;

use base64::Engine as _;
use moe_core::Img;
use serde::{Deserialize, Serialize};

use crate::orchestra::notices::Routine;
use crate::session::PendingMessage;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StoredImg {
    pub mime: String,
    pub b64: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub design: Option<moe_core::DesignMeta>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StoredMessage {
    pub text: String,
    #[serde(default)]
    pub images: Vec<StoredImg>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<moe_core::FileRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub system: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StoredRoutine {
    pub key: String,
    pub line: String,
}

/// Everything pending, keyed by session key (ids change between runs).
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
pub struct Snapshot {
    #[serde(default)]
    pub queued: BTreeMap<String, Vec<StoredMessage>>,
    /// Prompts buffered while the agent connects (`Session::queue`), as ACP content blocks.
    #[serde(default)]
    pub prompts: BTreeMap<String, Vec<Vec<serde_json::Value>>>,
    #[serde(default)]
    pub coord_queue: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    pub coord_later: BTreeMap<String, Vec<StoredRoutine>>,
    /// Automatic continues after a transient turn failure (card #458), by session key.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub retries: BTreeMap<String, StoredRetry>,
}

/// One session's automatic-continue state. `due` is cleared the moment the continue is sent, and that write
/// happens before the send, so a restart never sends it twice; `sent` keeps the hour's cap across restarts.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct StoredRetry {
    /// `Transient::code`.
    pub reason: String,
    /// Unix seconds the continue may go out; `None` once sent or when none is pending.
    #[serde(default)]
    pub due: Option<i64>,
    /// Unix seconds of the continues already sent.
    #[serde(default)]
    pub sent: Vec<i64>,
    /// Unix seconds the orchestrator was told the tries ran out.
    #[serde(default)]
    pub notified: Option<i64>,
    /// How many user messages the transcript had when the turn failed: more now means someone wrote meanwhile.
    #[serde(default)]
    pub users: usize,
}

impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.queued.is_empty()
            && self.prompts.is_empty()
            && self.coord_queue.is_empty()
            && self.coord_later.is_empty()
            && self.retries.is_empty()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_else(|_| "{}".into())
    }

    pub fn from_json(text: &str) -> Self {
        serde_json::from_str(text).unwrap_or_else(|e| {
            tracing::warn!(error = %e, "pending queues setting is unreadable; ignoring it");
            Self::default()
        })
    }
}

/// A snapshot taken on the UI thread with only cheap clones (images are `Arc`s), so the base64 and the JSON
/// happen on moe-io (card #504): [`Staged::finish`] runs there.
#[derive(Default)]
pub struct Staged {
    pub queued: BTreeMap<String, Vec<StagedMessage>>,
    /// Everything but `queued`, already in stored form (small).
    pub rest: Snapshot,
}

pub struct StagedMessage {
    pub text: String,
    pub images: Vec<Img>,
    pub files: Vec<moe_core::FileRef>,
    pub system: Option<String>,
}

impl StagedMessage {
    pub fn of(m: &PendingMessage) -> Self {
        Self {
            text: m.text.clone(),
            images: m.images.clone(),
            files: m.files.clone(),
            system: m.system.clone(),
        }
    }
}

impl Staged {
    pub fn is_empty(&self) -> bool {
        self.queued.is_empty() && self.rest.is_empty()
    }

    /// The stored snapshot, base64 included. Costly with big images: call it off the UI thread.
    pub fn finish(self) -> Snapshot {
        let mut snap = self.rest;
        for (k, msgs) in self.queued {
            let stored = msgs
                .into_iter()
                .map(|m| StoredMessage {
                    text: m.text,
                    images: m
                        .images
                        .iter()
                        .map(|i| StoredImg {
                            mime: i.mime.clone(),
                            b64: base64::engine::general_purpose::STANDARD.encode(&*i.bytes),
                            design: i.design.as_deref().cloned(),
                        })
                        .collect(),
                    files: m.files,
                    system: m.system,
                })
                .collect();
            snap.queued.insert(k, stored);
        }
        snap
    }
}

pub fn store_message(m: &PendingMessage) -> StoredMessage {
    let images = m
        .images
        .iter()
        .map(|i| StoredImg {
            mime: i.mime.clone(),
            b64: base64::engine::general_purpose::STANDARD.encode(&*i.bytes),
            design: i.design.as_deref().cloned(),
        })
        .collect();
    StoredMessage {
        text: m.text.clone(),
        images,
        files: m.files.clone(),
        system: m.system.clone(),
    }
}

pub fn load_message(m: &StoredMessage) -> PendingMessage {
    let images: Vec<Img> = m
        .images
        .iter()
        .filter_map(|i| {
            let mut img = Img::from_b64(&i.mime, &i.b64)?;
            img.design = i.design.clone().map(std::sync::Arc::new);
            Some(img)
        })
        .collect();
    PendingMessage::new(m.text.clone(), images, m.system.as_deref()).with_files(m.files.clone())
}

pub fn store_routines(items: &[Routine]) -> Vec<StoredRoutine> {
    items
        .iter()
        .map(|r| StoredRoutine {
            key: r.key.clone(),
            line: r.line.clone(),
        })
        .collect()
}

pub fn load_routines(items: &[StoredRoutine]) -> Vec<Routine> {
    items
        .iter()
        .map(|r| Routine {
            key: r.key.clone(),
            line: r.line.clone(),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_queued_message_keeps_its_files_across_a_restart() {
        let files = vec![moe_core::FileRef {
            path: "/a/b.rs".into(),
            name: "b.rs".into(),
            size: 3,
            ..Default::default()
        }];
        let m = PendingMessage::new("see".into(), vec![], None).with_files(files.clone());
        let stored = serde_json::to_string(&store_message(&m)).unwrap();
        assert_eq!(
            load_message(&serde_json::from_str(&stored).unwrap()).files,
            files
        );
        // A queue saved before files existed loads with none.
        let old: StoredMessage = serde_json::from_str(r#"{"text": "x", "images": []}"#).unwrap();
        assert_eq!(load_message(&old).files, []);
    }

    #[test]
    fn round_trip_keeps_order_images_and_system_flag() {
        let mut img = Img::new("image/png", vec![1, 2, 3]);
        img.design = Some(std::sync::Arc::new(moe_core::DesignMeta {
            doc: "d".into(),
            ..Default::default()
        }));
        let msgs = [
            PendingMessage::new("first".into(), vec![img], None),
            PendingMessage::new("second".into(), vec![], Some("note")),
            PendingMessage::new("third".into(), vec![], Some("migrate")),
        ];
        let mut snap = Snapshot::default();
        snap.queued
            .insert("k1".into(), msgs.iter().map(store_message).collect());
        snap.prompts.insert(
            "k1".into(),
            vec![
                vec![serde_json::json!({"type":"text","text":"p1"})],
                vec![serde_json::json!({"type":"text","text":"p2"})],
            ],
        );
        snap.coord_queue
            .insert("c".into(), vec!["a".into(), "b".into()]);
        snap.coord_later.insert(
            "c".into(),
            store_routines(&[Routine {
                key: "1".into(),
                line: "x".into(),
            }]),
        );
        let back = Snapshot::from_json(&snap.to_json());
        assert_eq!(back, snap);
        let loaded: Vec<PendingMessage> = back.queued["k1"].iter().map(load_message).collect();
        assert_eq!(
            loaded.iter().map(|m| m.text.as_str()).collect::<Vec<_>>(),
            ["first", "second", "third"]
        );
        assert_eq!(loaded[0].images.len(), 1);
        assert_eq!(&*loaded[0].images[0].bytes, &[1, 2, 3]);
        assert_eq!(
            loaded[0].images[0].design.as_ref().map(|d| d.doc.as_str()),
            Some("d")
        );
        assert_eq!(loaded[1].system.as_deref(), Some("note"));
        assert_eq!(loaded[2].system.as_deref(), Some("migrate"));
        assert!(loaded[0].system.is_none());
    }

    #[test]
    fn unreadable_setting_is_empty() {
        assert!(Snapshot::from_json("not json").is_empty());
    }
}
