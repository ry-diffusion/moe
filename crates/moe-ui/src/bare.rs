//! The window with nothing drawn, for the fast tests of what it does: the same state, turn, shortcuts and actions as in [`app`], over any
//! connection. What a person answers in a question or types in a field is a method here, and it calls what the button and the field call.

use moe_kit::WINDOW;
use rune::{El, Env, Key, KeyEvent, Mods, Runtime, Tx, el};

use crate::actions::{self, Action};
use crate::acts;
use crate::app::{State, Surface, app};
use crate::commands;
use crate::model::{Event, SEARCH_AFTER};
use crate::view::{arrows, said, typed};
use crate::{
    board, changes, code, create, files, group, manager, project, session, sheets, side, tasks,
    term, welcome,
};
use moe_proto::{Command, MigrateScope, Slot};

pub struct Bare(Runtime<State>);

impl std::ops::Deref for Bare {
    type Target = State;
    fn deref(&self) -> &State {
        &self.0.state
    }
}

impl std::ops::DerefMut for Bare {
    fn deref_mut(&mut self) -> &mut State {
        &mut self.0.state
    }
}

impl Bare {
    /// The window after what its connection answers at once.
    pub fn new(state: State) -> Self {
        let mut app = app(state);
        app.spec.view = |_, _| -> El { el() };
        let mut bare = Self(app.headless_runtime(WINDOW, Env::default()));
        bare.turn();
        bare
    }

    /// Asks, takes the answers that are already there, and asks what they ask for.
    pub fn turn(&mut self) {
        for _ in 0..4 {
            self.0.frame(0.0);
        }
    }

    /// Goes to this much later at once.
    pub fn wait(&mut self, secs: f64) {
        self.0.frame(secs);
        self.turn();
    }

    /// The runtime itself: its clipboard and its dialogs of the system.
    pub fn runtime(&mut self) -> &mut Runtime<State> {
        &mut self.0
    }

    pub fn send(&mut self, event: Event) {
        self.0.update(|s, tx| {
            s.send(tx.clock(), event);
        });
        self.turn();
    }

    /// Does this action, which must be one that can be done now.
    #[track_caller]
    pub fn act(&mut self, id: &str) {
        let a = action(id);
        assert_eq!(a.blocked(self), None, "{id} cannot be done");
        self.0.update(|s, tx| a.press(s, tx));
        self.turn();
    }

    /// A key while the row keyed `at_row` has the focus, when there is one: the row has it first, and then the shortcuts.
    pub fn key(&mut self, key: Key, mods: Mods) {
        let ev = KeyEvent { key, mods };
        let row = self.at_row.clone();
        let mut taken = false;
        self.0.update(|s, tx| {
            taken = row.is_some_and(|row| arrows(s, &row, &ev, tx));
        });
        if !taken {
            self.0.key(ev);
        }
        self.turn();
    }

    /// Finds the action by its name in the search, and does it with Return.
    #[track_caller]
    pub fn find_and_do(&mut self, id: &str) {
        self.act("search");
        let name = action(id).name(&self.i18n);
        self.look_for(&name);
        for _ in 0..self.lines().len() {
            if self.lit().as_deref() == Some(id) {
                break;
            }
            self.in_search(Key::Down);
        }
        assert_eq!(self.lit().as_deref(), Some(id), "{:?}", self.lines());
        self.in_search(Key::Enter);
    }

    /// Types this in the search.
    pub fn look_for(&mut self, words: &str) {
        self.0.update(|s, tx| {
            s.query.replace_text(words);
            commands::changed(s, tx);
        });
        self.turn();
    }

    pub fn in_search(&mut self, key: Key) {
        self.0.update(|s, tx| {
            commands::typed(s, &KeyEvent::from(key), tx);
        });
        self.turn();
    }

    /// The keys of what the search has, from the top, without what is off.
    pub fn lines(&self) -> Vec<String> {
        commands::offered(self).0
    }

    /// What Return would do there.
    pub fn lit(&self) -> Option<String> {
        commands::offered(self).1
    }

    /// The button of the question or of the dialog that is open, the one that does it.
    #[track_caller]
    pub fn yes(&mut self) {
        let open = self.surface;
        self.0.update(|s, tx| match open {
            Some(Surface::Delete) => session::delete(s, tx),
            Some(Surface::Replace) => session::replace(s, tx),
            Some(Surface::Stops) => session::stop_and_change(s, tx),
            Some(Surface::RemoveProject) => project::remove(s, tx.clock()),
            Some(Surface::EditProject) => project::save(s, tx.clock()),
            Some(Surface::NameGroup) => project::save_group(s, tx.clock()),
            Some(Surface::Contract) => crate::contract::save(s, tx.clock()),
            Some(Surface::CodeShut) => crate::code::drop_it(s, tx.clock()),
            Some(
                Surface::CardAccept
                | Surface::CardStop
                | Surface::CardIntegrate
                | Surface::CardApprove
                | Surface::CardRefuse,
            ) => board::yes(s, tx.clock()),
            Some(Surface::Doubt) => crate::inside::yes(s, tx.clock()),
            Some(Surface::Sure) => crate::settings::form::sure(s, tx),
            Some(Surface::CardEdit) => board::save(s, tx.clock()),
            Some(Surface::CommitBase) => changes::commit_on_base(s, tx),
            Some(Surface::RunTask) => tasks::run_approved(s, tx),
            Some(Surface::CloseTab) => term::close_running(s, tx),
            None if s.board.settings == Some(board::Section::Rules) => {
                sheets::save_rules(s, tx.clock());
            }
            None if s.board.settings == Some(board::Section::Watch) => sheets::watch(s, tx.clock()),
            Some(Surface::Migrate) => sheets::migrate(s, tx.clock()),
            other => panic!("{other:?} asks nothing"),
        });
        self.turn();
    }

    /// What a press inside a panel does.
    pub fn with(&mut self, press: impl FnOnce(&mut State, &mut Tx)) {
        self.0.update(press);
        self.turn();
    }

    /// The buttons of the lines of the manager.
    pub fn end_process(&mut self, p: &moe_proto::ProcessUse, count: usize) {
        manager::end(self, p, p.name.clone(), count);
        self.turn();
    }

    pub fn stop_owner(&mut self, o: &moe_proto::OwnerUse) {
        manager::stop(self, o);
        self.turn();
    }

    pub fn remove_worktree(&mut self, w: &moe_proto::WorktreeInfo) {
        manager::remove(self, w);
        self.turn();
    }

    pub fn measure(&mut self) {
        self.0.update(|s, tx| manager::measure(s, tx.clock()));
        self.turn();
    }

    /// Writes this beside the open conversation and sends it.
    pub fn say_beside(&mut self, words: &str) {
        self.write_beside(words);
        self.0.update(|s, tx| side::send(s, tx.clock()));
        self.turn();
    }

    pub fn write_beside(&mut self, words: &str) {
        self.0.update(|s, _| {
            let edit = side::edit(s).expect("no conversation is open");
            edit.replace_text(words);
        });
    }

    /// What is written there.
    pub fn beside(&mut self) -> String {
        let edit = side::edit(self);
        edit.map_or_else(String::new, |e| e.text.clone())
    }

    /// Does what a control of the settings does.
    pub fn settings(&mut self, act: impl FnOnce(&mut State, f64)) {
        self.0.update(|s, tx| act(s, tx.clock()));
        self.turn();
    }

    /// Writes this in the box of the open conversation, in place of what is there.
    #[track_caller]
    pub fn write(&mut self, words: &str) {
        let draft = self.0.state.model.draft_mut();
        let draft = draft.expect("no conversation is open");
        draft.text.replace_text(words);
    }

    /// The answer of the question before a conversation goes back: with the files, or only what was said.
    #[track_caller]
    pub fn rewind(&mut self, files: bool) {
        assert!(matches!(self.surface, Some(Surface::Rewind(_))));
        self.0.update(|s, tx| acts::rewind(s, tx, files));
        self.turn();
    }

    /// Types this in the search of the open conversation, and waits for what it has.
    #[track_caller]
    pub fn find_here(&mut self, words: &str) {
        self.0.update(|s, tx| {
            let (_, edit) = s.finding.as_mut().expect("the search is closed");
            edit.replace_text(words);
            acts::found_words(s, tx);
        });
        self.wait(SEARCH_AFTER);
    }

    /// A key while the search of the open conversation has the focus.
    pub fn in_find(&mut self, key: Key, mods: Mods) {
        self.0.update(|s, tx| {
            typed(s, &KeyEvent { key, mods }, tx);
        });
        self.turn();
    }

    /// Picks this bot in the dialog that calls one, and writes after its name.
    pub fn call(&mut self, bot: &str, words: &str) {
        group::call(&mut self.0.state, bot);
        let text = format!("{}{words}", self.0.state.bot.message.text);
        self.0.state.bot.message.replace_text(text);
    }

    /// Return in that dialog, and its button.
    pub fn start_chat(&mut self) {
        self.0.update(group::start);
        self.turn();
    }

    /// Presses a member of the group chat that has a conversation.
    pub fn open_member(&mut self, session: &str) {
        let id = session.to_string();
        self.0.update(|s, tx| group::open_member(s, tx, id));
        self.turn();
    }

    /// Writes the idea of a new app, and asks to see the plan.
    /// Presses "run for me" of a step of a new app.
    pub fn run_step(&mut self, step: &str, command: &str) {
        let command = command.to_string();
        self.0.update(|s, tx| create::run(s, tx, step, command));
        self.turn();
    }

    pub fn stop_step(&mut self) {
        self.0.update(create::stop);
        self.turn();
    }

    pub fn see_plan(&mut self, idea: &str) {
        self.0.state.create.idea.replace_text(idea);
        self.0.update(create::see_plan);
        self.turn();
    }

    /// Says yes to the plan.
    pub fn confirm_plan(&mut self) {
        self.0.update(create::confirm);
        self.turn();
    }

    /// Types the name of the project or of the group in its dialog.
    pub fn name(&mut self, words: &str) {
        self.0.state.asked.name.replace_text(words);
    }

    pub fn code(&mut self, words: &str) {
        self.0.state.asked.code.replace_text(words);
    }

    pub fn code_refusal(&self) -> Option<String> {
        project::code_refusal(self)
    }

    /// The new title of the session being renamed; `None` gives it up.
    #[track_caller]
    pub fn title(&mut self, words: Option<&str>) {
        self.0.update(|s, tx| {
            let (_, edit) = s.renaming.as_mut().expect("nothing is being renamed");
            edit.replace_text(words.unwrap_or_default());
            session::renamed(s, tx, words.is_some());
        });
        self.turn();
    }

    pub fn put(&mut self, slot: Slot) {
        self.0.update(|s, tx| project::put(s, tx.clock(), slot));
        self.turn();
    }

    pub fn switch(&mut self, branch: &str) {
        self.0
            .update(|s, tx| project::switch(s, tx.clock(), branch.into()));
        self.turn();
    }

    /// Answers the system's question for a folder or a file.
    #[track_caller]
    pub fn picked(&mut self, path: Option<&str>) {
        let answered = self.0.resolve_file_dialog(path.map(Into::into));
        answered.expect("the system was not asked for a file");
        self.turn();
    }

    /// Records what is written in the box of the open card.
    pub fn decide(&mut self) {
        self.0.update(board::decide);
        self.turn();
    }

    /// Sends the change that is asked of the open issue.
    pub fn ask_change(&mut self) {
        self.0.update(crate::pr::ask_change);
        self.turn();
    }

    /// The button of a lane in the open card, or a card dropped there.
    pub fn go(&mut self, lane: moe_proto::Lane) {
        self.0.update(|s, tx| board::go(s, tx.clock(), lane));
        self.turn();
    }

    /// A card dragged to a lane, or over another card.
    pub fn drop_on_lane(&mut self, id: i64, lane: moe_proto::Lane) {
        self.0.update(|s, tx| {
            let over = board::over_lane(s, id, lane);
            board::let_go(s, tx.clock(), id, over);
        });
        self.turn();
    }

    /// Whether the card it is let go over takes it; when it does not, its lane does.
    pub fn drop_on_card(&mut self, id: i64, target: i64) -> bool {
        let takes = board::card_takes(self, id, target);
        if takes {
            self.0.update(|s, tx| {
                let over = board::over_card(s, id, target);
                board::let_go(s, tx.clock(), id, over);
            });
            self.turn();
        }
        takes
    }

    /// Picks this frame for the card whose frames are open.
    pub fn link(&mut self, doc: &str, frame: i64) {
        let doc = doc.to_string();
        self.0.update(|s, tx| {
            board::link(s, tx.clock(), moe_proto::DesignRef { doc, frame });
        });
        self.turn();
    }

    /// A key while the shell has the keyboard. True when it took it.
    pub fn in_terminal(&mut self, key: Key, mods: Mods) -> bool {
        let mut taken = false;
        self.0.update(|s, tx| {
            taken = term::typed(s, &KeyEvent { key, mods }, tx);
        });
        self.turn();
        taken
    }

    pub fn paste_in_terminal(&mut self, words: &str) {
        self.0.update(|s, tx| term::paste(s, words, tx));
        self.turn();
    }

    /// Drags over the screen of the shell, from a column and row to others.
    pub fn select_in_terminal(&mut self, from: (u16, u16), to: (u16, u16)) {
        term::pick(&mut self.0.state, true, from);
        term::pick(&mut self.0.state, false, to);
        term::picked(&mut self.0.state);
    }

    /// The room its screen has, in columns and rows.
    pub fn terminal_fits(&mut self, size: (u16, u16)) {
        self.0.state.model.panes.fits(size);
        self.turn();
    }

    /// Opens a file in the page of the code of this project.
    pub fn open_source(&mut self, project: &str, path: &str) {
        self.send(Event::Focus(Some(project.into())));
        self.0.update(|s, tx| {
            files::open(s, tx.clock(), files::Shelf::Source);
            files::read(s, tx.clock(), path.into());
        });
        self.turn();
    }

    /// Writes this in the open file, in the place of all it has.
    pub fn write_source(&mut self, words: &str) {
        self.0.update(|s, tx| {
            s.code.text.replace_text(words);
            code::typed(s, tx);
        });
        self.turn();
    }

    /// Goes on from how to begin.
    pub fn begin(&mut self) {
        self.0.update(welcome::done);
        self.turn();
    }

    /// Presses the box of a changed file.
    pub fn stage(&mut self, path: &str, on: bool) {
        self.0
            .update(|s, tx| changes::stage(s, tx.clock(), vec![path.into()], on));
        self.turn();
    }

    pub fn commit_message(&mut self, words: &str) {
        changes::draft_mut(&mut self.0.state)
            .message
            .replace_text(words);
    }

    pub fn open_change(&mut self, path: &str) {
        changes::open_file(&mut self.0.state, Some(path.into()));
        self.turn();
    }

    /// Writes this about a line of the open diff and keeps it.
    pub fn comment(&mut self, line: usize, words: &str) {
        self.0.update(|s, tx| {
            let file = s.model.panes.file.clone().expect("no file is open");
            let l = s.model.panes.lines[line].clone();
            changes::edit_comment(s, tx, file, l);
            s.changes.words.replace_text(words);
            changes::keep_comment(s);
        });
        self.turn();
    }

    /// What the last commit lacked.
    pub fn changes_lack(&self) -> Option<&'static str> {
        self.changes.missing
    }

    pub fn comments(&self) -> usize {
        changes::draft(self).map_or(0, |d| d.comments.len())
    }

    /// The button that sends the comments.
    pub fn review(&mut self) {
        self.0.update(changes::review);
        self.turn();
    }

    /// Picks a task of the project, writes what goes with it and runs it.
    pub fn run_task(&mut self, name: &str, args: &str) {
        self.0.update(|s, tx| {
            tasks::pick(s, tx, name);
            s.tasks.args.replace_text(args);
            tasks::run(s, tx);
        });
        self.turn();
    }

    /// Opens or closes the end of the log of a run.
    pub fn log(&mut self, run: &str) {
        self.0
            .update(|s, tx| tasks::toggle(s, tx.clock(), run.into()));
        self.turn();
    }

    /// Writes the file of the tasks and saves it; false when it is wrong and stays.
    pub fn save_tasks(&mut self, words: &str) -> bool {
        self.0.update(|s, tx| {
            assert!(tasks::draft(s).is_some(), "the file is closed");
            tasks::draft_mut(s).text.replace_text(words);
            tasks::save(s, tx);
        });
        self.turn();
        self.tasks_file().is_none()
    }

    /// Writes in the open file of the tasks, and does not save it.
    pub fn write_tasks(&mut self, words: &str) {
        tasks::draft_mut(&mut self.0.state).text.replace_text(words);
        self.turn();
    }

    /// The file of the tasks as it is written here, while it is open.
    pub fn tasks_file(&self) -> Option<&str> {
        tasks::draft(self).map(|d| d.text.text.as_str())
    }

    /// Leaves it for what the project has now, when somebody else changed it meanwhile.
    pub fn take_their_tasks(&mut self) -> bool {
        let differ = tasks::differs(self);
        if differ {
            tasks::take_theirs(&mut self.0.state);
        }
        differ
    }

    /// The X of the page of a card.
    pub fn leave_card(&mut self) {
        self.0.update(|s, _| _ = board::leave(s));
        self.turn();
    }

    /// A limit that was typed: of the project whose board is open, or of this machine.
    pub fn limit(&mut self, machine: Option<&str>, limit: u32) {
        let project = self.model.board.clone().unwrap_or_default();
        let machine = machine.map(String::from);
        self.send(Event::Write(match machine {
            Some(machine) => Command::SetMachineWorkerLimit { machine, limit },
            None => Command::SetWorkerLimit { project, limit },
        }));
    }

    /// Who does this role, of the team or of the council.
    pub fn pick(&mut self, role: &str, agent: Option<&str>) {
        self.0
            .update(|s, tx| sheets::pick_engine(s, tx.clock(), role, agent));
        self.turn();
    }

    /// The profile of a role.
    pub fn profile(&mut self, role: &str, grade: &str) {
        self.0
            .update(|s, tx| sheets::pick_profile(s, tx.clock(), role, grade.into()));
        self.turn();
    }

    pub fn base(&mut self, branch: &str) {
        self.0
            .update(|s, tx| sheets::base(s, tx.clock(), branch.into()));
        self.turn();
    }

    /// What is chosen in the question of where the sessions go.
    pub fn migrates(&mut self, scope: MigrateScope, agent: &str, model: Option<&str>) {
        let to = &mut self.0.state.sheets.migrate;
        (to.scope, to.agent) = (scope, Some(agent.into()));
        to.model = model.map(Into::into);
    }

    /// Leaves the rules that were written for the ones the project has now, when they are others.
    pub fn take_their_rules(&mut self) -> bool {
        let differ = sheets::rules_differ(self);
        if differ {
            sheets::take_theirs(&mut self.0.state);
        }
        differ
    }

    /// How many notices have these words, in the title or under it.
    pub fn told(&self, words: &str) -> usize {
        let all = self.model.notices.iter().map(|n| said(self, n));
        let has = |(title, detail): &(String, Option<String>)| {
            title.contains(words) || detail.as_ref().is_some_and(|d| d.contains(words))
        };
        all.filter(has).count()
    }

    /// The keys of the rows of the list, from the top.
    pub fn rows(&self) -> Vec<String> {
        self.model.rows.iter().map(|r| r.key()).collect()
    }
}

#[track_caller]
fn action(id: &str) -> &'static Action {
    actions::find(id).unwrap_or_else(|| panic!("no action {id}"))
}
