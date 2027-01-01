//! A session's chat, folded from ACP `session/update` notifications.
//! Items are only appended (plans and tools update in place), so an item's index
//! is a stable identity for UI animations.

use std::sync::{Arc, OnceLock};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::orchestrator::Decision;

mod apply;
mod items;
mod permission;
mod rev;
mod tasks;
#[cfg(test)]
mod tests;
mod tools;

use apply::{block_image, block_text, command_of};

pub use items::*;
pub use rev::{BLOCK as ITEM_BLOCK, Items};
pub use permission::*;
pub use tasks::*;
pub use tools::*;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Transcript {
    pub items: Items,
    pub usage: Usage,
    /// Title the agent gave the session, if any.
    pub title: Option<String>,
    /// Slash commands the agent advertises. Shared: every state the Host publishes has them, and they hardly change.
    pub commands: Arc<Vec<Cmd>>,
    /// Token to resume the agent's own session later (Claude session id, Codex thread id).
    #[serde(default)]
    pub resume: Option<String>,
    /// Every artifact version, oldest first.
    #[serde(default)]
    pub artifacts: Vec<crate::Artifact>,
    /// The agent's plugin band (Claude Code mods' `AbovePrompt` tree); redrawn live, not saved.
    #[serde(skip)]
    /// Shared, so a screen can tell "the same payload" by pointer instead of walking it (card #481).
    pub above_prompt: Option<Arc<Value>>,
    /// The agent's MCP servers and their state (Claude's `mcp_status`), for Conectores.
    #[serde(default)]
    pub mcp: Vec<McpServer>,
    /// What fills the context window, by category (Claude's `get_context_usage`).
    #[serde(default)]
    pub context: Option<ContextUsage>,
    /// Claude Code's background tasks, oldest first (Moe's `_meta.moe.task`); live, not saved.
    #[serde(skip)]
    pub tasks: Vec<BgTask>,
    /// Since when (unix ms) the agent works with no prompt of Moe's: a background task woke it
    /// after its turn ended. Its `result` (`awake: false`) closes it; live, not saved.
    #[serde(skip)]
    pub awake: Option<u64>,
    /// Prompt cache TTL in seconds observed on this live session (3600 for 1h, 300 for 5m).
    #[serde(skip)]
    pub cache_ttl_secs: Option<u64>,
    /// The agent's guess at the next user message (Moe's `_meta.moe.suggestion`); live, cleared by the next prompt.
    #[serde(skip)]
    pub suggestion: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct McpServer {
    pub name: String,
    /// connected, needs-auth, failed, pending, disabled
    pub status: String,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContextUsage {
    pub total: u64,
    pub max: u64,
    /// (name, tokens, kind: used | deferred | buffer | free)
    pub categories: Vec<(String, u64, String)>,
}

impl Transcript {
    /// Tokens in the context window and how many fit: the agent's own count by category when it gave one, or else its last usage report.
    /// The size is 0 until it says anything.
    pub fn context_use(&self) -> (u64, u64) {
        match &self.context {
            Some(c) if c.max > 0 => (c.total, c.max),
            _ => (self.usage.ctx_used, self.usage.ctx_size),
        }
    }

    /// The saved fields without the items: what the store keeps in the session row (live-only
    /// fields are `serde(skip)`, so they are left at their defaults). Costs nothing per item.
    pub fn clone_without_items(&self) -> Self {
        Self {
            items: Items::default(),
            usage: self.usage.clone(),
            title: self.title.clone(),
            commands: self.commands.clone(),
            resume: self.resume.clone(),
            artifacts: self.artifacts.clone(),
            mcp: self.mcp.clone(),
            context: self.context.clone(),
            ..Self::default()
        }
    }

    /// Adds a version of artifact `id` (a new one when `id` is None) and its chat card.
    pub fn publish(&mut self, id: Option<&str>, kind: &str, title: &str, content: String) -> crate::Artifact {
        let id = id.map_or_else(|| format!("a{}", self.artifacts.iter().map(|a| a.id.clone()).collect::<std::collections::HashSet<_>>().len() + 1), str::to_string);
        let prev = self.artifacts.iter().rev().find(|a| a.id == id).cloned();
        let a = crate::Artifact {
            version: prev.as_ref().map_or(1, |p| p.version + 1),
            kind: if kind.is_empty() { prev.as_ref().map_or_else(|| "markdown".into(), |p| p.kind.clone()) } else { kind.to_string() },
            title: if title.is_empty() { prev.map_or_else(|| id.clone(), |p| p.title) } else { title.to_string() },
            id,
            content,
        };
        self.artifacts.push(a.clone());
        // The new version of a plan is a plan that waits again.
        let was = self.items.iter().rev().find_map(|i| match i {
            Item::Artifact { id, plan, .. } if *id == a.id => Some(plan.clone()),
            _ => None,
        });
        let plan = was.flatten().map(|p| crate::artifact::Plan { answer: None, ..p });
        self.items.push(Item::Artifact { id: a.id.clone(), version: a.version, plan });
        a
    }

    /// The last plan and where it is. An older one waits for nobody: this one came after it.
    pub fn shown_plan(&self) -> Option<(usize, &crate::artifact::Plan)> {
        self.items.iter().enumerate().rev().find_map(|(at, i)| match i {
            Item::Artifact { plan: Some(plan), .. } => Some((at, plan)),
            _ => None,
        })
    }

    /// The last thing the person wrote after the item at `index`.
    pub fn said_after(&self, index: usize) -> Option<&str> {
        self.items.iter().skip(index + 1).rev().find_map(|i| match i {
            Item::User { text, system: None, .. } => Some(text.trim()).filter(|t| !t.is_empty()),
            _ => None,
        })
    }

    /// A given version of an artifact (latest when `version` is None).
    pub fn artifact(&self, id: &str, version: Option<u32>) -> Option<&crate::Artifact> {
        self.artifacts.iter().rev().find(|a| a.id == id && version.is_none_or(|v| a.version == v))
    }

    fn images_mut(&mut self) -> impl Iterator<Item = &mut Img> {
        self.items.iter_mut().flat_map(Item::pictures_mut)
    }

    /// The picture with this hash, when its bytes are here. The one that stands for a lost picture is not it.
    pub fn picture(&self, sha256: &str) -> Option<&Img> {
        let mut all = self.items.iter().flat_map(Item::pictures);
        all.find(|i| !i.bytes.is_empty() && i.sha256() == sha256).filter(|i| i.bytes != Img::unavailable().bytes)
    }

    /// Every image with bytes, for the store to keep by hash.
    pub fn images(&mut self) -> Vec<&Img> {
        self.images_mut().map(|i| &*i).filter(|i| !i.bytes.is_empty()).collect()
    }

    /// Lets go of the bytes of the pictures with these hashes, which stay named: the store has them. Returns how many bytes.
    pub fn release_pictures(&mut self, saved: &std::collections::HashSet<String>) -> usize {
        let held = |i: &Img| !i.bytes.is_empty() && saved.contains(i.sha256());
        let of = |i: &Item| i.pictures().any(held);
        // Only the items that have one are touched: a block is copied when it is written while somebody else holds it.
        let at: Vec<usize> = self.items.iter().enumerate().filter(|(_, i)| of(i)).map(|(n, _)| n).collect();
        let mut freed = 0;
        for n in at {
            let Some(item) = self.items.get_mut(n) else { continue };
            for i in item.pictures_mut().filter(|i| held(i)) {
                freed += i.bytes.len();
                i.bytes = Arc::from([]);
            }
        }
        freed
    }

    /// Hashes of images read from a saved transcript that still need their bytes.
    pub fn unresolved_hashes(&mut self) -> Vec<String> {
        self.images_mut().filter(|i| i.is_stub()).map(|i| i.sha256().to_string()).collect()
    }

    /// Fills stub images from `find(hash) -> bytes`; a missing one becomes the "unavailable" image.
    pub fn resolve_images(&mut self, mut find: impl FnMut(&str) -> Option<Vec<u8>>) {
        for img in self.images_mut().filter(|i| i.is_stub()) {
            if let Some(b) = find(img.sha256()) {
                img.bytes = b.into();
            } else {
                tracing::warn!(sha256 = img.sha256(), "image blob missing; showing a placeholder");
                img.bytes = Img::unavailable().bytes;
            }
        }
    }

    /// Normalizes plain-ACP MCP tool/permission titles (e.g. Antigravity's `"Run mcp_<server>_<tool>"`)
    /// so saved history renders with pretty MCP labels and Moe cards.
    pub fn normalize_mcp(&mut self) {
        for item in &mut self.items {
            match item {
                Item::Tool(t) => tools::normalize_mcp_tool(t, None),
                Item::Permission(p) if p.command.is_none() => {
                    if let Some((server, name)) = tools::parse_mcp_title(&p.title) {
                        p.title = tools::format_mcp_label(&server, &name);
                        if p.tool.is_none() {
                            p.tool = Some(format!("mcp__{server}__{name}"));
                        }
                    }
                }
                _ => {}
            }
        }
    }

    pub fn push_user(&mut self, text: String, images: Vec<Img>) {
        self.push_user_files(text, images, vec![]);
    }

    pub fn push_user_files(&mut self, text: String, images: Vec<Img>, files: Vec<FileRef>) {
        let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.items.push(Item::User { text, images, files, at, system: None });
        // From here the prompt's own turn shows the work.
        self.awake = None;
        self.suggestion = None;
    }

    /// A prompt still waits for its turn end: the last user message comes after the last
    /// turn end (or error). Output after a turn end without a new prompt is the agent working
    /// on its own (a background task woke it), not a turn Moe could ever see end.
    pub fn awaiting_turn_end(&self) -> bool {
        let ended = self.items.iter().rposition(|i| matches!(i, Item::TurnEnd { .. } | Item::Error { .. }));
        self.items.iter().rposition(|i| matches!(i, Item::User { .. })) > ended
    }

    fn turn_start(&self) -> usize {
        self.items.iter().rposition(|i| matches!(i, Item::User { .. })).unwrap_or(0)
    }

    /// Items since the last user message.
    pub fn turn_items(&self) -> rev::Iter<'_> {
        self.items.skip_to(self.turn_start())
    }

    pub fn last_agent_text(&self) -> Option<&str> {
        self.items.iter().rev().find_map(|i| match i {
            Item::Agent { text, .. } if !text.trim().is_empty() => Some(text.as_str()),
            _ => None,
        })
    }

    /// The latest plan in the session.
    pub fn plan(&self) -> Option<&[Step]> {
        self.items.iter().rev().find_map(|i| match i {
            Item::Plan(p) => Some(p.as_slice()),
            _ => None,
        })
    }

    pub fn tools(&self) -> impl Iterator<Item = &Tool> {
        self.items.iter().filter_map(|i| match i {
            Item::Tool(t) => Some(t),
            _ => None,
        })
    }
}
