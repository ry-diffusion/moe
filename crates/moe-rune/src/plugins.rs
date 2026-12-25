//! What a plugin asks of the window after one of its buttons was pressed (card MOE-1221).

use moe_proto::PluginEffect;

use crate::acts::Job;
use crate::app::State;
use crate::writes::OPEN_FILE;

pub(crate) fn does(s: &mut State, now: f64, effect: PluginEffect) {
    match effect {
        PluginEffect::Copy { text } => s.copying = Some(text),
        PluginEffect::Open { target } => s.job(now, OPEN_FILE, Job::OpenAt(target)),
        PluginEffect::ShowView { .. } | PluginEffect::Unknown => {
            tracing::warn!(?effect, "a plugin asked for what this window does not know");
        }
    }
}
