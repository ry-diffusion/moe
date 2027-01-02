//! The diary of a project: what to look for in it, and what happened, day by day.

use moe_core::code::colour_of;
use moe_core::say::{day_now, hour_now};
use moe_kit::button::small;
use moe_kit::controls::{Tone, search};
use moe_kit::diary as look;
use moe_kit::diff::hint;
use moe_kit::{PEOPLE, SP_2, SP_3};
use rune::{El, Tx, col, row};
use rune_kit::{Kit, TextInput};

use super::project::of_read;
use crate::app::{State, Surface};
use crate::diary::{self, KINDS, Moment};
use crate::files;
use crate::model::Read;

/// This much of it is there at first, and as much again each time more is asked for.
const FIRST: usize = 150;

/// The number of the colour of somebody, which goes by their name.
fn colour(name: &str) -> u8 {
    u8::try_from(colour_of(name, PEOPLE)).unwrap_or_default()
}

fn kind_of(s: &State, kind: &str) -> (String, Tone) {
    let tone = match kind {
        "done" => Tone::Success,
        "waits" => Tone::Warning,
        "decision" | "record" => Tone::Accent,
        _ => Tone::Neutral,
    };
    let known = KINDS.contains(&kind);
    let name = if known {
        s.i18n.t(&format!("diary-{kind}"))
    } else {
        kind.into()
    };
    (name, tone)
}

/// The search, the kinds and who, with how many there are of each. A second press on one lets it go.
pub(super) fn filters(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let find = TextInput::new(&s.files.query)
        .on_edit(|s: &mut State| &mut s.files.query)
        .on_change(|s: &mut State, _: &mut Tx| diary::look(s));
    let find = search(k, "diary-search", i.t("diary-search"), find);
    let Some(diary) = s.model.sheets.diary(of).and_then(|d| d.shown()) else {
        return col().w_full().child(find);
    };
    let all = diary::all(s, diary);
    let (kinds, who) = diary::counts(&all, s.files.who.as_deref());
    let kinds = kinds.into_iter().map(|(kind, n)| {
        let on = s.files.what.as_deref() == Some(kind);
        let to = (!on).then(|| kind.to_string());
        let key = format!("diary-of-{kind}");
        look::choice(k, &key, kind_of(s, kind).0, n, None, on).on_press(move |s: &mut State| {
            s.files.what.clone_from(&to);
            diary::look(s);
        })
    });
    let who = who.into_iter().map(|(name, n)| {
        let on = s.files.who.as_deref() == Some(name);
        let to = (!on).then(|| name.to_string());
        let (key, who) = (format!("diary-by-{name}"), Some(colour(name)));
        look::choice(k, &key, name.into(), n, who, on).on_press(move |s: &mut State| {
            s.files.who.clone_from(&to);
            diary::look(s);
        })
    });
    let group =
        |key: &str, all: Vec<El>| (!all.is_empty()).then(|| look::choices(k, key, i.t(key), all));
    col()
        .w_full()
        .gap(SP_3)
        .child(find)
        .children(group("diary-kinds", kinds.collect()))
        .children(group("diary-people", who.collect()))
}

/// What happened, the last day first.
pub(super) fn days(s: &State, k: &Kit, of: &str) -> El {
    let i = &s.i18n;
    let asked = s.model.sheets.diary(of);
    let words = ("diary-failed", "diary-wait");
    of_read(s, k, asked, words, Read::Diary(of.into()), |diary| {
        let all = diary::all(s, diary);
        let chosen = diary::chosen(s, &all);
        if chosen.is_empty() {
            let id = if all.is_empty() {
                "diary-empty"
            } else {
                "diary-none"
            };
            return hint(k, i.t(id), false);
        }
        let most = FIRST * (s.files.pages + 1);
        let mut days: Vec<(String, Vec<&Moment>)> = Vec::new();
        for m in &chosen {
            let day = day_now(i, m.of.at).unwrap_or_default();
            match days.last_mut().filter(|d| d.0 == day) {
                Some(d) => d.1.push(m),
                None => days.push((day, vec![m])),
            }
        }
        let mut left = most;
        let days = days.into_iter().enumerate().map_while(|(n, (day, all))| {
            let here = left.min(all.len());
            left -= here;
            let count = i.ta("diary-n", &[("n", all.len().into())]);
            let head = look::day(k, &format!("diary-day-{n}"), day, count);
            let lines = all[..here].iter().map(|m| line(s, k, m));
            (here > 0).then(|| col().w_full().child(head).children(lines))
        });
        let days: Vec<_> = days.collect();
        let more = (chosen.len() > most).then(|| {
            let more = small(k, "diary-more", i.t("diary-more"), |b| {
                b.on_press(|s: &mut State| s.files.pages += 1)
            });
            row().px(SP_2).child(more)
        });
        let old = (diary.more && more.is_none()).then(|| hint(k, i.t("diary-old"), false));
        let page = col().w_full().gap(SP_3).children(days);
        page.children(more).children(old)
    })
}

fn line(s: &State, k: &Kit, m: &Moment) -> El {
    let hour = u64::try_from(m.of.at).ok().filter(|_| !m.of.day_only);
    let who = m.who.as_deref();
    let who = who.map(|name| (name.to_string(), colour(name)));
    let what = look::Moment {
        hour: hour.and_then(hour_now),
        who,
        kind: kind_of(s, &m.of.kind),
        title: m.title(),
        said: m.said().to_string(),
    };
    let to = (m.of.path.clone(), m.of.card);
    let key = match &to {
        (Some(path), _) => format!("diary-at-{path}"),
        (None, card) => format!(
            "diary-at-{}-{}-{}",
            card.unwrap_or_default(),
            m.of.at,
            m.of.kind
        ),
    };
    look::moment(k, &key, what).on_press(move |s: &mut State, tx: &mut Tx| match &to {
        (Some(path), _) => files::read(s, tx.clock(), path.clone()),
        (None, Some(card)) => s.surface = Some(Surface::Card(*card)),
        (None, None) => {}
    })
}
