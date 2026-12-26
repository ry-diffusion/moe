//! The board of a project on GitHub (card MOE-1160, ADR 0146): the repository, the Project and the people who may change the board from there. It
//! is switched on only over a dry run of the same choices.

use moe_i18n::I18n;
use moe_kit::button::{button, danger};
use moe_kit::containers::card;
use moe_kit::controls::field;
use moe_kit::dialog::dialog;
use moe_kit::{PALETTE_W, SP_1, SP_2, SP_3};
use moe_proto::{Command, GithubBoard, GithubStatus};
use rune::{Color, El, TextEdit, Tx, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use super::{failure, waiting};
use crate::app::{State, Surface};
use crate::load::Load;
use crate::model::{Event, Read};
use crate::tree::folder;

/// What is typed. The project is the one of the conversation open when it was asked for.
#[derive(Default)]
pub struct Form {
    pub project: String,
    pub repo: TextEdit,
    pub number: TextEdit,
    pub people: TextEdit,
    /// What the Host has was put in the fields.
    pub(crate) filled: bool,
}

impl Form {
    pub(crate) fn fill(&mut self, b: &GithubBoard) {
        self.repo.replace_text(&b.repo);
        let number = b.number.map(|n| n.to_string()).unwrap_or_default();
        self.number.replace_text(&number);
        self.people.replace_text(&b.people.join(", "));
        self.filled = true;
    }

    /// `None` when the number is not one.
    pub(crate) fn board(&self, on: bool) -> Option<GithubBoard> {
        let number = match self.number.text.trim().trim_start_matches('#') {
            "" => None,
            n => Some(n.parse().ok()?),
        };
        let people = self.people.text.split([',', ' ']).filter(|p| !p.is_empty());
        Some(GithubBoard {
            on,
            repo: self.repo.text.trim().to_string(),
            number,
            people: people.map(str::to_string).collect(),
        })
    }
}

/// Saves the choices. Off, the model asks for the dry run after it; on is only for the choices whose dry run is on screen.
fn save(s: &mut State, tx: &mut Tx, on: bool) {
    let (Some(board), Some(off)) = (s.github.board(on), s.github.board(false)) else {
        return;
    };
    let was = s.model.github.load.shown().is_some_and(|g| g.board.on);
    let shown = s.model.dry_of.as_ref() == Some(&off) && s.model.dry_run.load.shown().is_some();
    let board = if on && !was && !shown { off } else { board };
    let project = s.github.project.clone();
    s.send(
        tx.clock(),
        Event::Write(Command::SetGithubBoard { project, board }),
    );
}

fn state_of(i: &I18n, st: &GithubStatus) -> String {
    match (&st.problem, st.synced_at) {
        _ if !st.board.on => i.t("gh-set-off"),
        (Some(p), _) => i.ta("gh-set-problem", &[("error", p.as_str().into())]),
        (None, Some(_)) => i.t("gh-set-synced"),
        (None, None) => i.t("gh-set-first"),
    }
}

pub(super) fn github(s: &State, k: &Kit, layer: &mut Vec<El>, window: (f32, f32)) {
    let open = s.surface == Some(Surface::Github);
    let i = &s.i18n;
    dialog(
        k,
        layer,
        window,
        "github",
        &i.t("gh-set-title"),
        open,
        |d| {
            d.width(PALETTE_W)
                .description(folder(&s.github.project))
                .body_padded(true)
                .body_scrollable(true)
                .close_label(i.t("act-close"))
                .child(body(s, k))
                .on_close(|s: &mut State| s.surface = None)
        },
    );
}

fn line(k: &Kit, words: String, color: Color) -> El {
    text(words).font(k.ty.ui).color(color).wrap().w_full()
}

fn body(s: &State, k: &Kit) -> El {
    let i = &s.i18n;
    let read = Read::Github(s.github.project.clone());
    let around = |inside: El| col().w_full().gap(SP_3).child(inside);
    let status = match &s.model.github.load {
        Load::Failed { error, shown: None } => {
            return around(failure(s, k, "github-failed", "gh-set-failed", error, read));
        }
        load => match load.shown() {
            Some(status) => status,
            None => return around(waiting(s, k, "github-waiting", "gh-set-reading", read)),
        },
    };
    let bad = s.github.board(false).is_none();
    let input =
        |edit: &TextEdit, of: fn(&mut State) -> &mut TextEdit| TextInput::new(edit).on_edit(of);
    let repo = input(&s.github.repo, |s| &mut s.github.repo);
    let number = input(&s.github.number, |s| &mut s.github.number);
    let people = input(&s.github.people, |s| &mut s.github.people);
    let wrong = bad.then(|| i.t("gh-set-number-bad"));
    let busy = !s.model.pending.is_empty() || s.model.dry_run.load.waiting_for().is_some();
    let look = |words: &str, on: bool| {
        let b = Button::new(i.t(words)).disabled(busy || bad);
        b.on_press(move |s: &mut State, tx: &mut Tx| save(s, tx, on))
    };
    let main = |key: &str, words: &str, on: bool| {
        button(k, key, look(words, on).variant(ButtonVariant::Submit))
    };
    let mut buttons = row().gap(SP_2).flex_wrap();
    if status.board.on {
        buttons = buttons
            .child(main("github-save", "set-permissions-save", true))
            .child(danger(k, "github-off", look("gh-set-turn-off", false)));
    } else if s.model.dry_run.load.shown().is_some() {
        buttons = buttons
            .child(button(k, "github-preview", look("gh-set-preview", false)))
            .child(main("github-on", "gh-set-turn-on", true));
    } else {
        buttons = buttons.child(main("github-preview", "gh-set-preview", false));
    }
    let fields = col()
        .w_full()
        .gap(SP_3)
        .child(field(k, &i.t("gh-set-repo"), repo, None).key("github-repo"))
        .child(field(k, &i.t("gh-set-number"), number, wrong).key("github-number"))
        .child(field(k, &i.t("gh-set-people"), people, None).key("github-people"));
    col()
        .key("github-form")
        .w_full()
        .gap(SP_3)
        .child(line(k, state_of(i, status), k.c.text_base).key("github-state"))
        .child(line(k, i.t("gh-set-what"), k.c.text_muted))
        .child(card(k, fields).fill(k.c.bg_base))
        .child(line(k, i.t("gh-set-private"), k.c.text_muted))
        .children(dry_run(s, k, status.board.on))
        .child(buttons)
}

/// What the dry run said, or what is awaited of it.
fn dry_run(s: &State, k: &Kit, on: bool) -> Option<El> {
    let i = &s.i18n;
    let read = Read::DryRun(s.github.project.clone());
    let load = &s.model.dry_run.load;
    if on || matches!(load, Load::Idle) {
        return None;
    }
    if let Load::Failed { error, .. } = load {
        return Some(failure(
            s,
            k,
            "dry-run-failed",
            "gh-set-failed",
            error,
            read,
        ));
    }
    if load.waiting_for().is_some() {
        return Some(line(k, i.t("gh-set-wait"), k.c.text_muted));
    }
    let run = load.shown()?;
    let lists = [
        ("gh-set-out", &run.out),
        ("gh-set-back", &run.back),
        ("gh-set-held", &run.held),
    ];
    let lists = lists.map(|(title, lines)| {
        let mut said: Vec<String> = lines.clone();
        if said.is_empty() {
            said.push(i.t("gh-set-nothing"));
        }
        col()
            .key(title)
            .w_full()
            .gap(SP_1)
            .child(line(k, i.t(title), k.c.text_base))
            .children(said.into_iter().map(|l| line(k, l, k.c.text_muted)))
    });
    Some(col().key("dry-run").w_full().gap(SP_2).children(lists))
}
