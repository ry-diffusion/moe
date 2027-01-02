//! The screen: the frame of the window and what goes over it. The sidebar and the conversation are files of their own, and a new area is one too.

use moe_kit::button::button;
use moe_kit::containers::failure as failed;
use moe_kit::controls::Tone;
use moe_kit::dialog::{Notice, notice_action, notice_body, notice_close, notices};
use moe_kit::floating::{Glass, Over};
use moe_kit::motion::{self, Moves};
use moe_kit::nav::Room;
use moe_kit::swipe::EDGE;
use moe_kit::tree::summary;
use moe_kit::{Above, HOME_LINE, HOME_LINE_LOW, KEYBOARD_MIN, SP_2, SP_4, Width, width};
use moe_proto::{PlanStatus, Reason, SessionInfo};
use rune::{Cx, El, SwipeEdge, Tx, col, el, row, text};
use rune_kit::{Button, Kit, Toast, TooltipAppearance, TooltipStyle, root};

use crate::app::State;
use crate::commands::{dialogs, place_menu, row_menu};
use crate::load::LoadError;
use crate::model::{Event, Model, Patience, Read};
use crate::panes::Ask;
use crate::term;
use crate::tree::{Going, Mark, card_of, project_name, project_of};
use crate::writes::End;

mod board;
mod browser;
mod card;
mod chin;
mod code;
mod columns;
mod comments;
pub(crate) mod composer;
mod contract;
mod conversation;
mod create;
mod diary;
mod files;
mod fresh;
pub mod github;
mod group;
mod home;
mod inbox;
mod moving;
pub(crate) mod overview;
mod panel;
pub(crate) mod phone;
mod plan;
mod plugins;
mod pr;
mod progress;
mod project;
mod projects;
mod result;
mod session;
mod settings;
mod sheets;
mod sidebar;
mod slow_io;
mod symbols;
pub(crate) mod tab;
mod talk;
mod team;
mod twins;
mod views;
mod welcome;
mod who;
pub(crate) use talk::ask::meet;

pub(crate) use columns::{key_of as column_key, waits_in};
pub(crate) use conversation::{rows_key, talk_key};
pub(crate) use fresh::NEW_TAB;
pub(crate) use sidebar::{arrows, go_to, key_in};
pub(crate) use talk::{is_group, typed};

/// What is wrong with the connection, under the bar of a page with no list to say it. On a phone it is over every page.
fn trouble_under(s: &State, k: &Kit) -> Option<El> {
    let here = alone(s) && width(k) != Width::Compact && !s.model.parked;
    let trouble = here.then(|| crate::connection::trouble(s, k)).flatten()?;
    Some(trouble.pt(SP_2).fill(k.c.bg_base))
}

/// Whether the window has no list beside its page. A tab may be narrow in a window that has one.
fn alone(s: &State) -> bool {
    crate::hub::no_list(s) || !s.tabs.wide.get()
}

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    if s.reduce_motion {
        cx.reduced_motion(true);
    }
    let moves = Moves {
        feel: s.feel,
        reduced: s.reduce_motion || cx.is_reduced_motion(),
    };
    let mut k = moe_kit::kit(settings::dark(s, cx.system_dark()), moves);
    let wide = Width::of(cx.window_size().0);
    k.set_ext(wide);
    s.phone.set(wide == Width::Compact);
    s.tabs.wide.set(wide == Width::Expanded);
    if let Some(tell) = &s.around {
        tell(k.dark, wide != Width::Compact);
    }
    let window = cx.window_size();
    k.set_ext(team::Fits(team::fits(s, window)));
    let room = crate::panel::area(s, window).0 - group::column_w(s, window);
    k.set_ext(Room(room));
    let [above, _, under, _] = cx.safe_area();
    // A finger is wider than a pointer, and a page goes up to the edge of the screen.
    if wide == Width::Compact {
        k = k.with_touch_controls(true);
    }
    // On a phone what is wrong with the connection has a line of its own over the bar, and every page starts under it.
    let trouble = (wide == Width::Compact).then(|| crate::connection::trouble(s, &k));
    let trouble = trouble.flatten().map(|t| t.pt(SP_2));
    if wide == Width::Compact {
        let line = trouble
            .as_ref()
            .and_then(|_| cx.layout_size(crate::connection::BAR));
        k.set_ext(Above(above + line.map_or(0.0, |[_, h]| h)));
    }
    // What a keyboard of glass covers: all there is stands over it.
    let typing = cx.keyboard_inset();
    // An installed page on an iPhone always lacks as much as its clock takes (62 of 874): that is no keyboard, and taken for one it hid the
    // places and left a strip at the foot.
    let typing = if wide == Width::Compact && typing < KEYBOARD_MIN {
        0.0
    } else {
        (typing - s.keyboard_air).max(0.0)
    };
    // What is over the line of an iPhone is not left floating. More than it is the buttons of an Android, which are touched.
    let under = match under {
        _ if typing > 0.0 => 0.0,
        line if line <= HOME_LINE => line.min(HOME_LINE_LOW),
        buttons => buttons,
    };
    let many = columns::shown(s, window);
    s.beside_fits.borrow_mut().clear();
    let active = s.model.tab_key().filter(|_| many.is_empty());
    if let Some(open) = active {
        let open = open.to_string();
        columns::pane_fits(s, &open, room);
    }
    let high = |key| cx.layout_size(key).map_or(0.0, |[_, h]| h);
    let float = conversation::Float {
        glass: s.glass.pick(cx.system_reduced_transparency()),
        high: high(conversation::OVER),
        under: high(moe_kit::composer::UNDER),
    };
    let floats = many.into_iter().map(|key| {
        let of = columns::key_of(&key);
        let high = |part| cx.layout_size_in(&of, part).map_or(0.0, |[_, h]| h);
        let float = conversation::Float {
            glass: float.glass,
            high: high(conversation::OVER),
            under: high(moe_kit::composer::UNDER),
        };
        (key, float)
    });
    let floats: Vec<_> = floats.collect();
    s.tabs
        .sees(s.model.columns.now, &s.model.columns.all, &floats);
    k.set_ext(Over(float.glass));
    tab::screen(s);
    s.tabs.last.replace(Some(tab::Last {
        kit: k.clone(),
        window,
        floats: floats.iter().cloned().collect(),
    }));
    cx.help_look(TooltipStyle::from_kit(&k, TooltipAppearance::default()).help_look());
    let mut layer = Vec::new();
    let page = s.settings.page;
    let set = s.model.board.as_deref().zip(s.board.settings);
    let set = set.filter(|_| page.is_none() && crate::board::page(s).is_none());
    let list = s.list && wide != Width::Expanded;
    let side =
        (!alone(s) && page.is_none() && set.is_none()).then(|| sidebar::sidebar(s, &k, &mut layer));
    let column = page
        .is_none()
        .then(|| sidebar::rail(s, &k, side.is_none()))
        .flatten();
    let stand = column.is_some() && sidebar::lights_stand(side.is_none());
    if stand {
        cx.set_titlebar(moe_kit::values::TITLEBAR_COLUMN);
    }
    if let Some(tell) = &s.lights {
        tell(stand);
    }
    // One that a finger takes away goes with it, and the one that was under it is there already.
    let by_hand = s.swipe.held || s.swipe.landed;
    let comes = |page| {
        if by_hand {
            page
        } else {
            motion::page(&k, page)
        }
    };
    // Columns are sheets of their own; any other page has the one of the window.
    let mut apart = false;
    let inside = if let Some(page) = page {
        let page = settings::settings(s, &k, &mut layer, page, cx.window_size().0);
        comes(page)
    } else if let Some((of, on)) = set {
        let page = sheets::project_settings(s, &k, &mut layer, of, on);
        comes(page)
    } else if !floats.is_empty() {
        apart = true;
        columns::columns(s, &k, &mut layer, floats, window)
    } else if s.asks {
        // Of several there is room for this one.
        comes(fresh::page(s, &k, &mut layer))
    } else if let Some(page) = card::page(s, &k, &mut layer, window) {
        if by_hand { page } else { motion::opens(page) }
    } else if let Some(page) = tab::shelf(s, &k, &mut layer, float, window) {
        comes(page)
    } else if let Some(of) = s.model.focused().filter(|_| s.inbox) {
        let page = inbox::page(s, &k, &mut layer, of);
        comes(page)
    } else if s.views.page {
        let page = views::page(s, &k, &mut layer);
        comes(page)
    } else if list && wide == Width::Compact {
        let page = projects::page(s, &k, &mut layer, s.within.as_deref());
        comes(page)
    } else if list {
        let page = sidebar::sidebar(s, &k, &mut layer);
        comes(page)
    } else if s.home {
        let page = home::page(s, &k, &mut layer);
        comes(page)
    } else if s.model.create.shown {
        create::screen(s, &k, &mut layer)
    } else if s.model.board.is_some() {
        let page = board::board(s, &k, &mut layer);
        comes(page)
    } else if s.model.conversation().is_none() {
        let page = home::page(s, &k, &mut layer);
        comes(page)
    } else {
        let page = conversation::conversation(s, &k, &mut layer, float, cx.window_size());
        columns::lone(s, &k, page)
    };
    // The settings have their own list beside their sheet.
    let sheet = if page.is_some() || set.is_some() {
        inside
    } else if apart {
        moe_kit::columns::spread(column.is_none() && side.is_none(), inside)
    } else {
        moe_kit::containers::sheet(&k, column.is_none() && side.is_none(), inside)
    };
    let held = s.swipe.held && wide == Width::Compact;
    let beneath = held.then(|| phone::beneath(s, &k).unwrap_or_else(el));
    // The system's glass is of the system's theme.
    let glass = float.glass != Glass::Solid
        && wide != Width::Compact
        && settings::dark(s, cx.system_dark()) == cx.system_dark();
    let base = moe_kit::containers::shell(&k, glass)
        .children(column)
        .children(side)
        .child(
            s.swipe
                .page
                .draw(&k, s.swipe.armed, sheet, beneath)
                .on_wheel(crate::swipe::wheel),
        )
        .children(group::column(s, &k, cx.window_size()));
    let base = if wide == Width::Compact {
        let places = (typing <= 0.0)
            .then(|| phone::places(s, &k, under))
            .flatten();
        let foot = if places.is_none() { under } else { 0.0 };
        col()
            .w_full()
            .h_full()
            .pb(foot)
            .fill(k.c.bg_base)
            .child(base.grow(1.0).min_h(0.0))
            .children(places)
            .children(trouble.map(|t| {
                let top = col().pin(Some(0.0), Some(0.0), Some(0.0), None);
                top.pt(above).fill(k.c.bg_base).child(t)
            }))
            .on_edge_drag(SwipeEdge::Left, EDGE, crate::swipe::edge)
    } else {
        base
    };
    peek(s, &k, &mut layer);
    card::over(s, &k, &mut layer, cx.window_size());
    sheets::over(s, &k, &mut layer, cx.window_size());
    github::github(s, &k, &mut layer, cx.window_size());
    dialogs(s, &k, &mut layer, cx.window_size());
    row_menu(s, &k, &mut layer);
    place_menu(s, &k, &mut layer);
    columns::over(s, &k, &mut layer, cx.window_size());
    talk::whole(s, &k, &mut layer, cx.window_size());
    composer::map(s, &k, &mut layer, cx.window_size());
    talk::over(s, &k, &mut layer, cx.window_size(), moves.reduced);
    panel::design::over(s, &k, &mut layer, cx.window_size());
    panel::manager::doubt(s, &k, &mut layer, cx.window_size());
    views::sharing(s, &k, &mut layer, cx.window_size());
    session::questions(s, &k, &mut layer, cx.window_size());
    project::over(s, &k, &mut layer, cx.window_size());
    twins::over(s, &k, &mut layer, cx.window_size());
    moving::over(s, &k, &mut layer, cx.window_size());
    contract::over(s, &k, &mut layer, cx.window_size());
    code::over(s, &k, &mut layer, cx.window_size());
    panel::over(s, &k, &mut layer, cx.window_size());
    settings::sheet(s, &k, &mut layer, cx.window_size());
    settings::question(s, &k, &mut layer, cx.window_size());
    group::over_narrow(s, &k, &mut layer, cx.window_size());
    team::over(s, &k, &mut layer, cx.window_size());
    group::ask(s, &k, &mut layer, cx.window_size());
    group::old_chats(s, &k, &mut layer, cx.window_size());
    told(s, &k, &mut layer);
    crate::agent_browser::offstage(s, &mut layer);
    let all = root(base, layer);
    let all = if typing > 0.0 {
        let ground = if wide == Width::Compact {
            k.c.bg_base
        } else {
            k.c.bg_deep
        };
        let over = col().w_full().h_full().pb(typing).fill(ground);
        over.child(all.grow(1.0).min_h(0.0))
    } else {
        all
    };
    // What is pasted over no text field comes to the root.
    if s.term.focused {
        all.on_paste(term::paste)
    } else {
        all
    }
}

/// The state of a session, in words.
pub(crate) fn state_of(s: &State, info: &SessionInfo) -> String {
    state_in(s, &s.model, info)
}

/// The same of a conversation of this machine.
pub(crate) fn state_in(s: &State, m: &Model, info: &SessionInfo) -> String {
    match m.going(&info.session_id) {
        Some(going) => going_name(s, going),
        None => mark_name(s, m.mark_of(info)),
    }
}

/// What a move to another computer does to a conversation, in a word.
pub(crate) fn going_name(s: &State, going: &Going) -> String {
    match going {
        Going::Goes => s.i18n.t("move-mark-goes"),
        Going::Stuck => s.i18n.t("move-mark-stuck"),
        Going::Came => s.i18n.t("move-mark-came"),
        Going::Went(name) => {
            let name = name.as_str().into();
            s.i18n.ta("move-mark-went", &[("name", name)])
        }
    }
}

fn mark_name(s: &State, mark: Mark) -> String {
    s.i18n.t(match mark {
        Mark::Waiting => "ui-mark-waiting",
        Mark::Working => "ui-mark-working",
        Mark::Finished => "ui-mark-finished",
        Mark::Quiet => "ui-mark-quiet",
    })
}

/// The summary of the session the pointer rests on, or of the open one when it was asked for.
fn peek(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let Some((id, anchor)) = &s.peek else { return };
    let Some(info) = s.model.session(id) else {
        return;
    };
    let i = &s.i18n;
    let projects = s.model.grouped();
    let mut about = vec![
        state_of(s, info),
        project_name(&project_of(info, projects), projects),
    ];
    let card = card_of(info, s.model.cards.shown());
    about.extend(card.map(|c| c.code.clone()));
    let mut lines = vec![about.join(" · ")];
    let step = info.plan.iter().find(|p| p.status == PlanStatus::Running);
    let step = step.map(|p| i.ta("ui-peek-step", &[("step", p.content.as_str().into())]));
    lines.extend(step);
    lines.extend(info.last_message.clone().filter(|m| !m.trim().is_empty()));
    let files = s.model.digests.get(id).and_then(|d| d.shown());
    let files = files.map_or(0, |d| d.review_files.len());
    if files > 0 {
        lines.push(i.ta("ui-peek-files", &[("n", files.into())]));
    }
    summary(
        k,
        layer,
        anchor,
        info.title.clone(),
        lines,
        |s: &mut State| {
            s.peek = None;
        },
    );
}

/// The words of a notice: what was done or not, and why not.
pub(crate) fn said(s: &State, n: &crate::writes::Notice) -> (String, Option<String>) {
    let i = &s.i18n;
    let (end, detail) = match &n.end {
        End::Served { view, title } => {
            let blocked = crate::views::blocked(s, *view);
            let what = i.ta(n.what, &[("name", title.as_str().into())]);
            return (what, blocked.then(|| i.t("view-served-needs")));
        }
        End::Downloaded { name, done } => {
            let end = if *done { "done" } else { "failed" };
            return (i.t(&format!("{}-{end}", n.what)), Some(name.clone()));
        }
        End::Fell(at) => {
            let title = i.ta("app-fell", &[("at", at.as_str().into())]);
            return (title, Some(i.t("app-fell-kept")));
        }
        End::Done { .. } => (
            "done",
            n.count.map(|(done, of)| {
                i.ta(
                    "write-process-count",
                    &[("done", done.into()), ("of", of.into())],
                )
            }),
        ),
        End::Refused(e) if n.what == "write-watch" && e.reason == Some(Reason::TooMany) => {
            ("failed", Some(i.t("why-watch-many")))
        }
        End::Refused(e)
            if n.what.starts_with("write-bot") && e.reason == Some(Reason::BotNotFound) =>
        {
            ("failed", Some(i.t("why-bot-gone")))
        }
        End::Refused(e) => ("failed", Some(refusal(s, e.reason, &e.message))),
        End::NotSent => ("failed", Some(i.t("write-not-sent"))),
        End::Unknown => ("failed", Some(i.t("write-unknown"))),
    };
    (i.t(&format!("{}-{end}", n.what)), detail)
}

/// What became of the commands that were sent: in the corner, over everything.
fn told(s: &State, k: &Kit, layer: &mut Vec<El>) {
    let mut all: Vec<Toast> = Vec::new();
    for (n, m) in s.machines() {
        all.extend(told_by(s, k, n, m));
    }
    // Who owns this window tells of its own computer only.
    for n in s.first().in_the_corner() {
        let body = project::of_host(s, k, n, "said", None);
        all.push(Toast::custom(
            format!("said-toast-{}-{}", n.owner, n.id),
            body,
        ));
    }
    notices(k, layer, all);
}

/// What became of the commands that were sent to this machine.
fn told_by(s: &State, k: &Kit, of: usize, m: &Model) -> Vec<Toast> {
    let i = &s.i18n;
    let slow = m.pending.iter().filter(|p| p.patience == Patience::Slow);
    let mut all: Vec<Toast> = slow
        .map(|p| {
            let doing = i.t(&format!("{}-doing", p.what));
            let said = Notice {
                title: i.t("write-slow"),
                detail: Some(doing),
                tone: Tone::Accent,
            };
            let key = key_in(s, of, &format!("slow-{}", p.id));
            Toast::custom(key, notice_body(k, said, None))
        })
        .collect();
    for n in &m.notices {
        let id = n.id;
        let (title, detail) = said(s, n);
        let tone = match &n.end {
            End::Done { .. } | End::Downloaded { done: true, .. } => Tone::Success,
            End::Refused(_) | End::Downloaded { done: false, .. } => Tone::Danger,
            End::NotSent | End::Unknown | End::Fell(_) => Tone::Warning,
            End::Served { .. } => Tone::Accent,
        };
        let back = matches!(n.end, End::Done { undo: Some(_) });
        let undo = back.then(|| {
            let key = key_in(s, of, &format!("undo-{id}"));
            notice_action(k, &key, i.t("write-undo"), tone).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.send_to(tx.clock(), of, Event::Undo(id));
                },
            )
        });
        let served = match &n.end {
            End::Served { view, .. } => Some(*view),
            _ => None,
        };
        let opens = served.map(|view| {
            // The way to get what is missing is there, and nothing is got before the press.
            let gets = crate::views::blocked(s, view) && crate::views::may_get(s);
            let name = if gets {
                "set-browser-engine-download"
            } else {
                "port-open"
            };
            notice_action(k, &format!("open-view-{id}"), i.t(name), tone).on_press(
                move |s: &mut State, tx: &mut Tx| {
                    s.send(tx.clock(), Event::Dismiss(id));
                    if gets {
                        crate::views::get_engine(s);
                    }
                    crate::views::show(s, tx.clock(), crate::tree::ViewId::Live(view));
                },
            )
        });
        let key = key_in(s, of, &format!("dismiss-{id}"));
        let close = notice_close(k, &key, i.t("act-close")).on_press(move |s: &mut State| {
            s.send_to(0.0, of, Event::Dismiss(id));
        });
        let said = Notice {
            title,
            detail,
            tone,
        };
        let body = notice_body(k, said, undo.into_iter().chain(opens).chain([close]));
        let toast = Toast::custom(key_in(s, of, &format!("notice-{id}")), body)
            .on_hover_change(move |s: &mut State, over, tx: &mut Tx| {
                s.send_to(tx.clock(), of, Event::Hold(over));
            })
            .on_focus_within_change(move |s: &mut State, there, tx: &mut Tx| {
                s.send_to(tx.clock(), of, Event::Hold(there));
            });
        all.push(toast);
    }
    all
}

/// Why the Host refused, in our words where the reason is one a person can do something about; otherwise as it came.
fn refusal(s: &State, reason: Option<Reason>, said: &str) -> String {
    match reason {
        Some(Reason::SessionNotFound) => s.i18n.t("why-session-gone"),
        Some(Reason::ProjectNotFound) => s.i18n.t("why-project-gone"),
        Some(Reason::GroupNotFound) => s.i18n.t("why-group-gone"),
        Some(Reason::EmptyName) => s.i18n.t("why-empty-name"),
        Some(Reason::FolderMissing) => s.i18n.t("why-folder-gone"),
        Some(Reason::AppMissing) => s.i18n.t("why-no-app"),
        Some(Reason::NotAChat) => s.i18n.t("why-not-a-chat"),
        Some(Reason::OrchestratorExists) => s.i18n.t("why-orchestrator"),
        Some(Reason::WorkerWorktree) => s.i18n.t("why-worktree"),
        Some(Reason::BranchNotFound) => s.i18n.t("why-branch-gone"),
        Some(Reason::NoticeGone) => s.i18n.t("why-notice-gone"),
        Some(Reason::NameTaken) => s.i18n.t("why-name-taken"),
        Some(Reason::FolderExists) => s.i18n.t("why-folder-exists"),
        Some(Reason::BotNotFound) => s.i18n.t("why-no-bot"),
        Some(Reason::CodeInvalid) => s.i18n.t("why-code-invalid"),
        Some(Reason::CodeTaken) => s.i18n.t("why-code-taken"),
        Some(Reason::IconMissing) => s.i18n.t("why-icon-gone"),
        Some(Reason::NeedsWindow) => s.i18n.t("why-needs-window"),
        Some(Reason::RepositoryInvalid) => s.i18n.t("why-repository"),
        Some(Reason::PersonInvalid) => s.i18n.t("why-person"),
        Some(Reason::PrivateListMissing) => s.i18n.t("why-private-list"),
        Some(Reason::QueuedGone) => s.i18n.t("why-queued-gone"),
        Some(Reason::AgentRefused) => s.i18n.t("why-agent-refused"),
        Some(Reason::SuggestionGone) => s.i18n.t("why-suggestion-gone"),
        Some(Reason::PlanGone) => s.i18n.t("why-plan-gone"),
        Some(Reason::EmptyRule) => s.i18n.t("mem-usage"),
        Some(Reason::RuleExists) => s.i18n.t("mem-exists"),
        Some(Reason::CardWithPerson) => s.i18n.t("why-card-with-person"),
        Some(Reason::CardDraft) => s.i18n.t("why-card-draft"),
        Some(Reason::CardHasParts) => s.i18n.t("why-card-has-parts"),
        Some(Reason::MessageNotFound) => s.i18n.t("why-message-gone"),
        Some(Reason::DesignChanged) => s.i18n.t("why-design-changed"),
        Some(Reason::AppNewer) => s.i18n.t("why-design-app-newer"),
        Some(Reason::EditorMissing) => s.i18n.t("why-design-editor"),
        Some(Reason::NotThroughAnother) => s.i18n.t("why-design-through"),
        Some(Reason::TurnRunning) => s.i18n.t("why-turn-running"),
        // Who has them is only in what the Host says.
        Some(Reason::FilesTaken) => {
            format!("{} {said}", s.i18n.t("why-files-taken"))
        }
        Some(Reason::WorkInBackground) => s.i18n.t("why-in-background"),
        Some(Reason::CheckpointMissing) => s.i18n.t("why-no-checkpoint"),
        // Which file and why is only in what the Host says.
        Some(Reason::FilesNotRestored) => {
            format!("{}. {said}", s.i18n.t("rewind-files-failed"))
        }
        Some(Reason::ArtifactNotFound) => s.i18n.t("why-artifact-gone"),
        Some(Reason::ArtifactNotOpenable) => s.i18n.t("why-artifact-kind"),
        Some(Reason::TaskNotFound) => s.i18n.t("why-task-gone"),
        Some(Reason::TaskNotCancellable) => s.i18n.t("why-task-over"),
        Some(Reason::WatcherNotFound) => s.i18n.t("why-watch-gone"),
        Some(Reason::CardNotFound) => s.i18n.t("why-card-gone"),
        Some(Reason::CardWrongLane) => s.i18n.t("why-card-lane"),
        Some(Reason::CardInBundle) => s.i18n.t("why-card-bundled"),
        Some(Reason::DependencyInvalid) => s.i18n.t("why-card-deps"),
        Some(Reason::ReportPending) => s.i18n.t("why-report-pending"),
        Some(Reason::OrchestratorOnly) => s.i18n.t("why-orchestrator-only"),
        Some(Reason::EngineUnknown) => s.i18n.t("why-engine-unknown"),
        Some(Reason::NothingToChange) => s.i18n.t("why-nothing-changed"),
        Some(Reason::NoDesign) => s.i18n.t("why-no-design"),
        Some(Reason::BundleRefused) => s.i18n.t("why-bundle"),
        Some(Reason::DesignUnavailable) => s.i18n.t("why-design-closed"),
        Some(Reason::CardBlocked) => s.i18n.t("why-card-blocked"),
        Some(Reason::CardHasWorker) => s.i18n.t("why-card-has-worker"),
        Some(Reason::CardNoWorker) => s.i18n.t("why-card-no-worker"),
        Some(Reason::LimitReached) => s.i18n.t("why-no-room"),
        Some(Reason::DiskLow) => s.i18n.t("why-disk-low"),
        Some(Reason::NoBaseBranch) => s.i18n.t("why-no-base"),
        Some(Reason::QueueOff) => s.i18n.t("why-queue-off"),
        Some(Reason::ModelNeedsEngine) => s.i18n.t("why-model-engine"),
        Some(Reason::IntegrateBusy) => s.i18n.t("why-integrating"),
        Some(Reason::NoBranch) => s.i18n.t("why-no-branch"),
        Some(Reason::NeedsRead) => s.i18n.t("why-needs-read"),
        Some(Reason::ReviewMissing) => s.i18n.t("why-review-missing"),
        Some(Reason::CommentsOpen) => s.i18n.t("why-comments-open"),
        Some(Reason::TestsMissing) => s.i18n.t("why-tests-missing"),
        Some(Reason::MergeConflict) => s.i18n.t("why-merge-conflict"),
        Some(Reason::CheckoutNotReady) => s.i18n.t("why-checkout"),
        Some(Reason::TabNotFound) => s.i18n.t("why-tab-gone"),
        Some(Reason::TabEnded) => s.i18n.t("why-tab-ended"),
        Some(Reason::TaskUnknown) => s.i18n.t("why-task-unknown"),
        Some(Reason::TaskNeedsApproval) => s.i18n.t("why-task-approval"),
        Some(Reason::TasksOff) => s.i18n.t("why-tasks-off"),
        Some(Reason::NotARepository) => s.i18n.t("why-no-repository"),
        Some(Reason::NothingStaged) => s.i18n.t("changes-stage-needed"),
        Some(Reason::EmptyMessage) => s.i18n.t("why-empty-message"),
        Some(Reason::ConfirmBase) => s.i18n.t("why-confirm-base"),
        Some(Reason::FileUnchanged) => s.i18n.t("why-file-unchanged"),
        Some(Reason::NotPushed) => s.i18n.t("why-not-pushed"),
        Some(Reason::SiteUnknown) => s.i18n.t("why-site-unknown"),
        Some(Reason::BlastOff) => s.i18n.t("br-off"),
        // What git or the file says is only in the words of the Host.
        Some(Reason::GitRefused) => format!("{}: {said}", s.i18n.t("why-git")),
        Some(Reason::TasksInvalid) => format!("{}: {said}", s.i18n.t("why-tasks-file")),
        Some(Reason::ProcessGone) => s.i18n.t("why-process-gone"),
        Some(Reason::ProcessNotOurs) => s.i18n.t("why-process-not-ours"),
        Some(Reason::WorktreeMissing) => s.i18n.t("why-worktree-gone"),
        Some(Reason::CardNotDone) => s.i18n.t("why-card-not-done"),
        Some(Reason::WorktreeDirty) => s.i18n.t("why-worktree-dirty"),
        Some(Reason::DocumentNotFound) => s.i18n.t("why-document-gone"),
        Some(Reason::PluginStopped) => s.i18n.t("why-plugin-stopped"),
        Some(Reason::PluginActionGone) => s.i18n.t("why-plugin-action-gone"),
        Some(Reason::ViewNotFound) => s.i18n.t("why-view-gone"),
        Some(Reason::AgentStopped) => s.i18n.t("why-agent-stopped"),
        Some(Reason::SideChatBusy) => s.i18n.t("why-side-busy"),
        // The version of the file, or the rule, that this window had.
        Some(Reason::FileChanged) => s.i18n.t("why-file-changed"),
        Some(Reason::FileTooLarge) => s.i18n.t("why-file-large"),
        Some(Reason::FileNotListed) => s.i18n.t("why-file-gone"),
        Some(Reason::SymbolGone) => s.i18n.t("why-symbol-gone"),
        Some(Reason::FileUnreadable) => s.i18n.t("why-file-unreadable"),
        Some(Reason::PermissionNotFound) => s.i18n.t("why-permission-gone"),
        Some(Reason::ValueInvalid) => s.i18n.t("why-value"),
        Some(Reason::LimitInvalid) => s.i18n.t("why-number"),
        Some(Reason::OneAccountOnly) => s.i18n.t("why-one-account"),
        Some(Reason::AccountNotFound) => s.i18n.t("why-account-gone"),
        Some(Reason::NameInvalid) => s.i18n.t("why-name"),
        Some(Reason::TooMany) => s.i18n.t("why-too-many"),
        Some(Reason::PluginNotFound) => s.i18n.t("why-plugin-gone"),
        Some(Reason::RemoteUnavailable) => s.i18n.t("why-remote"),
        Some(Reason::NoDevicePaired) => s.i18n.t("set-remote-no-device"),
        Some(Reason::NotConfirmed) => s.i18n.t("set-remote-cancelled"),
        Some(Reason::AddressInvalid) => s.i18n.t("why-address"),
        Some(Reason::ConnectionNotFound) => s.i18n.t("why-connection-gone"),
        Some(Reason::TokenRefused) => s.i18n.t("set-connect-refused-token"),
        Some(Reason::MachineNotFound) => s.i18n.t("why-machine-gone"),
        Some(Reason::Unreachable) => s.i18n.t("why-unreachable"),
        Some(Reason::LoginRefused) => s.i18n.t("set-machines-fail-login"),
        Some(Reason::HostKeyNew) => s.i18n.t("set-machines-fail-new"),
        Some(Reason::HostKeyChanged) => s.i18n.t("set-machines-fail-changed"),
        Some(Reason::ShellMissing) => s.i18n.t("set-machines-fail-shell"),
        Some(Reason::PullRequestInvalid) => s.i18n.t("why-pull-request"),
        Some(Reason::TriggerUnknown) => s.i18n.t("why-watch-trigger"),
        Some(Reason::RoleUnknown) => s.i18n.t("why-role"),
        Some(Reason::DecisionNotFound) => s.i18n.t("why-decision-gone"),
        Some(Reason::AlreadyOverturned) => s.i18n.t("why-decision-overturned"),
        Some(Reason::AdrNotFound) => s.i18n.t("why-adr-gone"),
        Some(Reason::MoveOff) => s.i18n.t("why-move-off"),
        Some(Reason::MoveBusy) => s.i18n.t("why-move-busy"),
        Some(Reason::MoveLed) => s.i18n.t("why-move-led"),
        Some(Reason::MoveAlready) => s.i18n.t("why-move-already"),
        Some(Reason::MoveStays) => s.i18n.t("why-move-stays"),
        Some(Reason::MoveWaits) => s.i18n.t("why-move-waits"),
        Some(Reason::MoveOtherAccount) => s.i18n.t("why-move-other-account"),
        Some(Reason::MoveUnknownAccount) => s.i18n.t("why-move-unknown-account"),
        Some(Reason::MoveFolder) => s.i18n.t("why-move-folder"),
        Some(Reason::MoveOtherRepository) => s.i18n.t("why-move-other-project"),
        Some(Reason::MoveNotForHere) => s.i18n.t("why-move-not-for-here"),
        Some(Reason::MovePackageBad) => s.i18n.t("why-move-damaged"),
        Some(Reason::MoveNoRoom) => s.i18n.t("why-move-no-room"),
        Some(Reason::MoveEngineFile) => s.i18n.t("why-move-engine-file"),
        Some(Reason::MoveProof) => s.i18n.t("why-move-proof"),
        Some(Reason::MoveWrongState) => s.i18n.t("why-move-step"),
        // Which line is wrong is only in what the Host says.
        Some(Reason::RulesInvalid) => format!("{} {said}", s.i18n.t("why-rules")),
        _ => said.to_string(),
    }
}

fn again(s: &State, k: &Kit, key: &'static str, read: Read) -> El {
    button(
        k,
        key,
        Button::new(s.i18n.t("u-retry")).on_press(move |s: &mut State, tx: &mut Tx| {
            s.send(tx.clock(), Event::Again(read.clone()));
        }),
    )
}

/// Before the first answer of all, on a page that has only its frame. When it did not come the list says so.
fn first_wait(s: &State, k: &Kit) -> Option<El> {
    let of = &s.model.projects.load;
    let waits = of.shown().is_none() && of.error().is_none();
    let wait = || moe_kit::feedback::loading(k).busy(true);
    waits.then(|| wait().key("first-loading"))
}

/// It takes long: what is waited for, and the way to ask again, under the shape that was there alone.
pub(super) fn waiting(s: &State, k: &Kit, key: &'static str, words: &str, read: Read) -> El {
    let said = text(s.i18n.t(words)).font(k.ty.ui).color(k.c.text_muted);
    let said = said.wrap().align(rune::Align::Center);
    let retry = again(s, k, retry_key(&read), read);
    moe_kit::feedback::loading_with(k, vec![said, retry]).key(key)
}

/// The same in a line, over what is shown already.
pub(super) fn waiting_over(s: &State, k: &Kit, key: &'static str, words: &str, read: Read) -> El {
    let name = s.i18n.t(words);
    let turns = moe_kit::feedback::loader(k, &name);
    let said = text(name).font(k.ty.ui).color(k.c.text_muted).wrap();
    let said = said.grow(1.0).shrink().min_w(0.0);
    let line = row().w_full().gap(SP_2).items_center();
    col()
        .key(key)
        .w_full()
        .padding(SP_4)
        .gap(SP_2)
        .child(line.child(turns).child(said))
        .child(row().child(again(s, k, retry_key(&read), read)))
}

pub(super) fn failure(
    s: &State,
    k: &Kit,
    key: &'static str,
    words: &str,
    error: &LoadError,
    read: Read,
) -> El {
    failed(
        k,
        key,
        s.i18n.t(words),
        crate::connection::why(s, error),
        again(s, k, retry_key(&read), read),
    )
}

fn retry_key(read: &Read) -> &'static str {
    match read {
        Read::Sessions => "sessions-retry",
        Read::Projects => "projects-retry",
        Read::Conversation(_) => "conversation-retry",
        Read::Older(..) => "older-retry",
        Read::Cards => "cards-retry",
        Read::Card(_) => "card-retry",
        Read::CardLog(_) => "card-log-retry",
        Read::CardTalk(_) => "card-talk-retry",
        Read::CardReviews(_) => "issue-reviews-retry",
        Read::CardChanges(_) => "issue-changes-retry",
        Read::CardDiff(..) => "issue-diff-retry",
        Read::TestLog(..) => "issue-log-retry",
        Read::Details(..)
        | Read::Digest(_)
        | Read::Search(_)
        | Read::Branches(_)
        | Read::Places(_)
        | Read::Notices
        | Read::Progress
        | Read::Peers
        | Read::Picture(_)
        | Read::Logo(_)
        | Read::Found(..)
        | Read::File(_)
        | Read::Queue(_)
        | Read::Names(..)
        | Read::Board(_)
        | Read::Watchers(_)
        | Read::Council(_)
        | Read::Files(..)
        | Read::Trees(_)
        | Read::Source(..)
        | Read::Symbols(..)
        | Read::CodeMap(..)
        | Read::Symbol(..)
        | Read::Rules(_)
        | Read::Diary(_)
        | Read::Machines
        | Read::Engines
        | Read::Frames(_)
        | Read::SavedViews(_)
        | Read::SavedView(..)
        | Read::Map(_) => "read-retry",
        Read::Tasks(_) => "tasks-retry",
        Read::Output(..) => "output-retry",
        Read::Panel(of) => match of {
            Ask::Tabs(_) => "tabs-retry",
            Ask::Screen(..) => "screen-retry",
            Ask::Changes(_) => "changes-retry",
            Ask::Diff(..) => "diff-retry",
            Ask::Blast(_) => "blast-retry",
            Ask::Tasks(_) => "project-tasks-retry",
            Ask::Digest(_) => "digest-retry",
        },
        Read::Beside(_) => "beside-retry",
        Read::Group(_) => "group-retry",
        Read::Bots => "bot-retry",
        Read::Plan(..) => "idea-retry",
        Read::Setup(_) => "setup-retry",
        Read::Github(_) => "github-retry",
        Read::DryRun(_) => "dry-run-retry",
        Read::Settings(ask) => ask.retry(),
    }
}
