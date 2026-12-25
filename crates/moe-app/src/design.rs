//! The one watch of the design tool (FigCraft) while Moe is open: what changes in a design linked to a card, its comments and the frames that
//! are ready go to the orchestrators and to the board ([`moe_host::design_link::sync`]).

use std::path::Path;
use std::sync::Weak;
use std::time::{Duration, Instant};

use moe_figcraft::Source;
use moe_host::actor::HostHandle;

use crate::desk::Desk;

/// Until it is looked for again when it is not open.
const IDLE: Duration = Duration::from_secs(30);

/// Runs until the desk is gone. Blocking: the tool holds each question up to 20 s.
pub(crate) fn watch(host: &HostHandle, desk: &Weak<Desk>) {
    let (mut source, mut after): (Option<Source>, _) = (None, None);
    while desk.strong_count() > 0 {
        let started = Instant::now();
        let Some(tool) = source.take().or_else(|| Source::detect(Path::new("")).ok().filter(Source::is_app)) else {
            after = None;
            std::thread::sleep(IDLE);
            continue;
        };
        let first = after.is_none();
        let looked = tool.wait_events(after).and_then(|(cursor, events)| Ok((cursor, moe_host::design_link::sync(&tool, &host.snapshot().projects, events || first, None)?)));
        match looked {
            Ok((cursor, found)) => {
                (after, source) = (Some(cursor), Some(tool));
                host.post_named("design_synced", move |h| {
                    for (project, text) in found.notes {
                        h.notify_coordinator(Path::new(&project), text, false);
                    }
                    if found.touched {
                        h.board_dirty();
                    }
                });
            }
            Err(error) => {
                tracing::debug!(%error, "design events failed");
                after = None;
                std::thread::sleep(IDLE);
            }
        }
        // A question that is answered at once must not spin.
        std::thread::sleep(Duration::from_secs(1).saturating_sub(started.elapsed()));
    }
}
