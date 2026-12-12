//! Optimistic session edits (card #536, the mould of #510's card move): rename, archive and delete show in the sidebar at once,
//! on top of the snapshot, and the Host decides. The edit is posted; when its answer arrives the overlay goes and the snapshot the
//! actor published is the truth: if the Host refused, the row simply goes back (the rollback), and a warning is logged.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use moe_host::actor::Snapshot;
use moe_host::session::Session;
use moe_proto::{SessionRead, SessionsRead};

use super::Moe;

/// One edit the shell shows before the Host has answered.
#[derive(Clone, Debug)]
pub(crate) enum Opt {
    Rename { id: u64, title: String },
    Archive { ids: Vec<u64>, target: bool },
    Delete { ids: Vec<u64> },
}

/// The snapshot with the pending edits laid over it: the sessions an edit touches are copies, the rest are the snapshot's own.
pub(crate) struct Overlaid {
    snap: Arc<Snapshot>,
    patched: HashMap<u64, Session>,
    gone: HashSet<u64>,
}

impl Overlaid {
    pub(crate) fn build(snap: &Arc<Snapshot>, pending: &[(u64, Opt)]) -> Self {
        let mut o = Self { snap: snap.clone(), patched: HashMap::new(), gone: HashSet::new() };
        for (_, op) in pending {
            match op {
                Opt::Rename { id, title } => {
                    if let Some(s) = o.copy_of(*id) {
                        s.title = title.clone();
                        s.t.title = None;
                        s.title_locked = true;
                    }
                }
                Opt::Archive { ids, target } => {
                    for id in ids {
                        if let Some(s) = o.copy_of(*id) {
                            s.archived = *target;
                        }
                    }
                }
                Opt::Delete { ids } => o.gone.extend(ids.iter().copied()),
            }
        }
        o
    }

    fn copy_of(&mut self, id: u64) -> Option<&mut Session> {
        if !self.patched.contains_key(&id) {
            let s = self.snap.session(id)?.read_copy();
            self.patched.insert(id, s);
        }
        self.patched.get_mut(&id)
    }

    /// The Host's own type of a session, with the pending edits on it.
    pub(crate) fn session(&self, id: u64) -> Option<&Session> {
        if self.gone.contains(&id) {
            return None;
        }
        self.patched.get(&id).or_else(|| self.snap.session(id))
    }
}

impl SessionsRead for Overlaid {
    fn get(&self, id: u64) -> Option<&dyn SessionRead> {
        self.session(id).map(|s| s as &dyn SessionRead)
    }
    fn by_key(&self, key: &str) -> Option<&dyn SessionRead> {
        self.snap.sessions.iter().find(|s| s.key == key).and_then(|s| self.get(s.id))
    }
    fn all(&self) -> Box<dyn Iterator<Item = &dyn SessionRead> + '_> {
        Box::new(self.snap.sessions.iter().filter_map(|s| self.get(s.id)))
    }
}

impl Moe {
    /// Shows `op` now and returns its token for [`Self::opt_end`].
    pub(crate) fn opt_begin(&mut self, op: Opt) -> u64 {
        self.opt_seq += 1;
        let token = self.opt_seq;
        self.opt_pending.push((token, op));
        self.opt_rebuild();
        token
    }

    /// The Host answered: the edit stops being shown (the snapshot has the truth) and a refusal is the rollback.
    pub(crate) fn opt_end(&mut self, token: u64, accepted: bool) {
        let Some(at) = self.opt_pending.iter().position(|(t, _)| *t == token) else { return };
        let (_, op) = self.opt_pending.remove(at);
        if !accepted {
            tracing::warn!(?op, "the host refused a session edit: rolled back");
        }
        self.snap = self.host.snapshot();
        self.opt_rebuild();
    }

    /// After the snapshot changed, or an edit began or ended.
    pub(crate) fn opt_rebuild(&mut self) {
        self.opt_view = (!self.opt_pending.is_empty()).then(|| Overlaid::build(&self.snap, &self.opt_pending));
    }
}

impl Moe {
    /// Awaits the Host's answer to an optimistic edit in a spawn and ends it: `reply` says whether the Host applied it.
    pub(crate) fn opt_settle(&self, token: u64, reply: impl std::future::Future<Output = Option<bool>> + 'static, cx: &mut gpui::Context<Self>) {
        cx.spawn(async move |this, cx| {
            let accepted = reply.await.unwrap_or(false);
            this.update(cx, |this, cx| {
                this.opt_end(token, accepted);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
}
