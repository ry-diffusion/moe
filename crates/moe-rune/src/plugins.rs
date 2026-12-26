//! The plugins around the open conversation: what is shown of them, what a press on their buttons sends, and what they ask of the window
//! afterwards (card MOE-1221). They run on the computer of the Host, and only a window there may press them.

use std::sync::OnceLock;

use moe_core::tiles::Pane;
use moe_proto::{Command, PluginBand, PluginEffect, PluginUi, SessionStatus};
use serde_json::Value;

use crate::acts::Job;
use crate::app::State;
use crate::beside::Ask;
use crate::model::Event;
use crate::panel::{self, is_visible};
use crate::writes::OPEN_FILE;

#[derive(Default)]
pub struct Form {
    /// The one whose menu is open.
    pub which: String,
    /// The band of the agent shows all it says.
    pub open: bool,
    /// The session it is about, and how it was then.
    seen: Option<(String, SessionStatus)>,
    /// The pane was on screen.
    pane: bool,
}

pub(crate) fn does(s: &mut State, now: f64, effect: PluginEffect) {
    match effect {
        PluginEffect::Copy { text } => s.copying = Some(text),
        PluginEffect::Open { target } => s.job(now, OPEN_FILE, Job::OpenAt(target)),
        PluginEffect::ShowView { plugin, id } => show(s, plugin, id),
        PluginEffect::Unknown => {
            tracing::warn!("a plugin asked for what this window does not know");
        }
    }
}

/// Opens this screen of a plugin in its pane.
pub fn show(s: &mut State, plugin: String, id: String) {
    if let Some(l) = panel::layout_mut(s) {
        l.plugin_view = Some((plugin, id));
        panel::show(s, Pane::Plugin);
    }
}

pub fn ui(s: &State) -> Option<&PluginUi> {
    s.model.beside.plugins(s.model.open.as_deref()?)
}

/// The screen the pane shows: the one that was chosen while the plugin still has it, or the first.
pub fn screen(s: &State) -> Option<(&str, &str)> {
    let all = &ui(s)?.views;
    let chosen = panel::layout(s).and_then(|l| l.plugin_view.as_ref());
    let chosen = chosen.and_then(|(p, id)| all.iter().find(|v| v.plugin == *p && v.id == *id));
    let v = chosen.or_else(|| all.first())?;
    Some((&v.plugin, &v.id))
}

/// A press on something a plugin draws.
pub fn act(s: &mut State, now: f64, plugin: &str, action: &str) {
    let command = Command::RunPluginAction {
        session_id: s.model.open.clone(),
        plugin: plugin.into(),
        action: action.into(),
    };
    s.send(now, Event::Write(command));
}

/// A press on a button of the band the agent draws.
pub fn press(s: &mut State, now: f64, plugin: &str, handle: u64) {
    let Some(session_id) = s.model.open.clone() else {
        return;
    };
    let command = Command::PressAgentBand {
        session_id,
        plugin: plugin.into(),
        handle,
    };
    s.send(now, Event::Write(command));
}

pub(crate) fn follow(s: &mut State, now: f64, asks: &mut Vec<Ask>) {
    let pane = is_visible(s, Pane::Plugin);
    if crate::panel::covered(s) {
        // What draws may be another one after it: the settings turn plugins on and off.
        s.inside.plugins.seen = None;
        return;
    }
    let of = s.model.open.as_deref();
    let Some(info) = of
        .filter(|_| s.model.local)
        .and_then(|id| s.model.session(id))
    else {
        return;
    };
    let ask = Ask::Plugins(info.session_id.clone());
    let seen = Some((info.session_id.clone(), info.status.clone()));
    let form = &mut s.inside.plugins;
    // Nothing tells that a plugin draws something now. Where none does, it is looked at again only when the agent starts or stops, or the
    // person opens the pane.
    if form.seen != seen || (pane && !form.pane) {
        s.model.beside.again(now, |a| *a == ask);
    }
    (form.seen, form.pane) = (seen, pane);
    asks.push(ask);
    if pane && let Some((plugin, id)) = screen(s) {
        asks.push(Ask::Screen(plugin.into(), id.into()));
    }
}

/// The modes that are on and the numbers, in the order of the plugins.
pub fn facts(bands: &[PluginBand]) -> Vec<String> {
    let of = |b: &PluginBand| {
        let on = b.chips.iter().filter(|c| c.on).map(|c| c.label.clone());
        let number = b.metrics.iter().map(|m| {
            let both = [m.label.trim(), m.value.trim()];
            let both = both.into_iter().filter(|t| !t.is_empty());
            both.collect::<Vec<_>>().join(" ")
        });
        on.chain(number).collect::<Vec<_>>()
    };
    let all = bands.iter().flat_map(of);
    all.filter(|t| !t.is_empty()).collect()
}

/// A button of the band of an agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Press {
    pub name: String,
    pub plugin: String,
    pub handle: u64,
}

/// What the band of an agent says, a line for each of its boxes, and its buttons. Its engine draws it as a tree of boxes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Band {
    pub lines: Vec<String>,
    pub presses: Vec<Press>,
}

/// `None` when it says nothing.
pub fn band(json: &str) -> Option<Band> {
    let tree: Value = match serde_json::from_str(json) {
        Ok(tree) => tree,
        Err(error) => {
            static SAID: OnceLock<()> = OnceLock::new();
            SAID.get_or_init(|| tracing::warn!(%error, "the band of an agent is unreadable"));
            return None;
        }
    };
    let mut band = Band::default();
    walk(&tree, &mut band, &mut String::new());
    let some = !band.lines.is_empty() || !band.presses.is_empty();
    some.then_some(band)
}

/// Its own words, or the ones of what is in it.
fn words(v: &Value) -> String {
    let props = &v["props"];
    let own = [&props["label"], &props["text"], &props["source"]];
    let own = v
        .as_str()
        .or_else(|| own.into_iter().find_map(Value::as_str));
    own.map_or_else(|| children(v).map(words).collect(), str::to_string)
}

fn children(v: &Value) -> impl Iterator<Item = &Value> {
    v["children"].as_array().into_iter().flatten()
}

fn walk(v: &Value, to: &mut Band, line: &mut String) {
    let end = |to: &mut Band, line: &mut String| {
        let said = std::mem::take(line);
        if !said.trim().is_empty() {
            to.lines.push(said.trim().to_string());
        }
    };
    if v["type"] == "Button" {
        let press = &v["press"];
        let of = press["plugin"].as_str().zip(press["handle"].as_u64());
        to.presses.extend(of.map(|(plugin, handle)| Press {
            name: words(v).trim().to_string(),
            plugin: plugin.into(),
            handle,
        }));
    } else if v["type"] == "Box" {
        let column = v["props"]["flexDirection"] == "column";
        for child in children(v) {
            walk(child, to, line);
            if column {
                end(to, line);
            }
        }
        end(to, line);
    } else if v["type"] != "Svg" {
        let said = words(v);
        if !line.is_empty() && !line.ends_with(char::is_whitespace) {
            line.push(' ');
        }
        line.push_str(&said);
        if v["type"] == "Markdown" || v["type"] == "Code" {
            end(to, line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_band_of_an_agent_is_its_words_in_lines_and_its_buttons() {
        let json = r#"{"type":"Box","props":{"flexDirection":"column"},"children":[
            {"type":"Text","children":["Um ",{"type":"Text","children":["aviso"]}]},
            {"type":"Box","children":[{"type":"Text","children":["Duas"]},{"type":"Text","children":["partes"]}]},
            {"type":"Svg","props":{"source":"<svg/>"}},
            {"type":"Button","press":{"plugin":"p","handle":7},"props":{"label":"Ok"}},
            {"type":"Button","props":{"label":"Sem ação"}}]}"#;
        let band = band(json).unwrap();
        assert_eq!(band.lines, ["Um aviso", "Duas partes"]);
        let ok = Press {
            name: "Ok".into(),
            plugin: "p".into(),
            handle: 7,
        };
        assert_eq!(band.presses, [ok]);
    }

    #[test]
    fn a_band_with_nothing_to_say_is_none() {
        assert_eq!(band("{}"), None);
        assert_eq!(band("not a tree"), None);
    }
}
