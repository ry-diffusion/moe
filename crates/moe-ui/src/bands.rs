
//! The plugin bands above the composer and the agent's own band (cards #481, #633, #708): `impl Ui`. The plugin bands come as plain data
//! ([`PluginBand`], from `ShellReads::plugin_bands`, so the plugin host stays in the shell); the agent's band is the tree Claude Code's engine
//! renders for Claude Desktop (Box / Text / Button / Svg), and a press goes back by `ShellActions::agent_ui_press`.

use std::rc::Rc;

use gpui::component::Sizable as _;
use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{PopupMenuItem};
use gpui::component::{ActiveTheme as _, Icon, h_flex, v_flex};
use gpui::{AnimationExt as _, AnyElement, Context, FontWeight, IntoElement, ObjectFit, SharedString, div, img, prelude::*};
use moe_core::ph;

use crate::menu::{MoeDropdown as _};
use crate::artifacts::svg_for_theme;
use crate::chat::COLUMN;
use crate::kit::eid;
use crate::scale::{LEAD_MD, LEAD_SM, RAD_LG, RAD_MD, RAD_SM, SP_1, SP_2, SP_3, SP_6, TXT_BASE, TXT_MD, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::status::Status;
use crate::theme::{Pal, z};
use crate::ui::Ui;

/// One plugin's band, as the shell read it from the plugin host: chips, buttons, metrics and a notice, with the action each press sends back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PluginBand {
    pub plugin: String,
    pub id: String,
    /// (label, on, action)
    pub chips: Vec<(String, bool, String)>,
    /// (label, action)
    pub buttons: Vec<(String, String)>,
    /// (label, value, sub)
    pub metrics: Vec<(String, String, Option<String>)>,
    /// (text, buttons as (label, action))
    pub notice: Option<(String, Vec<(String, String)>)>,
}

/// One piece of the plugins' status in the composer's chin (card #732): a mode that is on, or a number with its label.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusFact {
    /// The debug selector and element id (`<plugin>-<id>-chip-<n>` for a mode, `<plugin>-<id>-fact-<n>` for a number).
    pub key: String,
    pub text: String,
    /// (plugin, action) a press sends: only modes have one.
    pub press: Option<(String, String)>,
}

/// One action of the plugins' status, for the title bar's menu (card #732): a button, or a mode to switch to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatusAction {
    pub label: String,
    pub plugin: String,
    pub action: String,
    /// `Some(on)` for a mode (drawn with a check), `None` for a plain button.
    pub mode: Option<bool>,
}

/// Takes the bands apart: what is read (the modes that are on, then each number as "label value") and what is pressed (every
/// mode, then the buttons). A notice is neither: it stays a line of its own.
pub fn status_parts(bands: &[PluginBand]) -> (Vec<StatusFact>, Vec<StatusAction>) {
    let (mut facts, mut actions) = (Vec::new(), Vec::new());
    for b in bands {
        let (plugin, id) = (&b.plugin, &b.id);
        for (n, (label, on, action)) in b.chips.iter().enumerate() {
            if *on {
                facts.push(StatusFact { key: format!("{plugin}-{id}-chip-{n}"), text: label.clone(), press: Some((plugin.clone(), action.clone())) });
            }
            actions.push(StatusAction { label: label.clone(), plugin: plugin.clone(), action: action.clone(), mode: Some(*on) });
        }
        for (n, (label, value, _)) in b.metrics.iter().enumerate() {
            let text = [label.trim(), value.trim()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" ");
            if !text.is_empty() {
                facts.push(StatusFact { key: format!("{plugin}-{id}-fact-{n}"), text, press: None });
            }
        }
        for (label, action) in &b.buttons {
            actions.push(StatusAction { label: label.clone(), plugin: plugin.clone(), action: action.clone(), mode: None });
        }
    }
    (facts, actions)
}

/// What the plugins are doing while no band is up: `Some(None)` = loading, `Some(Some(name))` = loading that plugin, `None` = ready.
pub type PluginsLoading = Option<Option<String>>;

fn solid(v: &serde_json::Value) -> bool {
    v.as_str().is_none_or(|s| !s.trim().is_empty())
}

/// The engine can put a single child in a Box to carry layout props.
fn unwrap_band_box(mut node: &serde_json::Value) -> &serde_json::Value {
    while node["type"] == "Box" {
        let Some(children) = node["children"].as_array() else { break };
        let mut children = children.iter().filter(|v| solid(v));
        match (children.next(), children.next()) {
            (Some(child), None) if !child.is_string() => node = child,
            _ => break,
        }
    }
    node
}

/// A band note is either a column ending in actions or a row of copy followed by actions.
fn note_split(node: &serde_json::Value) -> Option<(Vec<&serde_json::Value>, Vec<&serde_json::Value>)> {
    let is_btn = |v: &serde_json::Value| v["type"] == "Button";
    let kids: Vec<_> = node["children"].as_array()?.iter().filter(|v| solid(v)).collect();
    let (copy, btns) = if node["props"]["flexDirection"] == "column" {
        let (last, rest) = kids.split_last()?;
        let last = unwrap_band_box(last);
        let btns = if is_btn(last) {
            vec![last]
        } else if last["type"] == "Box" && last["props"]["flexDirection"] != "column" {
            last["children"].as_array()?.iter().filter(|v| solid(v)).map(unwrap_band_box).collect()
        } else {
            return None;
        };
        // Some plugins put a Text hint after the buttons. Keep it with the copy.
        let end = btns.iter().position(|v| !is_btn(v)).unwrap_or(btns.len());
        if !btns[end..].iter().all(|v| v["type"] == "Text") {
            return None;
        }
        (rest.iter().chain(&btns[end..]).copied().collect(), btns[..end].to_vec())
    } else {
        let i = kids.iter().position(|v| is_btn(unwrap_band_box(v)))?;
        (kids[..i].to_vec(), kids[i..].iter().map(|v| unwrap_band_box(v)).collect())
    };
    (!copy.is_empty() && !btns.is_empty() && btns.iter().all(|v| is_btn(v))).then_some((copy, btns))
}

/// You Should Know sends either a leading Box plus body or an inline title run.
fn note_title(first: &serde_json::Value) -> Option<(String, serde_json::Value)> {
    let title_text = |v| ui_text(v).trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let node = unwrap_band_box(first);
    if node["type"] == "Box" && node["props"]["flexDirection"] != "column" {
        let mut children = node["children"].as_array()?.iter().filter(|v| solid(v));
        if let (Some(lead), Some(copy), None) = (children.next(), children.next(), children.next())
            && lead["type"] == "Box" && lead["props"]["flexShrink"] == 0
        {
            let title = title_text(lead);
            return (!title.is_empty()).then(|| (title, copy.clone()));
        }
    }
    let parts = node["children"].as_array().filter(|c| node["type"] == "Text" && c.len() > 1 && c[0]["type"] == "Text")?;
    let title = title_text(&parts[0]);
    let mut rest = node.clone();
    rest["children"] = serde_json::Value::Array(parts[1..].to_vec());
    rest["props"]["wrap"] = serde_json::Value::Null;
    (!title.is_empty()).then_some((title, rest))
}

/// Ink's named colours on Moe's palette.
fn ui_tone(c: &serde_json::Value, p: &Pal) -> Option<gpui::Hsla> {
    match c.as_str() {
        Some("suggestion") => Some(p.acc),
        Some("inactive") => Some(p.subtle),
        Some("warning") => Some(Status::Waiting.color(p)),
        Some("success") => Some(Status::Ok.color(p)),
        Some("error") => Some(Status::Failed.color(p)),
        _ => None,
    }
}

/// Note copy as one paragraph that wraps at the band's width, like Desktop's inline copyLine:
/// GPUI flex items don't shrink below their text, so one div per Text overflowed the band.
fn ui_paragraph(nodes: &[&serde_json::Value], p: &Pal) -> AnyElement {
    fn walk(v: &serde_json::Value, style: gpui::HighlightStyle, p: &Pal, s: &mut String, runs: &mut Vec<(std::ops::Range<usize>, gpui::HighlightStyle)>) {
        if let Some(t) = v.as_str() {
            let start = s.len();
            s.push_str(t);
            if style != gpui::HighlightStyle::default() {
                runs.push((start..s.len(), style));
            }
            return;
        }
        let props = &v["props"];
        let mut style = style;
        if let Some(c) = ui_tone(&props["color"], p).or((props["dimColor"] == true).then_some(p.subtle)) {
            style.color = Some(c);
        }
        if props["bold"] == true {
            style.font_weight = Some(FontWeight::SEMIBOLD);
        }
        for c in v["children"].as_array().into_iter().flatten() {
            walk(c, style, p, s, runs);
        }
    }
    let (mut s, mut runs) = (String::new(), vec![]);
    for v in nodes {
        // Siblings of a row Box sit apart, as Ink's gap does.
        if !s.is_empty() && !s.ends_with(char::is_whitespace) {
            s.push(' ');
        }
        walk(v, gpui::HighlightStyle::default(), p, &mut s, &mut runs);
    }
    div().w_full().min_w_0().child(gpui::StyledText::new(s).with_highlights(runs)).into_any_element()
}

/// The notice's one-line summary: a box's pieces joined with " · " (`ui_text` glues them), buttons left for the open view.
fn summary_text(v: &serde_json::Value) -> String {
    if !v["press"].is_null() {
        return String::new();
    }
    if v["type"] != "Box" {
        return ui_text(v).trim().to_string();
    }
    v["children"].as_array().into_iter().flatten().map(summary_text).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ")
}

/// The text of a plugin UI node: its label/text/source, or its children's strings in order.
fn ui_text(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        _ => v["props"]["label"]
            .as_str()
            .or(v["props"]["text"].as_str())
            .or(v["props"]["source"].as_str())
            .map_or_else(|| v["children"].as_array().into_iter().flatten().map(ui_text).collect(), str::to_string),
    }
}

/// True if `v` or any descendant is a rich node (`Markdown`, `Code`, `Svg`) that must be rendered
/// through `ui_node` rather than flattened into a plain `ui_paragraph`.
fn has_rich_node(v: &serde_json::Value) -> bool {
    matches!(v["type"].as_str(), Some("Markdown" | "Code" | "Svg"))
        || v["children"].as_array().is_some_and(|kids| kids.iter().any(has_rich_node))
}

/// What the band's analysis found out about each node, worked out once per payload (card #481). `ui_node` used to
/// re-walk the same `Value` every frame to decide how to draw a node (is it a note, a row of copy, does it hold
/// markdown); the answers only change when the payload does. Keyed by the node's address, which is stable because the
/// entry keeps the payload alive and nothing mutates it; a node it does not know (a clone `note_title` made) is
/// worked out on the spot.
pub struct BandInfo {
    root: std::sync::Arc<serde_json::Value>,
    facts: std::collections::HashMap<*const serde_json::Value, Facts>,
}

#[derive(Clone, Copy)]
pub struct Facts {
    pub rich: bool,
    pub is_note: bool,
    pub text_row: bool,
}

/// A `Box` that is a row of only copy: drawn as one wrapping paragraph.
fn is_text_row(node: &serde_json::Value) -> bool {
    let row = node["props"]["flexDirection"] != "column";
    let mut texts = node["children"].as_array().into_iter().flatten().filter(|v| solid(v)).peekable();
    row && texts.peek().is_some() && texts.all(|v| v.is_string() || (v["type"] == "Text" && v["props"]["wrap"] != "truncate-end"))
}

impl BandInfo {
    pub fn new(root: std::sync::Arc<serde_json::Value>) -> Self {
        fn walk(v: &serde_json::Value, out: &mut std::collections::HashMap<*const serde_json::Value, Facts>) -> bool {
            let mut rich = matches!(v["type"].as_str(), Some("Markdown" | "Code" | "Svg"));
            for c in v["children"].as_array().into_iter().flatten() {
                rich |= walk(c, out);
            }
            let is_box = v["type"] == "Box";
            out.insert(v, Facts { rich, is_note: is_box && note_split(v).is_some(), text_row: is_box && is_text_row(v) });
            rich
        }
        let mut facts = std::collections::HashMap::new();
        walk(&root, &mut facts);
        Self { root, facts }
    }

    pub fn payload(&self) -> &std::sync::Arc<serde_json::Value> {
        &self.root
    }

    /// The facts of a node, as computed now (what the cache holds when it knows the node).
    pub fn facts_of(&self, v: &serde_json::Value) -> Facts {
        self.facts.get(&std::ptr::from_ref(v)).copied().unwrap_or_else(|| Facts { rich: has_rich_node(v), is_note: note_split(v).is_some(), text_row: is_text_row(v) })
    }

    pub fn rich(&self, v: &serde_json::Value) -> bool {
        self.facts.get(&std::ptr::from_ref(v)).map_or_else(|| has_rich_node(v), |f| f.rich)
    }

    fn is_note(&self, v: &serde_json::Value) -> bool {
        self.facts.get(&std::ptr::from_ref(v)).map_or_else(|| note_split(v).is_some(), |f| f.is_note)
    }

    fn text_row(&self, v: &serde_json::Value) -> bool {
        self.facts.get(&std::ptr::from_ref(v)).map_or_else(|| is_text_row(v), |f| f.text_row)
    }
}

impl Ui {
    // ---- bottom: plugin bands + composer -----------------------------------

    /// Bands plugins drew (chips, buttons, metrics, notice), above the composer.
    /// The agent's plugin band, drawn from the tree Claude Code's engine renders for
    /// Claude Desktop (Box / Text / Button / Svg); presses go back by handle.
    pub fn agent_band<V: ShellActions + ShellReads>(&self, shell: &V, p: &Pal, gutter: gpui::Pixels, cx: &mut Context<V>) -> AnyElement {
        // Drawn from what the shell saw: the band keeps its last tree while it leaves (card #633).
        let Some((tree, leaving)) = shell.agent_band_shown() else { return div().into_any_element() };
        let info = self.band_info(&tree);
        let mut n = 0;
        let Some(body) = self.ui_node(shell, &info, &tree, &mut n, p, cx) else { return div().into_any_element() };
        if self.chat_look {
            // A notice is one quiet line (card #734): an icon, its words in secondary text cut at the column's edge, and an arrow that
            // opens the whole of it (its buttons too) under a thin rule. No box.
            let p = *p;
            let open = self.band_open.get();
            let summary = moe_core::one_line(&summary_text(&tree));
            let line = h_flex()
                .id("agent-band-line")
                .debug_selector(|| "agent-band-line".into())
                .w_full()
                .min_w_0()
                .gap(z(SP_2))
                .items_center()
                .cursor_pointer()
                .text_size(z(TXT_MD))
                .line_height(z(LEAD_MD))
                .text_color(p.subtle)
                .hover(move |st| st.text_color(p.muted))
                .child(crate::kit::icon(ph!("warning-circle"), 14., p.subtle))
                .child(div().min_w_0().truncate().child(summary))
                .child(crate::kit::icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 13., p.subtle))
                .on_click(cx.listener(|this, _, _, cx| {
                    let open = &this.ui_mut().band_open;
                    open.set(!open.get());
                    cx.notify();
                }));
            let whole = open.then(|| {
                div().id("agent-band-body").debug_selector(|| "agent-band-body".into()).mt(z(SP_1)).ml(z(SP_2)).pl(z(SP_3)).border_l_2().border_color(p.line).max_h(z(LEAD_MD) * 11.).overflow_y_scroll().text_size(z(TXT_MD)).line_height(z(LEAD_MD)).text_color(p.muted).child(body)
            });
            let band = div().w_full().max_w(z(COLUMN) + gutter * 2.).mx_auto().px(gutter).pb(z(SP_1)).child(v_flex().debug_selector(|| "agent-band".into()).w_full().min_w_0().child(line).children(whole));
            return crate::motion::leaving(band, "agent-band-in", crate::motion::Kind::Banner, !leaving, cx);
        }
        let band = div()
            .w_full()
            .max_w(z(COLUMN) + gutter * 2.)
            .mx_auto()
            .px(gutter)
            .pb(z(SP_2))
            // Desktop: body 0.875rem, at most 11 lines + 40px tall, scrolling past that.
            .child(div().id("agent-band").debug_selector(|| "agent-band".into()).w_full().min_w_0().rounded(z(RAD_MD)).border_1().border_color(p.line).bg(p.fill).px(z(SP_3)).py(z(SP_2)).max_h(z(LEAD_MD) * 11. + z(SP_6)).overflow_y_scroll().text_size(z(TXT_BASE)).line_height(z(LEAD_MD)).text_color(p.text).child(body));
        // A band that appears drops in (the id is the band's, so an update of its content does not replay it).
        crate::motion::leaving(band, "agent-band-in", crate::motion::Kind::Banner, !leaving, cx)
    }

    /// Claude Desktop's note layout (band-layout.js m_/s_/o_): a row of texts then buttons, or a
    /// column ending in a row of buttons, becomes copy that wraps plus an actions group (gap-sm,
    /// wrapping under the copy when narrow). role=dismiss leaves the actions as the × at the
    /// right; for the you-should-know plugin (Desktop's keepsButtonsInView) dimColor buttons go
    /// into a ⋯ menu and the first word run becomes the title line above text-secondary copy.
    fn ui_note<V: ShellActions + ShellReads>(&self, shell: &V, info: &BandInfo, node: &serde_json::Value, n: &mut u64, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        use serde_json::Value;
        let (copy, btns) = note_split(node)?;
        let keeps = btns.iter().any(|b| b["press"]["plugin"].as_str().is_some_and(|s| s.contains("you-should-know")));
        let dismiss = btns.iter().find(|b| b["props"]["role"] == "dismiss");
        let (more, acts): (Vec<&Value>, Vec<&Value>) = btns.iter().filter(|b| b["props"]["role"] != "dismiss").partition(|b| keeps && b["props"]["dimColor"] == true);

        let gap = z(SP_2); // --cds-gap-sm
        let mut actions = h_flex().flex_none().flex_wrap().items_center().gap(gap).max_w_full().children(acts.iter().filter_map(|b| self.ui_node(shell, info, b, n, p, cx)));
        if !more.is_empty() {
            *n += 1;
            let entity = cx.entity();
            let items: Vec<(String, String, u64)> = more.iter().filter_map(|b| Some((ui_text(b), b["press"]["plugin"].as_str()?.to_string(), b["press"]["handle"].as_u64()?))).collect();
            actions = actions.child(Button::new(eid("agent-more", *n)).ghost().xsmall().icon(Icon::empty().path(ph!("dots-three"))).tooltip(shell.i18n().t("band-more")).moe_dropdown(move |mut menu, _, _| {
                for (label, plugin, h) in &items {
                    let (e, plugin, h) = (entity.clone(), plugin.clone(), *h);
                    menu = menu.item(PopupMenuItem::new(label.clone()).on_click(move |_, _, cx| e.read(cx).agent_ui_press(&plugin, h)));
                }
                menu
            }));
        }

        let titled = keeps.then(|| note_title(copy[0])).flatten();
        let mut inner = v_flex().flex_1().min_w_0().gap(z(SP_1));
        if let Some((title, first)) = titled {
            let mut body = v_flex()
                .id(eid("note-copy", *n))
                .w_full()
                .min_w_0()
                .gap(z(SP_2))
                .max_h(z(180.))
                .overflow_y_scroll()
                .text_color(p.muted)
                .child(if info.rich(&first) {
                    self.ui_node(shell, info, &first, n, p, cx).unwrap_or_else(|| ui_paragraph(&[&first], p))
                } else {
                    ui_paragraph(&[&first], p)
                });
            for c in &copy[1..] {
                if info.rich(c) {
                    if let Some(el) = self.ui_node(shell, info, c, n, p, cx) {
                        body = body.child(el);
                    }
                } else {
                    body = body.child(ui_paragraph(&[c], p));
                }
            }
            inner = inner
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(title))
                .child(body);
        } else if copy.iter().any(|c| info.rich(c)) {
            let mut body = v_flex().id(eid("note-copy", *n)).w_full().min_w_0().gap(z(SP_2)).max_h(z(180.)).overflow_y_scroll();
            for c in &copy {
                if info.rich(c) {
                    if let Some(el) = self.ui_node(shell, info, c, n, p, cx) {
                        body = body.child(el);
                    }
                } else {
                    body = body.child(ui_paragraph(&[c], p));
                }
            }
            inner = inner.child(body);
        } else {
            inner = inner.child(ui_paragraph(&copy, p));
        }
        let inner = inner.child(actions).into_any_element();
        Some(match dismiss {
            Some(x) => h_flex().w_full().items_start().gap(z(SP_1)).child(inner).child(div().flex_none().ml(z(SP_1)).children(self.ui_node(shell, info, x, n, p, cx))).into_any_element(),
            None => inner,
        })
    }

    fn ui_node<V: ShellActions + ShellReads>(&self, shell: &V, info: &BandInfo, node: &serde_json::Value, n: &mut u64, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        if let Some(s) = node.as_str() {
            return Some(div().child(s.to_string()).into_any_element());
        }
        let props = &node["props"];
        let kids = |n: &mut u64, cx: &mut Context<V>| -> Vec<AnyElement> { node["children"].as_array().into_iter().flatten().filter_map(|c| self.ui_node(shell, info, c, n, p, cx)).collect() };
        if node["type"] == "Box"
            && info.is_note(node)
            && let Some(note) = self.ui_note(shell, info, node, n, p, cx)
        {
            return Some(note);
        }
        let el = match node["type"].as_str()? {
            "engine" => return None,
            "Box" => {
                let row = props["flexDirection"] != "column";
                // A row of only texts is one line of copy: one paragraph that wraps (GPUI never
                // shrinks a text item below its one-line width, so separate items overflowed).
                if info.text_row(node) {
                    let texts: Vec<&serde_json::Value> = node["children"].as_array().into_iter().flatten().filter(|v| solid(v)).collect();
                    return Some(ui_paragraph(&texts, p));
                }
                let gap = z(SP_2) * props["gap"].as_f64().unwrap_or(0.) as f32;
                let d = if row { h_flex().flex_wrap().gap(gap) } else { v_flex().gap(gap) };
                d.when(props["flexGrow"].as_f64().unwrap_or(0.) > 0., gpui::Styled::flex_1)
                    .when(props["alignItems"] == "center", gpui::Styled::items_center)
                    .children(kids(n, cx))
                    .into_any_element()
            }
            "Text" => {
                // Shape styled runs together so even truncate-end stays one continuous line.
                let truncate = props["wrap"] == "truncate-end";
                // Only truncate-end texts may shrink; the rest keep whole words (a row of stats squeezed
                // to the band's width broke them letter by letter) and the row wraps instead.
                return Some(div().when(truncate, |d| d.min_w_0().w_full().truncate()).when(!truncate, |d| d.flex_none().max_w_full()).child(ui_paragraph(&[node], p)).into_any_element());
            }
            "Button" if props["role"] == "dismiss" => {
                *n += 1;
                let (plugin, handle) = (node["press"]["plugin"].as_str().unwrap_or_default().to_string(), node["press"]["handle"].as_u64());
                Button::new(eid("agent-x", *n))
                    .ghost()
                    .xsmall()
                    .icon(Icon::empty().path(ph!("x")))
                    .tooltip(ui_text(node))
                    .when_some(handle, |b, h| b.on_click(cx.listener(move |this, _, _, _| this.agent_ui_press(&plugin, h))))
                    .into_any_element()
            }
            "Button" => {
                *n += 1;
                let primary = props["variant"] == "primary";
                let (plugin, handle) = (node["press"]["plugin"].as_str().unwrap_or_default().to_string(), node["press"]["handle"].as_u64());
                let content: Vec<AnyElement> = match props["label"].as_str() {
                    Some(l) if node["children"].as_array().is_none_or(Vec::is_empty) => vec![div().child(l.to_string()).into_any_element()],
                    _ => kids(n, cx),
                };
                let color = if primary { p.content } else if props["dimColor"] == true { p.subtle } else { p.text };
                let p2 = *p;
                h_flex()
                    .id(eid("agent-btn", *n))
                    .gap(z(SP_1))
                    .px(z(SP_3)) // --cds-pad-md
                    .py(z(SP_2))
                    .rounded(z(RAD_SM)) // --cds-radius
                    .text_color(color)
                    .when(primary, |d| d.bg(p.text))
                    .when(!primary, |d| d.hover(move |st| st.bg(p2.hover).text_color(p2.text)))
                    .when_some(handle, |d, h| d.cursor_pointer().on_click(cx.listener(move |this, _, _, _| this.agent_ui_press(&plugin, h))))
                    .children(content)
                    .into_any_element()
            }
            "Markdown" => {
                *n += 1;
                let text = props["text"].as_str().or(props["source"].as_str()).map_or_else(|| ui_text(node), str::to_string);
                if text.trim().is_empty() {
                    return None;
                }
                div()
                    .w_full()
                    .min_w_0()
                    .text_color(p.text)
                    .child(gpui::component::text::TextView::markdown(eid("band-md", *n), text.trim().to_string()).selectable(true))
                    .into_any_element()
            }
            "Code" => {
                *n += 1;
                let src = props["source"].as_str().or(props["text"].as_str()).map_or_else(|| ui_text(node), str::to_string);
                if src.is_empty() {
                    return None;
                }
                let lang = props["language"].as_str().unwrap_or_default();
                let lang = if lang == "text" { "" } else { lang };
                let mono = cx.theme().mono_font_family.clone();
                div()
                    .w_full()
                    .min_w_0()
                    .rounded(z(RAD_SM))
                    .border_1()
                    .border_color(p.line)
                    .bg(p.code_bg)
                    .px(z(SP_3))
                    .py(z(SP_2))
                    .font_family(mono)
                    .text_size(z(TXT_MD))
                    .line_height(z(LEAD_SM))
                    .child(crate::iobox::code_inline(eid("band-code", *n), &src, lang))
                    .into_any_element()
            }
            "Svg" => {
                let src = svg_for_theme(props["source"].as_str()?, p.dark);
                let num = |k: &str| src.split(&format!(" {k}=\"")).nth(1).and_then(|r| r.split('"').next()).and_then(|v| v.parse::<f32>().ok());
                let (w, h) = (num("width").unwrap_or(720.), num("height").unwrap_or(64.));
                let image = std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, src.into_bytes()));
                img(image).w_full().max_w(z(w)).h(z(h)).object_fit(ObjectFit::Contain).into_any_element()
            }
            _ => v_flex().children(kids(n, cx)).into_any_element(),
        };
        Some(el)
    }

    /// The plugins' bands above the composer (a spinner line while the plugins load and none is up yet).
    pub fn bands<V: ShellActions + ShellReads>(&self, shell: &V, p: &Pal, gutter: gpui::Pixels, cx: &mut Context<V>) -> AnyElement {
        let bands = shell.plugin_bands();
        let i = shell.i18n();
        if bands.is_empty() {
            // Plugins load in the background: say so while they do, so the missing bands read as "not yet".
            return match shell.plugins_loading() {
                Some(name) => {
                    let text = match name {
                        Some(name) => i.ta("boot-plugin", &[("name", name.into())]),
                        None => i.t("plugins-loading"),
                    };
                    h_flex().w_full().max_w(z(COLUMN) + gutter * 2.).mx_auto().px(gutter).gap(z(SP_2)).items_center().text_size(z(TXT_SM)).text_color(p.subtle).child(crate::spinner::ispinner("plugins-loading-spinner", 12., p.subtle)).child(text).into_any_element()
                }
                None => div().into_any_element(),
            };
        }
        let p = *p;
        // Taken apart (card #732): the chips, numbers and buttons are in the chin and the title bar; only a notice is drawn here.
        let chin = crate::chat_look::status_place(self.chat_look) == crate::chat_look::StatusPlace::Chin;
        let bands: Vec<PluginBand> = if chin { bands.into_iter().filter(|b| b.notice.is_some()).collect() } else { bands };
        if bands.is_empty() {
            return div().into_any_element();
        }
        let mono = cx.theme().mono_font_family.clone();
        let click = |plugin: String, action: String, id: String, cx: &mut Context<V>| {
            let sel = id.clone();
            div().id(SharedString::from(id)).debug_selector(move || sel.clone()).cursor_pointer().on_click(cx.listener(move |this, _, _, _| this.plugin_action(&plugin, action.clone())))
        };
        v_flex()
            .w_full()
            .max_w(z(COLUMN) + gutter * 2.)
            .mx_auto()
            .px(gutter)
            .gap(z(SP_2))
            .children(bands.into_iter().map(|b| {
                let (plugin, id) = (b.plugin.clone(), b.id.clone());
                let mut top = h_flex().flex_wrap().gap(z(SP_3)).font_family(mono.clone()).text_size(z(TXT_MD));
                for (n, (label, on, action)) in b.chips.iter().enumerate() {
                    let el = click(plugin.clone(), action.clone(), format!("{plugin}-{id}-chip-{n}"), cx);
                    top = top.child(el.when(*on, |d| d.text_color(p.acc).font_weight(FontWeight::BOLD).child(format!("[ {label} ]"))).when(!*on, |d| d.text_color(p.subtle).child(label.clone())));
                }
                top = top.child(div().flex_1());
                for (n, (label, action)) in b.buttons.iter().enumerate() {
                    let el = click(plugin.clone(), action.clone(), format!("{plugin}-{id}-btn-{n}"), cx);
                    top = top.child(el.text_color(p.muted).hover(move |st| st.text_color(p.text)).child(label.clone()));
                }
                let has_top = !chin && (!b.chips.is_empty() || !b.buttons.is_empty());
                let band_sel = format!("band-{plugin}-{id}");
                v_flex()
                    .debug_selector(move || band_sel.clone())
                    .when(!chin, |d| d.px(z(SP_3)).py(z(SP_2)).rounded(z(RAD_LG)).bg(p.code_bg))
                    .when(chin, |d| d.px(z(SP_1)).text_color(p.muted))
                    .gap(z(SP_2))
                    .when(has_top, |d| d.child(top))
                    .when(!chin && !b.metrics.is_empty(), |d| {
                        d.child(h_flex().items_start().font_family(mono.clone()).text_size(z(TXT_SM)).children(b.metrics.iter().map(|(label, value, sub)| {
                            v_flex()
                                .flex_1()
                                .child(div().text_color(p.subtle).child(label.clone()))
                                .child(div().child(value.clone()))
                                .when_some(sub.clone(), |d, s| d.child(div().text_color(p.subtle).child(s)))
                        })))
                    })
                    .when_some(b.notice.clone(), |d, (text, buttons)| {
                        let mut row = h_flex().gap(z(SP_3)).text_size(z(TXT_MD)).child(div().text_color(p.acc).child("✦")).child(div().flex_1().min_w_0().when(chin, gpui::Styled::truncate).child(text));
                        for (k, (label, action)) in buttons.iter().enumerate() {
                            let el = click(plugin.clone(), action.clone(), format!("{plugin}-{id}-n-{k}"), cx);
                            row = row.child(el.text_color(p.muted).hover(move |st| st.text_color(p.text)).child(label.clone()));
                        }
                        d.child(row)
                    })
                    .with_animation(SharedString::from(format!("band-{plugin}-{id}")), crate::motion::timed(crate::motion::STEP_IN), gpui::Styled::opacity)
            }))
            .into_any_element()
    }

    /// The plugins' numbers in the composer's chin (card #732): each a quiet piece of its own, a mode pressable. Nothing when
    /// the status is drawn as a band (the look of before) or no plugin has any.
    pub fn status_facts<V: ShellActions + ShellReads>(&self, shell: &V, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        if crate::chat_look::status_place(self.chat_look) != crate::chat_look::StatusPlace::Chin {
            return None;
        }
        let (facts, _) = status_parts(&shell.plugin_bands());
        if facts.is_empty() {
            return None;
        }
        let p = *p;
        Some(
            h_flex()
                .debug_selector(|| "chin-status".into())
                .flex_shrink(1.)
                .min_w_0()
                .overflow_hidden()
                .items_center()
                .gap(z(SP_2))
                .pr(z(SP_1))
                .text_size(z(TXT_SM))
                .text_color(p.muted)
                .children(facts.into_iter().map(|f| {
                    let sel = f.key.clone();
                    let el = div().id(SharedString::from(f.key)).debug_selector(move || sel.clone()).flex_none().whitespace_nowrap().child(f.text);
                    match f.press {
                        Some((plugin, action)) => el
                            .px(z(SP_1))
                            .rounded(z(crate::scale::RAD_SM))
                            .cursor_pointer()
                            .hover(move |st| st.bg(p.hover).text_color(p.text))
                            .active(move |st| st.bg(p.fill))
                            .on_click(cx.listener(move |this, _, _, _| this.plugin_action(&plugin, action.clone()))),
                        None => el,
                    }
                }))
                .into_any_element(),
        )
    }

    /// The analysis of the band's payload, worked out again only when it is a different one.
    pub fn band_info(&self, tree: &std::sync::Arc<serde_json::Value>) -> Rc<BandInfo> {
        if let Some(info) = self.band_cache.borrow().as_ref()
            && std::sync::Arc::ptr_eq(info.payload(), tree)
        {
            return info.clone();
        }
        let info = Rc::new(BandInfo::new(tree.clone()));
        *self.band_cache.borrow_mut() = Some(info.clone());
        info
    }
}

#[cfg(test)]
mod status_tests {
    use super::*;

    /// Card #732: the band "full $0.95 last $0.59 4m 34s Review Audit Board Details" comes apart into pieces of its own.
    #[test]
    fn a_band_comes_apart_into_numbers_for_the_chin_and_actions_for_the_title_bar() {
        let band = PluginBand {
            plugin: "stats".into(),
            id: "main".into(),
            chips: vec![("full".into(), true, "mode-full".into()), ("lean".into(), false, "mode-lean".into())],
            buttons: vec![("Review".into(), "review".into()), ("Audit".into(), "audit".into()), ("Board".into(), "board".into()), ("Details".into(), "details".into())],
            metrics: vec![(String::new(), "$0.95".into(), None), ("last".into(), "$0.59".into(), None), (" ".into(), "4m 34s".into(), Some("agent".into()))],
            notice: Some(("heads up".into(), vec![("ok".into(), "ok".into())])),
        };
        let (facts, actions) = status_parts(&[band]);
        assert_eq!(facts.iter().map(|f| f.text.as_str()).collect::<Vec<_>>(), ["full", "$0.95", "last $0.59", "4m 34s"], "each piece is its own text, never glued");
        assert_eq!(facts[0].press, Some(("stats".into(), "mode-full".into())), "the mode that is on can be pressed");
        assert!(facts[1..].iter().all(|f| f.press.is_none()), "numbers are only read");
        assert_eq!(facts[0].key, "stats-main-chip-0");
        assert_eq!(actions.iter().map(|a| a.label.as_str()).collect::<Vec<_>>(), ["full", "lean", "Review", "Audit", "Board", "Details"]);
        assert_eq!(actions.iter().map(|a| a.mode).collect::<Vec<_>>(), [Some(true), Some(false), None, None, None, None]);
        assert!(!actions.iter().any(|a| a.label == "ok"), "a notice's buttons stay with the notice");
        assert_eq!(status_parts(&[]), (vec![], vec![]));
    }

    #[test]
    fn the_new_look_takes_the_status_apart() {
        use crate::chat_look::{StatusPlace, status_place};
        assert_eq!(status_place(true), StatusPlace::Chin);
        assert_eq!(status_place(false), StatusPlace::OverComposer, "the rollback keeps the band over the composer");
    }
}

#[cfg(test)]
mod note_tests {
    use super::{note_split, note_title, summary_text, ui_text};
    use serde_json::json;

    pub(super) fn btn(label: &str, props: &serde_json::Value) -> serde_json::Value {
        let mut b = json!({"type": "Button", "props": props.clone(), "press": {"plugin": "cc-plugin-you-should-know@builtin", "handle": 1}});
        b["props"]["label"] = json!(label);
        b
    }

    #[test]
    fn summary_joins_pieces_and_leaves_buttons_out() {
        let t = |s: &str| json!({"type": "Text", "children": [s]});
        let tree = json!({"type": "Box", "children": [t("full"), t("$3.50"), {"type": "Box", "children": [t("last $0.50"), " ", t("4m 22s")]}, btn("Review", &json!({})), btn("Audit", &json!({}))]});
        assert_eq!(summary_text(&tree), "full · $3.50 · last $0.50 · 4m 22s");
    }

    #[test]
    fn heads_up_column_splits_into_title_copy_and_buttons() {
        let text = json!({"type": "Text", "props": {"wrap": "truncate-end"}, "children": [{"type": "Text", "props": {"bold": true}, "children": ["Heads up · "]}, "O restart completo pegou o card #23 no meio."]});
        let buttons = json!({"type": "Box", "props": {"gap": 1}, "children": [btn("Learn more", &json!({})), " ", btn("Dismiss", &json!({"role": "dismiss"}))]});
        let note = json!({"type": "Box", "props": {"flexDirection": "column"}, "children": [{"type": "Box", "children": [text]}, buttons]});

        let (copy, btns) = note_split(&note).unwrap();
        assert_eq!(copy.len(), 1);
        assert_eq!(btns.iter().map(|b| ui_text(b)).collect::<Vec<_>>(), ["Learn more", "Dismiss"]);

        let (title, rest) = note_title(copy[0]).unwrap();
        assert_eq!(title, "Heads up");
        assert_eq!(ui_text(&rest), "O restart completo pegou o card #23 no meio.");
        assert!(rest["props"]["wrap"].is_null(), "the copy wraps instead of truncating");
    }

    #[test]
    fn heads_up_leading_box_keeps_copy_below_the_title() {
        let note = json!({
            "type": "Box", "props": {"flexDirection": "column"},
            "children": [{
                "type": "Box", "props": {"alignItems": "flex-start"},
                "children": [
                    {"type": "Box", "props": {"flexShrink": 0}, "children": [
                        {"type": "Svg"}, {"type": "Text", "children": ["Heads up · "]}
                    ]},
                    {"type": "Text", "props": {"wrap": "truncate-end"}, "children": ["Long copy that wraps below the heading."]}
                ]
            }, {"type": "Box", "children": [{"type": "Box", "children": [
                btn("Learn more", &json!({})),
                btn("Dismiss", &json!({"role": "dismiss"})),
                {"type": "Text", "children": ["Hint"]}
            ]}]}]
        });

        let (copy, buttons) = note_split(&note).unwrap();
        let (title, body) = note_title(copy[0]).unwrap();
        assert_eq!(title, "Heads up");
        assert_eq!(ui_text(&body), "Long copy that wraps below the heading.");
        assert_eq!(ui_text(copy[1]), "Hint");
        assert_eq!(buttons[1]["props"]["role"], "dismiss");
    }

    #[test]
    fn row_of_texts_then_buttons_splits_and_others_do_not() {
        let row = json!({"type": "Box", "children": [{"type": "Text", "children": ["hi"]}, btn("Go", &json!({}))]});
        let (copy, btns) = note_split(&row).unwrap();
        assert!(copy.len() == 1 && btns.len() == 1);

        let buttons_first = json!({"type": "Box", "children": [btn("Go", &json!({})), {"type": "Text", "children": ["hi"]}]});
        assert!(note_split(&buttons_first).is_none());
        let no_buttons = json!({"type": "Box", "props": {"flexDirection": "column"}, "children": [{"type": "Text", "children": ["a"]}, {"type": "Text", "children": ["b"]}]});
        assert!(note_split(&no_buttons).is_none());
    }

    #[test]
    fn explaining_and_explained_trees_preserve_markdown_and_code() {
        // Reconstructed "explaining" shape (no buttons, renders directly as inline text).
        let explaining = json!({
            "type": "Box", "props": {"marginTop": 1},
            "children": [
                {"type": "Text", "children": ["✦"]},
                {"type": "Text", "props": {"wrap": "truncate-end", "dimColor": true}, "children": [" ", "Working on a deeper explanation…"]}
            ]
        });
        assert!(note_split(&explaining).is_none());
        assert!(ui_text(&explaining).contains("Working on a deeper explanation…"));

        // Reconstructed "explained" shape: header box, explanation box (Markdown + Code + Markdown), buttons box.
        let explained = json!({
            "type": "Box", "props": {"flexDirection": "column", "marginTop": 1},
            "children": [
                {"type": "Box", "props": {"flexDirection": "column", "marginBottom": 1}, "children": [
                    {"type": "Text", "children": [
                        {"type": "Text", "props": {"bold": true}, "children": ["Note · "]},
                        "Short summary line."
                    ]}
                ]},
                {"type": "Box", "props": {"flexDirection": "column", "marginBottom": 1, "marginLeft": 2}, "children": [
                    {"type": "Markdown", "props": {"text": "**Why it matters** Details about the behavior.\n\n"}},
                    {"type": "Code", "props": {"source": "step 1 -> step 2", "language": "text", "wrap": "truncate-end"}},
                    {"type": "Markdown", "props": {"text": "Closing caption.\n\n"}}
                ]},
                {"type": "Box", "children": [
                    btn("Got it", &json!({})),
                    btn("Ask in chat", &json!({})),
                    btn("Dismiss", &json!({"role": "dismiss"}))
                ]}
            ]
        });
        let (copy, btns) = note_split(&explained).unwrap();
        assert_eq!(copy.len(), 2);
        assert_eq!(btns.len(), 3);
        assert!(super::has_rich_node(copy[1]), "explanation box must be routed to ui_node");
        let text = ui_text(copy[1]);
        assert!(text.contains("Details about the behavior."));
        assert!(text.contains("step 1 -> step 2"));
        assert!(text.contains("Closing caption."));
    }

    fn each<'a>(v: &'a serde_json::Value, out: &mut Vec<&'a serde_json::Value>) {
        out.push(v);
        v["children"].as_array().into_iter().flatten().for_each(|c| each(c, out));
    }

    #[test]
    fn the_analysis_of_every_node_agrees_with_working_it_out_again() {
        let note = serde_json::json!({"type": "Box", "props": {"flexDirection": "row"}, "children": [
            {"type": "Text", "props": {}, "children": ["copy"]}, btn("Go", &serde_json::json!({}))]});
        let rich = serde_json::json!({"type": "Box", "props": {"flexDirection": "column"}, "children": [note.clone(), {"type": "Markdown", "children": ["# x"]}, {"type": "Box", "props": {}, "children": ["a", " ", {"type": "Text", "props": {"wrap": "truncate-end"}}]}]});
        let info = super::BandInfo::new(std::sync::Arc::new(rich));
        let mut nodes = vec![];
        each(info.payload(), &mut nodes);
        assert!(nodes.len() > 8);
        for v in nodes {
            let f = info.facts[&std::ptr::from_ref(v)];
            assert_eq!(f.rich, super::has_rich_node(v));
            assert_eq!(f.is_note, v["type"] == "Box" && note_split(v).is_some());
            assert_eq!(f.text_row, v["type"] == "Box" && super::is_text_row(v));
        }
    }
}
