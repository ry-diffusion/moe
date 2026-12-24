//! A tool call in the chat (card #659): the step's one-line label, the caption of a settled group, a Moe tool's card, and the expanded
//! Input/Output of a step. `tool` and `moe_card_header` are `impl Ui`: opening a row, going to a card or a session go through
//! [`ShellActions`]; what they read (the open rows, the board, the sessions) comes through [`ShellReads`].

use std::time::Duration;

use gpui::component::{h_flex, v_flex, ActiveTheme as _};
use gpui::{div, prelude::*, AnyElement, Context, ElementId, FontWeight};
use moe_core::{ph, Diff, Tool, ToolStatus, one_line};
pub use moe_core::steps::{SumPart, group_images, steps_summary, steps_summary_parts, verb_id, verb_key};
use moe_core::steps::{output_tail, step_activity, StepLabel, step_label};
use moe_i18n::I18n;
use moe_proto::SessionRead;

use crate::artifacts::diff_view;
use crate::iobox;
use crate::kit::{eid, icon, key};
use crate::shell::{ShellActions, ShellReads};
use crate::shimmer::ShimmerText;
use crate::status::step_status_icon;
use crate::theme::{z, Pal};
use crate::theme::{LEAD_MD, LEAD_SM, RAD_MD, SP_1, SP_2, SP_3, SP_5, TXT_BASE, TXT_MD, TXT_SM};
use crate::ui::Ui;

/// A step's label like Claude Code's: a quiet verb ("Ran", "Read", "Failed to read"; shimmering
/// while it runs) and the subject in full ink: a command's description or the command, a file, a
/// subagent's description. Other tools (MCP calls say "Used …" themselves) are one text.
pub fn tool_label(i: &I18n, t: &Tool, base: &str, p: &Pal, id: &ElementId) -> AnyElement {
    let StepLabel { verb, what: meta } = step_label(i, t, base);
    let live = t.status.is_live();
    let shimmer = |s: String| ShimmerText::new(s).id(id.clone()).highlight_color(p.text).duration(Duration::from_millis(3000));
    let Some(verb) = verb else {
        return div().min_w_0().truncate().when(live, |d| d.child(shimmer(meta.clone()))).when(!live, |d| d.child(meta.clone())).into_any_element();
    };
    h_flex()
        .gap(z(SP_1))
        .min_w_0()
        .child(div().flex_none().text_color(p.subtle).when(live, |d| d.child(shimmer(verb.clone()))).when(!live, |d| d.child(verb.clone())))
        .child(div().min_w_0().truncate().text_color(p.text).child(meta))
        .into_any_element()
}

impl Ui {
    /// The card for a call to one of Moe's own tools (None: draw the generic row).
    fn moe_card_for(&self, reads: &impl ShellReads, t: &Tool) -> Option<moe_core::moe_cards::MoeCard> {
        use moe_core::moe_cards::{Lookup, State};
        if t.server.as_deref() != Some("moe") {
            return None;
        }
        let state = match t.status {
            ToolStatus::Pending | ToolStatus::Running => State::Live,
            ToolStatus::Done => State::Done,
            ToolStatus::Failed => State::Failed,
        };
        let (card_title, card_code) = (|n: i64| reads.card_title(n), |n: i64| reads.card_code(n));
        let session = |v: &serde_json::Value| {
            let (key, num) = (v.as_str(), v.as_u64().or_else(|| v.as_str().and_then(|k| k.parse().ok())));
            reads.sessions().all().find(|s| key.is_some_and(|k| s.key() == k) || num == Some(s.id())).map(|s| (s.id(), s.card_id(), s.display_title().to_string()))
        };
        moe_core::moe_cards::card(t.name.as_deref()?, t.input.as_ref().map_or(&serde_json::Value::Null, moe_core::ToolInput::value), &t.output, state, &Lookup { card_title: &card_title, card_code: &card_code, session: &session })
    }

    /// A Moe card row: icon, headline, card title, lane chip(s); a note under it (2 lines, all of
    /// it when open). A click focuses the card or session; the caret opens the details.
    pub fn moe_card_header<V: ShellActions>(&self, i: &I18n, c: &moe_core::moe_cards::MoeCard, k: u64, open: bool, sid: u64, idx: usize, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        use moe_core::moe_cards::Target;
        let p = *p;
        let args: Vec<(&str, moe_i18n::Value)> = c.args.iter().map(|(n, v)| (*n, if *n == "what" && v.starts_with("mc-") { i.t(v).into() } else { v.clone().into() })).collect();
        let headline = i.ta(&c.key, &args).trim_end().to_string();
        let tint = if c.failed { crate::status::Status::Failed.color(&p) } else { p.muted };
        let glyph = if c.failed { crate::status::Status::Failed.icon().unwrap_or(c.icon) } else { c.icon };
        let chip = |lane: &str| {
            let a = crate::status::lane_accent(lane, &p);
            div().flex_none().px(z(SP_2)).rounded_full().text_size(z(TXT_SM)).text_color(a).bg(p.tint(a)).child(i.t(&format!("lane-{lane}")))
        };
        let target = c.target.clone();
        let headline_el: AnyElement = if c.live {
            ShimmerText::new(headline).id(eid("mc-sh", k)).highlight_color(p.text).duration(Duration::from_millis(3000)).into_any_element()
        } else {
            headline.into_any_element()
        };
        let main = h_flex()
            .id(eid("mc", k))
            .flex_1()
            .min_w_0()
            .gap(z(SP_2))
            .when(target.is_some(), gpui::Styled::cursor_pointer)
            .child(icon(glyph, 16., tint))
            .child(div().flex_none().text_color(if c.failed { p.red } else { p.text }).child(headline_el))
            .when_some(c.title.clone(), |d, t| d.child(div().min_w_0().truncate().text_color(p.muted).child(t)))
            .when_some(c.lane.clone(), |d, (from, to)| {
                d.when(!from.is_empty(), |d| d.child(chip(&from)).child(icon(ph!("caret-right"), 12., p.subtle))).child(chip(&to))
            })
            .on_click(cx.listener(move |this: &mut V, _, _, cx| match &target {
                Some(Target::Card(n)) => this.open_card_ref(*n, cx),
                Some(Target::Session(s)) => {
                    this.select_session(*s, cx);
                }
                None => {}
            }));
        let has_more = c.detail.is_some();
        v_flex()
            .debug_selector(|| "mc-card".into())
            .w_full()
            .gap(z(SP_1))
            .px(z(SP_3))
            .py(z(SP_2))
            .rounded(z(RAD_MD))
            .border_1()
            .border_color(p.line)
            .text_size(z(TXT_BASE))
            .line_height(z(LEAD_MD))
            .child(
                h_flex().gap(z(SP_2)).child(main).child(
                    div()
                        .id(eid("mc-caret", k))
                        .flex_none()
                        .cursor_pointer()
                        .child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 14., p.subtle))
                        .on_click(cx.listener(move |this: &mut V, _, _, cx| this.toggle_open(sid, idx, cx))),
                ),
            )
            .when_some(c.detail.clone(), |d, t| {
                d.child(div().debug_selector(|| "mc-detail".into()).ml(z(SP_5)).text_size(z(TXT_MD)).line_height(z(LEAD_SM)).text_color(p.subtle).when(!open, |d| d.line_clamp(2).text_ellipsis()).child(t)).when(!has_more, |d| d)
            })
            .into_any_element()
    }

    /// One step like Claude Code's: no icon, the label shimmering while it runs, "Failed" in red
    /// when it failed; open, it shows Input and Output.
    pub fn tool<V: ShellActions>(&self, i: &I18n, reads: &impl ShellReads, s: &dyn SessionRead, idx: usize, t: &Tool, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let (sid, k, p) = (s.id(), key(s.id(), idx), *p);
        let base = format!("{}/", s.cwd().display());
        let rel = |x: &str| x.replace(&base, "");
        let open = reads.is_open(sid, idx);
        let mono = cx.theme().mono_font_family.clone();
        let live = matches!(t.status, ToolStatus::Pending | ToolStatus::Running);
        let (rem, add) = t.diffs.iter().map(Diff::stats).fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
        let label = tool_label(i, t, &base, &p, &eid("tool-sh", k));
        // A running subagent: "<latest tool> · <count>", or finished step count when collapsed.
        let activity = step_activity(i, t);
        let mcard = self.moe_card_for(reads, t);
        // The line's pieces, in order: what was done, a failure, a subagent's activity, the lines changed, the arrow.
        let mut words: Vec<AnyElement> = vec![label.into_any_element()];
        if t.status == ToolStatus::Failed {
            words.push(h_flex().flex_none().gap(z(SP_1)).text_color(p.red).child(icon(crate::status::Status::Failed.icon().unwrap_or_default(), 13., p.red)).child(i.t(crate::status::Status::Failed.label_key())).into_any_element());
        }
        if let Some(a) = activity {
            words.push(div().flex_none().text_color(p.subtle).child(a).into_any_element());
        }
        if add + rem > 0 {
            words.push(h_flex().gap(z(SP_1)).text_size(z(TXT_SM)).font_family(mono.clone()).child(div().text_color(p.green).child(format!("+{add}"))).child(div().text_color(p.red).child(format!("−{rem}"))).into_any_element());
        }
        words.push(div().debug_selector(|| "tool-arrow".into()).flex_none().child(icon(if open { ph!("caret-down") } else { ph!("caret-right") }, 14., p.subtle)).into_any_element());
        let generic = h_flex()
            .id(eid("tool", k))
            .debug_selector(|| "tool-line".into())
            .gap(z(SP_2))
            .min_h(z(SP_5))
            .cursor_pointer()
            .text_size(z(TXT_BASE))
            .line_height(z(LEAD_MD))
            .text_color(p.muted)
            .hover(move |st| st.text_color(p.text));
        // Plain on the line, or inside a pill when the style has one (card #756), like the line of a group.
        let generic = match self.look().tool_pill.filter(|_| self.chat_look) {
            None => generic.children(words),
            Some(pill) => generic.child(
                h_flex()
                    .debug_selector(|| "tool-pill".into())
                    .flex_shrink(1.)
                    .min_w_0()
                    .h(z(pill.h))
                    .px(z(pill.px))
                    .gap(z(SP_2))
                    .items_center()
                    .rounded_full()
                    .bg(p.text.opacity(if p.dark { pill.fill.0 } else { pill.fill.1 }))
                    .text_size(z(pill.txt))
                    .children(words),
            ),
        };
        let generic = generic
            // A picture the tool brought: small at the line's right edge while the row is folded (open, the picture is in the output).
            .when_some(self.line_thumbs(i, &t.images.iter().collect::<Vec<_>>(), &p).filter(|_| self.chat_look && !open), |d, thumbs| d.w_full().child(div().flex_1()).child(thumbs))
            .on_click(cx.listener(move |this: &mut V, _, _, cx| this.toggle_open(sid, idx, cx)));
        // A run of `run_task` is a live card (card #856); a run nobody knows keeps the generic row.
        let task = crate::task_card::run_of(t).and_then(|run| {
            let chip = reads.tasks_chip();
            crate::task_card::card_for(i, &run, chip.as_ref(), || crate::task_card::end_note(reads.items_of(s), idx, &run.id))
        });
        let header: AnyElement = match (&task, &mcard) {
            (Some(c), _) => {
                let (e1, e2, e3) = (cx.entity(), cx.entity(), cx.entity());
                let acts = crate::task_card::CardActions {
                    row: crate::tasks_chip::RowActions {
                        open: std::rc::Rc::new(move |id, window, cx| e1.update(cx, |this, cx| this.task_open_terminal(id, window, cx))),
                        cancel: std::rc::Rc::new(move |id, cx| e2.update(cx, |this, cx| this.task_cancel(id, cx))),
                    },
                    toggle: Some(std::rc::Rc::new(move |_, cx| e3.update(cx, |this, cx| this.toggle_open(sid, idx, cx)))),
                    open,
                };
                crate::task_card::card(c, k, i, &p, mono.clone(), &acts).into_any_element()
            }
            (None, Some(c)) => self.moe_card_header(i, c, k, open, sid, idx, &p, cx),
            (None, None) => generic.into_any_element(),
        };
        // Just toggled: the body stays mounted while its height animates (opening or closing); otherwise it exists only when open.
        let recent = self.toggled.get(&(sid, idx)).is_some_and(|t| t.elapsed() < crate::motion::ENTER_WINDOW);
        if !open && !recent {
            return v_flex().w_full().child(header).into_any_element();
        }
        let folder = format!("~/…/{} $", s.folder());
        let out_tail = output_tail(t);
        let heading = |key: &str| div().text_size(z(TXT_BASE)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(i.t(key));
        let card_radius = self.look().steps_card.filter(|_| self.chat_look).map_or(RAD_MD, |c| c.radius);
        let card = || v_flex().w_full().min_w_0().rounded(z(card_radius)).border_1().border_color(p.border).overflow_hidden().font_family(mono.clone()).text_size(z(TXT_MD)).line_height(z(LEAD_MD));
        let has_output = !out_tail.is_empty() || !t.diffs.is_empty() || !t.images.is_empty();
        let input = iobox::input_text(t);
        let in_lang = input.as_deref().map_or_default(|x| iobox::lang_for(t, x, true));
        let out_lang = iobox::lang_for(t, &out_tail, false);
        // The dialog shows both in full, the output as the transcript keeps it.
        let sections: Vec<(String, String, String)> = input.iter().map(|x| (i.t("tool-input"), x.clone(), in_lang.clone()))
            .chain((!t.output.is_empty()).then(|| (i.t("tool-output"), t.output.clone(), iobox::lang_for(t, &t.output, false)))).collect();
        let (dlg_title, expand_tip) = (one_line(&t.title.replace(&base, "")), i.t("tool-expand"));
        let expand = (!sections.is_empty()).then(|| {
            div().id(eid("expand", k)).flex_none().cursor_pointer().child(icon(ph!("arrows-out"), 14., p.subtle))
                .hover(move |st| st.opacity(0.7))
                .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(expand_tip.clone()).build(window, cx))
                .on_click(cx.listener(move |_, _, window, cx| iobox::open_tool_dialog(window, cx, dlg_title.clone(), sections.clone(), k)))
        });
        // The button sits in the Input heading, or in the Output one when there is no Input.
        let (in_btn, out_btn) = if input.is_some() { (expand, None) } else { (None, expand) };
        // Claude's result: "Input" only when there is one (cut to a few lines; the dialog has the rest), then "Output" (max-h 400 px).
        let body = v_flex()
            .debug_selector(|| "tool-body".into())
            .w_full()
            .min_w_0()
            .mt(z(SP_2))
            .gap(z(SP_2))
            .when(!t.subagent_steps.is_empty(), |d| {
                let steps_title = i.ta("subagent-steps", &[("n", (t.subagent_steps.len() as i64).into())]);
                let mono_s = mono.clone();
                d.child(div().text_size(z(TXT_BASE)).font_weight(FontWeight::SEMIBOLD).text_color(p.text).child(steps_title))
                    .child(
                        v_flex()
                            .id(eid("substeps", k))
                            .w_full()
                            .min_w_0()
                            .max_h(z(240.))
                            .overflow_y_scroll()
                            .rounded(z(RAD_MD))
                            .border_1()
                            .border_color(p.border)
                            .bg(p.code_bg)
                            .p(z(SP_2))
                            .gap(z(SP_1))
                            .children(t.subagent_steps.iter().enumerate().map(|(si, st)| {
                                let status_ic = step_status_icon(eid("substep", k * 1000 + si as u64), 11., st, &p);
                                h_flex()
                                    .w_full()
                                    .min_w_0()
                                    .gap(z(SP_2))
                                    .items_center()
                                    .text_size(z(TXT_SM))
                                    .child(status_ic)
                                    .child(div().flex_none().text_color(if st.failed { p.red } else { p.text }).child(st.name.clone()))
                                    .when_some(st.detail.as_ref(), |row, det| {
                                        row.child(div().flex_1().min_w_0().truncate().font_family(mono_s.clone()).text_size(z(TXT_SM)).text_color(p.subtle).child(rel(det)))
                                    })
                            })),
                    )
            })
            .when_some(input.clone(), |d, c| {
                let (shown, _) = iobox::compact(&c, iobox::INPUT_LINES);
                // Keep the prompt inside the text flow, so wrapped lines use the whole card.
                let shown = if t.command.is_some() { format!("{folder} {shown}") } else { shown };
                d.child(h_flex().justify_between().items_center().child(heading("tool-input")).children(in_btn))
                    .child(card().child(div().id(eid("in", k)).w_full().min_w_0().px(z(SP_3)).py(z(SP_2))
                        .child(div().w_full().min_w_0().max_h(z(160.)).overflow_hidden().child(iobox::code_inline(eid("in-t", k), &shown, &in_lang)))))

            })
            .child(h_flex().justify_between().items_center().child(heading("tool-output")).children(out_btn))
            .when(!has_output, |d| d.child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(i.t(if live { "tool-waiting" } else { "tool-no-output" }))))
            .when(!out_tail.is_empty() && t.diffs.is_empty(), |d| {
                d.child(iobox::scroll_box(format!("io-out-{sid}-{}", t.id), 400., iobox::code(eid("out", k), &out_tail, &out_lang)))
            })
            .when(!t.diffs.is_empty() || !t.images.is_empty(), |d| {
                d.child(card().children(t.diffs.iter().map(|df| diff_view(df, rel(&df.path), &p)))
                    .when(!t.images.is_empty(), |d| d.child(div().p(z(SP_3)).child(self.image_strip(i, &t.images, crate::chat::COLUMN - 2. * SP_3, None, &p)))))
            });
        let body = if recent { crate::motion::reveal(body.into_any_element(), eid("tool-body", k), open, cx) } else { body.into_any_element() };
        v_flex().w_full().child(header).child(body).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use gpui::{div, prelude::*};

    /// Card #734: one file of a kind is named (its name apart, for the text colour); several are counted; failures stay the tail.
    #[test]
    fn a_single_file_is_named_and_several_are_counted() {
        use moe_core::{Tool, ToolStatus};
        use moe_i18n::{I18n, Lang};
        let t = |kind: &str, title: &str, status| Tool { id: String::new(), title: title.into(), kind: kind.into(), status, command: None, output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] };
        let ok = ToolStatus::Done;
        let line = |lang, ts: &[Tool]| super::steps_summary_parts(&I18n::new(lang), &ts.iter().collect::<Vec<_>>()).into_iter().map(|p| match p.name { Some(n) => format!("{} [{n}]", p.text), None => p.text }).collect::<Vec<_>>().join(", ");
        let one = [t("execute", "ls", ok), t("read", "Read shots/h.png", ok)];
        assert_eq!(line(Lang::PtBr, &one), "Executou 1 comando, leu [h.png]");
        assert_eq!(line(Lang::En, &one), "Ran a command, read [h.png]");
        let two = [t("read", "Read a.png", ok), t("read", "Read b.png", ok), t("execute", "ls", ToolStatus::Failed)];
        assert_eq!(line(Lang::En, &two), "Read 2 files, ran a command, 1 failed");
        // A new file is named by its diff's path; the first piece is the one that gets the capital, named or not.
        let mut made = t("edit", "Write x", ok);
        made.diffs = vec![moe_core::Diff { path: "proj-a/teste_telas.py".into(), old: None, new: "b".into() }];
        let created = [made, t("execute", "a", ok), t("execute", "b", ok)];
        assert_eq!(line(Lang::PtBr, &created), "Executou 2 comandos, criou [teste_telas.py]");
        // A read with no subject keeps the count, and the plain caption is unchanged by the pieces.
        let bare = [t("read", "Read", ok)];
        assert_eq!(line(Lang::En, &bare), "Read a file");
        assert_eq!(super::steps_summary(&I18n::new(Lang::En), &one.iter().collect::<Vec<_>>()), "Ran a command, read a file");
        // The pictures of a group, in order, whatever tool brought them.
        let mut shot = t("other", "Screenshot", ok);
        shot.images = vec![moe_core::Img::new("image/png", vec![1]), moe_core::Img::new("image/png", vec![2])];
        assert_eq!(super::group_images(&[&one[0], &shot]).len(), 2);
    }

    #[test]
    fn steps_summary_reads_like_claude() {
        use moe_core::{Tool, ToolStatus};
        use moe_i18n::{I18n, Lang};
        let n = std::cell::Cell::new(0);
        let t = |kind: &str, status| Tool { id: String::new(), title: { n.set(n.get() + 1); format!("{kind} {}", n.get()) }, kind: kind.into(), status, command: None, output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] };
        let ok = ToolStatus::Done;
        let ts = [t("execute", ok), t("read", ok), t("execute", ToolStatus::Failed), t("read", ok), t("execute", ok), t("other", ok)];
        let en = |ts: &[Tool]| super::steps_summary(&I18n::new(Lang::En), &ts.iter().collect::<Vec<_>>());
        let pt = |ts: &[Tool]| super::steps_summary(&I18n::new(Lang::PtBr), &ts.iter().collect::<Vec<_>>());
        assert_eq!(en(&ts), "Ran 3 commands, read 2 files, used a tool, 1 failed");
        assert_eq!(pt(&ts), "Executou 3 comandos, leu 2 arquivos, usou 1 ferramenta, 1 com falha");
        // More than three kinds: the two biggest and a fold; ties keep first-seen order.
        let many = [t("execute", ok), t("read", ok), t("edit", ok), t("search", ok), t("fetch", ok)];
        assert_eq!(pt(&many), "Executou 1 comando, leu 1 arquivo, e mais 3 etapas");
        assert_eq!(en(&many), "Ran a command, read a file, and 3 more steps");
        // Biggest first, whatever came first; the generic bucket loses a tie.
        let mixed = [t("other", ok), t("read", ok), t("execute", ok), t("execute", ok)];
        assert_eq!(en(&mixed), "Ran 2 commands, read a file, used a tool");
        // Distinct files: five edits of one file read as one file edited; a new file is "created".
        let edit = |path: &str, new: bool| {
            let mut x = t("edit", ok);
            x.diffs = vec![moe_core::Diff { path: path.into(), old: (!new).then(|| "a".into()), new: "b".into() }];
            x
        };
        let edits = [edit("a.rs", false), edit("a.rs", false), edit("a.rs", false), edit("b.rs", false), edit("c.rs", true)];
        assert_eq!(en(&edits), "Edited 2 files, created a file");
        // Failures are a tail, also when they sit in the folded part.
        let mut f = many.to_vec();
        f[4].status = ToolStatus::Failed;
        assert_eq!(en(&f), "Ran a command, read a file, and 3 more steps, 1 failed");
    }

    fn tool(kind: &str, title: &str, status: moe_core::ToolStatus) -> moe_core::Tool {
        moe_core::Tool { id: String::new(), title: title.into(), kind: kind.into(), status, command: None, output: String::new(), diffs: vec![], images: vec![], server: None, name: None, input: None, activity: None, subagent_steps: vec![] }
    }

    #[test]
    fn each_kind_picks_its_verb_in_each_state() {
        use moe_core::ToolStatus::{Done, Failed, Running};
        use moe_i18n::{I18n, Lang};
        let (en, pt) = (I18n::new(Lang::En), I18n::new(Lang::PtBr));
        // (kind, title, [done, live, failed] in en, [done, live, failed] in pt-BR)
        let rows: [(&str, &str, [&str; 3], [&str; 3]); 6] = [
            ("read", "Read a.rs", ["Read", "Reading", "Failed to read"], ["Leu", "Lendo", "Falha ao ler"]),
            ("search", "Grep foo", ["Searched", "Searching", "Failed to search"], ["Buscou", "Buscando", "Falha ao buscar"]),
            ("fetch", "Fetch https://a.b", ["Read page", "Reading page", "Failed to read page"], ["Abriu a página", "Abrindo a página", "Falha ao abrir a página"]),
            ("fetch", "Search rust news", ["Searched the web", "Searching the web", "Failed to search the web"], ["Buscou na web", "Buscando na web", "Falha ao buscar na web"]),
            ("execute", "ls", ["Ran", "Running", "Failed to run"], ["Executou", "Executando", "Falha ao executar"]),
            ("edit", "Edit a.rs", ["Edited", "Editing", "Failed to edit"], ["Editou", "Editando", "Falha ao editar"]),
        ];
        for (kind, title, e, p) in rows {
            for (n, st) in [Done, Running, Failed].into_iter().enumerate() {
                let t = tool(kind, title, st);
                let id = super::verb_id(super::verb_key(&t).unwrap_or_else(|| panic!("{kind} has a verb")), st);
                assert_eq!(en.t(&id), e[n], "{title} en {st:?}");
                assert_eq!(pt.t(&id), p[n], "{title} pt {st:?}");
            }
        }
        // An unknown kind and an MCP call keep one plain text.
        assert_eq!(super::verb_key(&tool("other", "x", Done)), None);
        let mut m = tool("fetch", "Search q", Done);
        m.server = Some("srv".into());
        assert_eq!(super::verb_key(&m), None);
    }

    /// A view that draws one step's label, for the three states.
    struct Label(moe_core::Tool);
    impl gpui::Render for Label {
        fn render(&mut self, _: &mut gpui::Window, _: &mut gpui::Context<Self>) -> impl gpui::IntoElement {
            let p = crate::theme::Pal::new(false);
            div().debug_selector(|| "label".into()).child(super::tool_label(&moe_i18n::I18n::new(moe_i18n::Lang::En), &self.0, "", &p, &gpui::ElementId::Name("l".into())))
        }
    }

    #[gpui::test]
    fn the_label_draws_live_done_and_failed(cx: &mut gpui::TestAppContext) {
        use moe_core::ToolStatus::{Done, Failed, Running};
        cx.update(gpui::component::init);
        for kind_title in [("search", "Grep foo"), ("fetch", "Fetch https://a.b"), ("fetch", "Search rust news")] {
            for st in [Running, Done, Failed] {
                let (_, vcx) = cx.add_window_view(|_, _| Label(tool(kind_title.0, kind_title.1, st)));
                vcx.run_until_parked();
                let b = vcx.debug_bounds("label").unwrap_or_else(|| panic!("{kind_title:?} {st:?} draws"));
                assert!(f32::from(b.size.width) > 0. && f32::from(b.size.height) > 0., "{kind_title:?} {st:?}: {b:?}");
            }
        }
    }
}
