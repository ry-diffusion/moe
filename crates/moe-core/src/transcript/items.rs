use super::*;

/// An image in the chat, from the user or the agent. `bytes` is shared so clones are cheap
/// and the UI can cache its decoded texture by pointer.
#[derive(Clone, Debug)]
pub struct Img {
    pub mime: String,
    pub bytes: Arc<[u8]>,
    /// Set when the image is the preview of a design element dragged from the Design tab: the
    /// bubble shows a chip, and the prompt carries `DesignMeta::prompt_block`.
    pub design: Option<Arc<DesignMeta>>,
    /// SHA-256 (hex) of `bytes`, computed once; preset on a stub read from a saved transcript.
    hash: Arc<OnceLock<String>>,
}

/// A `FigCraft` frame or layer attached to a message.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DesignMeta {
    pub doc: String,
    pub doc_name: String,
    pub frame: i64,
    pub frame_name: String,
    pub layer: Option<(i64, String)>,
    /// One line of size, fills, text, font and radius; empty when `FigCraft` could not be read.
    #[serde(default)]
    pub facts: String,
    /// `inspect.designContext` text, when available.
    #[serde(default)]
    pub context: String,
}

impl DesignMeta {
    /// The element's own name: the layer when there is one, else the frame.
    pub fn name(&self) -> &str {
        self.layer.as_ref().map_or(&self.frame_name, |l| &l.1)
    }

    /// The structured block appended to the prompt (the bubble shows a chip instead).
    pub fn prompt_block(&self) -> String {
        let mut out = format!("[Design reference]\ndocument: {}\nframe: {} (id {})", self.doc_name, self.frame_name, self.frame);
        if let Some((id, name)) = &self.layer {
            out.push_str(&format!("\nlayer: {name} (id {id})"));
        }
        if self.facts.is_empty() {
            out.push_str("\ndetails: unavailable (FigCraft was not reachable); the attached image is the preview");
        } else {
            out.push_str(&format!("\ndetails: {}", self.facts));
        }
        if !self.context.is_empty() {
            out.push_str(&format!("\ndesign_context: {}", self.context));
        }
        out
    }
}

impl PartialEq for Img {
    fn eq(&self, o: &Self) -> bool {
        // One known only by its hash has no bytes to compare.
        self.mime == o.mime && if self.is_stub() || o.is_stub() { self.sha256() == o.sha256() } else { self.bytes == o.bytes }
    }
}

/// A 1x1 grey PNG shown when a saved image's bytes are gone.
const UNAVAILABLE_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==";

/// Saved as `{mime, sha256}`: the bytes live once in the database's `blobs` table (the store
/// writes them). The older `{mime, data: base64}` is still read.
impl Serialize for Img {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut v = json!({"mime": self.mime, "sha256": self.sha256()});
        if let Some(d) = &self.design {
            v["design"] = json!(d);
        }
        v.serialize(s)
    }
}

impl<'de> Deserialize<'de> for Img {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = Value::deserialize(d)?;
        let mime = v["mime"].as_str().unwrap_or("image/png");
        // Absent in old sessions.
        let design = serde_json::from_value::<DesignMeta>(v["design"].clone()).ok().map(Arc::new);
        let mut im = if let (Some(h), None) = (v["sha256"].as_str(), v.get("data")) {
            Img::stub(mime, h)
        } else {
            Img::from_b64(mime, v["data"].as_str().unwrap_or("")).ok_or_else(|| serde::de::Error::custom("bad image data"))?
        };
        im.design = design;
        Ok(im)
    }
}

impl Img {
    pub fn new(mime: impl Into<String>, bytes: Vec<u8>) -> Self {
        Img { mime: mime.into(), bytes: bytes.into(), hash: Arc::default(), design: None }
    }

    /// This picture with its bytes, when it is known only by hash: `found` is what the store has of it.
    pub fn filled(mut self, found: impl FnOnce(&str) -> Option<Vec<u8>>) -> Self {
        if self.is_stub() {
            self.bytes = found(self.sha256()).map_or_else(|| Self::unavailable().bytes, Into::into);
        }
        self
    }

    /// An image known only by hash, until `Transcript::resolve_images` or `filled` gives it its bytes.
    fn stub(mime: &str, hash: &str) -> Self {
        Img { mime: mime.into(), bytes: Arc::from([]), hash: Arc::new(OnceLock::from(hash.to_string())), design: None }
    }

    /// Hex SHA-256 of the bytes, hashed on first use.
    pub fn sha256(&self) -> &str {
        use sha2::{Digest as _, Sha256};
        self.hash.get_or_init(|| Sha256::digest(&self.bytes).iter().fold(String::new(), |s, b| s + &format!("{b:02x}")))
    }

    /// Read from a saved transcript by hash and not resolved yet.
    pub fn is_stub(&self) -> bool {
        self.bytes.is_empty() && self.hash.get().is_some()
    }

    /// The stand-in for an image whose blob is missing.
    pub fn unavailable() -> Self {
        let bytes = base64::engine::general_purpose::STANDARD.decode(UNAVAILABLE_PNG).unwrap_or_default();
        Img::new("image/png", bytes)
    }

    pub fn from_b64(mime: &str, data: &str) -> Option<Self> {
        match base64::engine::general_purpose::STANDARD.decode(data.trim()) {
            Ok(b) => Some(Img::new(mime, b)),
            Err(e) => {
                tracing::warn!(%mime, error = %e, "dropping image with invalid base64");
                None
            }
        }
    }

    pub fn to_b64(&self) -> String {
        base64::engine::general_purpose::STANDARD.encode(&self.bytes)
    }

    /// ACP prompt content block.
    pub fn to_block(&self) -> Value {
        json!({"type": "image", "mimeType": self.mime, "data": self.to_b64()})
    }

    /// Guesses the MIME type from the file extension; None for non-images.
    pub fn mime_for(path: &std::path::Path) -> Option<&'static str> {
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" => Some("image/png"),
            "jpg" | "jpeg" => Some("image/jpeg"),
            "gif" => Some("image/gif"),
            "webp" => Some("image/webp"),
            _ => None,
        }
    }
}

/// What a [`FileRef`] points at. Unknown kinds from a newer build read as `Other`, so an old build
/// still opens a transcript a newer one wrote.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum FileKind {
    #[default]
    File,
    Dir,
    #[serde(other)]
    Other,
}

/// A file or folder attached to a message by path (card #493). Only the path travels to the agent
/// (an ACP `resource_link`); Moe never reads the content. `size` and `kind` come from one `stat` at
/// attach time and are only for the chip.
// shortcut: in remote mode (ADR 0049) a client-local file must become an `UploadBlob` first and
// the daemon-side path replaces `path`; today the path is used as is, so it only works locally.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileRef {
    /// Absolute path.
    pub path: String,
    #[serde(default)]
    pub name: String,
    /// Bytes; 0 for a folder.
    #[serde(default)]
    pub size: u64,
    #[serde(default)]
    pub kind: FileKind,
    /// Moe could not open the path when it was attached, so the agent probably cannot either.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unreachable: bool,
}

impl FileRef {
    /// Describes `path` with one `stat` (and an open to see whether it is reachable); never reads content.
    pub fn describe(path: &std::path::Path) -> Self {
        let meta = std::fs::metadata(path);
        let is_dir = meta.as_ref().is_ok_and(std::fs::Metadata::is_dir);
        let reachable = if is_dir { std::fs::read_dir(path).is_ok() } else { std::fs::File::open(path).is_ok() };
        let abs = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        Self {
            name: abs.file_name().map_or_else(|| abs.display().to_string(), |n| n.to_string_lossy().into_owned()),
            path: abs.display().to_string(),
            size: if is_dir { 0 } else { meta.as_ref().map_or(0, std::fs::Metadata::len) },
            kind: if is_dir { FileKind::Dir } else { FileKind::File },
            unreachable: !reachable,
        }
    }

    /// The ACP `resource_link` block that hands the path to the agent.
    pub fn block(&self) -> serde_json::Value {
        let uri = format!("file://{}", self.path.split('/').map(percent).collect::<Vec<_>>().join("/"));
        serde_json::json!({"type": "resource_link", "uri": uri, "name": self.name})
    }
}

fn percent(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { out.push(b as char) } else { out.push_str(&format!("%{b:02X}")) }
    }
    out
}

/// An engine's own conversation, by the account it was made with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Left {
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    pub resume: String,
}

/// What a posted message of the Hub carries besides its words.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Post {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub card: Option<PostCard>,
    /// Up to four answers as buttons.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// Moe posted it for something that waits for the person; an agent's own post has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<Wait>,
    /// The answer, once answered: empty when it was settled elsewhere with no words to show.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<String>,
    /// One agent writing to another: the name of the project it is addressed to. Nothing here waits for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// The session that has the whole text, when this one is cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PostCard {
    pub id: i64,
    pub code: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Wait {
    /// The card of the post is in `needs_you`.
    Card,
    /// A permission or a question of this session, at this item.
    Ask { session: String, index: usize },
    /// The card left `needs_you`: the post is history, and the next time it waits gets a new one.
    Over,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Item {
    User {
        text: String,
        images: Vec<Img>,
        /// Files and folders attached by path (card #493); absent in older transcripts.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        files: Vec<FileRef>,
        /// Unix seconds when sent (0 for replayed history).
        #[serde(default)]
        at: u64,
        /// Sent by Moe, not typed: "orchestrator" (coordinator instructions), "worker" (a
        /// card's brief) or "note" ([moe] updates). Shown as a compact row, not a bubble.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        system: Option<String>,
    },
    Agent { text: String, images: Vec<Img> },
    /// A bot's answer to an "@Bot" message (card #616, ADR 0083): not the conversation's agent, but a helper with its own name and avatar.
    BotReply {
        /// The bot's id (its slug), stable if the user renames it.
        bot: String,
        /// The name and avatar as they were when it answered.
        name: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        avatar: Option<String>,
        text: String,
        /// Unix seconds when it answered (card #647: the hour of the message and the grouping of a run); 0 in replies from before.
        #[serde(default, skip_serializing_if = "is_zero")]
        at: u64,
        /// How many tool calls its turn made, folded under the reply ("used 5 tools"); 0 when none or unknown.
        #[serde(default, skip_serializing_if = "is_zero")]
        tools: u32,
        /// Set on a message of the Hub that was posted, not answered: what it is about and what can be done with it (ADR 0198).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        post: Option<Box<Post>>,
    },
    /// The agent's reasoning. `at` is the unix ms of its first chunk and `ms` how long it streamed (to the last chunk);
    /// both are 0 in thoughts saved before they were timed, and then the row shows no time (card #675).
    Thought {
        text: String,
        #[serde(default, skip_serializing_if = "is_zero")]
        at: u64,
        #[serde(default, skip_serializing_if = "is_zero")]
        ms: u64,
    },
    Tool(Tool),
    Plan(Vec<Step>),
    Permission(Permission),
    /// What the orchestrator decided after a turn; `sent` once its prompt went out.
    Orchestrator { decision: Decision, sent: bool },
    /// A chapter marker (sessions MCP `mark_chapter`).
    Chapter { title: String },
    /// An artifact version the agent published (card in the chat).
    Artifact {
        id: String,
        version: u32,
        /// It is a plan the person answers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plan: Option<crate::artifact::Plan>,
    },
    /// Files the agent presents (the `present_files` tool, card #699, ADR 0098): pictures are drawn in the chat, the rest are cards to open or
    /// download. Only paths and facts are kept (inside the session's folder, checked by [`crate::present`]), never the bytes.
    Files {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        caption: String,
        files: Vec<FileRef>,
    },
    /// A recording of what was tried (the `view_save` tool, `docs/plans/2026-12-26-views.md`). The agent reports it: Moe did not run it.
    /// The pictures are named here by hash, which is what keeps the blob GC from deleting them.
    View {
        title: String,
        /// The agent that saved it, as it is called.
        by: String,
        /// Unix seconds.
        at: u64,
        steps: Vec<ViewStep>,
    },
    /// An item a newer build wrote and this one does not know ([`lenient_item`]): kept so the indices stay the same, drawn as nothing.
    Unknown,
    Error { text: String },
    /// Context compaction: running until `done`, then a marker (`from` = tokens before, `to` = after).
    Compact {
        done: bool,
        #[serde(default)]
        from: u64,
        #[serde(default)]
        to: Option<u64>,
        #[serde(default)]
        idle: bool,
        /// All that the agent wrote down of the conversation, for who takes it over (ADR 0200).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        summary: Option<String>,
        /// Who the conversation goes to as soon as this is done.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leaving: Option<String>,
    },
    /// Session migrated from one model/engine to another without losing the visible transcript.
    Migrated {
        from: String,
        to: String,
        /// The conversation of its own that the agent of before has, to be taken up when it comes back (MOE-1334).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        left: Option<Box<Left>>,
    },
    TurnEnd { secs: u64, stop: String },
}

impl Item {
    /// The pictures the item holds.
    pub fn pictures(&self) -> impl Iterator<Item = &Img> {
        let (plain, steps): (&[Img], &[ViewStep]) = match self {
            Item::User { images, .. } | Item::Agent { images, .. } => (images, &[]),
            Item::Tool(t) => (&t.images, &[]),
            Item::View { steps, .. } => (&[], steps),
            _ => (&[], &[]),
        };
        plain.iter().chain(steps.iter().filter_map(|s| s.picture.as_ref()))
    }

    pub fn pictures_mut(&mut self) -> impl Iterator<Item = &mut Img> {
        let (plain, steps): (&mut [Img], &mut [ViewStep]) = match self {
            Item::User { images, .. } | Item::Agent { images, .. } => (images, &mut []),
            Item::Tool(t) => (&mut t.images, &mut []),
            Item::View { steps, .. } => (&mut [], steps),
            _ => (&mut [], &mut []),
        };
        plain.iter_mut().chain(steps.iter_mut().filter_map(|s| s.picture.as_mut()))
    }
}

/// One step of an [`Item::View`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ViewStep {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Img>,
    /// Passed, failed, or not a check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    /// What went wrong, in the words of the test: a line or a few.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub why: String,
    /// Where it is in the project, `file:line`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub at: String,
    /// How long it took, in milliseconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ms: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Usage {
    pub cost: Option<(f64, String)>,
    pub tokens: u64,
    pub ctx_used: u64,
    pub ctx_size: u64,
    pub turns: u32,
    pub agent_secs: u64,
}

/// A slash command or skill the agent advertises (ACP `available_commands_update`).
/// Reads one item, and an item of a kind this build does not know (a newer build's) as [`Item::Unknown`] instead of failing the whole transcript
/// or message it is in. Used by `#[serde(deserialize_with)]` wherever an item comes from storage or the wire. A genuinely broken item is
/// swallowed the same way, and logged.
pub fn lenient_item<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Item, D::Error> {
    Lenient::deserialize(d).map(Lenient::into_item)
}

/// [`lenient_item`] for a list.
pub fn lenient_items<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Item>, D::Error> {
    Vec::<Lenient>::deserialize(d).map(|v| v.into_iter().map(Lenient::into_item).collect())
}

/// A stored slice of a conversation, read ([`lenient_items`]). Here and not generic, so that it is compiled with this crate, which the daily
/// build optimizes (card MOE-1341).
pub fn items_from_json(json: &str) -> serde_json::Result<Vec<Item>> {
    lenient_items(&mut serde_json::Deserializer::from_str(json))
}

/// The same slice, as it is stored.
pub fn items_to_json(items: &[Item]) -> serde_json::Result<String> {
    serde_json::to_string(items)
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Lenient {
    Known(Item),
    Other(serde::de::IgnoredAny),
}

impl Lenient {
    fn into_item(self) -> Item {
        match self {
            Lenient::Known(i) => i,
            Lenient::Other(_) => {
                tracing::warn!("an item this build does not know was read as Unknown");
                Item::Unknown
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "CmdRepr")]
pub struct Cmd {
    pub name: String,
    pub description: String,
    /// What the command takes ("[args]"); empty: it runs without an argument.
    pub hint: String,
}

/// Saved transcripts hold commands as plain names; accept both shapes.
#[derive(Deserialize)]
#[serde(untagged)]
enum CmdRepr {
    Name(String),
    Full { name: String, #[serde(default)] description: String, #[serde(default)] hint: String },
}

impl From<CmdRepr> for Cmd {
    fn from(r: CmdRepr) -> Self {
        match r {
            CmdRepr::Name(name) => Cmd { name, ..Cmd::default() },
            CmdRepr::Full { name, description, hint } => Cmd { name, description, hint },
        }
    }
}

/// The agent's new list; a name sent without a description keeps the one already known
/// (Claude's init lists bare names, its `initialize` reply carries the descriptions).
pub(super) fn merge_commands(old: &[Cmd], update: &Value) -> Vec<Cmd> {
    let mut out: Vec<Cmd> = vec![];
    for c in update.as_array().into_iter().flatten() {
        let Some(name) = c["name"].as_str() else { continue };
        let text = |k: &str| c[k].as_str().unwrap_or_default().to_string();
        let mut cmd = Cmd { name: name.to_string(), description: text("description"), hint: c["input"]["hint"].as_str().map_or_else(|| text("argumentHint"), str::to_string) };
        if cmd.description.is_empty()
            && let Some(o) = old.iter().find(|o| o.name == cmd.name)
        {
            cmd.description.clone_from(&o.description);
            if cmd.hint.is_empty() {
                cmd.hint.clone_from(&o.hint);
            }
        }
        if !out.iter().any(|o| o.name == cmd.name) {
            out.push(cmd);
        }
    }
    out
}

fn is_zero<T: Default + PartialEq>(n: &T) -> bool {
    *n == T::default()
}

#[cfg(test)]
mod present_tests {
    use super::*;

    fn files() -> Item {
        Item::Files {
            caption: "the model".into(),
            files: vec![FileRef { path: "/w/preview.png".into(), name: "preview.png".into(), size: 12, kind: FileKind::File, unreachable: false }],
        }
    }

    #[derive(Deserialize)]
    struct One(#[serde(deserialize_with = "lenient_item")] Item);

    #[test]
    fn the_files_item_round_trips_and_an_empty_caption_is_not_written() {
        let it = files();
        assert_eq!(serde_json::from_str::<Item>(&serde_json::to_string(&it).unwrap()).unwrap(), it);
        let bare = Item::Files { caption: String::new(), files: vec![] };
        assert!(!serde_json::to_string(&bare).unwrap().contains("caption"));
        assert_eq!(serde_json::from_str::<Item>(&serde_json::to_string(&bare).unwrap()).unwrap(), bare);
    }

    /// A transcript a newer build wrote (an item kind this build lacks) still opens: the item is `Unknown` and the rest is intact.
    #[test]
    fn an_item_of_a_kind_this_build_lacks_is_unknown_in_a_list() {
        let json = r#"[{"Chapter":{"title":"a"}},{"Hologram":{"depth":3}},"Sparkle",{"Chapter":{"title":"b"}}]"#;
        let items: Items = serde_json::from_str(json).unwrap();
        assert_eq!(items.to_vec(), [Item::Chapter { title: "a".into() }, Item::Unknown, Item::Unknown, Item::Chapter { title: "b".into() }]);
        assert_eq!(serde_json::from_str::<Item>("\"Unknown\"").unwrap(), Item::Unknown);
        assert_eq!(serde_json::to_string(&Item::Unknown).unwrap(), "\"Unknown\"");
        assert_eq!(serde_json::from_str::<One>(r#"{"Hologram":1}"#).unwrap().0, Item::Unknown);
    }
}
