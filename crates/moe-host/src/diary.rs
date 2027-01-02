//! The diary of a project (MOE-1548): what its cards went through, its decisions and its log book, in one list with the last thing first.
//! Nobody writes it: all of it is there already.

use std::collections::HashMap;
use std::path::Path;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use moe_db::CardEvent;
use moe_proto::{Diary, DiaryEntry};

use crate::orchestra::autopilot::is_bookkeeping_decision;

/// The most that is sent, and the most of the log of the cards that is looked at for it.
const MOST: usize = 1_000;
pub const EVENTS: usize = 4_000;
/// The letters of what was said that are sent: the card or the file has all of it.
const SAID: usize = 300;
/// The two folders with a file for each thing, and what one of them is.
const FOLDERS: [(&str, &str); 2] = [("docs/adr", "decision"), ("docs/logbook", "record")];
/// How the log of a card says that a decision went to a file.
const ADR: &str = "ADR ";

/// What a line of the log of a card is in the diary, and what was said. `None`: only Moe has a use for it.
fn of_card(e: &CardEvent) -> Option<(&'static str, &str)> {
    if e.kind == "decision" {
        let link = [crate::design_link::MATCH, crate::design_link::PROPOSED].iter().any(|mark| e.text.starts_with(mark));
        return (!link && !is_bookkeeping_decision(&e.text)).then_some(("decision", &e.text));
    }
    let (from, to) = e.text.split_once(" → ")?;
    let (to, why) = to.split_once(':').unwrap_or((to, ""));
    let kind = match (from, to.trim()) {
        // Back from the checks it is the same work going on.
        ("inbox" | "paused", "building") => "started",
        (_, "done") => "done",
        (_, "needs_you") => "waits",
        (_, "paused") => "paused",
        _ => return None,
    };
    Some((kind, why.trim()))
}

/// The day a file is of: the one its name starts with, or the one it says.
fn day_of(name: &str, text: &str) -> Option<Date> {
    let said = || text.lines().take(12).find_map(|l| l.trim_start_matches("- ").strip_prefix("Date:"));
    let day = |s: &str| s.trim().get(..10)?.parse().ok();
    day(name).or_else(|| day(said()?))
}

/// Each file of the two folders that has a day. Blocking.
fn files(project: &Path) -> Vec<DiaryEntry> {
    let mut all = vec![];
    for (folder, kind) in FOLDERS {
        for file in std::fs::read_dir(project.join(folder)).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if !name.ends_with(".md") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(file.path()) else { continue };
            let noon = day_of(&name, &text).and_then(|d| d.at(12, 0, 0, 0).to_zoned_datetime(TimeZone::UTC).ok());
            let Some(noon) = noon else { continue };
            let title = text.lines().find_map(|l| l.strip_prefix("# ")).unwrap_or(&name).trim().to_string();
            all.push(DiaryEntry { at: noon.timestamp().as_second(), day_only: true, kind: kind.into(), text: title, card: None, path: Some(format!("{folder}/{name}")) });
        }
    }
    all
}

/// The diary, from the project's folder and the log of its cards with the last one first. Blocking.
pub fn of(project: &Path, events: &[CardEvent]) -> Diary {
    let mut entries = files(project);
    // A decision that a card took to a file is one thing: the file has the words, and the card the hour.
    let at: HashMap<String, usize> = entries.iter().enumerate().filter_map(|(n, e)| Some((e.path.as_ref()?.rsplit('/').next()?.to_string(), n))).collect();
    for e in events {
        let Some((kind, said)) = of_card(e) else { continue };
        if let Some(file) = said.strip_prefix(ADR).filter(|_| kind == "decision") {
            let name = file.trim().rsplit(['/', '\\']).next().unwrap_or_default();
            if let Some(&n) = at.get(name) {
                (entries[n].at, entries[n].day_only, entries[n].card) = (e.at, false, Some(e.card_id));
                continue;
            }
        }
        let text = said.lines().next().unwrap_or_default();
        let cut = text.char_indices().nth(SAID).map_or(text.len(), |(at, _)| at);
        entries.push(DiaryEntry { at: e.at, day_only: false, kind: kind.into(), text: text[..cut].into(), card: Some(e.card_id), path: None });
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.at));
    let more = entries.len() > MOST || events.len() >= EVENTS;
    entries.truncate(MOST);
    Diary { entries, more }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(at: i64, card_id: i64, kind: &str, text: &str) -> CardEvent {
        CardEvent { id: at, card_id, at, kind: kind.into(), text: text.into(), ..CardEvent::default() }
    }

    #[test]
    fn a_day_has_what_happened_to_the_cards_and_the_files_of_it() {
        let dir = moe_tmp::TempPath::new("moe-diary", "");
        let put = |path: &str, text: &str| {
            let path = dir.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        put("docs/adr/0001-one-page.md", "# One page\n\nStatus: accepted\nDate: 2026-12-30\n");
        put("docs/adr/0002-two.md", "# Two\n\n- Status: accepted\n- Date: 2026-12-29\n");
        put("docs/adr/template.md", "# A title\n");
        put("docs/logbook/2026-12-31-the-night.md", "# The night it fell\n");
        // 2026-12-30, 15:00 UTC, and after.
        let t = 1_798_642_800;
        let events = [
            event(t + 5, 7, "move", "building → done: it is live\nand more"),
            event(t + 4, 7, "move", "validating → building: the tests failed"),
            event(t + 3, 7, "decision", "ADR /home/x/copy/docs/adr/0001-one-page.md"),
            event(t + 2, 7, "decision", "leu o diff #7: ok"),
            event(t + 1, 7, "move", "inbox → building"),
            event(t, 7, "move", "created in inbox"),
        ];
        let all = of(&dir, &events);
        let said: Vec<_> = all.entries.iter().map(|e| (e.kind.as_str(), e.text.as_str(), e.card, e.day_only)).collect();
        assert_eq!(
            said,
            [
                ("record", "The night it fell", None, true),
                ("done", "it is live", Some(7), false),
                ("decision", "One page", Some(7), false),
                ("started", "", Some(7), false),
                ("decision", "Two", None, true),
            ]
        );
        assert_eq!(all.entries[0].path.as_deref(), Some("docs/logbook/2026-12-31-the-night.md"));
        assert!(!all.more);
    }
}
