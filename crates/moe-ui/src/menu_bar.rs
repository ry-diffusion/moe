//! The menu bar of the Mac (card MOE-1562). Each item is an action of [`ACTIONS`](crate::actions::ACTIONS): its name, its shortcut, whether it can
//! be done now and whether it is the one in use are read from there, and a pick does what the same action does anywhere else.

use std::cell::OnceCell;
use std::rc::Rc;

use rune::{App, KeyPlatform, MenuItem, Shortcut};

use crate::actions::{Action, find};
use crate::app::{State, app};

enum Entry {
    Act(&'static str),
    Line,
    /// A menu inside the menu: the message with its name, and its actions.
    Inside(&'static str, &'static [&'static str]),
}

use Entry::{Act, Inside, Line};

/// The menu with the name of the app.
const OF_APP: &str = "";

/// The system's menu these join, and the item of the system they come after.
const OF_EDIT: (&str, &str) = ("Edit", "selectAll:");

/// Each menu by the name Rune knows it by, which orders the bar and is never shown: [`name_of`] is.
const MENUS: &[(&str, &[Entry])] = &[
    (
        OF_APP,
        &[
            Line,
            Act("settings"),
            Act("devices"),
            Line,
            Act("account-page"),
            Act("account-join"),
            Act("account-leave"),
        ],
    ),
    (
        "File",
        &[
            Act("session-new"),
            Act("hub-open"),
            Act("session-open"),
            Line,
            Act("project-new"),
            Act("create-app"),
            Act("project-add"),
            Act("group-new"),
            Line,
            Act("attach"),
            Act("code-save"),
        ],
    ),
    (OF_EDIT.0, &[Line, Act("conversation-find")]),
    (
        "View",
        &[
            Act("search"),
            Act("sidebar"),
            Line,
            Act("nav-back"),
            Act("nav-forward"),
            Line,
            Inside(
                "bar-columns",
                &[
                    "tab-new",
                    "tab-back",
                    "column-left",
                    "column-right",
                    "column-move-left",
                    "column-move-right",
                    "column-even",
                    "column-hidden",
                    "column-only",
                    "column-close",
                ],
            ),
            Line,
            Inside(
                "bar-filter",
                &[
                    "filter-all",
                    "filter-waiting",
                    "filter-running",
                    "filter-idle",
                    "filter-archived",
                ],
            ),
            Inside(
                "bar-detail",
                &[
                    "detail-normal",
                    "detail-thinking",
                    "detail-verbose",
                    "detail-scripts",
                ],
            ),
            Line,
            Act("sessions-reload"),
            Act("notices"),
        ],
    ),
    (
        "Conversation",
        &[
            Act("conversation-latest"),
            Act("conversation-summary"),
            Act("conversation-plan"),
            Act("conversation-reload"),
            Line,
            Act("session-rename"),
            Act("session-fork"),
            Act("session-copy"),
            Line,
            Act("folder-open"),
            Inside(
                "bar-folder",
                &[
                    "folder-files",
                    "folder-terminal",
                    "folder-zed",
                    "folder-code",
                    "folder-cursor",
                ],
            ),
            Line,
            Act("session-stop"),
            Act("session-archive"),
            Act("session-unarchive"),
            Act("session-delete"),
        ],
    ),
    (
        "Project",
        &[
            Act("overview"),
            Act("board-open"),
            Act("project-orchestrator"),
            Act("project-branch"),
            Line,
            Act("project-edit"),
        ],
    ),
    (
        "Panels",
        &[
            Act("panel-terminal"),
            Act("panel-changes"),
            Act("panel-tasks"),
            Act("panel-activity"),
            Act("panel-side"),
            Act("panel-artifact"),
            Act("panel-design"),
            Act("panel-plugin"),
            Act("panel-manager"),
            Line,
            Act("panel-hide"),
            Line,
            Act("panel-terminal-beside"),
            Act("panel-changes-beside"),
            Act("panel-tasks-beside"),
        ],
    ),
    ("Help", &[Act("help"), Act("welcome")]),
];

/// The message with the name of a menu of the bar.
pub(crate) fn name_of(menu: &str) -> Option<&'static str> {
    Some(match menu {
        "File" => "bar-file",
        "Edit" => "bar-edit",
        "View" => "bar-view",
        "Conversation" => "act-group-conversation",
        "Project" => "bar-project",
        "Panels" => "act-group-panel",
        "Window" => "bar-window",
        "Help" => "bar-help",
        _ => return None,
    })
}

fn actions() -> impl Iterator<Item = &'static Action> {
    let all = MENUS.iter().flat_map(|(_, entries)| entries.iter());
    all.flat_map(|e| match e {
        Act(id) => std::slice::from_ref(id),
        Inside(_, ids) => ids,
        Line => &[],
    })
    .filter_map(|id| find(id))
}

fn item(s: &State, a: &'static Action) -> MenuItem<State> {
    let pick = |s: &mut State, tx: &mut rune::Tx| {
        // The bar is there with the window closed too, and what was picked is to be seen.
        if let Some(front) = &s.bar.front {
            front();
        }
        a.press(s, tx);
    };
    let item = MenuItem::with_action(a.name(&s.i18n), pick)
        .id(a.id)
        .enabled(a.blocked(s).is_none());
    let item = match a.on {
        Some(on) => item.checked(on(s)),
        None => item,
    };
    match Shortcut::parse_on(a.keys, KeyPlatform::Mac) {
        // The window has the key first, as before there was a menu: a field or the terminal may want it.
        Ok(keys) => item.key_equivalent(keys).keys_first(),
        Err(_) => item,
    }
}

/// The items of the bar, as the window is now. The system's own ones (Hide, Copy, Minimize, Quit) are beside them.
pub fn items(s: &State) -> Vec<MenuItem<State>> {
    let of = |menu: &'static str, e: &Entry| {
        let item = match e {
            Act(id) => item(s, find(id)?),
            Line => MenuItem::separator(),
            Inside(name, ids) => {
                let ids = ids.iter().filter_map(|id| find(id));
                let all: Vec<_> = ids.map(|a| item(s, a)).collect();
                let any = all.iter().any(MenuItem::is_enabled);
                MenuItem::submenu(s.i18n.t(name), all)
                    .id(*name)
                    .enabled(any)
            }
        };
        Some(match menu {
            OF_APP => item,
            _ if menu == OF_EDIT.0 => item.menu(menu).after(OF_EDIT.1),
            _ => item.menu(menu),
        })
    };
    let menus = MENUS.iter();
    menus
        .flat_map(|(menu, entries)| entries.iter().filter_map(move |e| of(menu, e)))
        .collect()
}

/// What the bar shows that can change: the language, and of each action whether it can be done and whether it is in use.
#[derive(PartialEq)]
struct Shown(moe_i18n::Lang, Vec<(bool, bool)>);

/// The bar of the system, when there is one.
#[derive(Default)]
pub struct Bar {
    /// Puts these in the place of the last ones.
    pub tell: Option<Box<dyn Fn(Vec<MenuItem<State>>)>>,
    /// Brings the window to the front, even if it was closed.
    pub front: Option<Box<dyn Fn()>>,
    shown: Option<Shown>,
}

/// Tells the bar only when it changes: the system makes all of it again each time.
pub(crate) fn follow(s: &mut State) {
    if s.bar.tell.is_none() {
        return;
    }
    let now = actions().map(|a| (a.blocked(s).is_none(), a.on.is_some_and(|on| on(s))));
    let now = Shown(s.i18n.lang, now.collect());
    if s.bar.shown.as_ref() == Some(&now) {
        return;
    }
    let items = items(s);
    s.bar.shown = Some(now);
    if let Some(tell) = &s.bar.tell {
        tell(items);
    }
}

/// [`app`], for the window of a person: on a Mac with the menu bar of its own.
pub fn app_with_bar(mut state: State) -> App<State> {
    if !cfg!(target_os = "macos") {
        return app(state);
    }
    let handle = Rc::new(OnceCell::<rune::AppHandle<State>>::new());
    let to = handle.clone();
    state.bar.tell = Some(Box::new(move |items| {
        if let Some(Err(error)) = to.get().map(|app| app.set_menu(items)) {
            tracing::warn!(%error, "the menu bar stays as it was");
        }
    }));
    let to = handle.clone();
    state.bar.front = Some(Box::new(move || {
        if let Some(app) = to.get() {
            app.open();
        }
    }));
    let app = app(state);
    // Nobody set it before: it was made above.
    let _ = handle.set(app.handle());
    app
}
