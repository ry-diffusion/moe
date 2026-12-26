//! What the owner asks of the system it is on: the menu bar item, the notifications, the number on the app's icon (ADR 0177). The words and
//! when to say them are [`moe_app::desk`]'s.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use moe_app::desk::{Desk, Face, Place, Question};
use moe_daemon::owner::Answer;
use moe_app::notify::Note;
use moe_app::tray::{Entry, Model};
use moe_core::notice::Notification;
use moe_kit::values::TRAY_ICON;
use moe_rune::app::State;
use moe_rune::watch;
use rune::message_dialog::MessageButton;
use rune::{AppHandle, MessageDialog, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec};

/// The app, as the system knows it: the same one as before.
const APP_ID: &str = "br.com.zesmoi.moe";

/// What the person has in front of them, as the window told last.
#[derive(Default)]
pub struct Looks {
    pub focused: AtomicBool,
    /// The key of the session on the screen.
    session: Mutex<Option<String>>,
}

impl Looks {
    pub fn at(&self, place: Option<&watch::Place>) {
        let key = match place {
            Some(watch::Place::Session(key)) => Some(key.clone()),
            _ => None,
        };
        *self.session.lock().unwrap_or_else(PoisonError::into_inner) = key;
    }

    fn session(&self) -> Option<String> {
        self.session
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The window, and the system around it.
pub struct Window {
    pub app: AppHandle<State>,
    pub looks: Arc<Looks>,
    pub desk: Arc<Desk>,
}

thread_local! {
    /// Lives on the interface's thread, where macOS wants it.
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

/// The menu as the system takes it. The clickable items are numbered in order, as [`Desk::picked`] counts them.
pub fn menu(m: &Model) -> Vec<TrayItem> {
    let mut at = 0;
    let item = |e: &Entry| match e {
        Entry::Separator => TrayItem::Separator,
        Entry::Header(label) => TrayItem::Action {
            id: String::new(),
            label: label.clone(),
            enabled: false,
        },
        Entry::Item(label, _) => {
            at += 1;
            TrayItem::Action {
                id: (at - 1).to_string(),
                label: label.clone(),
                enabled: true,
            }
        }
    };
    m.entries.iter().map(item).collect()
}

/// A notification as the system takes it. Its id is what it is about, so a newer one takes the place of the last one about the same.
pub fn notification(n: &Note) -> rune_notify::Notification {
    rune_notify::Notification::new(n.target.id(), &n.title)
        .body(&n.body)
        .sound(true)
}

fn new_tray(desk: Arc<Desk>, m: &Model) -> Result<Tray, rune::TrayError> {
    let icon = TrayIcon::from_png(include_bytes!("../../../assets/moe-tray.png"))?
        .template(true)
        .point_size(TRAY_ICON, TRAY_ICON);
    let spec = TraySpec::new(APP_ID, "Moe", icon)
        .menu(menu(m))
        .menu_on_primary_click(true);
    Tray::new(spec, move |event| {
        if let TrayEvent::Menu(id) = event
            && let Ok(at) = id.parse()
        {
            desk.picked(at);
        }
    })
}

/// Before the interface runs: a click may be what opened the app.
pub fn prepare(desk: Arc<Desk>) {
    if let Err(error) = rune_notify::register(&rune_notify::Identity::new(APP_ID, "Moe")) {
        tracing::warn!(error, "the app has no name for its notifications");
    }
    rune_notify::on_click(move |click| desk.clicked(&click.id));
    if rune_notify::available() {
        let asks = rune_notify::PermissionOptions::new().sound(true);
        rune_notify::request_permission_with_options(asks, |said| {
            tracing::info!(?said, "notification permission");
        });
    } else {
        tracing::info!("not running from an app bundle: no notifications of the system");
    }
}

impl Face for Window {
    fn quit(&self) {
        self.app.quit();
    }

    fn copy(&self, text: String) {
        self.app.update(move |s, _| s.copy(text));
    }

    fn show(&self, place: Place) {
        self.app.open();
        let place = match place {
            Place::Here => return,
            Place::Session(key) => watch::Place::Session(key),
            Place::Board(project) => watch::Place::Board(project),
        };
        self.app.update(move |s, tx| {
            s.go(tx.clock(), place);
        });
    }

    fn browser(&self, session: String, tool: String, args: serde_json::Value, answer: Answer) {
        self.app.update(move |s, tx| {
            moe_rune::agent_browser::call(s, tx, &session, &tool, &args, answer);
        });
    }

    fn looks_at(&self) -> (bool, Option<String>) {
        let focused = self.looks.focused.load(Ordering::Relaxed) && self.app.is_visible();
        (focused, self.looks.session())
    }

    fn notices(&self, open: Vec<(String, String, Notification)>) {
        let at = moe_db::now();
        let open = open
            .into_iter()
            .map(|(owner, id, notice)| moe_proto::Notice {
                owner,
                id,
                notice,
                at,
                open: true,
            })
            .collect();
        self.app.update(move |s, _| s.shows(open));
    }

    fn slow_io(&self, slowest: Option<Vec<(String, u64, usize)>>) {
        self.app.update(move |s, _| s.slow_io(slowest));
    }

    fn tray(&self, m: &Model) {
        let (m, desk) = (m.clone(), self.desk.clone());
        self.app.update_if(move |_, _| {
            TRAY.with_borrow_mut(|tray| {
                if tray.is_none() {
                    match new_tray(desk, &m) {
                        Ok(new) => *tray = Some(new),
                        Err(error) => {
                            tracing::warn!(%error, "no menu bar item");
                            return;
                        }
                    }
                }
                if let Some(tray) = tray {
                    tray.set_menu(menu(&m));
                    tray.set_title(&m.title);
                    let tip = if m.title.is_empty() {
                        "Moe".to_string()
                    } else {
                        format!("Moe — {}", m.title)
                    };
                    tray.set_tooltip(tip);
                }
            });
            false
        });
    }

    fn post(&self, note: &Note) {
        tracing::info!(title = %note.title, "notifying the person");
        rune_notify::post(&notification(note));
    }

    fn badge(&self, n: usize) {
        let n = u32::try_from(n).ok().filter(|n| *n > 0);
        self.app.update_if(move |_, _| {
            if let Err(error) = rune::taskbar::set_app_badge(n) {
                tracing::debug!(%error, "no number on the app's icon");
            }
            false
        });
    }

    fn ask(&self, q: Question, yes: Box<dyn FnOnce() + Send>) {
        self.app.update_if(move |_, _| {
            let said = MessageDialog::warning(q.title)
                .detail(q.body)
                .button(MessageButton::default_action(q.yes))
                .button(MessageButton::cancel(q.no))
                .show();
            if said == Some(0) {
                yes();
            }
            false
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use moe_app::notify::Target;
    use moe_app::tray::{Act, act_at};

    #[test]
    fn the_menu_of_the_system_has_each_item_with_the_number_the_desk_counts() {
        let entries = vec![
            Entry::Header("2 sessions".into()),
            Entry::Item("Uma · proj".into(), Act::Focus(4)),
            Entry::Separator,
            Entry::Item("Open".into(), Act::Open),
            Entry::Item("Quit".into(), Act::QuitApp),
        ];
        let model = Model {
            title: "● 1/3".into(),
            entries,
        };
        let asked = menu(&model);
        assert_eq!(asked.len(), model.entries.len());
        let mut found = Vec::new();
        for (item, entry) in asked.iter().zip(&model.entries) {
            match (item, entry) {
                (TrayItem::Separator, Entry::Separator) => {}
                (TrayItem::Action { label, enabled, .. }, Entry::Header(t)) => {
                    assert!(label == t && !enabled);
                }
                (TrayItem::Action { id, label, enabled }, Entry::Item(t, act)) => {
                    assert!(label == t && *enabled);
                    assert_eq!(act_at(&model.entries, id.parse().unwrap()), Some(*act));
                    found.push(*act);
                }
                other => panic!("{other:?}"),
            }
        }
        assert_eq!(found, [Act::Focus(4), Act::Open, Act::QuitApp]);
    }

    #[test]
    fn a_notification_is_audible_and_named_by_what_it_is_about() {
        let note = Note {
            title: "Uma conversa".into(),
            body: "pronto".into(),
            target: Target::Card(7),
        };
        let asked = rune_notify::Notification::new("c:7", "Uma conversa")
            .body("pronto")
            .sound(true);
        assert_eq!(notification(&note), asked);
    }

    #[test]
    fn the_icon_of_the_menu_bar_is_a_picture_the_system_takes() {
        assert!(TrayIcon::from_png(include_bytes!("../../../assets/moe-tray.png")).is_ok());
    }
}
