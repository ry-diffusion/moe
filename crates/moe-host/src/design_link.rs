#![allow(clippy::doc_markdown)] // "FigCraft" is a product name, not code
//! Card ↔ FigCraft frame links (ADR 0028). FigCraft is read off the UI thread by the callers:
//! everything here blocks.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use moe_db::{Card, CardEvent, CardFrame, NewCard};
use moe_figcraft::{Comment, Outline, ReadyFrame, Source};
use serde_json::Value;

use crate::store;

/// A design ref as the board tools take it: `{doc, frame}`.
#[derive(Clone, Debug, PartialEq)]
pub struct DesignRef {
    pub doc: String,
    pub frame: i64,
}

/// The refs in a tool's `design` argument; entries without a doc or a numeric frame are errors.
pub fn parse_refs(v: &Value) -> Result<Vec<DesignRef>, String> {
    let Some(arr) = v.as_array() else {
        return Ok(vec![]);
    };
    arr.iter()
        .map(|r| {
            let doc = r["doc"]
                .as_str()
                .filter(|d| !d.is_empty())
                .ok_or("each design ref needs a doc")?;
            let frame = r["frame"]
                .as_i64()
                .or_else(|| r["frame"].as_str().and_then(|s| s.trim().parse().ok()))
                .ok_or("each design ref needs a numeric frame id")?;
            Ok(DesignRef {
                doc: doc.into(),
                frame,
            })
        })
        .collect()
}

/// Links `frame` of `doc` to `card`, filling name, page and revision from FigCraft. When FigCraft
/// is unreachable or doesn't have the frame, the link is kept with a placeholder name and
/// fingerprint 0 (unknown: no change alerts until the next sync adopts one) so the ref is not lost. Blocking.
pub fn link_frame_to_card(card: i64, doc: &str, frame: i64) -> Result<CardFrame, String> {
    let project = store::read("card", |db| db.card(card))
        .map(|c| c.project)
        .ok_or("no such card")?;
    let source = Source::detect(Path::new(&project));
    let found = source.as_ref().map_err(ToString::to_string).and_then(|s| s.locate_frame(doc, frame).map_err(|e| e.to_string())).inspect_err(|e| tracing::warn!(card, doc, frame, error = %e, "could not read the frame from FigCraft; linking without its details")).ok().flatten();
    let (page, name, _) = found
        .clone()
        .unwrap_or_else(|| (String::new(), format!("#{frame}"), 0));
    // The frame's own fingerprint; 0 (unknown, adopted at the next sync) with only the headless CLI.
    let revision = found
        .and(source.ok())
        .and_then(|s| s.frame_fingerprint(doc, frame).ok())
        .unwrap_or(0);
    let f = CardFrame {
        card_id: card,
        doc: doc.into(),
        frame,
        name,
        page,
        revision,
        linked_at: 0,
    };
    store::with("link frame", |db| db.link_frame(&f)).ok_or("could not link the frame")?;
    Ok(f)
}

/// Per frame, so one huge frame cannot swamp the brief.
const BRIEF_CAP: usize = 6000;
/// The whole fetch; FigCraft slower than this is treated as unreachable.
const BRIEF_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(25);

fn clip(s: &str, n: usize) -> String {
    if s.len() <= n {
        return s.into();
    }
    let end = (0..=n).rev().find(|&i| s.is_char_boundary(i)).unwrap_or(0);
    format!(
        "{}… (cut, {} more bytes; run design_context yourself for the rest)",
        &s[..end],
        s.len() - end
    )
}

/// The "Design" section of a worker's brief: per linked frame its design context and code-connect
/// mappings. A single line when FigCraft is unreachable. Blocking up to [`BRIEF_TIMEOUT`]; never fails.
pub fn design_section(project: &Path, frames: &[CardFrame]) -> String {
    if frames.is_empty() {
        return String::new();
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let (project, owned) = (project.to_path_buf(), frames.to_vec());
    std::thread::Builder::new()
        .name("moe-design-brief".into())
        .spawn(move || {
            let r = moe_figcraft::Source::detect(&project).and_then(|s| {
                owned
                    .iter()
                    .map(|f| s.design_brief(&f.doc, f.frame).map(|b| (f.clone(), b)))
                    .collect::<Result<Vec<_>, _>>()
            });
            let _ = tx.send(r);
        })
        .expect("thread spawn");
    match rx.recv_timeout(BRIEF_TIMEOUT) {
        Ok(Ok(parts)) => format_section(&parts),
        Ok(Err(e)) => {
            tracing::warn!(error = %e, "design brief unavailable");
            unreachable_line()
        }
        Err(_) => {
            tracing::warn!("design brief timed out");
            unreachable_line()
        }
    }
}

fn unreachable_line() -> String {
    "\n\nDesign: this card has linked FigCraft frames, but FigCraft was unreachable when the brief was written. Continue from the brief; use the figcraft MCP (design_context, component_mappings) if it is up.".into()
}

fn format_section(parts: &[(CardFrame, (String, String))]) -> String {
    let mut out = String::from(
        "\n\nDesign (linked FigCraft frames; build to match them, the reviewer compares the result against each):",
    );
    for (f, (ctx, map)) in parts {
        out += &format!(
            "\n\n### {} (document {}, frame {})\nDesign context:\n{}\nCode-connect mappings:\n{}",
            f.name,
            f.doc,
            f.frame,
            clip(ctx, BRIEF_CAP),
            clip(map, BRIEF_CAP / 2)
        );
    }
    out
}

/// The reviewer's extra instructions for a card with linked frames; empty without any.
pub fn review_instructions(frames: &[CardFrame]) -> String {
    if frames.is_empty() {
        return String::new();
    }
    let list = frames
        .iter()
        .map(|f| format!("{} (document {}, frame {})", f.name, f.doc, f.frame))
        .collect::<Vec<_>>()
        .join("; ");
    format!(
        "\n\nDesign gate: this card implements FigCraft frames: {list}. For each, run compare_design (figcraft MCP) on the frame against the running UI or a screenshot of it, and report the differences. When the review passes and every frame matches, also call board_decide with text starting \"{MATCH}\" and the frames checked. If a frame does not match, say so in your note and send the card back; do not write that line."
    )
}

/// The decision-log line a reviewer writes when every linked frame matched.
pub const MATCH: &str = "Design match:";

/// Whether a reviewer logged a design match for the card.
pub fn design_checked(events: &[moe_db::CardEvent]) -> bool {
    events
        .iter()
        .any(|e| e.kind == "decision" && e.text.starts_with(MATCH))
}

// ---- design trust layer, part 2 (ADR 0028): comments, ready for dev, design changed ----

/// A card out of play: no comment notes, no alerts, and its frames may be proposed again.
fn closed(lane: &str) -> bool {
    matches!(lane, "done" | "wontdo")
}

/// Lanes where a design change matters: the work is under way or built.
fn building_or_later(lane: &str) -> bool {
    matches!(lane, "building" | "validating" | "ready")
}

/// First words of the decision a proposed card carries: Autopilot never starts it by itself.
pub const PROPOSED: &str = "Proposed from FigCraft (ready for dev):";

/// FigCraft signs an agent's comment "<name> (agent)".
fn by_agent(author: &str) -> bool {
    author.ends_with("(agent)")
}

/// Keyed by the message's creation time (stable when a reply is deleted), its position when FigCraft sent none.
fn thread_tag(doc: &str, thread: i64, created: i64, n: usize) -> String {
    format!(
        "[figcraft {doc}#{thread}.{}]",
        if created != 0 { created } else { n as i64 }
    )
}

/// Notes for the unseen messages of the open threads on `frames` (one card's frames in one
/// document): the thread's first message and each reply, once, by thread id and position, so
/// agent replies (signed "(agent)") and a rescan never repeat a note.
pub fn comment_notes(
    frames: &[&CardFrame],
    comments: &[Comment],
    events: &[CardEvent],
) -> Vec<String> {
    let mut out = vec![];
    for f in frames {
        for c in comments
            .iter()
            .filter(|c| c.frame == Some(f.frame) && !c.resolved)
        {
            let msgs = std::iter::once((&c.author, &c.text, c.created))
                .chain(c.replies.iter().map(|r| (&r.author, &r.text, r.created)));
            for (n, (author, text, created)) in msgs.enumerate() {
                let tag = thread_tag(&f.doc, c.id, created, n);
                if !by_agent(author)
                    && !events
                        .iter()
                        .any(|e| e.kind == "note" && e.text.starts_with(&tag))
                {
                    out.push(format!(
                        "{tag} FigCraft comment by {author} on \"{}\": {}",
                        f.name,
                        clip(text, 1500)
                    ));
                }
            }
        }
    }
    out
}

/// Whether the frame's own design moved past the fingerprint it was linked at (0: unknown, never).
fn moved_past(f: &CardFrame, now: Option<u64>) -> bool {
    f.revision != 0 && now.is_some_and(|n| n != f.revision)
}

/// Fingerprints per open document, recomputed only when the document's hash moves (a save, a
/// restart or an edit elsewhere moves it too, but then the frame's fingerprint comes out the same).
static FINGERPRINTS: std::sync::Mutex<Option<HashMap<String, (u64, HashMap<i64, u64>)>>> =
    std::sync::Mutex::new(None);

fn fingerprint(source: &Source, doc: &str, outline: &Outline, frame: i64) -> Option<u64> {
    if !outline
        .pages
        .iter()
        .any(|p| p.frames.iter().any(|x| x.id == frame))
    {
        return None;
    }
    let mut g = FINGERPRINTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = g
        .get_or_insert_default()
        .entry(doc.to_string())
        .or_default();
    if entry.0 != outline.revision {
        *entry = (outline.revision, HashMap::new());
    }
    if let Some(&fp) = entry.1.get(&frame) {
        return Some(fp);
    }
    drop(g);
    let fp = source
        .frame_fingerprint(doc, frame)
        .inspect_err(
            |e| tracing::debug!(doc, frame, error = %e, "design sync: fingerprint unreadable"),
        )
        .ok()?;
    let mut g = FINGERPRINTS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let entry = g
        .get_or_insert_default()
        .entry(doc.to_string())
        .or_default();
    if entry.0 == outline.revision {
        entry.1.insert(frame, fp);
    }
    Some(fp)
}

fn changed_tag(f: &CardFrame) -> String {
    format!(
        "[figcraft-changed {}#{} since {}]",
        f.doc, f.frame, f.revision
    )
}

/// Whether a ready-for-dev frame proposes a card: not proposed at this revision before, no open
/// card already on it, and, once a card existed, only after FigCraft says it changed since it was marked.
fn should_propose(item: &ReadyFrame, linked_lanes: &[String], proposed_at_rev: bool) -> bool {
    !proposed_at_rev
        && !linked_lanes.iter().any(|l| !closed(l))
        && (linked_lanes.is_empty() || item.changed)
}

/// A hash of the open cards' (card, doc, frame) links: it moves when a frame is linked or unlinked.
fn links_signature(cards: &[(Card, Vec<CardFrame>)]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    cards
        .iter()
        .filter(|(c, _)| !closed(&c.lane))
        .for_each(|(c, fs)| fs.iter().for_each(|f| (c.id, &f.doc, f.frame).hash(&mut h)));
    h.finish()
}

static LAST_LINKS: std::sync::Mutex<Option<u64>> = std::sync::Mutex::new(None);

/// Records `sig`; true when it differs from the last pass's.
fn links_changed(sig: u64) -> bool {
    last_changed(
        &mut LAST_LINKS
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
        sig,
    )
}

fn last_changed(last: &mut Option<u64>, sig: u64) -> bool {
    last.replace(sig) != Some(sig)
}

/// What one pass over FigCraft found, for the UI thread to apply.
#[derive(Default)]
pub struct Synced {
    /// (project, text) for the orchestrator.
    pub notes: Vec<(String, String)>,
    /// Cards whose linked frame changed, with the frame to compare: (doc, frame).
    pub changed: HashMap<i64, (String, i64)>,
    /// The Design tab's document comments, re-read because events arrived.
    pub panel: Option<Vec<Comment>>,
    /// The board changed (notes, proposals).
    pub touched: bool,
}

/// One pass over the open documents (blocking): comment threads on linked frames become notes,
/// frames moved past their linked revision raise "design changed", frames marked ready for dev
/// propose inbox cards. `read_comments`: events arrived (or first pass). Never starts a worker.
pub fn sync(
    source: &Source,
    projects: &[PathBuf],
    read_comments: bool,
    panel_doc: Option<&str>,
) -> Result<Synced, moe_figcraft::Error> {
    let docs = source.docs()?;
    let cards: Vec<(Card, Vec<CardFrame>)> = store::read("cards with frames", |db| {
        let cards = db.cards(None)?;
        let mut frames = db.card_frames_for(&cards.iter().map(|c| c.id).collect::<Vec<_>>())?;
        Ok(cards
            .into_iter()
            .map(|c| {
                let f = frames.remove(&c.id).unwrap_or_default();
                (c, f)
            })
            .collect())
    })
    .unwrap_or_default();
    // A frame linked since the last pass (tool, popup or proposal) has threads no event announced.
    let read_comments = read_comments || links_changed(links_signature(&cards));
    let mut out = Synced::default();
    for d in &docs {
        let path = d.path.as_ref().map(|p| p.to_string_lossy().into_owned());
        let on_doc = |f: &CardFrame| f.doc == d.id || path.as_deref() == Some(&f.doc);
        let linked: Vec<&(Card, Vec<CardFrame>)> = cards
            .iter()
            .filter(|(c, fs)| !closed(&c.lane) && fs.iter().any(on_doc))
            .collect();
        let outline = match source.outline(&d.id) {
            Ok(o) => o,
            Err(e) => {
                tracing::debug!(doc = %d.id, error = %e, "design sync: outline unreadable");
                continue;
            }
        };
        let comments = if read_comments && (!linked.is_empty() || panel_doc == Some(d.id.as_str()))
        {
            source.comments(&d.id).inspect_err(|e| tracing::debug!(doc = %d.id, error = %e, "design sync: comments unreadable")).ok()
        } else {
            None
        };
        if panel_doc == Some(d.id.as_str()) {
            out.panel.clone_from(&comments);
        }
        for (card, frames) in linked {
            let mine: Vec<&CardFrame> = frames.iter().filter(|f| on_doc(f)).collect();
            let events = store::read("card events", |db| db.events(card.id)).unwrap_or_default();
            for text in comments
                .iter()
                .flat_map(|c| comment_notes(&mine, c, &events))
            {
                out.touched |=
                    store::with("comment note", |db| db.log(card.id, "note", &text)).is_some();
            }
            if !building_or_later(&card.lane) {
                continue;
            }
            for f in &mine {
                let now = fingerprint(source, &d.id, &outline, f.frame);
                if f.revision == 0
                    && let Some(n) = now
                {
                    // Linked without a fingerprint (headless CLI): today's design is the baseline.
                    store::with("adopt fingerprint", |db| {
                        db.link_frame(&CardFrame {
                            revision: n,
                            ..(*f).clone()
                        })
                    });
                    continue;
                }
                if !moved_past(f, now) {
                    continue;
                }
                out.changed
                    .entry(card.id)
                    .or_insert_with(|| (f.doc.clone(), f.frame));
                let tag = changed_tag(f);
                if !events.iter().any(|e| e.text.starts_with(&tag)) && store::with("design changed note", |db| db.log(card.id, "note", &format!("{tag} Design changed: \"{}\" moved past the revision linked to this card.", f.name))).is_some() {
                    out.touched = true;
                    out.notes.push((card.project.clone(), format!("Design changed on card #{} \"{}\" ({}): frame \"{}\" moved past the revision linked to it. Use Compare on the card; re-link the frame once the change is handled.", card.id, card.title, card.lane, f.name)));
                }
            }
        }
        if let Some(path) = path {
            propose_ready(source, &cards, &d.id, &path, &outline, projects, &mut out);
        }
    }
    Ok(out)
}

/// The longest project root that holds `doc`.
fn project_of_doc<'a>(doc: &str, projects: &'a [PathBuf]) -> Option<&'a PathBuf> {
    projects
        .iter()
        .filter(|p| Path::new(doc).starts_with(p))
        .max_by_key(|p| p.as_os_str().len())
}

fn propose_ready(
    source: &Source,
    cards: &[(Card, Vec<CardFrame>)],
    doc_id: &str,
    path: &str,
    outline: &Outline,
    projects: &[PathBuf],
    out: &mut Synced,
) {
    let Some(project) = project_of_doc(path, projects) else {
        return;
    };
    let items = match source.ready_for_dev(doc_id) {
        Ok(i) => i,
        Err(e) => {
            return tracing::debug!(doc = doc_id, error = %e, "design sync: ready-for-dev unreadable");
        }
    };
    for item in items {
        let Some(fp) = fingerprint(source, doc_id, outline, item.id) else {
            continue;
        };
        let key = format!("design-proposed:{path}#{}@{fp}", item.id);
        let seen = store::read("proposed?", |db| db.setting(&key))
            .flatten()
            .is_some();
        let lanes: Vec<String> = cards
            .iter()
            .filter(|(_, fs)| fs.iter().any(|f| f.doc == path && f.frame == item.id))
            .map(|(c, _)| c.lane.clone())
            .collect();
        if !should_propose(&item, &lanes, seen) {
            continue;
        }
        let new = NewCard {
            project: project.to_string_lossy().into_owned(),
            title: format!("Build the \"{}\" design", item.name),
            spec: format!(
                "FigCraft frame \"{}\" (document {path}, frame {}) was marked ready for dev. Build it to match the design; its design context comes with the brief.",
                item.name, item.id
            ),
            ..Default::default()
        };
        let link = CardFrame {
            card_id: 0,
            doc: path.into(),
            frame: item.id,
            name: item.name.clone(),
            page: item.page.clone(),
            revision: fp,
            linked_at: 0,
        };
        let made = store::with("propose card", |db| {
            let id = db.add_card(&new)?;
            db.log(
                id,
                "decision",
                &format!("{PROPOSED} a person starts it; Autopilot does not."),
            )?;
            db.link_frame(&CardFrame {
                card_id: id,
                ..link
            })?;
            db.set_setting(&key, "1")?;
            Ok(id)
        });
        if let Some(id) = made {
            tracing::info!(
                card = id,
                frame = item.id,
                doc = path,
                "ready-for-dev frame proposed as a card"
            );
            out.touched = true;
            out.notes.push((new.project, format!("FigCraft frame \"{}\" is ready for dev: proposed card #{id} in the inbox. It is held: start it yourself (spawn_worker) when the user wants it.", item.name)));
        }
    }
}

/// Replies to comment thread `thread` as the agent `agent` (FigCraft signs it "(agent)"), on a
/// frame linked to `card`. Blocking.
pub fn reply_as_agent(card: i64, thread: i64, text: &str, agent: &str) -> Result<(), String> {
    let (project, frames) = store::read("card frames", |db| {
        Ok((db.card(card)?.project, db.card_frames(card)?))
    })
    .ok_or("no such card")?;
    let source = Source::detect(Path::new(&project)).map_err(|e| e.to_string())?;
    let mut docs: Vec<&str> = frames.iter().map(|f| f.doc.as_str()).collect();
    docs.dedup();
    for doc in docs {
        let found = source
            .comments(doc)
            .map_err(|e| e.to_string())?
            .into_iter()
            .any(|c| {
                c.id == thread
                    && frames
                        .iter()
                        .any(|f| f.doc == doc && Some(f.frame) == c.frame)
            });
        if found {
            return source
                .reply_comment(doc, thread, text, Some(agent))
                .map_err(|e| e.to_string());
        }
    }
    Err(format!(
        "no comment thread {thread} on a frame linked to card #{card}"
    ))
}

/// One frame the "Link design" popup offers.
#[derive(Clone, Debug, PartialEq)]
pub struct PickItem {
    pub doc: String,
    pub page: String,
    pub frame: i64,
    pub name: String,
}

fn pick_items(doc: &str, o: &moe_figcraft::Outline) -> Vec<PickItem> {
    o.pages
        .iter()
        .flat_map(|p| {
            p.frames.iter().map(|f| PickItem {
                doc: doc.into(),
                page: p.name.clone(),
                frame: f.id,
                name: f.name.clone(),
            })
        })
        .collect()
}

/// The frames of the document in front in FigCraft (or the headless file). Blocking.
pub fn open_doc_frames(project: &Path) -> Result<Vec<PickItem>, String> {
    let fail = |e: moe_figcraft::Error| {
        tracing::warn!(error = %e, "could not list FigCraft frames");
        e.to_string()
    };
    let source = moe_figcraft::Source::detect(project).map_err(fail)?;
    let docs = source.docs().map_err(fail)?;
    let doc = docs
        .iter()
        .find(|d| d.active)
        .or(docs.first())
        .ok_or("no document is open in FigCraft")?;
    // A path survives a restart of FigCraft; the tab id does not.
    let key = doc
        .path
        .as_ref()
        .map_or_else(|| doc.id.clone(), |p| p.to_string_lossy().into_owned());
    let items = pick_items(&key, &source.outline(&doc.id).map_err(fail)?);
    if items.is_empty() {
        Err("the open document has no frames".into())
    } else {
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use moe_figcraft::{Frame, Outline, Page};

    #[test]
    fn pick_items_flatten_pages_in_order() {
        let f = |id, n: &str| Frame {
            id,
            name: n.into(),
            width: 1.,
            height: 1.,
        };
        let o = Outline {
            pages: vec![
                Page {
                    id: 1,
                    name: "A".into(),
                    frames: vec![f(1, "x"), f(2, "y")],
                },
                Page {
                    id: 2,
                    name: "B".into(),
                    frames: vec![f(3, "z")],
                },
            ],
            current_page: None,
            revision: 1,
        };
        let got: Vec<_> = super::pick_items("/d", &o)
            .into_iter()
            .map(|i| (i.page, i.frame, i.name))
            .collect();
        assert_eq!(
            got,
            [
                ("A".into(), 1, "x".into()),
                ("A".into(), 2, "y".into()),
                ("B".into(), 3, "z".into())
            ]
        );
    }

    use super::*;
    use serde_json::json;

    fn frame(doc: &str, frame: i64, revision: u64) -> CardFrame {
        CardFrame {
            card_id: 1,
            doc: doc.into(),
            frame,
            name: "Home".into(),
            revision,
            ..Default::default()
        }
    }

    fn thread(id: i64, frame: i64, author: &str, replies: &[(&str, &str)]) -> Comment {
        Comment {
            id,
            text: "make it bigger".into(),
            author: author.into(),
            created: 0,
            resolved: false,
            frame: Some(frame),
            pos: None,
            replies: replies
                .iter()
                .map(|(a, t)| moe_figcraft::Reply {
                    author: (*a).into(),
                    text: (*t).into(),
                    created: 0,
                })
                .collect(),
        }
    }

    #[test]
    fn threads_become_notes_once_and_agent_replies_stay_out() {
        let f = frame("/d.figcraft", 3, 7);
        let cs = [
            thread(
                9,
                3,
                "Ana",
                &[("Moe worker #1 (agent)", "done"), ("Ana", "thanks")],
            ),
            thread(10, 4, "Ana", &[]),
            Comment {
                resolved: true,
                ..thread(11, 3, "Ana", &[])
            },
        ];
        let notes = comment_notes(&[&f], &cs, &[]);
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(
            notes[0].starts_with("[figcraft /d.figcraft#9.0]")
                && notes[1].starts_with("[figcraft /d.figcraft#9.2]")
        );
        let seen: Vec<_> = notes
            .iter()
            .map(|t| CardEvent {
                id: 0,
                card_id: 1,
                at: 0,
                kind: "note".into(),
                text: t.clone(),
            })
            .collect();
        assert_eq!(comment_notes(&[&f], &cs, &seen).len(), 0);
        let more = [thread(
            9,
            3,
            "Ana",
            &[
                ("Moe worker #1 (agent)", "done"),
                ("Ana", "thanks"),
                ("Bo", "also this"),
            ],
        )];
        assert_eq!(comment_notes(&[&f], &more, &seen).len(), 1);
    }

    #[test]
    fn a_change_needs_a_known_fingerprint_and_a_frame_still_there() {
        assert!(moved_past(&frame("/d", 3, 7), Some(8)));
        assert!(!moved_past(&frame("/d", 3, 8), Some(8)));
        assert!(
            !moved_past(&frame("/d", 3, 0), Some(8)),
            "unknown fingerprint never alerts"
        );
        assert!(
            !moved_past(&frame("/d", 3, 7), None),
            "frame gone or unreadable"
        );
    }

    #[test]
    fn a_deleted_reply_does_not_hide_the_next_one() {
        let f = frame("/d.figcraft", 3, 7);
        let with = |replies: &[(i64, &str)]| Comment {
            replies: replies
                .iter()
                .map(|(t, a)| moe_figcraft::Reply {
                    author: (*a).into(),
                    text: "x".into(),
                    created: *t,
                })
                .collect(),
            created: 100,
            ..thread(9, 3, "Ana", &[])
        };
        let seen: Vec<_> = comment_notes(&[&f], &[with(&[(200, "Bo"), (300, "Cy")])], &[])
            .into_iter()
            .map(|t| CardEvent {
                id: 0,
                card_id: 1,
                at: 0,
                kind: "note".into(),
                text: t,
            })
            .collect();
        let after = comment_notes(&[&f], &[with(&[(300, "Cy"), (400, "Di")])], &seen);
        assert_eq!(after.len(), 1);
        assert!(after[0].starts_with("[figcraft /d.figcraft#9.400]"));
    }

    #[test]
    fn ready_for_dev_proposes_once_and_never_on_an_open_card() {
        let item = |changed| ReadyFrame {
            id: 3,
            name: "Home".into(),
            page: "A".into(),
            changed,
        };
        let lanes = |l: &[&str]| l.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert!(should_propose(&item(false), &[], false));
        assert!(
            !should_propose(&item(false), &[], true),
            "same revision twice"
        );
        assert!(
            !should_propose(&item(true), &lanes(&["inbox"]), false),
            "an open card already covers it"
        );
        assert!(
            !should_propose(&item(false), &lanes(&["done"]), false),
            "finished card, no design change"
        );
        assert!(should_propose(
            &item(true),
            &lanes(&["done", "wontdo"]),
            false
        ));
    }

    #[test]
    fn linking_a_frame_triggers_a_comment_read() {
        let card = |lane: &str| Card {
            id: 1,
            lane: lane.into(),
            ..Default::default()
        };
        let one = vec![(card("building"), vec![frame("/d", 3, 7)])];
        let two = vec![(card("building"), vec![frame("/d", 3, 7), frame("/d", 4, 7)])];
        let closed_card = vec![(card("done"), vec![frame("/d", 3, 7)])];
        assert_ne!(links_signature(&one), links_signature(&two));
        assert_eq!(
            links_signature(&one),
            links_signature(&[(card("ready"), vec![frame("/d", 3, 99)])]),
            "a revision change is not a link change"
        );
        assert_eq!(links_signature(&closed_card), links_signature(&[]));
        let mut last = None;
        assert!(last_changed(&mut last, links_signature(&one)), "first pass");
        assert!(!last_changed(&mut last, links_signature(&one)));
        assert!(last_changed(&mut last, links_signature(&two)), "a new link");
    }

    #[test]
    fn a_doc_belongs_to_the_longest_project_root() {
        let ps = [PathBuf::from("/g/moe"), PathBuf::from("/g/moe/sub")];
        assert_eq!(project_of_doc("/g/moe/sub/d.figcraft", &ps), Some(&ps[1]));
        assert_eq!(project_of_doc("/g/moe/d.figcraft", &ps), Some(&ps[0]));
        assert_eq!(project_of_doc("/other/d.figcraft", &ps), None);
    }

    #[test]
    fn refs_take_numeric_or_string_frames_and_reject_bad_ones() {
        let r = parse_refs(
            &json!([{"doc": "/a.figcraft", "frame": 3}, {"doc": "/b.figcraft", "frame": " 7 "}]),
        )
        .unwrap();
        assert_eq!(
            r,
            [
                DesignRef {
                    doc: "/a.figcraft".into(),
                    frame: 3
                },
                DesignRef {
                    doc: "/b.figcraft".into(),
                    frame: 7
                }
            ]
        );
        assert_eq!(parse_refs(&json!(null)).unwrap(), []);
        assert!(parse_refs(&json!([{"frame": 3}])).is_err());
    }

    #[test]
    fn brief_sections_clip_and_the_gate_reads_the_log() {
        assert_eq!(design_section(Path::new("/x"), &[]), "");
        assert!(clip(&"é".repeat(100), 51).len() < 200 && clip("ab", 5) == "ab");
        let f = CardFrame {
            name: "Home".into(),
            doc: "/d.figcraft".into(),
            frame: 3,
            ..Default::default()
        };
        let s = format_section(&[(f.clone(), ("{ctx}".into(), "{map}".into()))]);
        assert!(s.contains("### Home") && s.contains("{ctx}") && s.contains("{map}"));
        assert!(
            review_instructions(&[f]).contains("compare_design")
                && review_instructions(&[]).is_empty()
        );
        let ev = |t: &str| moe_db::CardEvent {
            id: 0,
            card_id: 1,
            at: 0,
            kind: "decision".into(),
            text: t.into(),
        };
        assert!(design_checked(&[ev("Design match: Home")]) && !design_checked(&[ev("other")]));
        assert!(parse_refs(&json!([{"doc": "/a", "frame": "x"}])).is_err());
    }
}
