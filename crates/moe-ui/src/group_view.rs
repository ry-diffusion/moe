//! The group chat of the Chat tab as `impl Ui` (card #662), drawn like a Discord channel (card #647): every message on the left, yours too, no
//! bubbles. A message has a round avatar and, on the first line, the author's name in bold in the author's colour and the hour in small grey;
//! the messages that follow from the same author under five minutes later repeat neither (their hour shows on hover). Hovering a message
//! lightens it and shows a small bar to copy it, reply quoting it and, for a project, open its session in Code. A reply shows a thin line
//! above it with the quoted message's avatar and beginning. Under the composer, "Name is typing…" while a participant is in a turn. The rules
//! (runs, quotes, hues) are [`crate::group_chat`]; the colours are the theme's, only tinted per participant. What the screen asks of the
//! shell (reply, open a project's session, the user's name, a project's icon) goes through [`ShellActions`] and [`ShellReads`].

use gpui::component::{h_flex, v_flex};
use gpui::{div, prelude::*, AnimationExt as _, AnyElement, Context, Hsla};
use moe_core::{ph, Item};

use crate::avatar::{still, Character, Mood};
use crate::group_chat::{continues, hue_of, snippet, split_quote, Kind, Quote, ReplyTo, Who};
use crate::kit::{eid, icon, key};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{z, Pal};
use crate::theme::{GLYPH_LG, GLYPH_MD, LEAD_BASE, RAD_MD, RAD_SM, ROW_MAIN, SP_1, SP_2, SP_3, SP_4, TXT_BASE, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// Avatar size of a message, in points.
const FACE: f32 = ROW_MAIN;
/// Width of the members list at the right of a chat.
pub const MEMBERS_W: f32 = 200.;
/// Width of the left gutter that holds the avatar (or the hour of a continued message).
const GUTTER_W: f32 = ROW_MAIN + SP_4;

/// The colour of a participant's name: its hue, kept readable on the theme.
fn name_color(who: &Who, p: &Pal) -> Hsla {
    match who.kind {
        Kind::You => p.acc,
        Kind::Fujoshi => gpui::hsla(0.93, 0.62, if p.dark { 0.72 } else { 0.45 }, 1.),
        _ => gpui::hsla(hue_of(&who.id), 0.55, if p.dark { 0.70 } else { 0.40 }, 1.),
    }
}

impl Ui {
    /// The author of a message, and when it was written.
    pub fn who_of(&self, shell: &impl ShellReads, it: &Item) -> Option<(Who, u64)> {
        match it {
            Item::User { system: None, at, .. } => Some((Who { id: "you".into(), name: shell.user_first_name(), kind: Kind::You }, *at)),
            Item::BotReply { bot, name, at, .. } => {
                let kind = match shell.project_of(bot) {
                    Some(path) => Kind::Project(path),
                    None if bot == shell.fujoshi_id() => Kind::Fujoshi,
                    None => Kind::Other,
                };
                Some((Who { id: bot.clone(), name: name.clone(), kind }, *at))
            }
            _ => None,
        }
    }

    /// The round avatar of an author: the user's is the footer's, the Fujoshi's the chibi (animated only for the newest answer), a project's its icon.
    fn face<V: ShellReads>(&self, shell: &V, sid: u64, live: bool, who: &Who, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        self.face_sized(shell, sid, live, who, FACE, p, cx)
    }

    pub fn face_sized<V: ShellReads>(&self, shell: &V, sid: u64, live: bool, who: &Who, size: f32, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let round = |el: AnyElement| div().size(z(size)).flex_none().rounded_full().overflow_hidden().child(el).into_any_element();
        match &who.kind {
            Kind::You => round(still(Character::Moe, Mood::Idle, size).into_any_element()),
            Kind::Fujoshi => self.voice_avatar(sid, live, Character::Fujoshi, size, cx),
            Kind::Project(path) => div().size(z(size)).flex_none().child(shell.project_icon(path, p, size)).into_any_element(),
            Kind::Other => div().size(z(size)).rounded_full().bg(p.card).border_1().border_color(p.border).flex().items_center().justify_center().text_size(z(size) * 0.4).child(who.name.chars().next().map_or_default(|c| c.to_uppercase().to_string())).into_any_element(),
        }
    }

    /// One message of a group chat. `prev` is the item before it, for the run it may continue. Returns the row and whether it is a continuation
    /// (the caller spaces a continued message closer to the one above).
    pub fn group_row<V: ShellReads + ShellActions>(&self, shell: &V, sid: u64, idx: usize, p: &Pal, cx: &mut Context<V>) -> (AnyElement, bool) {
        let p = *p;
        let Some(s) = shell.sessions().get(sid) else { return (div().into_any_element(), false) };
        let win = shell.items_of(s);
        let Some(it) = win.get(idx).cloned() else { return (div().into_any_element(), false) };
        let prev = idx.checked_sub(1).and_then(|i| win.get(i)).and_then(|i| self.who_of(shell, i));
        let live = self.voice_is_live(shell, s, idx);
        let k = key(sid, idx);
        // A failure of a participant (or an unknown name) is a quiet line, not a message.
        if let Item::Error { text } = &it {
            let row = h_flex()
                .w_full()
                .px(z(SP_4))
                .gap(z(SP_2))
                .items_center()
                .text_size(z(TXT_MD))
                .text_color(p.red)
                .child(div().w(z(GUTTER_W - SP_4)).flex_none().flex().justify_end().child(icon(ph!("warning-circle"), 15., p.red)))
                .child(div().flex_1().min_w_0().child(text.clone()))
                .into_any_element();
            return (row, false);
        }
        let Some((who, at)) = self.who_of(shell, &it) else { return (div().into_any_element(), false) };
        let cont = continues(prev.as_ref().map(|(w, t)| (w.id.as_str(), *t)), &who.id, at);
        let (text, tools, quote) = match &it {
            Item::User { text, .. } => {
                let (q, rest) = split_quote(text);
                (rest.to_string(), 0, q)
            }
            Item::BotReply { text, tools, .. } => (text.clone(), *tools, None),
            _ => (String::new(), 0, None),
        };
        let gid = gpui::SharedString::from(format!("gm-{k}"));
        let color = name_color(&who, &p);
        let hour = shell.clock(at);
        // The left gutter: the avatar on a run's first message, its hour on hover for the rest.
        let gutter = if cont {
            div().w(z(GUTTER_W - SP_4)).flex_none().pt(z(SP_1)).flex().justify_end().text_size(z(TXT_SM)).text_color(p.subtle).invisible().group_hover(gid.clone(), gpui::Styled::visible).child(hour.clone())
        } else {
            div().w(z(FACE)).flex_none().debug_selector(move || format!("gm-face-{idx}")).child(self.face(shell, sid, live, &who, &p, cx))
        };
        let header = (!cont).then(|| {
            h_flex().gap(z(SP_2)).items_baseline().debug_selector(move || format!("gm-head-{idx}")).child(div().text_size(z(TXT_BASE)).font_weight(gpui::FontWeight::BOLD).text_color(color).child(who.name.clone())).child(div().text_size(z(TXT_SM)).text_color(p.subtle).child(hour.clone()))
        });
        let quote_line = quote.as_ref().map(|q| self.quote_line(shell, sid, q, &p, cx));
        // A reply that just arrived appears word by word, as an answer does (card #621); the rest is drawn whole.
        let shown = if matches!(it, Item::BotReply { .. }) { &text[..self.revealed_len(sid, idx, &text)] } else { text.as_str() };
        let body = div().text_size(z(TXT_BASE)).line_height(z(LEAD_BASE)).child(self.md_view(eid("gmd", k), shown, cx).stream_fade(self.reveal_on));
        let tools_line = (tools > 0).then(|| {
            let open = matches!(who.kind, Kind::Project(_));
            let label = shell.i18n().ta("group-tools", &[("n", u64::from(tools).into())]);
            let who_path = if let Kind::Project(path) = &who.kind { Some(path.clone()) } else { None };
            h_flex()
                .id(eid("gtools", k))
                .gap(z(SP_1))
                .items_center()
                .text_size(z(TXT_MD))
                .text_color(p.subtle)
                .when(open, |d| d.cursor_pointer().hover(move |st| st.text_color(p.text)))
                .child(div().child(label))
                .when(open, |d| d.child(icon(ph!("caret-right"), 11., p.subtle)))
                .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                    if let Some(path) = &who_path {
                        this.open_participant_session(sid, path, cx);
                    }
                }))
        });
        // The hover bar: copy, reply, and for a project its session in Code.
        let copy_text = text.clone();
        let reply = ReplyTo { sid, author: who.id.clone(), name: who.name.clone(), snippet: snippet(&text) };
        let project = if let Kind::Project(path) = &who.kind { Some(path.clone()) } else { None };
        let act = |id: &'static str, icon_path: &'static str, tip: String| {
            div().id(eid(id, k)).size(z(GLYPH_LG)).flex().items_center().justify_center().rounded(z(RAD_SM)).cursor_pointer().hover(move |st| st.bg(p.hover)).tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)).child(icon(icon_path, 14., p.muted))
        };
        let bar = h_flex()
            .debug_selector(move || format!("gm-bar-{idx}"))
            .absolute()
            .top(z(-SP_4))
            .right(z(SP_4))
            .p(z(SP_1))
            .gap(z(SP_1))
            .rounded(z(RAD_MD))
            .bg(p.card)
            .border_1()
            .border_color(p.border)
            .shadow(p.card_shadow())
            .invisible()
            .group_hover(gid.clone(), gpui::Styled::visible)
            .child(act("gm-copy", ph!("copy-simple"), shell.i18n().t("group-copy")).on_click(cx.listener(move |_: &mut V, _, _, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string(copy_text.clone())))))
            .child(act("gm-reply", ph!("chat-circle"), shell.i18n().t("group-reply")).on_click(cx.listener(move |this: &mut V, _, window, cx| this.start_reply(reply.clone(), window, cx))))
            .when_some(project, |d, path| d.child(act("gm-open", ph!("arrow-square-out"), shell.i18n().t("group-open-code")).on_click(cx.listener(move |this: &mut V, _, _, cx| this.open_participant_session(sid, &path, cx)))));
        let row = h_flex()
            .id(gid.clone())
            .debug_selector(move || format!("gm-row-{idx}"))
            .group(gid.clone())
            .relative()
            .w_full()
            .px(z(SP_4))
            .py(z(SP_1))
            .gap(z(SP_3))
            .items_start()
            .rounded(z(RAD_SM))
            .hover(move |st| st.bg(p.hover))
            .child(gutter)
            .child(v_flex().flex_1().min_w_0().gap(z(SP_1)).children(header).children(quote_line).child(body).children(tools_line))
            .child(bar)
            .into_any_element();
        (row, cont)
    }

    /// The thin line above a reply: the quoted author's small avatar, their name and the start of what they said.
    fn quote_line<V: ShellReads>(&self, shell: &V, sid: u64, q: &Quote, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let who = self.participant_named(shell, sid, &q.name);
        let color = name_color(&who, p);
        h_flex()
            .gap(z(SP_2))
            .items_center()
            .text_size(z(TXT_MD))
            .text_color(p.subtle)
            .child(div().w(z(SP_4)).h(z(SP_3)).flex_none().border_l_2().border_t_2().border_color(p.line).rounded_tl(z(RAD_SM)))
            .child(self.face_sized(shell, sid, false, &who, 16., p, cx))
            .child(div().flex_none().font_weight(gpui::FontWeight::SEMIBOLD).text_color(color).child(who.name.clone()))
            .child(div().flex_1().min_w_0().truncate().child(q.snippet.clone()))
            .into_any_element()
    }

    /// The participant of chat `sid` called `name` (a quote keeps the name, not the id).
    pub fn participant_named(&self, shell: &impl ShellReads, sid: u64, name: &str) -> Who {
        if name.eq_ignore_ascii_case(&shell.user_first_name()) {
            return Who { id: "you".into(), name: name.into(), kind: Kind::You };
        }
        if name.eq_ignore_ascii_case(shell.fujoshi_name()) {
            return Who { id: shell.fujoshi_id().into(), name: name.into(), kind: Kind::Fujoshi };
        }
        let path = shell.sessions().get(sid).map_or_default(|s| shell.items_of(s).iter().cloned().collect::<Vec<_>>()).iter().find_map(|it| match it {
            Item::BotReply { bot, name: n, .. } if n == name => shell.project_of(bot),
            _ => None,
        });
        match path {
            Some(p) => Who { id: shell.participant_id(&p), name: name.into(), kind: Kind::Project(p) },
            None => Who { id: name.to_lowercase(), name: name.into(), kind: Kind::Other },
        }
    }

    /// Everyone in chat `sid`: you, the Fujoshi and each project that joined (a child session of the chat in the project's folder), with whether they are in a turn.
    pub fn members_of(&self, shell: &impl ShellReads, sid: u64) -> Vec<(Who, bool)> {
        let typing = self.typing_in(shell, sid);
        let mut out = vec![
            (Who { id: "you".into(), name: shell.user_first_name(), kind: Kind::You }, false),
            (Who { id: shell.fujoshi_id().into(), name: shell.fujoshi_name().into(), kind: Kind::Fujoshi }, typing.iter().any(|n| n == shell.fujoshi_name())),
        ];
        // The projects that joined: each one that answered in this chat (its replies carry `project:<path>`), and each whose orchestrator is
        // handling a request of this chat now (card #669: the project's coordinator answers, not a session of the chat's own).
        let mut paths: Vec<std::path::PathBuf> = shell.sessions().get(sid).map_or_default(|s| shell.items_of(s).iter().filter_map(|it| if let Item::BotReply { bot, .. } = it { shell.project_of(bot) } else { None }).collect());
        paths.extend(shell.sessions().all().filter(|s| s.role() == "coordinator" && !s.archived() && s.handling_chats().contains(&sid)).map(|s| s.cwd().to_path_buf()));
        for path in paths {
            if out.iter().any(|(w, _)| w.kind == Kind::Project(path.clone())) {
                continue;
            }
            let name = shell.project_name(&path);
            let working = shell.sessions().all().any(|c| c.role() == "coordinator" && !c.archived() && c.cwd() == path && c.handling_chats().contains(&sid));
            out.push((Who { id: shell.participant_id(&path), name, kind: Kind::Project(path) }, working));
        }
        out
    }

    /// The members list at the right of a group chat: collapsible, each member with a dot (green free, amber working).
    pub fn members_panel<V: ShellReads + ShellActions>(&self, shell: &V, sid: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let members = self.members_of(shell, sid);
        let mut col = v_flex()
            .id("members")
            .debug_selector(|| "members".into())
            .w(z(MEMBERS_W))
            .h_full()
            .flex_none()
            .px(z(SP_3))
            .pt(z(SP_3))
            .gap(z(SP_1))
            .bg(p.card)
            .border_l_1()
            .border_color(p.line)
            .child(div().px(z(SP_2)).pb(z(SP_2)).text_size(z(TXT_SM)).font_weight(gpui::FontWeight::SEMIBOLD).text_color(p.subtle).child(shell.i18n().ta("group-members", &[("n", (members.len() as u64).into())])));
        for (n, (who, working)) in members.into_iter().enumerate() {
            let color = name_color(&who, &p);
            let dot = if working { p.amber } else { p.green };
            let tip = shell.i18n().t(if working { "group-working" } else { "group-free" });
            let path = if let Kind::Project(path) = &who.kind { Some(path.clone()) } else { None };
            col = col.child(
                h_flex()
                    .id(eid("member", n as u64))
                    .debug_selector(move || format!("member-{n}"))
                    .h(z(ROW_MAIN))
                    .px(z(SP_2))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded(z(RAD_SM))
                    .when(path.is_some(), |d| d.cursor_pointer().hover(move |st| st.bg(p.hover)))
                    .child(div().relative().size(z(GLYPH_LG)).flex_none().child(self.face_sized(shell, sid, false, &who, 28., &p, cx)).child(
                        div().id(eid("member-dot", n as u64)).debug_selector(move || format!("member-dot-{n}")).absolute().right(z(-2.)).bottom(z(-2.)).size(z(SP_3)).rounded_full().bg(dot).border_2().border_color(p.card).tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)),
                    ))
                    .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_BASE)).font_weight(gpui::FontWeight::MEDIUM).text_color(color).child(who.name.clone()))
                    .on_click(cx.listener(move |this: &mut V, _, _, cx| {
                        if let Some(path) = &path {
                            this.open_participant_session(sid, path, cx);
                        }
                    })),
            );
        }
        col.into_any_element()
    }

    /// The participants of a chat as small overlapping avatars (the sidebar's channel row).
    pub fn channel_faces<V: ShellReads>(&self, shell: &V, sid: u64, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let mut row = h_flex().flex_none().items_center();
        for (n, (who, _)) in self.members_of(shell, sid).into_iter().skip(1).enumerate() {
            row = row.child(div().when(n > 0, |d| d.ml(z(-SP_1))).rounded_full().border_1().border_color(p.chrome).child(self.face_sized(shell, sid, false, &who, 15., p, cx)));
        }
        row.into_any_element()
    }

    /// The participants in a turn right now, by name: the Fujoshi's helper, and the projects whose orchestrator is answering this chat.
    pub fn typing_in(&self, shell: &impl ShellReads, sid: u64) -> Vec<String> {
        // The Fujoshi's helper while it works; a project, while its orchestrator is handling this chat's request (not merely busy with its own work).
        let helpers = shell.sessions().all().filter(|s| s.parent() == Some(sid) && s.working() && !s.archived() && s.role() != "chat").map(|_| shell.fujoshi_name().to_string());
        let projects = shell.sessions().all().filter(|s| s.role() == "coordinator" && !s.archived() && s.handling_chats().contains(&sid)).map(|s| shell.project_name(s.cwd()));
        helpers.chain(projects).collect()
    }

    /// "Name is typing…" with three dots that come and go, under the composer; nothing when no one is in a turn.
    pub fn typing_line(&self, shell: &impl ShellReads, p: &Pal, cx: &gpui::App) -> Option<AnyElement> {
        let sid = shell.current_id().filter(|&id| shell.is_group_chat(id))?;
        let names = self.typing_in(shell, sid);
        if names.is_empty() {
            return None;
        }
        let text = match names.as_slice() {
            [one] => shell.i18n().ta("group-typing-one", &[("name", one.clone().into())]),
            [a, b] => shell.i18n().ta("group-typing-two", &[("a", a.clone().into()), ("b", b.clone().into())]),
            _ => shell.i18n().t("group-typing-many"),
        };
        let still = crate::motion::Motion::reduce(cx);
        let dot = |n: u64| {
            let d = div().size(z(SP_1)).rounded_full().bg(p.subtle);
            if still { d.opacity(0.6).into_any_element() } else { d.with_animation(eid("typing-dot", n), crate::motion::typing_dot(n), |el, v| el.opacity(0.25 + 0.75 * v)).into_any_element() }
        };
        Some(h_flex().h(z(GLYPH_MD)).px(z(SP_4)).gap(z(SP_2)).items_center().text_size(z(TXT_SM)).text_color(p.subtle).child(h_flex().gap(z(SP_1)).child(dot(0)).child(dot(1)).child(dot(2))).child(div().child(text)).into_any_element())
    }

    /// The bar above the composer while a reply is pending: the quoted author and start, and a button to drop it.
    pub fn reply_bar<V: ShellReads + ShellActions>(&self, shell: &V, p: &Pal, cx: &mut Context<V>) -> Option<AnyElement> {
        let to = shell.reply_to().cloned().filter(|r| Some(r.sid) == shell.current_id())?;
        let who = self.participant_named(shell, to.sid, &to.name);
        let color = name_color(&who, p);
        let p = *p;
        Some(
            h_flex()
                .id("reply-bar")
                .w_full()
                .px(z(SP_3))
                .py(z(SP_2))
                .gap(z(SP_2))
                .items_center()
                .rounded_t(z(RAD_MD))
                .bg(p.fill)
                .text_size(z(TXT_MD))
                .text_color(p.subtle)
                .child(div().child(shell.i18n().t("group-replying")))
                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).text_color(color).child(to.name.clone()))
                .child(div().flex_1().min_w_0().truncate().child(to.snippet.clone()))
                .child(
                    div()
                        .id("reply-cancel")
                        .size(z(GLYPH_MD))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(z(RAD_SM))
                        .cursor_pointer()
                        .hover(move |st| st.bg(p.hover))
                        .child(icon(ph!("x"), 11., p.muted))
                        .on_click(cx.listener(|this: &mut V, _, _, cx| this.cancel_reply(cx))),
                )
                .into_any_element(),
        )
    }
}
