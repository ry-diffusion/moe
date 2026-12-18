//! The artifacts of a conversation (card #659): the chart, SVG, mermaid and diff views a message draws, the artifact's card in the chat, the
//! side panel that shows one, and the image thumbnail's hover card. The card and the panel are `impl Ui`: what they do to the shell (show an
//! artifact) goes through [`ShellActions`], and the pane layout they read comes through [`ShellReads`].

use std::sync::Arc;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::menu::{PopupMenuItem};
use gpui::component::text::TextView;
use gpui::component::{h_flex, v_flex, ActiveTheme as _, Icon, Sizable as _};
use gpui::{div, img, prelude::*, AnyElement, Context, FontWeight, ObjectFit, Render, SharedString, Window};
use moe_core::{ph, Artifact, ChartKind, ChartSpec, Diff, Img};
use moe_i18n::I18n;
use moe_proto::SessionRead;

use crate::menu::{MoeDropdown as _};
use crate::kit::{eid, icon};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{RAD_LG, RAD_MD, RAD_SM, ROW_LIST, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, TXT_BASE, TXT_MD, TXT_SM};
use crate::ui::Ui;

pub fn artifact_icon(kind: &str) -> &'static str {
    match kind {
        "chart" => ph!("database"),
        "svg" | "mermaid" => ph!("tree-structure"),
        "diff" => ph!("git-merge"),
        "code" | "html" => ph!("terminal-window"),
        _ => ph!("file-text"),
    }
}

/// Native chart (gpui-component plots): bar, line, area or pie.
pub fn chart_view(c: &ChartSpec, key: u64, p: &Pal) -> AnyElement {
    use gpui::component::chart::{AreaChart, BarChart, LineChart, PieChart};
    let data = c.points.clone();
    let palette = [p.acc, p.green, p.amber, p.red, gpui::hsla(0.6, 0.55, 0.55, 1.), gpui::hsla(0.75, 0.45, 0.6, 1.)];
    let acc = p.acc;
    let chart: AnyElement = match c.kind {
        ChartKind::Bar => BarChart::new(data).band(|d: &(String, f64)| d.0.clone()).value(|d| d.1).fill(move |_, _, _, _| acc).id(eid("chart", key)).into_any_element(),
        ChartKind::Line => LineChart::new(data).x(|d: &(String, f64)| d.0.clone()).y(|d| d.1).stroke(acc).id(eid("chart", key)).into_any_element(),
        ChartKind::Area => AreaChart::new(data).x(|d: &(String, f64)| d.0.clone()).y(|d| d.1).into_any_element(),
        ChartKind::Pie => {
            let labels: Vec<String> = c.points.iter().map(|x| x.0.clone()).collect();
            PieChart::new(data)
                .value(|d: &(String, f64)| d.1 as f32)
                .color(move |d: &(String, f64)| palette[labels.iter().position(|l| *l == d.0).unwrap_or(0) % palette.len()])
                .label(|d: &(String, f64)| SharedString::from(d.0.clone()))
                .into_any_element()
        }
    };
    v_flex()
        .w_full()
        .gap(z(SP_2))
        .p(z(SP_4))
        .rounded(z(RAD_LG))
        .border_1()
        .border_color(p.border)
        .bg(p.card)
        .when_some(c.title.clone(), |d, t| d.child(div().text_size(z(TXT_BASE)).font_weight(FontWeight::MEDIUM).child(t)))
        .child(div().w_full().h(z(240.)).child(chart))
        .into_any_element()
}

/// An SVG drawn as an image (no scripts: GPUI rasterizes it).
/// Keeps a mod SVG's `prefers-color-scheme: dark` rules only in dark mode (resvg ignores media queries).
pub fn svg_for_theme(src: &str, dark: bool) -> String {
    const KEY: &str = "@media (prefers-color-scheme:dark){";
    let Some(i) = src.find(KEY) else { return src.to_string() };
    let start = i + KEY.len();
    let mut depth = 1;
    let Some(end) = src[start..].char_indices().find_map(|(j, ch)| {
        match ch {
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        (depth == 0).then_some(start + j)
    }) else {
        return src.to_string();
    };
    format!("{}{}{}", &src[..i], if dark { &src[start..end] } else { "" }, &src[end + 1..])
}

pub fn svg_view(src: &str, max: f32) -> AnyElement {
    let image = std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Svg, src.as_bytes().to_vec()));
    img(image).max_w(z(max)).max_h(z(max)).object_fit(ObjectFit::Contain).into_any_element()
}

/// Mermaid source, shown as code (native rendering is not there yet; the browser button draws it).
pub fn mermaid_view(src: &str, p: &Pal, mono: SharedString) -> AnyElement {
    v_flex()
        .w_full()
        .rounded(z(RAD_MD))
        .border_1()
        .border_color(p.border)
        .child(div().px(z(SP_3)).py(z(SP_2)).border_b_1().border_color(p.line).text_size(z(TXT_SM)).text_color(p.subtle).child("mermaid"))
        .child(div().px(z(SP_3)).py(z(SP_3)).font_family(mono).text_size(z(TXT_MD)).text_color(p.muted).child(src.to_string()))
        .into_any_element()
}

/// Hover card for a thumbnail: the picture up to 320 px, aspect ratio kept.
pub struct ImgPreview(pub Arc<gpui::Image>, pub Pal);

impl Render for ImgPreview {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p(z(SP_1)).rounded(z(RAD_MD)).bg(self.1.card).border_1().border_color(self.1.border).shadow(self.1.card_shadow())
            .child(img(self.0.clone()).max_w(z(320.)).max_h(z(320.)).object_fit(ObjectFit::Contain))
    }
}

/// Full size: Moe has no overlay to reuse, so the system viewer opens the picture.
pub fn open_image(image: &Img, cx: &gpui::App) {
    let ext = match image.mime.as_str() { "image/jpeg" => "jpg", "image/gif" => "gif", "image/webp" => "webp", _ => "png" };
    let dir = std::env::temp_dir().join("moe-images");
    let path = dir.join(format!("{:x}.{ext}", image.bytes.iter().fold(image.bytes.len(), |h, b| h.wrapping_mul(31).wrapping_add(*b as usize))));
    match std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, &*image.bytes)) {
        Ok(()) => drop(crate::platform::platform(cx).open_path(path.as_os_str())),
        Err(e) => tracing::warn!(error = %e, "image not written"),
    }
}

/// HTML/SVG artifacts open in the default browser from a temp file (the browser sandboxes them).
fn open_in_browser(content: &str, kind: &str, cx: &gpui::App) {
    let dir = std::env::temp_dir().join("moe-artifacts");
    let path = dir.join(format!("{:x}.{}", content.len() ^ content.bytes().fold(0usize, |h, b| h.wrapping_mul(31).wrapping_add(b as usize)), if kind == "svg" { "svg" } else { "html" }));
    let r = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&path, content));
    match r {
        Ok(()) => drop(crate::platform::platform(cx).open_path(path.as_os_str())),
        Err(e) => tracing::warn!(error = %e, "artifact not written"),
    }
}

pub fn diff_view(df: &Diff, path: String, p: &Pal) -> impl IntoElement {
    let old: Vec<&str> = df.old.as_deref().unwrap_or("").lines().collect();
    let new: Vec<&str> = df.new.lines().collect();
    let removed: Vec<String> = old.iter().filter(|l| !new.contains(l)).take(40).map(|l| format!("- {l}")).collect();
    let added: Vec<String> = new.iter().filter(|l| !old.contains(l)).take(60).map(|l| format!("+ {l}")).collect();
    let p = *p;
    v_flex()
        .border_t_1()
        .border_color(p.line)
        .child(div().px(z(SP_3)).py(z(SP_2)).text_color(p.subtle).child(path))
        .children(removed.into_iter().map(move |l| div().px(z(SP_3)).bg(p.red.opacity(0.10)).text_color(p.red).child(l)))
        .children(added.into_iter().map(move |l| div().px(z(SP_3)).bg(p.green.opacity(0.10)).text_color(p.green).child(l)))
}

/// The artifact the pane shows: the one picked, else the newest.
fn selected_artifact<'a>(reads: &impl ShellReads, session: &'a dyn SessionRead) -> Option<&'a Artifact> {
    reads.layout_of(session.id()).and_then(|l| l.artifact.as_ref())
        .and_then(|(id, v)| session.transcript().artifact(id, *v))
        .or_else(|| session.transcript().artifacts.last())
}

impl Ui {
    pub fn artifact_card<V: ShellActions>(&self, i: &I18n, reads: &impl ShellReads, s: &dyn SessionRead, id: &str, version: u32, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let Some(a) = s.transcript().artifact(id, Some(version)) else { return div().into_any_element() };
        let p = *p;
        let (sid, id2) = (s.id(), id.to_string());
        let open = reads.layout_of(sid).is_some_and(|layout| {
            layout.shows(crate::tiles::Pane::Artifact)
                && selected_artifact(reads, s).is_some_and(|a| a.id == id && a.version == version)
        });
        h_flex()
            .id(SharedString::from(format!("art-{sid}-{id}-{version}")))
            .w(z(332.))
            .max_w_full()
            .p(z(SP_3))
            .gap(z(SP_3))
            .rounded(z(RAD_MD))
            .border_1()
            .border_color(if open { p.acc } else { p.border })
            .bg(p.card)
            .cursor_pointer()
            .hover(move |st| st.border_color(p.subtle))
            .child(div().size(z(ROW_LIST)).flex_none().rounded(z(RAD_SM)).bg(p.sel).flex().items_center().justify_center().child(icon(artifact_icon(&a.kind), 16., p.acc)))
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .child(div().truncate().text_size(z(TXT_BASE)).font_weight(FontWeight::MEDIUM).child(a.title.clone()))
                    .child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(format!("{} · v{}", i.t(&format!("art-{}", a.kind)), a.version))),
            )
            .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                this.show_artifact(sid, id2.clone(), Some(version), cx);
            }))
            .into_any_element()
    }

    /// The session artifact inside the same resizable dock as the other panes.
    pub fn artifact_panel<V: ShellActions>(&self, i: &I18n, reads: &impl ShellReads, sid: u64, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        let s = reads.sessions().get(sid)?;
        let a = selected_artifact(reads, s)?;
        let versions: Vec<u32> = s.transcript().artifacts.iter().filter(|x| x.id == a.id).map(|x| x.version).collect();
        let mut seen = std::collections::HashSet::new();
        let artifacts: Vec<_> = s.transcript().artifacts.iter().rev().filter(|x| seen.insert(&x.id))
            .map(|x| (x.id.clone(), x.title.clone(), x.id == a.id)).collect();
        let p = *p;
        let mono = cx.theme().mono_font_family.clone();
        let body: AnyElement = match a.kind.as_str() {
            "chart" => moe_core::parse_chart(&a.content).map_or_else(|| div().text_color(p.red).child(i.t("art-bad-chart")).into_any_element(), |c| chart_view(&c, 9_999, &p)),
            "svg" => svg_view(&a.content, 520.),
            "mermaid" => mermaid_view(&a.content, &p, mono.clone()),
            "diff" => v_flex()
                .font_family(mono.clone())
                .text_size(z(TXT_MD))
                .children(a.content.lines().map(|l| {
                    let c = if l.starts_with('+') && !l.starts_with("+++") { Some(p.green) } else if l.starts_with('-') && !l.starts_with("---") { Some(p.red) } else { None };
                    div().px(z(SP_2)).when_some(c, |d, c| d.text_color(c).bg(c.opacity(0.08))).child(l.to_string())
                }))
                .into_any_element(),
            "code" | "html" => div().font_family(mono.clone()).text_size(z(TXT_MD)).child(a.content.clone()).into_any_element(),
            _ => TextView::markdown("art-md", a.content.clone()).selectable(true).into_any_element(),
        };
        let (cid, copy_text) = (a.id.clone(), a.content.clone());
        let html = (a.kind == "html" || a.kind == "svg").then(|| (a.content.clone(), a.kind.clone()));
        let active_version = a.version;
        let artifact_entity = cx.entity();
        let version_entity = artifact_entity.clone();
        Some(
            v_flex()
                .size_full()
                .min_w_0()
                .min_h_0()
                .child(
                    h_flex()
                        .h(z(ROW_MAIN))
                        .flex_none()
                        .px(z(SP_3))
                        .gap(z(SP_2))
                        .border_b_1()
                        .border_color(p.line)
                        .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_BASE)).font_weight(FontWeight::MEDIUM).child(a.title.clone()))
                        .when(artifacts.len() > 1, |d| d.child(
                            Button::new("art-switch").ghost().xsmall().icon(Icon::empty().path(ph!("caret-down")))
                                .tooltip(i.t("art-switch"))
                                .moe_dropdown(move |mut menu, _, _| {
                                    for (id, title, checked) in &artifacts {
                                        let (e, id) = (artifact_entity.clone(), id.clone());
                                        menu = menu.item(PopupMenuItem::new(title.clone()).checked(*checked).on_click(move |_, _, cx| {
                                            e.update(cx, |m: &mut V, cx| m.show_artifact(sid, id.clone(), None, cx));
                                        }));
                                    }
                                    menu
                                }),
                        ))
                        .when(versions.len() > 1, |d| d.child(
                            Button::new("art-versions").ghost().xsmall().label(format!("v{active_version}"))
                                .tooltip(i.t("art-versions"))
                                .moe_dropdown(move |mut menu, _, _| {
                                    for &v in versions.iter().rev() {
                                        let (e, id) = (version_entity.clone(), cid.clone());
                                        menu = menu.item(PopupMenuItem::new(format!("v{v}")).checked(v == active_version).on_click(move |_, _, cx| {
                                            e.update(cx, |m: &mut V, cx| m.show_artifact(sid, id.clone(), Some(v), cx));
                                        }));
                                    }
                                    menu
                                }),
                        ))
                        .when_some(html, |d, (content, kind)| {
                            d.child(Button::new("art-browser").ghost().xsmall().icon(Icon::empty().path(ph!("globe-simple"))).tooltip(i.t("art-open-browser")).on_click(move |_, _, cx| open_in_browser(&content, &kind, cx)))
                        })
                        .child(Button::new("art-copy").ghost().xsmall().icon(Icon::empty().path(ph!("copy-simple"))).tooltip(i.t("act-copy-content")).on_click(move |_, _, cx| {
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_text.clone()));
                        })),
                )
                .child(div().id("art-body").flex_1().min_h_0().overflow_y_scroll().p(z(SP_4)).text_size(z(TXT_BASE)).child(body))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn svg_dark_rules_only_in_dark() {
        let s = "<style>.v{fill:#000}@media (prefers-color-scheme:dark){.v{fill:#fff}.d{stroke:#fff}}</style>";
        assert_eq!(super::svg_for_theme(s, false), "<style>.v{fill:#000}</style>");
        assert_eq!(super::svg_for_theme(s, true), "<style>.v{fill:#000}.v{fill:#fff}.d{stroke:#fff}</style>");
    }
}
