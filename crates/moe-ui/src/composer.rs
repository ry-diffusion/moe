//! The composer (card #680, C-1): the text box, the send and stop buttons, the attachments row, the "/" list, the sleep band and the chin
//! with the folder, the model picker, the mode picker and the context ring. It is `impl Ui` now: it reads one [`ComposerProps`] the shell
//! gathers each frame (plain data, no `gpui` entity but the input's) and reaches the shell only through [`ShellActions`]' `composer_*`
//! block, so sending, queueing and the shortcuts behave as they did (`characterization/composer_680.rs` in the shell pins them).
//!
//! Above the box there is a **dock**: the place where an approval card (A-5, card #682) is pinned. Nothing in here decides what goes in it;
//! the shell hands the element over in [`ComposerProps::dock`], and an empty dock takes no room.

use std::path::PathBuf;

use gpui::component::button::{Button, ButtonVariants as _};
use gpui::component::input::{self, Textarea, TextareaState};
use gpui::component::menu::{PopupMenuItem};
use gpui::component::{h_flex, v_flex, Sizable as _};
use gpui::{AnimationExt as _, AnyElement, Context, Entity, ExternalPaths, IntoElement, Pixels, div, img, prelude::*};
use moe_core::{Cmd, FileRef, Img, ph};
use moe_proto::ModelOpt;

use crate::menu::{MoeDropdown as _};
use crate::chat::COLUMN;
use crate::context_ring::{ContextPopover, context_ring_img};
use crate::kit::{cds_icon_btn, eid, icon};
use crate::scale::{GLYPH_LG, GLYPH_MD, LEAD_MD, RAD_LG, RAD_MD, RAD_SM, ROW_LIST, SP_1, SP_2, SP_3, SP_4, TXT_BASE, TXT_MD, TXT_SM};
use crate::shell::{ShellActions, ShellReads};
use crate::theme::{Pal, z};
use crate::ui::Ui;

/// The box's inner padding on every side, Claude Desktop's "md" padding step (12), where the old box kept 8 around its buttons.
pub const BOX_PAD: f32 = SP_3;
/// The gap between what sits in the box's row (the plus, the text, the buttons): Claude's "sm" gap (12).
pub const BOX_GAP: f32 = SP_3;
/// The space between the dock and the box, and between the box and the chin (Claude's "xs" gap, 8).
pub const DOCK_GAP: f32 = SP_2;
/// The box's text: the body size with its 20 px line.
pub const BOX_LEAD: f32 = LEAD_MD;

const IC_XS: f32 = 11.5;
const IC_SM: f32 = 14.;
const IC_MD: f32 = 17.;

/// The keys the composer's box hands to the "/" list before the box itself sees them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ComposerKey {
    Up,
    Down,
    Escape,
    Enter,
    /// Tab: picks the highlighted row; with the box empty and no list, takes the suggestion.
    Tab,
    /// Right arrow: takes the suggestion.
    Right,
}

/// An engine the user can start a conversation with (`code` is the engine's stable code, `name` what the menu says).
#[derive(Clone, Debug, PartialEq)]
pub struct AgentOpt {
    pub code: String,
    pub name: String,
}

/// What the model picker shows: engine, models, effort.
#[derive(Clone)]
pub struct ModelPick {
    pub agent: AgentOpt,
    pub agents: Vec<AgentOpt>,
    pub models: Vec<ModelOpt>,
    /// The model in use (or the first one the engine lists).
    pub current: Option<ModelOpt>,
    pub effort: Option<String>,
    /// The session whose engine is locked (it started a turn): the menu offers to migrate it instead of switching.
    pub locked: Option<u64>,
}

/// The list over the box: what `/` or `@` offers, as it was drawn (it keeps its content while it leaves).
#[derive(Clone)]
pub struct SlashList {
    pub cmds: Vec<Cmd>,
    pub sel: usize,
    pub mark: char,
    pub leaving: bool,
}

/// The sleep band: the session and the clock time it wakes at.
#[derive(Clone)]
pub struct SleepBand {
    pub sid: u64,
    pub at: String,
    pub leaving: bool,
}

/// Where a machine of the "where the session runs" picker is (card #749).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MachineState {
    /// This computer: it is always there.
    Here,
    Connected,
    Connecting,
    Disconnected,
}

/// A machine the picker lists: this computer, or another Moe this one knows a link to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Machine {
    pub id: String,
    pub name: String,
    /// "macOS", "Linux"…, when it is known.
    pub os: Option<String>,
    pub state: MachineState,
    /// Where the session runs now (the check and the chip's label).
    pub current: bool,
}

/// A place the project's tasks can run: `machine` is None for this computer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskPlace {
    pub machine: Option<String>,
    pub current: bool,
}

/// The chin's "where the session runs" picker. `None` in [`ComposerProps::machines`] draws no picker (a browser runs nothing itself).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MachinePick {
    pub machines: Vec<Machine>,
    /// Where the project's tasks and tests run (ADR 0134), this computer first; empty when the user listed no machine.
    pub tasks: Vec<TaskPlace>,
    /// "Add machine…" is offered (it opens Settings).
    pub can_add: bool,
}

/// How far a file that goes up in pieces is (card #749, ADR 0104): bytes and pieces sent of the whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileUpload {
    Sending { sent: u64, total: u64, part: u32, parts: u32 },
    Sent,
}

/// Everything one frame of the composer reads.
pub struct ComposerProps {
    pub input: Entity<TextareaState>,
    pub running: bool,
    /// Nothing to send: no text, no picture, no file, no design chip.
    pub empty: bool,
    /// The text has more than one line: the buttons sit at the bottom.
    pub multiline: bool,
    /// The Chat tab's group chat: wide, with no chin (the reply bar and the typing line show instead).
    pub wide: bool,
    pub gutter: Pixels,
    pub images: Vec<Img>,
    pub files: Vec<FileRef>,
    /// The upload of each file of [`Self::files`], by index, where the shell knows it (the browser's): drawn as a bar and a line under the
    /// name. Shorter than `files`, or `None`, draws the plain chip.
    pub file_uploads: Vec<Option<FileUpload>>,
    /// A line at the right of the attachments ("up to 8 MB per file").
    pub attach_hint: Option<String>,
    /// The device may only read (ADR 0064): no attach, no send, no remove; the box says why.
    pub read_only: bool,
    /// The design chips waiting in the box, drawn by the shell (they own their × and the Design tab link).
    pub design_chips: Vec<AnyElement>,
    pub slash: Option<SlashList>,
    pub sleep: Option<SleepBand>,
    pub folder: String,
    pub branch: Option<String>,
    /// The "where the session runs" picker (card #749).
    pub machines: Option<MachinePick>,
    pub can_pick_folder: bool,
    pub model: ModelPick,
    /// The permission mode in use (`auto`, `default`, `acceptEdits`, `plan`, `bypassPermissions`).
    pub mode: String,
    pub ring: ContextPopover,
    /// Whether the ring's popover is asked open, and whether it is drawn leaving.
    pub ring_open: (bool, bool),
    /// The dock above the box, where an approval card is pinned (A-5). `None`: the dock is empty and takes no room.
    pub dock: Option<AnyElement>,
}

/// What a picture or a file piece is assumed to be wide while it is gone, for the slide of the pieces after it (the row has no way to
/// read a width that is no longer laid out; the thumbnail is at most 72 wide and a pill about this).
const PIECE_W_IMG: f32 = 72.;
const PIECE_W_FILE: f32 = 180.;

fn image_key(im: &Img) -> u64 {
    (std::sync::Arc::as_ptr(&im.bytes).cast::<u8>() as u64).wrapping_mul(31)
}

fn file_key(f: &FileRef) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    f.path.hash(&mut h);
    h.finish() | 1
}

/// What the row remembers between frames: the pieces it drew last, and for each piece the slide it owes (a generation that
/// restarts its animation, and how far it starts from its place).
#[derive(Default)]
struct AttachRow {
    prev: Vec<(u64, f32)>,
    slide: std::collections::HashMap<u64, (u64, f32)>,
}

impl gpui::Global for AttachRow {}

/// Compares this frame's pieces with the last one's: when one left, every piece that was after it owes a slide of the room it left.
/// Returns each piece's `(generation, shift)`; `(0, 0.)` is "no slide". Under Reduce motion nothing slides.
fn track_row(now: &[(u64, f32)], reduce: bool, cx: &mut gpui::App) -> Vec<(u64, f32)> {
    let row = cx.default_global::<AttachRow>();
    let gone: Vec<usize> = row.prev.iter().enumerate().filter(|(_, (k, _))| !now.iter().any(|(n, _)| n == k)).map(|(ix, _)| ix).collect();
    if !gone.is_empty() && !reduce {
        let freed: f32 = gone.iter().map(|&ix| row.prev[ix].1 + SP_2).sum();
        let first = gone[0];
        let after: Vec<u64> = row.prev.iter().enumerate().filter(|&(ix, (k, _))| ix > first && now.iter().any(|(n, _)| n == k)).map(|(_, &(k, _))| k).collect();
        for k in after {
            let round = row.slide.get(&k).map_or(0, |s| s.0) + 1;
            row.slide.insert(k, (round, freed));
        }
    }
    row.slide.retain(|k, _| now.iter().any(|(n, _)| n == k));
    row.prev = now.to_vec();
    now.iter().map(|(k, _)| row.slide.get(k).copied().unwrap_or((0, 0.))).collect()
}

/// The remove button of a piece, picture or file alike: a round ×. On a picture (`overlay`) it sits on the corner; on a pill it
/// closes the pill. The caller adds the click.
fn remove_button(id: gpui::ElementId, selector: String, overlay: bool, p: &Pal) -> gpui::Stateful<gpui::Div> {
    let (ink, hover) = (p.subtle, p.hover);
    let d = div().id(id).debug_selector(move || selector.clone()).size(z(GLYPH_MD)).flex_none().rounded_full().flex().items_center().justify_center().cursor_pointer();
    if overlay {
        d.absolute().top(z(-SP_2)).right(z(-SP_2)).bg(p.text).child(icon(ph!("x"), IC_XS, p.card))
    } else {
        d.hover(move |st| st.bg(hover)).child(icon(ph!("x"), IC_XS, ink))
    }
}

/// One piece of the attachments row: it enters with a short rise and fade (0.18 s), and when a piece before it was removed it
/// slides into the room that was left. Under Reduce motion it is drawn as it rests, with no animation at all.
fn piece(key: u64, body: AnyElement, (round, shift): (u64, f32), reduce: bool) -> AnyElement {
    if reduce {
        return div().child(body).into_any_element();
    }
    let entering = div().child(body).with_animation(eid("att-in", key), crate::motion::timed(crate::motion::ATTACH), |el, t| {
        let (f, inset) = crate::motion::attach_enter(t, false);
        el.opacity(f.opacity).relative().top(gpui::px(f.dy)).p(z(inset))
    });
    if shift <= 0. {
        return div().child(entering).into_any_element();
    }
    let id = gpui::ElementId::NamedChild(std::sync::Arc::new(eid("att-slide", key)), format!("g{round}").into());
    div()
        .child(entering)
        .with_animation(id, crate::motion::timed(crate::motion::ATTACH), move |el, t| el.relative().left(gpui::px(crate::motion::attach_slide(t, shift, false))))
        .into_any_element()
}

/// A file that goes up in pieces (card #749): its name, "3.5 MB of 6.2 MB · part 7 of 13" with a bar, or "12 KB · sent".
fn upload_chip(n: usize, f: &FileRef, up: FileUpload, i: &moe_i18n::I18n, p: &Pal, rm: Option<AnyElement>) -> AnyElement {
    let (line, frac) = match up {
        FileUpload::Sending { sent, total, part, parts } => (
            i.ta(
                "upload-progress",
                &[("sent", moe_core::text::fmt_bytes(sent).into()), ("total", moe_core::text::fmt_bytes(total).into()), ("part", part.into()), ("parts", parts.into())],
            ),
            Some(if total == 0 { 0. } else { (sent as f32 / total as f32).clamp(0., 1.) }),
        ),
        FileUpload::Sent => (i.ta("upload-sent", &[("size", moe_core::text::fmt_bytes(f.size).into())]), None),
    };
    let p = *p;
    h_flex()
        .id(eid("fup", n as u64))
        .debug_selector(move || format!("file-upload-{n}"))
        .gap(z(SP_2))
        .p(z(SP_2))
        .items_center()
        .max_w(z(340.))
        .rounded(z(RAD_MD))
        .border_1()
        .border_color(p.border)
        .bg(p.hover.opacity(0.4))
        .child(div().flex_none().size(z(GLYPH_LG)).rounded(z(RAD_SM)).bg(p.hover).flex().items_center().justify_center().child(icon(ph!("file-text"), IC_MD, p.muted)))
        .child(
            v_flex()
                .min_w(z(160.))
                .min_w_0()
                .gap(z(2.))
                .child(div().text_size(z(TXT_MD)).text_color(p.text).truncate().child(f.name.clone()))
                .child(div().text_size(z(TXT_SM)).text_color(p.subtle).truncate().child(line))
                .when_some(frac, |d, frac| {
                    d.child(
                        div()
                            .debug_selector(move || format!("file-upload-bar-{n}"))
                            .w_full()
                            .h(z(3.))
                            .rounded_full()
                            .bg(p.line)
                            .child(div().h_full().rounded_full().bg(p.acc).w(gpui::relative(frac))),
                    )
                }),
        )
        .children(rm)
        .into_any_element()
}

impl Ui {
    /// The model picker: engine (before the first turn), model and effort in one menu.
    fn model_picker<V: ShellActions + ShellReads>(&self, shell: &V, m: ModelPick, p: &Pal, cx: &mut Context<V>) -> impl IntoElement {
        let i = shell.i18n();
        let entity = cx.entity();
        let model_name = m.current.as_ref().map_or_else(|| m.agent.name.clone(), |c| c.name.clone());
        let label = match &m.effort {
            Some(e) => format!("{model_name}  {}", i.t(&format!("effort-{e}"))),
            None => model_name,
        };
        let (agents_t, model_t, effort_t, migrate_t) = (i.t("pick-agent"), i.t("pick-model"), i.t("pick-effort"), i.t("m-migrate"));
        let effort_names: std::collections::HashMap<String, String> = ["low", "medium", "high", "xhigh", "max", "minimal", "none"].iter().map(|e| ((*e).to_string(), i.t(&format!("effort-{e}")))).collect();
        let (agent, current, effort) = (m.agent.clone(), m.current.clone(), m.effort.clone());
        Button::new("model-picker").ghost().small().child(
            h_flex()
                .gap(z(SP_1))
                .items_center()
                .child(img(format!("agents/{}.svg", agent.code)).size(z(SP_3)).flex_none())
                .child(div().text_color(p.text).child(label)),
        ).moe_dropdown_with_anchor(gpui::Anchor::BottomRight, move |menu, _, _| {
            let mut menu = menu.min_w(z(220.));
            if let Some(sid) = m.locked {
                menu = menu.label(m.agent.name.clone()).label(migrate_t.clone());
                for a in m.agents.iter().filter(|a| a.code != m.agent.code) {
                    let (e, code) = (entity.clone(), a.code.clone());
                    menu = menu.item(PopupMenuItem::new(a.name.clone()).on_click(move |_, _, cx| e.update(cx, |s, cx| s.composer_migrate(sid, &code, cx))));
                }
                menu = menu.separator();
            } else {
                menu = menu.label(agents_t.clone());
                for a in &m.agents {
                    let (e, code) = (entity.clone(), a.code.clone());
                    menu = menu.item(PopupMenuItem::new(a.name.clone()).checked(a.code == m.agent.code).on_click(move |_, _, cx| e.update(cx, |s, cx| s.composer_set_agent(&code, cx))));
                }
                menu = menu.separator();
            }
            menu = menu.label(model_t.clone());
            for mo in &m.models {
                let (e, id) = (entity.clone(), mo.id.clone());
                let eff = effort.clone();
                menu = menu.item(PopupMenuItem::new(mo.name.clone()).checked(current.as_ref().is_some_and(|c| c.id == mo.id)).on_click(move |_, _, cx| {
                    let (id, eff) = (id.clone(), eff.clone());
                    e.update(cx, |s, cx| s.composer_set_choice(Some(id), eff, cx));
                }));
            }
            if let Some(c) = current.as_ref().filter(|c| !c.efforts.is_empty()) {
                menu = menu.separator().label(effort_t.clone());
                for ef in &c.efforts {
                    let (e, id, ef2) = (entity.clone(), c.id.clone(), ef.clone());
                    menu = menu.item(PopupMenuItem::new(effort_names.get(ef).cloned().unwrap_or_else(|| ef.clone())).checked(effort.as_ref() == Some(ef)).on_click(move |_, _, cx| {
                        let (id, ef2) = (id.clone(), ef2.clone());
                        e.update(cx, |s, cx| s.composer_set_choice(Some(id), Some(ef2), cx));
                    }));
                }
            }
            menu.max_h(z(420.)).scrollable(true)
        })
    }

    /// Permission mode for the session (Claude's "Automático / Ignorar permissões").
    fn mode_picker<V: ShellActions + ShellReads>(&self, shell: &V, current: String, cx: &mut Context<V>) -> impl IntoElement {
        let i = shell.i18n();
        let entity = cx.entity();
        // Claude's order and copy: label over a one-line description, check on the right.
        let modes: Vec<(String, String, String)> =
            ["auto", "default", "acceptEdits", "plan", "bypassPermissions"].iter().map(|m| ((*m).to_string(), i.t(&format!("perm-{m}")), i.t(&format!("perm-{m}-d")))).collect();
        let label = modes.iter().find(|(m, ..)| *m == current).map_or_else(|| current.clone(), |(_, l, _)| l.clone());
        let header = i.t("mode");
        Button::new("mode-picker").ghost().small().label(label).moe_dropdown_with_anchor(gpui::Anchor::BottomRight, move |menu, _, _| {
            let mut menu = menu.min_w(z(280.)).check_side(gpui::component::Side::Right).label(header.clone());
            for (m, l, d) in &modes {
                let (e, m2) = (entity.clone(), m.clone());
                let (l, d) = (l.clone(), d.clone());
                let item = PopupMenuItem::element(move |_, cx| {
                    let p = Pal::of(cx);
                    v_flex().py(z(SP_1)).child(div().text_size(z(TXT_BASE)).child(l.clone())).child(div().text_size(z(TXT_MD)).text_color(p.subtle).child(d.clone()))
                });
                menu = menu.item(item.checked(*m == current).on_click(move |_, _, cx| {
                    let m3 = m2.clone();
                    e.update(cx, |s, cx| s.composer_set_mode(m3, cx));
                }));
            }
            menu.max_h(z(420.)).scrollable(true)
        })
    }

    /// "Where the session runs" (card #749): this computer and the other Moe this one has a link to, each with its state, and "Add
    /// machine…". Picking one or adding goes to the shell; the shell owns every link (ADR 0087).
    fn machine_picker<V: ShellActions + ShellReads>(&self, shell: &V, m: MachinePick, p: &Pal, cx: &mut Context<V>) -> impl IntoElement {
        let i = shell.i18n();
        let entity = cx.entity();
        let current = m.machines.iter().find(|x| x.current).or_else(|| m.machines.first()).map_or_else(|| i.t("this-computer"), |x| x.name.clone());
        let current = match m.tasks.iter().find(|t| t.current).and_then(|t| t.machine.as_ref()) {
            Some(machine) => i.ta("machine-tasks-on", &[("machine", machine.as_str().into())]),
            None => current,
        };
        let (here, tasks_header, tasks) = (i.t("this-computer"), i.t("machine-tasks-where"), m.tasks);
        let header = i.t("machine-where");
        let add = m.can_add.then(|| i.t("machine-add"));
        let rows: Vec<(Machine, Option<String>)> = m
            .machines
            .into_iter()
            .map(|x| {
                let state = match x.state {
                    MachineState::Here => None,
                    MachineState::Connected => Some(i.t("machine-connected")),
                    MachineState::Connecting => Some(i.t("machine-connecting")),
                    MachineState::Disconnected => Some(i.t("machine-disconnected")),
                };
                let line = state.map(|st| x.os.as_ref().map_or_else(|| st.clone(), |os| format!("{os} · {st}")));
                (x, line)
            })
            .collect();
        let p = *p;
        Button::new("machine-picker")
            .ghost()
            .small()
            .child(h_flex().gap(z(SP_1)).items_center().text_color(p.muted).child(icon(ph!("laptop"), IC_SM, p.muted)).child(current).child(icon(ph!("caret-down"), IC_XS, p.subtle)))
            // It opens upwards: the chin is at the window's bottom, and a menu with no room below is pushed over its own button.
            .moe_dropdown_with_anchor(gpui::Anchor::BottomLeft, move |menu, _, _| {
                let mut menu = menu.min_w(z(260.)).check_side(gpui::component::Side::Right).label(header.clone());
                for (x, line) in &rows {
                    let (e, id) = (entity.clone(), x.id.clone());
                    let (name, line, state, here) = (x.name.clone(), line.clone(), x.state, x.state == MachineState::Here);
                    let item = PopupMenuItem::element(move |_, cx| {
                        let p = Pal::of(cx);
                        let dot = match state {
                            MachineState::Connected => Some(div().size(z(7.)).rounded_full().bg(p.green)),
                            MachineState::Connecting => Some(div().size(z(7.)).rounded_full().bg(p.amber)),
                            MachineState::Disconnected => Some(div().size(z(7.)).rounded_full().border_1().border_color(p.subtle)),
                            MachineState::Here => None,
                        };
                        h_flex()
                            .debug_selector(|| "machine-menu-row".into())
                            .w_full()
                            .gap(z(SP_2))
                            .items_center()
                            .child(icon(if here { ph!("laptop") } else { ph!("globe-simple") }, IC_SM, p.muted))
                            .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_BASE)).child(name.clone()))
                            .children(dot)
                            .when_some(line.clone(), |d, l| d.child(div().flex_none().text_size(z(TXT_SM)).text_color(p.subtle).child(l)))
                    });
                    menu = menu.item(item.checked(x.current).on_click(move |_, window, cx| {
                        let id = id.clone();
                        e.update(cx, |s, cx| s.composer_pick_machine(&id, window, cx));
                    }));
                }
                if !tasks.is_empty() {
                    menu = menu.separator().label(tasks_header.clone());
                }
                for t in &tasks {
                    let (e, machine) = (entity.clone(), t.machine.clone());
                    let (name, remote) = (machine.clone().unwrap_or_else(|| here.clone()), machine.is_some());
                    let item = PopupMenuItem::element(move |_, cx| {
                        let p = Pal::of(cx);
                        h_flex()
                            .debug_selector(move || if remote { "machine-menu-tasks-remote" } else { "machine-menu-tasks-here" }.into())
                            .w_full()
                            .gap(z(SP_2))
                            .items_center()
                            .child(icon(if remote { ph!("globe-simple") } else { ph!("laptop") }, IC_SM, p.muted))
                            .child(div().flex_1().min_w_0().truncate().text_size(z(TXT_BASE)).child(name.clone()))
                    });
                    menu = menu.item(item.checked(t.current).on_click(move |_, _, cx| {
                        let machine = machine.clone();
                        e.update(cx, |s, cx| s.composer_pick_task_machine(machine, cx));
                    }));
                }
                if let Some(add) = &add {
                    let (e, add) = (entity.clone(), add.clone());
                    menu = menu.separator().item(PopupMenuItem::element(move |_, cx| {
                        // Drawn as the machines are, so their icons and names share one column (an icon of the library's own indents the others).
                        let p = Pal::of(cx);
                        h_flex().debug_selector(|| "machine-menu-add".into()).w_full().gap(z(SP_2)).items_center().child(icon(ph!("plus"), IC_SM, p.muted)).child(div().text_size(z(TXT_BASE)).child(add.clone()))
                    }).on_click(move |_, window, cx| e.update(cx, |s, cx| s.composer_add_machine(window, cx))));
                }
                menu
            })
    }

    /// The context ring with its hover popover. Hover only: a click does not open the inspector.
    fn context_ring_button<V: ShellActions>(&self, pop: ContextPopover, open: (bool, bool), p: &Pal, cx: &mut Context<V>) -> AnyElement {
        let p = *p;
        let (open, leaving) = open;
        let pct = pop.pct;
        let this = cx.entity();
        gpui::component::popover::Popover::new("composer-ctx-popover")
            .open(open)
            .on_open_change(move |open, _, cx| {
                let open = *open;
                this.update(cx, |s, cx| s.composer_ring_open(open, cx));
            })
            .anchor(gpui::Anchor::BottomRight)
            .appearance(false)
            .trigger(
                Button::new("composer-ctx-ring")
                    .ghost()
                    .xsmall()
                    .rounded_full()
                    .w(z(GLYPH_LG))
                    .h(z(GLYPH_LG))
                    .p_0()
                    .child(img(context_ring_img(pct, &p)).size(z(SP_4))),
            )
            .content(move |_, _, cx| {
                let e = cx.new(|_| pop.clone());
                crate::motion::leaving(gpui::div().child(e), "composer-ctx-in", crate::motion::Kind::Slide, !leaving, cx)
            })
            .into_any_element()
    }

    /// The composer, with the band, the "/" list and the dock over it and the chin under it.
    pub fn composer<V: ShellActions + ShellReads>(&self, shell: &V, props: ComposerProps, p: &Pal, cx: &mut Context<V>) -> AnyElement {
        shell.ui().frame_stats.count_region("composer");
        let i = shell.i18n();
        let p = *p;
        let ComposerProps { input, running, empty, multiline, wide, gutter, images, files, file_uploads, attach_hint, read_only, design_chips, slash, sleep, folder, branch, machines, can_pick_folder, model, mode, ring, ring_open, dock } = props;
        let empty = empty || read_only;
        let send_tip = i.t(if running { "queue-send" } else { "u-send" });
        let stop_tip = i.t("m-stop");
        let stop = div()
            .id("stop")
            .debug_selector(|| "composer-stop".into())
            .size(z(GLYPH_LG))
            .flex_none()
            .rounded(z(RAD_MD))
            .border_1()
            .border_color(p.border)
            .bg(p.hover)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .hover(move |st| st.bg(p.fill).border_color(p.subtle))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(stop_tip.clone()).build(window, cx))
            .child(icon(ph!("stop"), IC_SM, p.text))
            .on_click(cx.listener(|this, _, window, cx| this.composer_stop(window, cx)));
        let send = div()
            .id("send")
            .debug_selector(|| "composer-send".into())
            .size(z(GLYPH_LG))
            .flex_none()
            .rounded(z(RAD_MD))
            .flex()
            .items_center()
            .justify_center()
            .when(!empty, |d| {
                d.bg(p.text)
                    .cursor_pointer()
                    .hover(move |st| st.opacity(0.88))
                    .on_click(cx.listener(|this, _, window, cx| this.composer_submit(window, cx)))
            })
            .when(empty, |d| d.bg(p.hover.opacity(0.5)))
            .tooltip(move |window, cx| gpui::component::tooltip::Tooltip::new(send_tip.clone()).build(window, cx))
            .child(icon(ph!("arrow-up"), IC_SM, if empty { p.subtle.opacity(0.55) } else { p.content }));
        let has_atts = !images.is_empty() || !files.is_empty() || !design_chips.is_empty();
        let reduce = crate::motion::Motion::reduce(cx);
        // Images and files are the same kind of piece: a stable key, one remove button, one entrance, one slide into a gap.
        let keys: Vec<(u64, f32)> = images.iter().map(|im| (image_key(im), PIECE_W_IMG)).chain(files.iter().map(|f| (file_key(f), PIECE_W_FILE))).collect();
        let slides = track_row(&keys, reduce, cx);
        let mut atts = h_flex().gap(z(SP_2)).flex_wrap();
        for (n, im) in images.iter().enumerate() {
            let rm = (!read_only).then(|| {
                remove_button(eid("rm", n as u64), format!("att-rm-{n}"), true, &p).on_click(cx.listener(move |this, _, _, cx| this.composer_remove_image(n, cx)))
            });
            let body = div().relative().child(self.thumb(i, im, 72., &p)).children(rm).into_any_element();
            atts = atts.child(piece(keys[n].0, body, slides[n], reduce));
        }
        for (n, f) in files.iter().enumerate() {
            let rm = (!read_only).then(|| {
                remove_button(eid("frm", n as u64), format!("file-rm-{n}"), false, &p)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.composer_remove_file(n, cx);
                    }))
                    .into_any_element()
            });
            let body = match file_uploads.get(n).copied().flatten() {
                Some(up) => upload_chip(n, f, up, i, &p, rm),
                None => crate::file_chip::file_pill(eid("fchip", n as u64), f, i, &p, rm),
            };
            atts = atts.child(piece(keys[images.len() + n].0, body, slides[images.len() + n], reduce));
        }
        let atts = atts.children(design_chips);
        let atts = h_flex()
            .w_full()
            .items_start()
            .gap(z(SP_2))
            .child(atts.flex_1().min_w_0())
            .when_some(attach_hint, |d, h| d.child(div().debug_selector(|| "attach-hint".into()).flex_none().pt(z(SP_3)).text_size(z(TXT_SM)).text_color(p.subtle).child(h)));
        // "/" lists the agent's commands and skills; Up/Down/Enter/Tab/Esc are caught below.
        let slash_leaving = slash.as_ref().is_some_and(|s| s.leaving);
        let slash_list = slash.map(|SlashList { cmds, sel, mark, .. }| {
            let mut list = v_flex()
                .id("slash-list")
                .debug_selector(|| "slash-list".into())
                .mb(z(SP_2))
                .p(z(SP_1))
                .rounded(z(RAD_LG))
                .border_1()
                .border_color(p.border)
                .bg(p.card)
                .shadow(p.card_shadow())
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.composer_slash_close(cx)));
            for (n, c) in cmds.into_iter().enumerate() {
                let desc = if c.hint.is_empty() { c.description } else { format!("{} {}", c.hint, c.description) };
                list = list.child(
                    h_flex()
                        .id(eid("slash", n as u64))
                        .debug_selector(move || format!("slash-{n}"))
                        .gap(z(SP_3))
                        .px(z(SP_3))
                        .min_h(z(ROW_LIST))
                        .items_center()
                        .rounded(z(RAD_MD))
                        .cursor_pointer()
                        .when(n == sel, |d| d.bg(p.hover))
                        .hover(move |st| st.bg(p.hover))
                        .child(div().flex_none().text_size(z(TXT_BASE)).text_color(p.text).child(format!("{mark}{}", c.name)))
                        .child(div().min_w_0().truncate().text_size(z(TXT_MD)).text_color(p.subtle).child(desc))
                        .on_click(cx.listener(move |this, _, window, cx| this.composer_slash_pick(n, window, cx))),
                );
            }
            list
        });
        let attach_btn = cds_icon_btn("attach", ph!("plus"), IC_MD, false, true, i.t("attach"), p)
            .debug_selector(|| "composer-attach".into())
            .size(z(GLYPH_LG))
            .rounded(z(RAD_MD))
            .on_click(cx.listener(|this, _, _, cx| this.composer_pick_images(cx)));
        let reply_bar = if wide { self.reply_bar(shell, &p, cx) } else { None };
        let typing = if wide { self.typing_line(shell, &p, cx) } else { None };
        let sleep_band = sleep.map(|SleepBand { sid, at, leaving }| {
            let band = h_flex()
                .debug_selector(|| "sleep-band".into())
                .w_full()
                .items_center()
                .gap(z(SP_2))
                .px(z(SP_3))
                .py(z(SP_2))
                .text_size(z(TXT_MD))
                .text_color(p.muted)
                .child(icon(ph!("clock"), 13., p.amber))
                .child(div().flex_1().min_w_0().truncate().child(i.ta("sleep-composer", &[("at", at.into())])))
                .child(div().debug_selector(|| "wake-now".into()).child(Button::new("wake-now").ghost().xsmall().label(i.t("sleep-wake-now")).on_click(cx.listener(move |this, _, _, cx| this.composer_wake(sid, cx)))));
            crate::motion::leaving(div().w_full().child(band), "sleep-band-in", crate::motion::Kind::Banner, !leaving, cx)
        });
        // The composer is always whole (card #734): it never takes more than a share of the chat column, and when what is pinned over the
        // box is taller than what is left, the dock gives way (it scrolls inside), never the box or the chin.
        let (look, style) = (self.chat_look, self.look());
        // How far the box reaches past the reading column on each side (card #756): the root grows by it and its gutter shrinks by it.
        let out = z(style.composer_out).min(gutter);
        let dock = dock.map(|d| {
            div().id("composer-dock").debug_selector(|| "composer-dock".into()).w_full().mb(z(DOCK_GAP)).when(look, |el| el.flex_shrink(1.).min_h_0().overflow_y_scroll()).child(d)
        });
        v_flex()
            .debug_selector(|| "composer-root".into())
            .w_full()
            .when(look, |d| d.flex_shrink_0().max_h(gpui::relative(crate::chat_look::COMPOSER_MAX_SHARE)))
            .when(!wide, |d| d.max_w(z(COLUMN) + gutter * 2.).mx_auto())
            .px(if wide { z(SP_4) } else { gutter - out })
            .pt(z(SP_2))
            .pb(z(SP_3))
            .children(reply_bar)
            // The dock: where an approval card is pinned (A-5). Empty, it takes no room.
            .children(dock)
            .when_some(slash_list, |d, list| d.child(crate::motion::leaving(list, "slash-list-in", crate::motion::Kind::Slide, !slash_leaving, cx)))
            .children(sleep_band)
            .child(
                v_flex()
                    .id("composer")
                    .debug_selector(|| "composer-box".into())
                    .flex_none()
                    .key_context("Composer")
                    .rounded(z(style.composer_radius))
                    .border_1()
                    .border_color(p.border)
                    .bg(style.composer_bg(&p))
                    .shadow(style.composer_shadow(&p))
                    .overflow_hidden()
                    // Files dragged over the composer: the border says it takes them.
                    .drag_over::<ExternalPaths>(move |st, _, _, _| st.border_color(p.acc).bg(p.acc.opacity(0.06)))
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        let paths: Vec<PathBuf> = paths.paths().to_vec();
                        this.composer_attach_paths(&paths, cx);
                    }))
                    .capture_action(cx.listener(|this, _: &input::MoveUp, window, cx| this.composer_key(ComposerKey::Up, window, cx)))
                    .capture_action(cx.listener(|this, _: &input::MoveDown, window, cx| this.composer_key(ComposerKey::Down, window, cx)))
                    .capture_action(cx.listener(|this, _: &input::Escape, window, cx| this.composer_key(ComposerKey::Escape, window, cx)))
                    .capture_action(cx.listener(|this, _: &input::Enter, window, cx| this.composer_key(ComposerKey::Enter, window, cx)))
                    .capture_action(cx.listener(|this, _: &input::IndentInline, window, cx| this.composer_key(ComposerKey::Tab, window, cx)))
                    .capture_action(cx.listener(|this, _: &input::MoveRight, window, cx| this.composer_key(ComposerKey::Right, window, cx)))
                    .capture_action(cx.listener(|this, _: &input::Paste, _, cx| {
                        if this.composer_paste(cx) {
                            cx.stop_propagation();
                        }
                    }))
                    .when(has_atts, |d| d.child(atts.px(z(SP_3)).pt(z(SP_3)).pb(z(SP_1))))
                    .child(
                        h_flex()
                            .w_full()
                            .min_w_0()
                            .when(multiline, gpui::Styled::items_end)
                            .when(!multiline, gpui::Styled::items_center)
                            .gap(z(BOX_GAP))
                            .p(z(BOX_PAD))
                            .when(!read_only, |d| d.child(attach_btn))
                            .child(div().flex_1().min_w_0().text_size(z(TXT_BASE)).line_height(z(BOX_LEAD)).child(Textarea::new(&input).appearance(false)))
                            .child(
                                h_flex()
                                    .flex_none()
                                    .items_center()
                                    .gap(z(SP_1))
                                    .when(running, |d| d.child(stop))
                                    .when(!read_only && (!running || !empty), |d| d.child(send)),
                            ),
                    ),
            )
            .when(!wide, |d| {
                d.child(
                    // The chin row under the box, as Claude Desktop's Code composer has it.
                    h_flex()
                        .debug_selector(|| "composer-chin".into())
                        .flex_none()
                        .w_full()
                        .min_w_0()
                        .h(z(GLYPH_LG))
                        .items_center()
                        .justify_between()
                        .gap(z(SP_2))
                        .px(z(SP_1))
                        .mt(z(DOCK_GAP))
                        .child(
                            h_flex()
                                .min_w_0()
                                .items_center()
                                .gap(z(SP_3))
                                .text_size(z(TXT_MD))
                                .text_color(p.muted)
                                .child(
                                    h_flex()
                                        .id("chin-folder")
                                        .min_w_0()
                                        .items_center()
                                        .gap(z(SP_1))
                                        .px(z(SP_1))
                                        .py(z(SP_1))
                                        .rounded(z(RAD_SM))
                                        .when(can_pick_folder, |d| {
                                            d.cursor_pointer()
                                                .hover(move |st| st.bg(p.hover).text_color(p.text))
                                                .on_click(cx.listener(|this, _, _, cx| this.composer_pick_folder(cx)))
                                        })
                                        .child(icon(ph!("folder-simple"), IC_SM, p.muted))
                                        .child(div().min_w_0().truncate().child(folder)),
                                )
                                .when_some(branch, |d, b| {
                                    d.child(
                                        h_flex()
                                            .min_w_0()
                                            .items_center()
                                            .gap(z(SP_1))
                                            .text_color(p.subtle)
                                            .child(icon(ph!("git-branch"), IC_SM, p.subtle))
                                            .child(div().min_w_0().truncate().max_w(z(140.)).child(b)),
                                    )
                                })
                                .when_some(machines, |d, m| d.child(div().debug_selector(|| "composer-machine".into()).child(self.machine_picker(shell, m, &p, cx))))
                                // Card #824: what the session's tasks and its card's gates are doing, and the queues used recently.
                                .children(self.tasks_chip(shell, &cx.entity(), &p)),
                        )
                        .child(
                            h_flex()
                                .flex_shrink(1.)
                                .min_w_0()
                                .items_center()
                                .gap(z(SP_1))
                                // The plugins' numbers (mode, cost, time) beside the model and the effort (card #732).
                                .children(self.status_facts(shell, &p, cx))
                                .child(div().debug_selector(|| "composer-model".into()).child(self.model_picker(shell, model, &p, cx)))
                                .child(div().debug_selector(|| "composer-mode".into()).child(self.mode_picker(shell, mode, cx)))
                                .child(div().debug_selector(|| "composer-ring".into()).child(self.context_ring_button(ring, ring_open, &p, cx))),
                        ),
                )
            })
            .children(typing)
            .into_any_element()
    }
}
