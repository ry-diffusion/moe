//! What can be pressed in this window, by key, for the rules of every screen (`moe_kit::check`). A button of an action of the registry is known by
//! its place there. Any other is here, and a new one comes here too: a button that is in neither stops the tests.

use moe_kit::check::Part;

use crate::actions::ACTIONS;

/// Buttons that answer what is open, or do to one row what an action does to another. The whole key.
const OTHERS: &[Part] = &[
    Part::new("card-close"),
    Part::new("card-issues"),
    Part::new("card-state"),
    Part::new("board-pages"),
    Part::new("nav-home"),
    Part::new("computers"),
    Part::new("computers-set"),
    Part::new("nav-projects"),
    Part::new("nav-talks"),
    Part::new("nav-hub"),
    Part::new("nav-search"),
    Part::new("nav-up"),
    Part::new("issues-clear"),
    Part::new("card-who"),
    Part::new("files-up"),
    Part::new("file-whole"),
    Part::new("files-close"),
    Part::new("card-before"),
    Part::new("card-after"),
    // The X of every dialog.
    Part::new("close"),
    // The questions and the dialogs.
    Part::new("delete-no"),
    Part::new("delete-yes"),
    Part::new("replace-no"),
    Part::new("replace-yes"),
    Part::new("remove-project-no"),
    Part::new("remove-project-yes"),
    Part::new("project-cancel"),
    Part::new("project-save"),
    Part::new("project-icon-pick"),
    Part::new("project-icon-auto"),
    Part::new("group-cancel"),
    Part::new("group-save"),
    Part::new("github-preview"),
    Part::new("github-on"),
    Part::new("github-off"),
    Part::new("github-save"),
    Part::new("move-pinned"),
    Part::new("move-none"),
    // Asking again for what did not come.
    Part::new("sessions-retry"),
    Part::new("projects-retry"),
    Part::new("conversation-retry"),
    Part::new("cards-retry"),
    Part::new("card-retry"),
    Part::new("card-log-retry"),
    // The questions about a card, and its form.
    Part::new("card-accept-no"),
    Part::new("card-accept-yes"),
    Part::new("card-stop-no"),
    Part::new("card-stop-yes"),
    Part::new("card-integrate-no"),
    Part::new("card-integrate-yes"),
    Part::new("card-edit-cancel"),
    Part::new("card-edit-save"),
    // The sheets of the board.
    Part::new("rules-save"),
    Part::new("rules-theirs"),
    Part::new("watch-add"),
    Part::new("migrate-cancel"),
    Part::new("migrate-yes"),
    Part::new("read-retry"),
    Part::new("older-retry"),
    Part::new("github-retry"),
    Part::new("beside-retry"),
    Part::new("side-send"),
    Part::new("artifact-note-send"),
    Part::new("artifact-go"),
    Part::new("changed-review"),
    // The design.
    Part::new("design-less"),
    Part::new("design-more"),
    Part::new("design-refresh"),
    Part::new("design-preview"),
    Part::new("frame-stage"),
    Part::new("frame-less"),
    Part::new("frame-more"),
    Part::new("frame-fit"),
    Part::new("frame-real"),
    Part::new("frame-solved"),
    Part::new("frame-comment"),
    Part::new("frame-send"),
    Part::new("comment-add"),
    Part::new("comment-reply"),
    // The artifacts.
    Part::new("artifact-switch"),
    Part::new("artifact-version"),
    // The browser.
    Part::new("web-back"),
    Part::new("web-forward"),
    Part::new("web-reload"),
    Part::new("web-pick"),
    Part::new("web-outside"),
    // The page of an agent.
    Part::new("web-again"),
    Part::new("web-give"),
    Part::new("web-restart"),
    // The plugins.
    Part::theirs("agent-band-line"),
    // The manager.
    Part::new("doubt-no"),
    Part::new("doubt-yes"),
    Part::new("share-no"),
    Part::new("share-yes"),
    Part::new("share-join"),
    Part::new("share-copy"),
    Part::new("share-end"),
    Part::new("use-measure"),
    Part::new("dry-run-retry"),
    // An action of the registry in another place.
    Part::new("connection-retry"),
    Part::new("connection-open"),
    Part::new("bulk-archive"),
    Part::new("bulk-delete"),
    Part::new("latest"),
    // The question before going back to a message.
    Part::new("rewind-no"),
    Part::new("rewind-chat"),
    Part::new("rewind-both"),
    // The search in the conversation.
    Part::new("find-before"),
    Part::new("find-next"),
    Part::new("find-close"),
    Part::new("find-retry"),
    // The large picture: `rune-kit`'s bar, and ours beside it.
    Part::new("image-preview-close"),
    Part::new("image-preview-zoom-out"),
    Part::new("image-preview-zoom-level"),
    Part::new("image-preview-zoom-in"),
    Part::new("picture-before"),
    Part::new("picture-next"),
    // The box where a message is written.
    Part::new("composer-send"),
    Part::new("reply-cancel"),
    // Under it.
    Part::theirs("composer-machine"),
    Part::theirs("composer-model"),
    Part::new("composer-mode"),
    Part::new("composer-wake"),
    // What the agent asks. The names of a permission's options are the agent's.
    Part::new("perm-always-project"),
    Part::new("perm-never"),
    Part::new("ask-before"),
    Part::new("ask-after"),
    Part::new("ask-dismiss"),
    Part::new("ask-skip"),
    Part::new("ask-next"),
    Part::new("composer-stop"),
    // The panes beside the conversation.
    Part::new("tabs-retry"),
    Part::new("screen-retry"),
    Part::new("changes-retry"),
    Part::new("diff-retry"),
    Part::new("blast-retry"),
    Part::new("project-tasks-retry"),
    Part::new("digest-retry"),
    Part::new("tasks-retry"),
    Part::new("output-retry"),
    Part::new("changes-review"),
    Part::new("comment-save"),
    Part::new("comment-cancel"),
    Part::new("commit-base-no"),
    Part::new("commit-base-yes"),
    Part::new("run-task-no"),
    Part::new("run-task-yes"),
    Part::new("close-tab-no"),
    Part::new("close-tab-yes"),
    Part::new("task-run"),
    Part::new("tasks-save"),
    Part::new("tasks-cancel"),
    Part::new("tasks-theirs"),
    Part::small("tasks-ended"),
    Part::new("activity-commit"),
    Part::new("subs-more"),
    // The name of the kind of task it is.
    Part::theirs("composer-tasks"),
    Part::new("map-copy"),
    Part::new("map-insert"),
    // The dialog that calls a bot.
    Part::new("bot-message"),
    Part::new("bot-send"),
    Part::new("bot-retry"),
    Part::new("group-retry"),
    // A new app.
    Part::new("idea"),
    Part::new("idea-folder"),
    Part::new("idea-plan"),
    Part::new("idea-own-folder"),
    Part::new("idea-go"),
    Part::new("idea-edit"),
    Part::new("idea-retry"),
    Part::new("setup-retry"),
    Part::new("setup-board"),
];

/// The same, one for each of many: how the key starts.
const MANY: &[Part] = &[
    // The start of the app: a conversation, a card or a project, and what can be begun there.
    Part::theirs("home-talk-"),
    Part::theirs("home-card-"),
    Part::theirs("old-chat-"),
    // A post of the Hub: its buttons, its card and the conversation that asks.
    Part::theirs("post-option-"),
    Part::new("post-card-"),
    Part::new("post-open-"),
    Part::new("hub-more-"),
    Part::theirs("home-project-"),
    // The projects on a phone, and what is in one.
    Part::theirs("projects-one-"),
    Part::theirs("projects-talk-"),
    Part::new("projects-"),
    Part::theirs("plugin-tool-"),
    Part::theirs("server-"),
    Part::theirs("tree-"),
    Part::theirs("home-to-"),
    Part::new("home-"),
    // The settings: the fields of a project, a plugin, a bot or a rule are called by it, and the rest have words of ours.
    Part::theirs("set-of-"),
    Part::theirs("set-page-"),
    Part::new("set-"),
    // The arrows on the row do the same.
    Part::small("fold-"),
    Part::new("project-more-"),
    Part::new("group-more-"),
    Part::new("new-in-"),
    // A bundle's cards, and what the open card can do: the actions of its menu.
    Part::theirs("member-"),
    Part::new("open-"),
    Part::new("lane-to-"),
    Part::new("page-close"),
    Part::new("project-set-up"),
    Part::new("project-back"),
    // The names of the parts of the list of a project.
    Part::new("part-"),
    Part::new("project-work"),
    Part::new("project-about"),
    // The parts of the list of issues.
    Part::new("issues-"),
    Part::new("panel-tab-"),
    // Beside the conversation: the shells name their tabs, and the files and the tasks are the project's.
    Part::theirs("term-tab-"),
    Part::theirs("change-"),
    Part::small("stage-"),
    Part::theirs("touched-"),
    Part::new("comment-"),
    Part::theirs("comment-edit-"),
    Part::new("uncomment-"),
    Part::theirs("project-task-"),
    Part::new("task-term-"),
    Part::new("task-cancel-"),
    Part::small("task-log-"),
    Part::theirs("kid-"),
    Part::theirs("sub-"),
    Part::theirs("made-"),
    Part::new("use-by-"),
    Part::new("use-stop-"),
    Part::new("use-end-"),
    Part::new("use-remove-"),
    // A line of the manager has the name of what it is of.
    Part::theirs("use-"),
    // The name of an artifact is its own.
    Part::theirs("artifact-switch-"),
    Part::new("artifact-version-"),
    // The name of the program that serves there.
    Part::theirs("web-port-"),
    // The names of these are of the plugin.
    Part::theirs("plugin-"),
    Part::theirs("agent-band-"),
    // The views: one of the list, and what is done with the one that is open.
    Part::theirs("view-"),
    // The names of the frames are of the design.
    Part::new("design-install"),
    Part::theirs("design-open-"),
    Part::theirs("design-save-"),
    Part::theirs("design-copy-"),
    Part::theirs("design-doc-"),
    Part::theirs("design-page-"),
    Part::theirs("design-frame-"),
    Part::small("comment-pin-"),
    Part::new("comment-open-"),
    Part::new("comment-resolve-"),
    Part::theirs("design-"),
    Part::theirs("frame-"),
    Part::new("agent-"),
    Part::theirs("branch-"),
    // The sheets of the board and its decisions. The models have the names of their engines.
    Part::theirs("base-"),
    Part::theirs("pick-"),
    Part::new("migrate-to-"),
    Part::new("overturn-"),
    Part::new("watcher-pause-"),
    Part::new("watcher-remove-"),
    Part::theirs("switch-"),
    Part::theirs("move-group-"),
    Part::theirs("computer-"),
    Part::theirs("connection-"),
    Part::new("undo-"),
    Part::new("dismiss-"),
    // The conversation. Copying: a message, a block of code, a part of a step.
    Part::new("copy-"),
    Part::new("answer-"),
    Part::new("group-md-"),
    Part::new("group-copy-"),
    Part::new("group-reply-"),
    Part::new("told-md-"),
    Part::new("thought-md-"),
    Part::new("whole-copy-"),
    // Its lines that open; their words are of who wrote or did it.
    Part::theirs("chapter-"),
    Part::theirs("told-"),
    Part::theirs("said-"),
    Part::theirs("tool-"),
    Part::theirs("steps-"),
    Part::theirs("thought-"),
    Part::theirs("plan-"),
    Part::theirs("run-"),
    Part::new("more-"),
    Part::new("whole-"),
    // The menus under the box: the engines name their models, and the person the machines.
    Part::theirs("model-"),
    Part::theirs("mode-"),
    Part::theirs("effort-"),
    Part::theirs("machine-"),
    Part::theirs("tasks-"),
    // What "/" and "@" list: the agent's commands, files and projects.
    Part::theirs("offered-option-"),
    // What is attached: opening it, showing where it is and taking it out.
    Part::theirs("attached-"),
    Part::new("reveal-"),
    Part::theirs("detach-"),
    Part::theirs("perm-option-"),
    Part::theirs("ask-option-"),
    Part::new("queue-edit-"),
    Part::new("queue-now-"),
    Part::new("queue-remove-"),
    Part::new("orch-send-"),
    Part::new("group-tools-"),
    Part::new("group-open-"),
    // A member of a group chat, by its place; a bot and an example, by theirs.
    Part::theirs("who-"),
    Part::theirs("bot-pick-"),
    Part::new("idea-example-"),
    Part::new("setup-page-"),
    Part::new("setup-run-"),
    Part::new("setup-stop-"),
    // The column of projects, the places of one, and who works on it.
    Part::new("rail-home"),
    Part::new("rail-add"),
    Part::theirs("rail-"),
    Part::new("go-"),
    Part::theirs("team-"),
    // What waits and what is read, by the names people gave.
    Part::theirs("inbox-talk-"),
    Part::theirs("inbox-card-"),
    Part::theirs("file-in-"),
    Part::theirs("folder-in-"),
    Part::new("tb-progress"),
    Part::new("tb-slow-io"),
    Part::theirs("tb-progress-x-"),
    Part::new("setup-copy-"),
    Part::new("setup-ok-"),
];

/// The part with this key. Its name is from the source, so it can be logged: the key has folders and branches in it.
pub fn part(key: &str) -> Option<Part> {
    let mut places = ACTIONS.iter().flat_map(|a| a.path);
    let action = places.find(|p| **p == key).map(|p| Part::new(p));
    let one = || OTHERS.iter().find(|p| p.name == key).copied();
    // One for each item of a conversation.
    let each = || {
        let mut places = ACTIONS.iter().flat_map(|a| a.path);
        let is = |p: &&&str| key.strip_prefix(**p).is_some_and(|r| r.starts_with('-'));
        // A card is its own button, and its words are a person's.
        let of = |p: &'static str| match p {
            "card-at" => Part::theirs(p),
            _ => Part::new(p),
        };
        places.find(is).map(|p| of(p))
    };
    let many = || MANY.iter().find(|p| key.starts_with(p.name)).copied();
    action.or_else(one).or_else(each).or_else(many)
}
