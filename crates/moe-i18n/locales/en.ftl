# Moe — English

composer-placeholder = Describe a task or ask a question
pick-folder = Choose the project folder
attach = Attach files or images (⇧⌘A)
loading-conversation = Loading conversation…
chat-older = Loading earlier messages…
connect-hint = If the agent needs a login, run it once in a terminal (claude, codex or agy) and try again.
untitled = New session
new-session = New session
new-project = New project
m-new-project = New Project
sessions = Sessions
hero-title = What are we making today?
sug-build = Fix the build and show it passing
sug-review = Review my uncommitted changes
sug-audit = Audit this repo for bugs and dead code
sug-feature = Plan and build the next feature
connecting = Starting { $name }…
working = Working… { $secs }
worked-for = Worked for { $secs }
steps = { $done }/{ $total } steps
tool-failed = Failed
tool-input = Input
tool-expand = Expand
tool-output = Output
tool-no-output = No output
tool-waiting = Waiting for the result
# An MCP tool row, as Claude says it; label is "server: tool".
mcp-used = Used { $label }
mcp-using = Using { $label }
mcp-use-failed = Failed to use { $label }
plan = Plan
ask-next = Next
ask-submit = Submit
ask-skip = Skip
ask-other = Other
ask-other-placeholder = Type your own answer here
ask-of = { $position } of { $count }
ask-prev-q = Show previous question
ask-next-q = Show next question
ask-skipped = Skipped
ask-dismiss = Dismiss question
band-more = More options
u-send = Send
queue-send = Steer the current turn · ⌘↵ to queue
queue-images = { $n ->
    [one] [Image]
   *[other] [{ $n } images]
    }
image-loading = Loading image…
image-failed = Image unavailable
queue-label = Queued
queue-joining = Joining the turn
queue-edit = Edit
queue-edit-tip = Move it back to the composer
queue-now = Send now
queue-now-tip = Send it into the current turn
queue-remove = Delete
queue-remove-tip = Delete this queued message
queue-change-failed = Couldn’t change that message. It may already be on its way.
queue-take-back-failed = Couldn’t take back the message. Press Stop or Esc again to interrupt the turn.
chat-latest = Jump to latest
ask-unanswered = Question { $n } is unanswered
ask-choose = Choose an option or skip this question
permission = Permission
orch-send = Send
orch-done = Orchestrator: verified, done.
orch-fix = Orchestrator: fix now — { $what }
orch-verify = Orchestrator: files changed without a check — verifying before calling it done.
orch-next = Orchestrator: next step ({ $done }/{ $total }) — { $step }
orch-resume = Orchestrator: cut off mid-work — resuming.
orch-loop = Orchestrator: stopped — "{ $what }" failed { $n } times. Needs you.
orch-limit = Orchestrator: round limit reached. Send the suggestion to keep going.
orch-cancelled = Orchestrator: you stopped this turn.
orch-refused = Orchestrator: the agent refused. Rephrase or switch agents.
lvl-off = No orchestrator
lvl-lite = Suggests the next move; you send it
lvl-full = Sends follow-ups by itself (up to 6 rounds)
lvl-ultra = Up to 20 rounds and approves "allow once" prompts
st-tokens = tokens
st-turns = { $n ->
    [one] 1 turn
   *[other] { $n } turns
    }
m-new = New Session
m-open-folder = Open Folder…
m-attach = Attach Images…
m-stop = Stop
m-copy-last = Copy Last Answer
m-quit = Quit Moe
m-hide = Hide Moe
m-hide-others = Hide Others
m-show-all = Show All
m-file = File
m-edit = Edit
m-view = View
m-undo = Undo
m-redo = Redo
m-cut = Cut
m-copy = Copy
m-paste = Paste
m-select-all = Select All
m-lang = Switch Language
m-focus = Focus Composer
projects = Projects
add-project = Add project folder
lvl-name-off = Orchestrator off
lvl-name-lite = Suggests
lvl-name-full = Auto
lvl-name-ultra = Ultra
settings = Settings
overview = Overview
env = Environment
this-computer = This computer
machine-where = Where the session runs
machine-tasks-where = Where this project's tasks and tests run
machine-tasks-on = Tasks on { $machine }
machine-add = Add machine…
machine-connected = connected
machine-connecting = connecting
machine-disconnected = disconnected
upload-progress = { $sent } of { $total } · part { $part } of { $parts }
upload-sent = { $size } · sent
upload-cap = up to { $size } per file
web-scope-control = Control
web-scope-read = Read
web-host-up = connected to { $host }
web-host-down = no link to { $host }
review = Review
subagents = Subagents · { $n }
subagents-more = More · { $n }
subagents-less = Less
subagent-steps = Steps · { $n }
agents-more = More · { $n } { $n ->
    [one] agent
   *[other] agents
    }
agents-less = Fewer agents
thinking = Thinking…
hero-sub-in = In { $name }. Describe the result you want below.
wt-hidden = Hiding { $n } discovered worktrees
wt-showing = { $n } discovered worktrees
pick-agent = Agent
pick-model = Model
pick-effort = Effort
boot = Starting…
boot-plugin = Loading plugin { $name }…
plugins-loading = Loading plugins…
set-title = Settings
set-sec-app = Moe
set-sec-agents = Agents and extensions
set-sec-access = Access and safety
set-work = Work
set-engines = Agents
set-search = Search…
set-bots-page = Bots
set-connections = Connections
set-grp-look = Look and language
set-grp-system = System
set-grp-chat = Conversation
set-grp-flow = Cards and autopilot
set-general = General
set-about = About
set-appearance = Appearance
set-appearance-system = System
set-appearance-light = Light
set-appearance-dark = Dark
set-chat-style = Style
set-chat-style-hint = How the chat of a session is drawn. Antigravity is rounder and roomier; it behaves the same.
set-chat-style-claude = Claude
set-chat-style-antigravity = Antigravity
set-tasks-full = Full tasks line
set-tasks-full-hint = Under the message box, the tasks item spells out every queue in one line, which may be cut. Off, it is short: the main task and the slot squares.
set-language = Language
set-group-column = Group column
set-group-column-hint = Shows one icon per project group at the left of the sidebar. Click an icon to see only that group.
set-orchestrator = Orchestrator
set-thinking = Keep reasoning open
set-thinking-hint = Reasoning stays expanded after a reply ends.
set-notifications = Notifications
set-notifications-hint = A notification and a Dock badge when something finishes or needs you.
set-push = Phone push (ntfy)
set-push-hint = Off while empty. Sends only "MOE-7 short title — precisa de você" (the card's code, with the project's letters, then its title, cut at 60 characters) for cards that need you, and one line a day on how many landed; never spec, code or notes.
set-push-placeholder = https://ntfy.sh/your-long-random-topic
set-push-warning = Anyone who knows a public ntfy.sh topic can read it: use a long random topic or your own ntfy server. This address is kept like a secret and never logged.
set-push-saved = Saved.
set-push-bad-shape = Use an address like https://ntfy.sh/your-topic.
set-push-bad-http = Use https; plain http only for a server on your own network (localhost, 192.168.x.x, 10.x.x.x, .local).
set-plugins = Plugins
set-plugins-hint = Each plugin runs in its own sandbox and can only do what its permissions allow.
set-builtin = built-in
set-plugin-error = Failed to load
set-permissions = permissions:
set-open-plugins = Open plugins folder
set-new-plugin = New plugin: npx moe-plugin new <name> (plugins/sdk)
set-agents = Agents
set-agents-hint = The agents installed on this computer and the accounts signed in to them.
m-settings = Settings…
thought = Thought
sidebar = Sidebar
context-title = Context
effort-low = Low
effort-medium = Medium
effort-high = High
effort-xhigh = Extra high
effort-max = Max
effort-minimal = Minimal
effort-none = None
set-thinking-display = Claude's reasoning
set-thinking-display-hint = How much reasoning Claude shares. Applies to new chats.
thinking-summarized = Summarized
thinking-highlights = Highlights
thinking-omitted = Hidden
m-open-in = Open in
m-rename = Rename
m-fork = Fork
m-share = Copy as Markdown
m-keep-awake = Keep Mac awake
m-keep-awake-hint = Keep Mac awake
m-keep-awake-on = { $n ->
    [one] Keeping the Mac awake: 1 agent working
   *[other] Keeping the Mac awake: { $n } agents working
    }
keep-awake-off = Off
keep-awake-while_agents_run = While agents run
keep-awake-always = Always
set-keep-awake = Keep Mac awake
set-keep-awake-hint = Keeps the Mac awake while agents work, and lets it sleep shortly after.
m-archive = Archive
m-delete = Delete
view-normal = Normal
view-thinking = Thinking
view-verbose = Detailed
finder = Finder
terminal = Terminal
connectors = Connectors
connectors-n = { $n } servers
changes = Changes
files-n = { $n } files
commit-changes = Commit changes
archived = Archived
search-archived-ph = Search archived…
lane-older = { $n } older cards not shown
archived-n = Archived · { $n }
art-markdown = Document
art-chart = Chart
art-svg = Diagram
art-diff = Diff
art-code = Code
art-html = HTML
art-mermaid = Mermaid
art-bad-chart = This chart's JSON could not be read.
art-open-browser = Open in browser
act-copy-content = Copy
artifacts-n = Artifacts · { $n }
sum-ran = { $n ->
    [one] ran a command
   *[other] ran { $n } commands
    }
sum-read = { $n ->
    [one] read a file
   *[other] read { $n } files
    }
sum-edited = { $n ->
    [one] edited a file
   *[other] edited { $n } files
    }
sum-created = { $n ->
    [one] created a file
   *[other] created { $n } files
    }
sum-searched = searched code
sum-fetched = { $n ->
    [one] fetched a page
   *[other] fetched { $n } pages
    }
sum-agents = { $n ->
    [one] ran a subagent
   *[other] ran { $n } subagents
    }
sum-used = { $n ->
    [one] used { $name }
   *[other] used { $name } { $n } times
    }
sum-other = { $n ->
    [one] used a tool
   *[other] used { $n } tools
    }
sum-more = { $n ->
    [one] and { $n } more step
   *[other] and { $n } more steps
    }
sum-failed = { $n } failed
perm-default = Manual
perm-acceptEdits = Accept edits
perm-plan = Plan
perm-auto = Auto
perm-bypassPermissions = Bypass permissions
ago = { $t } ago
u-fork = Fork from here
u-retry = Retry
u-edit = Edit
u-copy = Copy
verb-read = Read
verb-read-live = Reading
verb-read-failed = Failed to read
verb-edited = Edited
verb-edited-live = Editing
verb-edited-failed = Failed to edit
verb-ran = Ran
verb-ran-live = Running
verb-ran-failed = Failed to run
verb-agent = Ran subagent
verb-agent-live = Running subagent
verb-agent-failed = Failed to run subagent
verb-searched = Searched
verb-searched-live = Searching
verb-searched-failed = Failed to search
verb-fetched = Read page
verb-fetched-live = Reading page
verb-fetched-failed = Failed to read page
verb-websearched = Searched the web
verb-websearched-live = Searching the web
verb-websearched-failed = Failed to search the web
thought-for = Thought for { $time }
thought-time-s = { $s }s
thought-time-ms = { $m }m { $s }s
m-go = Go
m-back = Back
m-forward = Forward
m-window = Window
m-minimize = Minimize
m-zoom = Zoom
m-help = Help
m-logs = Open Logs
m-plugins-dir = Open Plugins Folder
compacting = Compacting session…
compacting-idle = Compacting while idle…
compacted = Compacted session
compacted-from = Compacted session · from { $tokens } tokens
compacted-saved = Compacted session · saved { $tokens } tokens
compacted-idle = Compacted while idle
compacted-idle-from = Compacted while idle · from { $tokens } tokens
compacted-idle-saved = Compacted while idle · saved { $tokens } tokens
idle-compact-label = Idle compaction
idle-compact-in = in { $t }
idle-compact-soon = shortly
idle-compact-running = compacting…
idle-compact-at = at ≥ { $tokens }
idle-compact-near-limit = paused (limit)
idle-compact-done = done
idle-compact-off = off
mode = Mode
perm-auto-d = Claude handles permission decisions
perm-default-d = Always ask before making changes
perm-acceptEdits-d = Automatically accept all file edits
perm-plan-d = Create a plan before making changes
perm-bypassPermissions-d = Accepts all permissions
m-unarchive = Unarchive
board = Board
board-wip = { $n }/{ $max } working{ $waiting ->
        [0] {""}
       *[other] {" · "}{ $waiting } waiting on you
    }{ $gates ->
        [0] {""}
       *[other] {" · "}gates { $gates }/{ $gates_max }
    }
board-machine = machine { $n }/{ $max }{ $waiting ->
        [0] {""}
       *[other] {" · "}{ $waiting } queued
    }
board-machine-workers = { $machine } { $n }/{ $max } workers{ $waiting ->
        [0] {""}
       *[other] {" · "}{ $waiting } waiting for a slot
    }
card-heavy-place = machine { $n }
card-holds-slot = Holds a worker slot
orch-start = Start orchestrator
orch-open = Open orchestrator
orch-session = Orchestrator · { $name }
lane-inbox = Inbox
lane-building = Building
lane-validating = Validating
lane-needs_you = Needs you
lane-paused = Paused
lane-ready = Ready to merge
lane-done = Done
card-orchestrator = Orchestrator is on it
badge-review = Review
badge-integrating = Integrating
badge-failed = Back to building
card-urgent = Urgent
card-waits-for = Waits for { $deps }
card-attempt = attempt { $n }
card-queue-place = queue { $n }
card-queue-now = Start now
card-queue-next = Next in line
card-queue-end = End of the line
consequences-low = Low
consequences-medium = Medium
consequences-high = High
consequences-tip = Consequences: who is affected and how much friction this change creates. Click to expand.
consequences-title = Consequences
consequences-affected = Who is affected
consequences-friction = Friction (0–5)
consequences-mitigations = Mitigations
consequences-irreversible = Irreversible
consequences-axis-breaking = Breaking
consequences-axis-ux = UX
consequences-axis-coordination = Coordination
consequences-axis-review = Review
consequences-axis-rollback = Rollback
consequences-gate-on = Consequence gate
consequences-gate-off = Consequence gate off
consequences-gate-tip = A card whose consequences score 4 or 5 on any axis, or that cannot be undone, waits in Needs you before a worker starts.
card-move = Move to
card-click-open = Click to open
m-board = Project Board
m-restart = Restart Moe
sys-orchestrator = Orchestrator instructions
sys-worker = Card brief
board-empty = Nothing on the board yet
board-empty-hint = Talk to the orchestrator (Orchestrator, right under the project). It decides the cards, splits the work and puts workers on it in their own worktrees; whatever needs you shows up in "Needs you".
orch-off = Orchestrator off
orch-off-hint = starts by itself when you ask for something
orch-starting = Starting the orchestrator…
orch-working = Orchestrator working
orch-idle = Orchestrator waiting
orch-error = Orchestrator error
lane-empty-inbox = The orchestrator puts here what it decides to do.
lane-empty-building = Working workers show up here.
lane-empty-validating = Moe runs the project's tests here.
lane-empty-needs_you = Nothing waiting on you.
lane-empty-paused = Put a card here to set it aside. Nothing starts it again by itself.
lane-empty-ready = Ready to merge, one at a time.
lane-empty-done = Merged and verified.
worker-starting = starting
worker-working = working
worker-working-for = working for { $m } min
worker-idle = stopped
proj-branch = Switch branch
proj-remove = Remove from list
branch-switched = Now on { $branch }
orchestrator = Orchestrator
orch-wip = Workers at once
orch-queue = Start queue (inbox order)
orch-stop = Stop orchestrator
proj-edit = Edit project
proj-edit-menu = Edit project…
proj-name = Name
proj-icon = Icon
proj-icon-pick = Choose icon…
proj-icon-auto = Use the detected one
proj-save = Save
proj-cancel = Cancel
cmd-clear = Start over: clears the conversation and stops the agent
orch-empty-sub = Tell it what you want in this project. It plans the work, splits it into cards and puts agents on them.
orch-sug-state = Show me the state of the project
orch-sug-fix = Is something broken? Check and fix it
orch-sug-plan = Let's plan the next feature
orch-sug-review = Review what is pending on the board
orch-base = Base branch
tip-detail = Detailed view (shows every step)
connectors-attention = { $n } to reconnect
mcp-needs-auth = needs login
mcp-failed = failed
mcp-disabled = off
mcp-pending = starting
show-more = Show more
show-less = Show less
ctx-used = { $pct }% used
ctx-after-turn = The breakdown shows up after the first turn.
ctx-messages = Messages
ctx-mcp-tools = MCP tools
ctx-system-tools = System tools
ctx-skills = Skills
ctx-system-prompt = System prompt
ctx-mcp-server-instructions = MCP server instructions
ctx-memory-files = Memory files
ctx-custom-agents = Custom agents
ctx-autocompact-buffer = Autocompact buffer
ctx-free-space = Free space
ctx-mcp-tools--deferred = MCP tools (deferred)
ctx-system-tools--deferred = System tools (deferred)
panel-terminal = Terminal
panel-browser = Browser
panel-side = Side chat
side-empty = A conversation next to the main one: ask about it, explore, without touching what the main one is doing.
side-placeholder = Ask something without interrupting the main conversation
panel-tasks = Background tasks
panel-pick = Panes
session-menu = Session options
panel-artifact = Artifacts
panel-plugin = Plugin
panel-plugins-section = Plugins
panel-plugin-empty = No plugin views available.
panel-plugin-loading = Loading plugin…
panel-plugin-updating = Updating…
panel-dock-split = Split side-by-side
panel-dock-tabs = Tabs
search-sidebar-ph = Search conversations…
search-chat-ph = Find in conversation…
search-no-results = No matching conversations
u-rewind = Rewind to here
rewind-title = Rewind to this message
rewind-body-files = Restoring files saves a safety backup ref first (refs/moe/checkpoints/) and never touches ignored build files or your branch history.
rewind-body-chat = No file checkpoint was recorded for this message. You can still rewind the conversation to this point.
rewind-both = Rewind chat & files
rewind-chat-only = Chat only
rewind-cancel = Cancel
rewind-files-failed = The files did not all go back, so the conversation was not touched
panel-add = Add panel
panel-close = Close panel
tb-status-actions = Plugin actions
panel-show = Show panels
panel-hide = Hide panels
art-switch = Switch artifact
art-versions = Artifact versions
activity-panel = Activity panel
changes-none = No changes since the last commit.
changes-comment = Add a comment on this line
changes-comment-placeholder = Comment for the agent
changes-comment-save = Save
changes-comment-cancel = Cancel
changes-comment-remove = Remove
changes-send-review = Send review ({ $n })
tasks-none = No background tasks
tasks-running = Running
tasks-finished = Finished
tasks-failed = Failed
tasks-stopped = Stopped
tasks-no-output-yet = No output yet
tasks-no-output = No output captured.
term-exited = [the shell ended: press any key for a new one]
orch-agent = Main agent
orch-agent-next = Applies the next time the orchestrator starts
orch-restart = Restart orchestrator now
orch-workers = Workers
orch-workers-auto = Same as orchestrator
orch-lean = Lean agents (Moe's MCPs only)
orch-reviewers = Reviewers
orch-reviewers-auto = Same engine, Sonnet on Claude
role-worker = Worker
role-reviewer = Reviewer
set-default-engine = Agent for new chats
set-default-engine-hint = The agent a new chat starts with.
set-role-engines = Agents and models
set-role-engines-hint = What each role uses. A project can change it on its board.
set-cli-status = Installed agents (CLI)
set-cli-found = Installed
set-cli-missing = Not found
set-account-none = Not signed in
set-account-add = Add account
set-account-signin = Sign in
set-account-remove = Remove
set-account-default = Default
model-default = Orchestrator's choice
ctx-window = Context window
ctx-send-hint = Send a message to see context usage.
limits-title = Usage limits
limits-5h = 5-hour session
limits-7d = Weekly (7d)
limits-7d-opus = Weekly · Opus
limits-7d-sonnet = Weekly · Sonnet
limits-resets-in = resets in { $t }
err-rate-limit = Usage limit reached
err-connection = Connection error
err-context = Conversation too long for the model: run /compact, or rewind further back
err-generic = Something went wrong
sel-count = { $n ->
    [one] 1 selected
   *[other] { $n } selected
    }
sel-clear = Clear selection
set-copy-cmd = Copy command
set-perm-ui = UI
set-perm-board = Board
set-perm-copy = Clipboard
set-perm-read = Read
set-perm-mcp = MCP
set-perm-open = Open
set-perm-exec = Runs programs as you (full access)

owner-scm = Repository
toast-more = +{ $n } more
# Moe's own tools as cards in the conversation
mc-board_add = Card {$n} created
mc-board_add-live = Creating card…
mc-board_move = {$n} moved
mc-board_move-live = Moving {$n}…
mc-board_decide = Decision on {$n}
mc-board_decide-live = Logging decision on {$n}…
mc-board_list = Board read
mc-board_list-live = Reading the board…
mc-board_list-card = Read card {$n}
mc-board_list-card-live = Reading card {$n}…
mc-board_list-all = Read the whole board
mc-board_list-all-live = Reading the whole board…
mc-spawn_worker = Worker started on {$what}
mc-spawn_worker-live = Starting worker on {$what}…
mc-integrate = Integrated {$n}
mc-integrate-live = Integrating {$n}…
mc-send_message = Message sent to {$n} {$what}
mc-send_message-live = Sending message to {$n}…
mc-adr = ADR written
mc-adr-live = Writing ADR…
mc-adr-n = ADR {$n} written
mc-set_base_branch = Base branch set to {$what}
mc-set_base_branch-live = Setting base branch…
mc-start_session = Session started
mc-start_session-live = Starting session…
mc-stop_session = Session {$n} stopped
mc-stop_session-live = Stopping session {$n}…
mc-get_session = Checked session {$n}
mc-get_session-live = Checking session {$n}…
mc-wrap_up = Turn wrapped up
mc-wrap_up-live = Wrapping up…
mc-update_plan = Plan updated · {$done}/{$total}
mc-update_plan-live = Updating plan…
mc-name-board_add = add card
mc-name-board_move = move card
mc-name-board_decide = log decision
mc-name-board_list = read board
mc-name-spawn_worker = start worker
mc-name-integrate = integrate
mc-name-send_message = send message
mc-name-adr = write ADR
mc-name-set_base_branch = set base branch
mc-name-start_session = start session
mc-name-stop_session = stop session
mc-name-get_session = check session
mc-name-wrap_up = wrap up
mc-name-update_plan = update plan
mc-failed = Could not {$what}
mc-moved = {$n} moved
mc-how-sent = {""}
mc-how-steered = (steering)
mc-how-queued = (queued)
mc-how-interrupted = (interrupting)


tray-header = { $n ->
    [one] 1 session running
   *[other] { $n } sessions running
} · { $w }/{ $l } workers{ $g ->
    [0] {""}
   *[other] {" · "}gates { $g }/{ $gl }
    }
tray-idle = No sessions running
tray-needs = Needs you: { $id } { $title }
tray-session-needs = Waiting for you: { $title }
tray-open = Open Moe
tray-quit-all = Quit Moe and all agents…
tray-confirm-title = Quit Moe and stop all agents?
tray-confirm-body = { $n ->
    [one] 1 running turn or worker will be interrupted.
   *[other] { $n } running turns or workers will be interrupted.
} Their cards stay where they are; the leases will expire.
tray-confirm-quit = Quit and stop agents
tray-confirm-cancel = Cancel

tray-detached = { $n ->
    [one] 1 agent running in the background
   *[other] { $n } agents running in the background
    }
tray-quit-app = Quit Moe only (agents keep running)

suggest-example = Explain this project's architecture

set-rules = Rules
set-rules-file = File
set-rules-hint = CLAUDE.md and AGENTS.md, as plain text: global (~/.claude, ~/.codex) and per project.
set-rules-global = Global
set-rules-exists = · exists
set-rules-new = · does not exist yet (created on save)
set-rules-save = Save
set-rules-discard = Discard
set-rules-reload = Reload
set-rules-overwrite = Overwrite
set-rules-conflict = This file changed on disk since you opened it.

perm-by-rule-allow = Allowed by rule { $rule }
perm-by-rule-deny = Denied by rule { $rule }
perm-run = Run this command?
perm-edit = Edit this file?
perm-mcp = Use a connected tool?
perm-always-project = Always in this project
perm-never = Never
set-permissions-page = Permissions
set-permissions-hint = Answer an agent's permission request without asking. A project rule wins over a global one, and deny wins over allow.
set-permissions-global = Global
set-permissions-empty = No rules yet. Use "Always in this project" or "Never" on a permission request.
set-permissions-allow = Allow
set-permissions-deny = Deny
set-permissions-save = Save
set-permissions-cancel = Cancel
set-permissions-edit = Edit
set-permissions-remove = Remove
perm-session-always = Allowed for this session

m-migrate = Migrate to…
m-make-orch = Make orchestrator
m-migrate-orch = Orchestrator only
m-migrate-workers = Active workers
m-migrate-preset-claude = Migrate all to Claude: Opus orchestrator, Sonnet workers
m-migrate-preset-codex = Migrate all to Codex
m-migrate-all = All project sessions
migrated-divider = Migrated from { $from } to { $to }
migrate-permission-expired = Expired on migration
migrate-quota-title = { $agent } quota reached
migrate-quota-body = Move { $n ->
    [one] 1 session
   *[other] { $n } sessions
} to { $to } without losing context?
migrate-quota-btn = Migrate to { $to }

img-dialog-title = Image
img-open = Open
img-download = Download
lightbox-of = of
lightbox-close = Close (Esc)
lightbox-prev = Previous (←)
lightbox-next = Next (→)
lightbox-copy = Copy image

changes-commit = Commit
changes-commit-suggest = Suggest
changes-push = Push
changes-open-pr = Open PR
changes-open-mr = Open MR
changes-stage-all = Stage all
changes-unstage-all = Unstage all
changes-stage-needed = Stage at least one file first.
changes-msg-needed = Enter a commit message first.
changes-base-warn = You are on base branch { $branch }. Click Commit again to confirm.
changes-copy-diff = Copy
changes-select-text = Select text
changes-comment-mode = Comment mode
changes-committed = Committed.
changes-pushed = Pushed.
changes-pr-opened = Opened PR/MR in browser.

set-blast-radius = Impact check in Changes
set-blast-radius-hint = Adds a button that lists the files your edits probably affect.
set-notices = Batch the orchestrator's routine notices
set-notices-hint = Routine updates wait and arrive together, so the orchestrator is woken less often.
set-auto-archive = Tidy up finished agents
set-auto-archive-hint = Agents whose work is done leave the list and come back when needed.
br-btn = Blast Radius
br-title = Blast Radius (heuristic scan)
br-risk-low = Low risk
br-risk-med = Medium risk
br-risk-high = High risk
br-callers = { $n } files that may reference the changes
br-no-callers = No external references matched
br-audit = Run heuristic scan
br-flag-dep = Dependencies changed
br-flag-schema = Schema / migration
br-flag-auth = Auth / security
br-flag-env = Env / config
br-flag-tests = Tests weakened
web-pick = Pick element into composer
web-pick-stop = Cancel element picker
web-picked = Element added to composer
cmd-remember = Save a permanent project rule to .moe/memory.md
cmd-map = Show the project symbol map
mem-usage = Usage: /remember <rule>
mem-saved = Saved to .moe/memory.md
mem-exists = Rule is already in .moe/memory.md
map-title = Project symbol map
map-insert = Insert into composer
map-empty = No symbols found in this folder
panel-design = Design
set-figcraft = Open FigCraft with Moe
set-figcraft-hint = Keeps the Design tab live. Does nothing if FigCraft is not installed.
design-refresh = Refresh
design-open = Open in FigCraft
design-preview = Preview prototype
design-send = Send to agent
design-comments = Comments
design-loading = Loading…
design-empty-page = This page has no top-level layers.
design-no-figcraft = FigCraft is not running and this project has no .figcraft file. Install FigCraft (github.com/storytold/figcraft) and turn on "Start FigCraft with Moe" in Settings.
design-no-cli = FigCraft is not running and figcraft-cli was not found on PATH or in ~/.local/bin.
design-error = Could not read the design: { $error }
design-ref = Design reference: { $doc }, frame "{ $frame }" (node { $id })

panel-resources = Task Manager
res-name = Name
res-cpu = CPU
res-ram = RAM
res-disk = Disk
res-total = Total
res-moe = Moe app
res-jobs = Background tasks
res-terminals = Terminals
res-figcraft = FigCraft
res-strays = Agents left running
res-agent = Agent
res-worktrees = Worktrees
res-apparent = Apparent size: APFS clones share blocks, so the disk holds less than this.
res-measure = Measure sizes
res-measuring = Measuring…
res-builds = Build folders
res-builds-hint = Occupies: the blocks the folder uses, those shared with clones included. Frees: what only it uses and the disk gets back if it is deleted.
res-builds-none = No build folders
res-builds-total = All together, nothing counted twice
res-occupied = Occupies
res-freed = Frees
res-build-project = project folder
res-build-integrate = integrate
res-build-shared = Shared cargo folder
res-reveal = Show in folder
res-cancel = Cancel
res-stop = Stop session
res-stop-title = Stop this session?
res-stop-body = The agent of "{ $title }" and everything it started are stopped. The next message resumes the session.
res-kill = Kill process tree
res-kill-title = Kill this process?
res-kill-body = { $name } (pid { $pid }) and { $count } process(es) in total will be killed. Unsaved work in them is lost.
res-remove = Remove worktree
res-remove-open = The card is not done yet
res-remove-title = Remove this worktree?
res-remove-body = The checkout of card { $card } is deleted, including its build folder. Refused if it has uncommitted changes.
res-removed = Worktree removed
res-remove-failed = Could not remove the worktree: { $error }
design-ref-layer = Design reference: { $doc }, frame "{ $frame }" (node { $fid }), layer "{ $layer }" (node { $id }){ $facts }
design-comment-mode = Comment
design-comment-ph = Comment on the pinned spot…
design-comment-add = Add comment
design-comment-hint = Click the screen to pin a comment
card-design-checked = Checked against the design
card-link-design = Link design…
card-design-changed = Design changed
card-design-compare = Compare
card-design-seen = Design change handled
card-link-design-loading = Loading frames…
card-link-design-title = Link a frame to { $id }
panel-place = Move pane
panel-open-popup = Open as popup
panel-open-tile = Open as tile
panel-to-dock = Move to dock
panel-dock-back = Dock back
file-folder = Folder
file-reveal = Show in folder
file-unreachable = Moe cannot open this path, so the agent may not reach it either.
design-chip-loading = Loading the design…
design-chip-unavailable = Details unavailable, preview only
design-thumb-smaller = Smaller thumbnails (⌘-scroll)
design-thumb-bigger = Bigger thumbnails
design-zoom-in = Zoom in
design-zoom-out = Zoom out
design-zoom-fit = Fit to window (click to reset)
design-zoom-100 = Actual size (100%)
design-comment-reply = Reply
design-comment-reply-ph = Reply…
design-comment-resolve = Resolve
design-comment-reopen = Reopen
design-comment-show-resolved = Resolved
design-zoom-fit-label = Fit

# Autopilot (card #149)
autopilot-settings-title = Autopilot settings
autopilot-section-autopilot = Autopilot
autopilot-section-gate = Consequence gate
autopilot-section-council = Agent council
autopilot-extras = Agent council or consequence gate on
autopilot-on = Autopilot
autopilot-off = Autopilot off
autopilot-tip = Autopilot: Moe integrates ready cards, starts the next inbox card when a worker slot frees and, for Moe's own project, rebuilds and restarts the app at a quiet moment. It only calls you when something needs you. Cards with high friction or irreversible impact wait for you before a worker starts.
autopilot-disk-low = Autopilot paused: low disk
autopilot-disk-low-body = Only { $gb } GB free; no worker starts and nothing integrates until there are { $need } GB.
autopilot-disk-low-body-freed = Only { $gb } GB free ({ $freed } GB of old build targets were just cleaned); no worker starts and nothing integrates until there are { $need } GB.
autopilot-landed = { $n ->
    [one] 1 change landed
   *[other] { $n } changes landed
    }
autopilot-restart-toast = Restarting to apply { $n } changes
autopilot-postpone = Postpone 15 min
autopilot-build-failed = Autopilot: the build failed, Moe was not restarted
sleep-badge = Sleeping until { $at }
sleep-composer = Sleeping until { $at }. Message will be sent at { $at }.
sleep-wake-now = Wake now
set-limit-title = When the plan limit is hit
set-limit-mode = On a usage limit
set-limit-sleep = Sleep and resume
set-limit-migrate = Offer to migrate
set-limit-hint = Pause and resume when the quota resets, or offer to move the work to another account.
loop-blocked = [moe] You sent the same message to { $to } 3 times and it was not delivered; its last reply was: { $reply } Change approach, or ask the user.
loop-needs-you = { $from } keeps sending the same message to { $to }. Sent: { $sent } Reply: { $reply }
limit-asks = { $title } stopped at its round limit and asks: { $question }
needs-you-toast = Needs you
integrate-landed = Card { $n } integrated
integrate-failed = Card { $n } was not integrated

council-form-decided = Decided by the council: { $choice } (tally { $score })
council-form-overrule = Overrule the council
council-allowed = Council allowed this once: { $choice }
council-rejected = Council rejected this: { $choice }
fsd-on = Agent council
fsd-off = Agent council off
fsd-tip = Agent council: three agents (product, engineering, risk) answers the questions that wait for you. Its limit is your plan's. Irreversible or outward-facing actions always stay with you. Needs Autopilot.
fsd-toast-on = Agent council is on
fsd-toast-on-body = From now on the council answers your workers' questions and permission prompts, including the workers already running. Its limit is your plan's usage limit. Shell, network, MCP and irreversible actions still come to you.
fsd-toast-off = Agent council is off
fsd-toast-off-body = Workers' questions and permission prompts come to you again.
fsd-toast-needs-autopilot = Turn Autopilot on too: the agent council only works with it.
council-decisions = Council decisions
council-overturn = Overturn
council-empty = No decisions yet
council-members = Council members
council-role-product = Product
council-role-engineering = Engineering
council-role-risk = Risk
proj-collapse = Collapse
proj-expand = Expand
view-orch = Orchestrator
view-board = Board
slow-io = Slow I/O
slow-io-body = Moe may not work correctly.
slow-io-slowest = Slowest operations
slow-io-row = { $ms } ms · { $n ->
    [one] 1 time
   *[other] { $n } times
    }
set-io-warning = Warn when Moe gets slow
set-io-warning-hint = A small sign in the title bar while Moe's storage is slow.

write-failed = A change could not be saved
write-failed-body = { $what } did not reach the database ({ $error }). The screen shows the new value, but it will be lost on restart.
# Worker personas (card #293)
persona-tip = { $name }: { $character } Lessons learned: { $n }.
# Automatic continue after a transient turn failure (card #458)
retry-reason-slept = the computer went to sleep mid-response
retry-reason-network = a network or connection error
retry-reason-overloaded = the API was overloaded
retry-reason-server = a server error from the API
retry-reason-cut = the response stream was cut off
retry-continue = Your last turn was cut off by { $reason }; continue where you stopped.
retry-notice-exhausted = "{ $title }" was cut off by { $reason } and did not recover after 3 automatic continues in the last hour. It is waiting for you.
retry-notice-chat = "{ $title }" was cut off by { $reason }. Continue it when you are ready.
set-auto-continue = Resume after a hiccup
set-auto-continue-hint = Continues a turn cut short by sleep or a network error, at most 3 times an hour.
lid-warning-title = Moe
lid-warning-body = Agents working: with the lid closed on battery the Mac sleeps. Plug in with an external display or leave the lid open.
set-sign-title = Signature in commits and PRs
set-sign-hint = Applies to every agent Moe starts. None leaves commits and pull requests unsigned.
set-sign-mode = Signature
set-sign-none = None
set-sign-agent = Agent default
set-sign-custom = Custom text
set-sign-commit = Commit trailer
set-sign-commit-hint = Added to the end of each commit message. Only used with Custom text.
set-sign-pr = PR footer
set-sign-pr-hint = Added to the end of each pull request body. Only used with Custom text.
set-sign-limit = Only Claude Code obeys this setting. Codex adds its trailer from a workspace policy set on your ChatGPT account, which Moe cannot change, and Antigravity has no setting for it.
set-sign-project = Signature in { $project }
set-sign-follow = Follow the global setting

# Sidebar top row: the "+" menu (card #492)
new-menu = New…
new-menu-chat = New conversation
new-menu-project = New project (open a folder)
new-menu-folder = Add existing folder

progress-one = { $title }: in progress
progress-many = { $n } in progress
progress-close = Dismiss
set-progress-in-header = Progress in the title bar
set-progress-in-header-hint = Show running tasks as a small item at the top instead of a notice.
watcher-button = Watcher
watcher-command = Watch Pull Request
watcher-paste-ph = Paste a PR URL or owner/repo#123
watcher-triggers = Notify the orchestrator when
watcher-trigger-checks_finished = Checks finish
watcher-trigger-checks_failed = A check fails
watcher-trigger-review = A review or comment arrives
watcher-trigger-closed = The PR is merged or closed
watcher-add = Watch
watcher-pause = Pause
watcher-resume = Resume
watcher-state-watching = watching
watcher-state-fired = fired
watcher-state-paused = paused
watcher-state-ended = ended

# Settings → Remote access (card #546, ADR 0064)
set-remote = Remote
set-remote-page = Remote
set-remote-hint = Lets paired devices reach this Moe through a port on this machine only (127.0.0.1): use an SSH tunnel or Tailscale. It is off every time Moe starts and turns on only after Touch ID or your password.
set-remote-warning = A device with the Control scope can run commands on this machine. Pair only devices you trust.
set-remote-pair = Pair device…
set-remote-conn = Connections
set-remote-accept = Accept connections
set-remote-state-on = Open on { $addr }, only to a device already paired
set-remote-state-off = Only on this computer (127.0.0.1) and only to a device already paired
set-remote-asking = Waiting for Touch ID or your password…
set-remote-was-on = It was on before the last restart. It stays off until you turn it on again.
set-remote-no-device = No device is paired. Pair a device first, then turn it on again.
set-remote-cancelled = Authentication was cancelled. Nothing was turned on.
set-remote-auth-failed = Authentication failed ({ $why }). Nothing was turned on.
set-remote-bind-failed = The port could not be opened ({ $why }). Nothing was turned on.
set-remote-unavailable = Not available in this build yet: it waits for the token in the Keychain and the browser checks.
set-remote-already-on = Already on.
set-remote-devices = Paired devices
set-remote-idle = unused for { $days } days, a device is removed
set-remote-devices-none = No paired devices.
set-remote-scope-control = Control
set-remote-scope-read = Read
set-remote-badge-control = Control
set-remote-badge-read = Read
set-remote-make-read = Change to Read: only follows the sessions and the board
set-remote-make-control = Change to Control: chats, sends files and runs commands
set-remote-seen-never = never connected
set-remote-seen = last access: { $when }
set-remote-ago-now = now
set-remote-ago-min = { $n } min ago
set-remote-ago-h = { $n } h ago
set-remote-ago-yesterday = yesterday
set-remote-ago-days = { $n } days ago
set-remote-revoke = Revoke
set-remote-revoked = Revoked { $name }. Its connection was closed.
set-remote-revoked-last = Revoked { $name }. It was the last device, so connections were turned off.
set-remote-revoke-failed = Could not revoke { $name }.
set-remote-granted = { $name } now has the { $scope } scope.
set-remote-grant-failed = Could not change the scope of { $name }.
set-remote-pair-failed = Pairing could not open ({ $why }).
set-remote-origins = Origins allowed in the browser
set-remote-origins-d = closed by default: with no origin in the list, no browser gets in
set-remote-origins-none = No origin: no browser gets in.
set-remote-origins-edit = Read only here: the list comes from web.conf in Moe's data folder and from MOE_WEB_ORIGINS.
set-pair-title = Pair device
set-pair-hint = The code is valid for 2 minutes and works only once.
set-pair-what = What the device can do
set-pair-control = Control
set-pair-control-d = chats, sends files and runs commands on this machine
set-pair-read = Read
set-pair-read-d = only follows the sessions and the board
set-pair-point = On the device, point the camera or type the code
set-pair-copy = Copy the code
set-pair-expires = expires in { $left }
set-pair-name = Device name
set-pair-name-d = the device gives its own name when it joins
set-pair-none-yet = No device joined yet
set-pair-waiting = waiting for the code
set-pair-done = { $name } joined with the { $scope } scope.
set-pair-expired = The code expired and nothing was paired. Make another code.
set-pair-later = To take the access away later: Settings › Remote › Revoke.
set-pair-cancel = Cancel
set-pair-again = Make another code

# Bots (card #616, ADR 0083)
bot-badge = Bot
bot-moe-about = Code and orchestrator: hands "implement this" to the project's orchestrator, which files the card
bot-fujoshi-about = Conversation only, without the orchestrator's tools
set-bots-title = Bots
set-bots-hint = Write @ and a bot's name at the start of a message in any conversation and it answers right there, with the conversation so far. Moe is the default.
set-bot-builtin = Built in
set-bot-name = Name
set-bot-name-hint = What you type after @, without spaces
set-bot-avatar = Avatar
set-bot-avatar-hint = A letter or an emoji
set-bot-engine = Engine
set-bot-engine-own = The conversation's own
set-bot-account = Account
set-bot-account-default = Default account
set-bot-instructions = Instructions
set-bot-board = Orchestrator access
set-bot-board-hint = Lets the bot send requests to the project's orchestrator, which decides the cards. Off: it only talks.
set-bot-cost = Each reply uses { $engine }, { $account }: it counts on that account's plan.
set-bot-cost-own = Each reply uses the engine and account of the conversation it is called in: it counts on that account's plan.
set-bot-delete = Delete bot
set-bot-add = Add a bot
set-bot-cap = { $n } of { $max } bots of your own
set-bot-error = Could not save the bots: { $why }

# Start from an idea (card #624)
create-title = What do you want to create?
create-sub = Tell your idea in your own words. Moe sets everything up and starts working; you don't need to know how to program.
create-placeholder = For example: a Roblox game where you build an AI
create-examples = Or start from an example:
create-example-roblox = a Roblox game about
create-example-site = a website for
create-example-app = an app for
create-where = It will be saved in
create-change = Change folder
create-see-plan = See the plan
create-plan-title = Here is what Moe will do
create-plan-sub = Nothing is created until you say yes.
create-go = Looks good, start
create-edit = Change the idea
create-exists = There is already a folder named { $name } there. Moe never writes over a folder that exists: pick another place or change the idea.
create-failed = Moe could not create the project: { $reason }
create-working = Setting things up…
create-advanced = Advanced: use a folder you already have
create-menu = Start from an idea
create-hero = Start from an idea
create-needs-idea = Write your idea first.
plan-folder = Create the folder { $folder } and keep a history of every change in it, so you can always go back.
plan-roblox-tools = Set up the tools for a Roblox game: Rojo, a tool that carries the files into Roblox Studio.
plan-roblox-code = Write the first files of the game, ready to open in Roblox Studio.
plan-cards = Open the first tasks on the board and start on the first one.
plan-roblox-you = Ask you to do the few things only you can: install Roblox Studio and connect it. Moe shows each step and checks by itself when it can.
plan-generic-tools = Write a short README with your idea so everyone knows what this is.
plan-start = Start working on the first task.
card-roblox-sync-title = Open the project in Roblox Studio
card-roblox-sync-spec = Make sure the Rojo project in this folder opens in Roblox Studio and the scripts in src/ sync (rojo serve, then Connect in the Rojo plugin). The game idea: { $idea }. Do not change the game yet.
card-roblox-play-title = First playable version
card-roblox-play-spec = Build the smallest version of the idea that a player can try in Studio. The idea: { $idea }. Server code goes in src/server, client code in src/client, shared code in src/shared, all in Luau. Say in plain words how to test it.
card-roblox-polish-title = Make it fun to play
card-roblox-polish-spec = After the first playable version works, improve what the player sees and hears and fix what feels wrong. The idea: { $idea }.
card-generic-shape-title = Draw the shape of the idea
card-generic-shape-spec = Turn the idea into a short list of what it does, in plain words, and ask the user what is unclear. The idea: { $idea }.
card-generic-first-title = First version
card-generic-first-spec = Build the smallest first version of the idea and show how to try it. The idea: { $idea }.
readme-roblox = # { $name }

    A Roblox game. The idea: { $idea }

    ## How to open it in Roblox Studio

    1. Install Roblox Studio (https://create.roblox.com/docs/studio/setup).
    2. Install Rojo (https://rojo.space/docs/v7/getting-started/installation/). This project pins its version in rokit.toml.
    3. Install the Rojo plugin in Studio (https://create.roblox.com/marketplace/asset/13916111004/Rojo).
    4. In this folder, run: rojo serve
    5. Open a new Baseplate place in Roblox Studio, open the Rojo plugin and click Connect.

    The scripts in the src folder now appear inside the game. Edit them here and Studio updates by itself.

    ## What is in here

    - default.project.json: tells Rojo where each folder goes in the game.
    - src/server: code that runs on the server (a Script).
    - src/client: code that runs on each player's computer (a LocalScript).
    - src/shared: code both sides can use (a ModuleScript).

    To make a place file you can open by hand: rojo build -o { $name }.rbxlx
readme-generic = # { $name }

    The idea: { $idea }

    This project was started with Moe.
brief-roblox = I want to create this: { $idea }

    Moe already created the project in { $folder }: a Rojo project for Roblox Studio with Luau code in src/ and a README that explains how to open it. It is a git repository on main with one commit, and these first cards are already open on the board:

    { $cards }

    Take it from here: start on the first card. The user does not know how to program, so talk in plain words, and when something depends on them outside Moe (installing Roblox Studio, turning on the Rojo plugin, testing in the game) say exactly what to click.
brief-generic = I want to create this: { $idea }

    Moe already created the project in { $folder } as a git repository on main, and these first cards are open on the board:

    { $cards }

    Take it from here: start on the first card. The user does not know how to program, so talk in plain words.
setup-studio-title = Install Roblox Studio
setup-studio-body = Roblox Studio is the program where you see and play your game. It is free.
setup-studio-button = Open the download page
setup-studio-done = Roblox Studio is installed
setup-rojo-title = Install Rojo
setup-rojo-body = Rojo carries this project into Roblox Studio. Follow the page, then come back: Moe checks by itself.
setup-rojo-button = Open the install page
setup-rojo-done = Rojo is installed
setup-plugin-title = Turn on the Rojo plugin in Studio
setup-plugin-body = In Roblox Studio, install the Rojo plugin from the page below and press Install. When it is done, tell Moe.
setup-plugin-button = Open the plugin page
setup-plugin-done = The Rojo plugin is ready
setup-serve-title = Start the connection
setup-serve-body = Moe turns this on for you in a terminal tab of its own, which you can see and stop. It checks by itself when it answers.
setup-serve-button = Turn it on for me
setup-serve-done = Ready: Studio can connect now
setup-serve-stop = Stop
setup-serve-running = It is running in a terminal tab of the orchestrator's chat.
setup-serve-copy = Copy the command
setup-serve-no-chat = Moe could not open its terminal yet. Wait a few seconds and try again.
setup-connect-title = Connect in Roblox Studio
setup-connect-body = Open Roblox Studio, open the Rojo plugin and click Connect. Moe cannot see this one: tell it when it is done.
setup-connect-button = Open the Rojo guide
setup-connect-done = Studio is connected
setup-title = What only you can do
setup-i-did-it = I did it
setup-copied = Copied
setup-waiting = Moe is checking by itself…
setup-all-done = Everything is ready: press Play in Studio and try the game.
plain-doing = Doing ({ $n }): { $what }
plain-ready = Ready to test ({ $n }): { $what }
plain-need-you = I need you ({ $n }): { $what }
plain-idle = Nothing is being done right now.
plain-done = { $n } done
plain-details = Details
plain-hide-details = Hide details
status-running = Running
status-ok = Done
status-failed = Failed
status-waiting = Waiting

# Sidebar redesign (card #623)
sb-new = New chat
sb-today = Today
sb-yesterday = Yesterday
sb-week = Last 7 days
sb-older = Earlier
sb-running = { $n ->
    [one] 1 working
   *[other] { $n } working
    }
grp-pinned = Pinned
grp-none = No group
grp-new = New group…
grp-new-title = New group
grp-rename = Rename group
grp-rename-title = Rename group
grp-delete = Delete group
grp-up = Move up
grp-down = Move down
grp-move-to = Move to group
grp-name = Name
grp-save = Save
grp-cancel = Cancel
grp-fold = Fold
grp-unfold = Open
grp-empty = Drop projects here
gcol-all = All
gcol-empty = No projects in this group
gcol-no-pinned = No pinned projects
sb-folders-tip = Other work folders ({ $n })
sb-account-fallback = You
sb-footer-aria = Account menu: { $name }, bot { $bot }
sb-footer-talk = Talk to a bot
sb-footer-archived = Archived ({ $n })
sb-footer-settings = Settings
sb-footer-language = Language
sb-devices = Devices
sb-card-working = working

# Settings → Connect to another Moe (card #604, debug builds only)
set-connect = Connect to another Moe
set-connect-hint = Shows the sessions and the board of a Moe running on another machine. Use the address of an SSH tunnel or a Tailscale port. To run tasks on another machine, use the Machines page.
set-connect-address = Address
set-connect-token = Device token
set-connect-token-placeholder = Empty: use the saved one
set-connect-token-hint = To get a token, run moe-daemon pair on the other machine. It is kept in this computer’s keychain, so you type it only once.
set-connect-go = Connect
set-connect-stop = Disconnect
set-connect-state-none = Not connected
set-connect-state-connecting = Connecting…
set-connect-state-on = Connected to { $addr }
set-connect-state-retry = Connection lost, trying again (attempt { $n })…
set-connect-refused-token = That host did not accept the token. Pair again and enter the new one.
set-connect-refused-protocol = That host speaks another version of the protocol: { $why }
set-connect-refused-other = Could not connect: { $why }
set-connect-sessions = Sessions on that host
set-connect-sessions-none = No sessions.
set-connect-board = Board
set-connect-message = Message
set-connect-send = Send
set-connect-steer = Steer
set-connect-sent = Message sent.
set-connect-steered = Steer sent.
set-connect-unavailable = That is not possible remotely yet.
set-connect-forbidden = This device may only read.
set-connect-notfound = That session or card is not on the host.
set-connect-failed = It did not go through: { $why }
set-connect-forget = Forget this device
set-connect-saved-keychain = Token saved in the system keychain.
set-connect-saved-file = No keychain found: token saved in a private file only you can read.
set-connect-forgotten = Forgotten. Pair this device again to reconnect.
set-connect-store-error = The saved token could not be used: { $why }
set-connect-store-open = the token file is open to other users, so Moe will not use it
token-pair-again = The saved token was not found or was refused. Pair this device again and enter the new token.

# The Chat | Code tabs (card #647)
tab-chat = Chat
tab-code = Code
chats = Chats
chats-empty = No chats yet. Write below to start one.
group-badge-project = Project
group-badge-fujoshi = Chat companion
group-unknown = There is no project called "{ $name }" here.
group-empty-ask = Write what you want from { $name } after its name.
from-chat = from chat { $chat }

# The group chat, like a channel (card #647)
group-placeholder = Talk in { $name }
group-new-chat = a new chat
group-copy = Copy
group-reply = Reply
group-open-code = Open in Code
group-replying = Replying to
group-tools = { $n ->
    [one] used 1 tool
   *[other] used { $n } tools
    }
group-typing-one = { $name } is typing…
group-typing-two = { $a } and { $b } are typing…
group-typing-many = Several are typing…

# What the chat says when a participant cannot answer (card #647)
bot-still-answering = @{ $name } is still answering the last request.
bot-failed = @{ $name }: { $why }
bot-no-answer = no answer
chat-ask-queue-full = { $name } has too many group-chat requests waiting; try again when it has answered some.
chat-ask-no-orchestrator = { $name } has no orchestrator and cannot get one here.
chat-ask-held = The same request to { $name } was repeated too often and was not delivered.
bot-hops-stopped = They stopped after { $n } hand-overs; write again to go on.
bot-same-again = @{ $from } asked @{ $to } the same thing again; stopped.
group-members = Members — { $n }
group-working = Working
group-free = Free
term-unavailable = The terminal is not available on this device.

# Settings: a row only the desktop can serve, on a device that cannot (card #698)
set-native-only = Only available in the Moe desktop app. This device cannot do it.

# Card bundles on the board (card #697, ADR 0095)
bundle-label = Bundle
bundle-progress = { $done }/{ $n } done
bundle-state-todo = To do
bundle-state-done = Done
bundle-state-back = Back in the inbox
bundle-take-out = Take out of bundle
bundle-join = Bundle selected cards
bundle-join-n = Bundle { $n } cards
bundle-join-max = Bundle (up to { $max } cards)
bundle-default-title = Bundle: { $first }
bundle-default-more = { $title } +{ $n }
bundle-open = Details
bundle-collapse = Collapse
bundle-expand = Expand
bundle-detail-title = Bundle { $id }
bundle-detail-spec = Spec
bundle-detail-log = Log
bundle-detail-loading = Loading…
bundle-detail-empty = Nothing logged yet.
bundle-select-tip = Ctrl/⌘-click selects cards to bundle
# Files the agent presents in the chat (card #699)
present-open = Open
present-download = Download
present-download-all = Download all
present-missing = File not found
present-remote = Open and download need this computer to hold the file; connect to the host that owns it to use them here.
present-remote-short = Not available from a remote connection
present-saved = Saved to { $where }
present-save-failed = Could not save { $name }: { $why }
present-open-failed = Could not open { $name }: { $why }
present-loading = Loading…
bundle-refused = Could not change the bundle
bundle-refused-other-bundle = Card { $id } is already in bundle { $other }; take it out of that one first.
bundle-refused-other-project = Card { $id } cannot join bundle { $pack }: it is in another project.
bundle-refused-is-bundle = Card { $id } cannot join bundle { $pack }: it is a bundle itself.
bundle-refused-member = Card { $id } is already a member of bundle { $pack }.
bundle-refused-not-free = Card { $id } cannot join bundle { $pack }: only cards in the inbox with no worker join a bundle.
bundle-refused-parked = Card { $id } cannot join bundle { $pack }: it waits in needs_you for something other than the consequences gate; answer it or move it to the inbox first.
web-read-only = This device can only look. Ask for the control scope on the host to send, attach or move cards.
web-too-many = A message carries at most 8 pictures.
web-bad-picture = Only PNG, JPEG, GIF and WebP pictures up to 8 MB can be attached.
web-bad-file = Files up to 8 MB each and 16 MB in all can be attached; empty files cannot.
web-uploading = A picture is still uploading; try again in a moment.
web-close-screen = Back to the conversation
months-short = jan feb mar apr may jun jul aug sep oct nov dec
sum-read-named = read
sum-edited-named = edited
sum-created-named = created
ask-waiting = Waiting for your answer
ask-other-row = Something else…
ask-position = Question { $position } of { $count }
ask-hint = ↑↓ to choose · Enter to send
ask-hint-multi = ↑↓ to choose · Enter to mark
set-orchestrator-hint = How much the orchestrator decides on its own.
set-sec-advanced = Advanced
set-advanced = Advanced
set-grp-tools = Tools
set-grp-recovery = Reliability
res-empty = Nothing running right now
res-empty-hint = Agents, terminals and helpers you start show up here with what they use.
welcome-open-board = Open the board
welcome-key-board = Board
welcome-key-terminal = Terminal
welcome-key-settings = Settings
welcome-key-folder = Open folder

## run_task: the tasks item under the composer (card #824)
tasks-title = Tasks
tasks-cancel = Cancel
tasks-open-terminal = Open in terminal
tasks-run-running = Running…
tasks-queued = Queued…
tasks-cancelled = Cancelled
tasks-machine = machine
tasks-machine-name = Machine
tasks-remote = remote
tasks-running-n = { $n } running
tasks-slot = slot { $n }
tasks-waiting = { $n } waiting
tasks-ago = { $t } ago
tasks-legend-mine = this session
tasks-legend-others = other sessions
tasks-legend-free = free
tasks-others = { $n } of other sessions
tasks-kind-build = Build
tasks-kind-test = Test
tasks-kind-lint = Lint
tasks-kind-format = Format
tasks-kind-typecheck = Typecheck
tasks-kind-bench = Bench
tasks-kind-bundle = Bundle
tasks-kind-migrate = Migrations
tasks-kind-deploy = Deploy
tasks-kind-other = Other
tasks-queue-running = { $kind } { $running }/{ $cap }
tasks-queue-waiting = { $kind } { $n } waiting
tasks-queue-free = { $kind } free
tasks-ago-s = { $n } s
tasks-ago-min = { $n } min
tasks-ago-h = { $n } h
tasks-why-behind = In the { $queue } queue: { $ord }
tasks-why-behind-of = In the { $queue } queue: { $ord } (behind { $who })
tasks-why-full = Waiting for a { $queue } slot… { $held }/{ $cap }
tasks-why-cpu = Waiting for CPU… load { $load }
tasks-why-ram = Waiting for RAM… { $free } / { $min } GB
tasks-why-disk = Waiting for disk… { $free } / { $need } GB
tasks-why-same-card = Waiting for another task of this card
tasks-why-gate-slot = Waiting for gate slot…
tasks-why-disk-serial = Waiting for another gate (disk)…
tasks-why-jobserver = Waiting for jobserver…
tasks-why-approval = Waiting for your approval…
task-card-more = and { $n } more
task-note-started = { $name } started
task-note-done = { $name } finished in { $time }
task-note-failed = { $name } failed in { $time }
task-note-cancelled = { $name } cancelled after { $time }
set-run-task = Tasks through run_task
set-run-task-hint = Heavy or side-effecting commands (lint, build, test, typecheck, bundle, migrations, deploy) run in Moe's queues through run_task; running one directly in an agent's shell is refused. Off: the tool is gone, nothing is refused, queued tasks are cancelled and their logs removed. A project can opt out with enforce = false in .moe/tasks.toml.

# Settings → Machines (card #917): the computers that run tasks over SSH
set-machines-page = Machines
set-machines = Machines that run tasks
set-machines-hint = Your other computers (devboxes) where Moe may run builds and tests over SSH. They only run tasks: to see the sessions and the board of a Moe on another machine, use Connections. Only you can change this list; agents cannot.
set-machines-none = No machine yet. Everything runs on this computer.
set-machines-add = Add machine
set-machines-name = Name
set-machines-address = SSH address
set-machines-save = Save
set-machines-cancel = Cancel
set-machines-edit = Edit
set-machines-remove = Remove
set-machines-remove-ask = Remove { $name } from the list? Nothing is deleted on that machine.
set-machines-test = Test connection
set-machines-testing = Testing the connection…
set-machines-running = Running now: { $task }
set-machines-queued = Waiting to run: { $task }
set-machines-this-mac = This Mac
set-machines-workers = Workers at once · { $n } running now
set-machines-no-limit = no limit
set-machines-slots = Tasks at once: { $project }
set-machines-ok = It works: connected without a password.
set-machines-tools = git and cargo are installed.
set-machines-no-git = git is missing there: Moe needs it to send the code.
set-machines-no-cargo = cargo is missing there: Rust tasks will not run.
set-machines-free = { $gb } GB free.
set-machines-fail-login = The machine refused the login. Moe connects without a password, so set up an SSH key for it.
set-machines-fail-new = This computer has never connected to that machine. Connect once with ssh in a terminal and accept its key.
set-machines-fail-changed = That machine's identity is not the one this computer knows. Find out why before you use it.
set-machines-fail-address = No machine was found at that address.
set-machines-fail-unreachable = The machine did not accept the connection. Check that it is on and that SSH is running.
set-machines-fail-timeout = The machine took too long to answer. Check that it is on and reachable from here.
set-machines-fail-shell = It connected, but the check could not run there. Moe needs bash on that machine.
set-machines-fail-ssh = Moe could not start ssh on this computer: { $why }
set-machines-fail-other = Could not connect: { $why }
set-machines-bad-name = That name does not work. Use only letters, digits, - and _; “local” means this computer.
set-machines-bad-address = That address does not work. Write it like user@example.com, with no spaces or port.
set-machines-taken = There is already a machine with that name.
set-machines-changed = The file changed in the meantime, so nothing was saved. Check the list and try again.
set-machines-broken = Moe cannot read { $path }, so it will not change it. Fix the file and the list comes back by itself.
set-machines-io = Could not save the list: { $why }

# The new interface (crates/moe-rune, ADR 0135)
rune-sessions = Sessions
rune-pick = Pick a session to open its conversation.
rune-empty = This conversation is still empty.
rune-filter-none = No session here with this filter.
rune-wait-sessions = Still waiting for the list of sessions.
rune-wait-conversation = Still waiting for this conversation.
rune-failed-sessions = The sessions did not load.
rune-failed-conversation = The conversation did not load.
rune-older = Loading older messages…
rune-older-failed = The older messages did not load
rune-picture = Image { $n }
rune-unreadable = The answer has a shape this version cannot read: { $why }
rune-this-computer = This computer
rune-absent = Moe is not open on this computer. This window connects by itself when it opens.
rune-opening-moe = Opening Moe…
act-more = More actions
act-close = Close
act-search-placeholder = Session, project, word or action
act-search-none = Nothing with these words.
act-group-conversation = Conversation
act-group-connection = Connection
act-group-window = Window
act-session-open = Open a session
act-session-open-help = Shows the sessions to pick one by name; Enter opens the conversation.
act-sessions-reload = Reload the sessions
act-sessions-reload-help = Asks for the lists of projects and sessions again.
act-filter-all = All sessions
act-filter-all-help = Shows the whole list, without the archived ones.
act-filter-running = Running sessions
act-filter-running-help = Shows only the sessions with an agent at work.
act-filter-idle = Idle sessions
act-filter-idle-help = Shows only the sessions with no agent working and nothing waiting for you.
act-conversation-latest = Go to the end of the conversation
act-conversation-latest-help = Goes down to the newest message.
act-conversation-reload = Reload the conversation
act-conversation-reload-help = Asks for the messages of the open conversation again.
act-connection-pick = Change the connection
act-connection-pick-help = Takes the keyboard to the list of computers; Enter connects.
act-connection-retry = Connect again
act-connection-retry-help = Tries again a connection that was refused.
act-host-open = Open Moe
act-host-open-help = Opens Moe on this computer when it is closed.
act-search = Search or run
act-search-help = Finds sessions and projects by name, the words of the conversations and any action.
act-help = Help and shortcuts
act-help-help = Shows everything that can be done here, and the shortcuts.
act-no-session = There is no session in the list now.
act-no-conversation = Open a conversation first.
act-at-end = The conversation is already at its end.
act-no-other-connection = This window has only one connection.
act-not-refused = The connection was not refused.
act-not-closed = Moe is already open, or is on another computer.
rune-projects = Projects
rune-actions = Actions
rune-in-talks = In conversations
rune-pinned = Pinned
rune-ungrouped = No group
rune-elsewhere = Other folders
rune-group-empty = No project in this group.
rune-archived = archived
rune-saving = saving
rune-mark-waiting = needs you
rune-mark-working = working
rune-mark-finished = finished
rune-mark-quiet = idle
rune-tab-waiting = { $name } ({ $n })
rune-filter = Choose what the list shows
rune-only-waiting = Waiting
rune-only-running = Running
rune-only-idle = Idle
rune-only-archived = Archived
rune-chats-none = No chats outside the projects.
rune-waiting-none = Nothing is waiting for you.
rune-wait-projects = Still waiting for the list of projects.
rune-failed-projects = The projects did not load. The sessions are listed by folder.
rune-offline = Not connected to Moe. Reconnecting…
rune-search-busy = Searching the conversations…
rune-search-slow = The search in the conversations is taking long.
rune-search-failed = The search in the conversations failed. Try again
rune-search-offline = Not connected: the search goes on when the connection is back.
rune-peek-step = Now: { $step }
rune-peek-files = { $n ->
    [one] 1 file changed
   *[other] { $n } files changed
    }
write-undo = Undo
write-slow = Moe has not confirmed yet
write-not-sent = Not connected to Moe. Nothing was sent.
write-unknown = The connection fell before the answer. Check the list: nothing is sent again by itself.
write-move-session-done = Session moved
write-move-session-failed = The session was not moved
write-move-session-doing = Move the session.
write-move-project-done = Project moved
write-move-project-failed = The project was not moved
write-move-project-doing = Move the project.
write-fold-done = List closed
write-fold-failed = What is open in the list was not saved
write-fold-doing = Save what is open in the list.
write-other-done = Done
write-other-failed = Not done
write-other-doing = Change sent.
why-session-gone = This session no longer exists.
why-project-gone = This project left the list.
why-group-gone = This group no longer exists.
act-filter-waiting = Waiting for you
act-filter-waiting-help = Shows only the sessions that need an answer from you.
act-filter-archived = Archived sessions
act-filter-archived-help = Shows what was archived; you can open and read it.
act-tabs-switch = Switch between Chat and Code
act-tabs-switch-help = Loose chats on one side, projects with their sessions on the other.
act-row-fold = Close or open the row
act-row-fold-help = Closes or opens the group, project or agents of the last row used. In the list, also with ← and →.
act-row-up = Move up
act-row-up-help = Moves up the project or session of the last row used. Dragging works too.
act-row-down = Move down
act-row-down-help = Moves down the project or session of the last row used. Dragging works too.
act-conversation-summary = Conversation summary
act-conversation-summary-help = Shows the state, the current step and the last message. In the list, rest the pointer on the session.
act-nav-back = Back
act-nav-back-help = Goes back to the conversation that was open before.
act-nav-forward = Forward
act-nav-forward-help = Goes to the conversation you came back from.
act-sidebar = Show or hide the sidebar
act-sidebar-help = Gives all the room to the conversation; the main buttons stay in the bar at the top.
act-undo = Undo the last change
act-undo-help = Takes back what the last notice says was done, while it shows.
act-no-back = There is no earlier conversation.
act-no-forward = You did not come back from any conversation.
act-not-here = The order only changes on the computer where Moe runs.
act-no-fold = Pick a row in the list that opens and closes.
act-no-up = Pick a project or session in the list that can still go up.
act-no-down = Pick a project or session in the list that can still go down.
act-nothing-done = There is no change to undo now.
act-group-session = This session
act-session-new = New conversation
act-session-new-help = Starts one in the project of the one that is open; on a project's row, in that project.
act-selection-clear = Clear selection
act-selection-clear-help = Unmarks everything selected in the list.
act-session-rename = Rename
act-session-rename-help = Changes the title in the bar; Return keeps it and Esc gives up.
act-session-fork = Fork
act-session-fork-help = Opens a copy that goes on from here and leaves this one alone.
act-session-copy = Copy as Markdown
act-session-copy-help = Puts the whole text in the clipboard.
act-session-orchestrator = Make orchestrator
act-session-orchestrator-help = It takes care of the project's board and its agents.
act-session-stop = Stop the agent
act-session-stop-help = Interrupts what the agent is doing now; what is written stays.
act-session-select = Select
act-session-select-help = Marks it to archive or delete several at once; again, unmarks it.
act-session-archive = Archive
act-session-archive-help = Takes it off the list and stops the agent. It can be undone.
act-session-unarchive = Unarchive
act-session-unarchive-help = Brings it back to the list.
act-session-delete = Delete
act-session-delete-help = Removes it for good, with its attachments, after asking.
act-folder-open = Open the folder
act-folder-open-help = Uses the last program picked in this window; the first is the file manager.
act-folder-files = File manager
act-folder-files-help = Shows the open project's folder in Finder or the system's own program.
act-folder-terminal = Terminal
act-folder-terminal-help = Opens the project's folder in the terminal.
act-folder-zed = Zed
act-folder-zed-help = Opens the project's folder in Zed.
act-folder-code = Visual Studio Code
act-folder-code-help = Opens the project's folder in Visual Studio Code.
act-folder-cursor = Cursor
act-folder-cursor-help = Opens the project's folder in Cursor.
act-starting = A new conversation is already being opened.
act-only-one = It can only be done to one session at a time.
act-not-working = The agent is already stopped.
act-archived = It is already archived.
act-not-archived = It is not archived.
act-no-selection = Nothing is selected.
act-only-here = It can only be done on the computer where Moe runs.
ask-cancel = Cancel
ask-delete = Delete “{ $title }”?
ask-delete-many = Delete { $n } sessions?
ask-delete-lost = { $n ->
    [one] The whole conversation and its attachments are deleted for good, and the agent stops. It cannot be undone. To only take it off the list, archive it.
   *[other] The whole conversations and their attachments are deleted for good, and the agents stop. It cannot be undone. To only take them off the list, archive them.
    }
ask-replace = Replace the orchestrator?
ask-replace-lost = This project already has one: “{ $old }”. It stops and is archived, and “{ $new }” takes its place.
ask-replace-yes = Replace
write-new-done = Conversation opened
write-new-failed = The new conversation was not opened
write-new-doing = Open a new conversation.
write-fork-done = Session forked
write-fork-failed = The session was not forked
write-fork-doing = Fork the session.
write-copy-done = Conversation copied as Markdown
write-copy-failed = The conversation was not copied
write-copy-doing = Copy the conversation.
write-rename-done = Renamed
write-rename-failed = It was not renamed
write-rename-doing = Rename the session.
write-archive-done = Archived
write-archive-failed = It was not archived
write-archive-doing = Archive.
write-unarchive-done = Back in the list
write-unarchive-failed = It did not go back to the list
write-unarchive-doing = Unarchive.
write-delete-done = Deleted
write-delete-failed = It was not deleted
write-delete-doing = Delete.
write-promote-done = It is now the project's orchestrator
write-promote-failed = It did not become the orchestrator
write-promote-doing = Make orchestrator.
write-stop-done = Agent stopped
write-stop-failed = The agent was not stopped
write-stop-doing = Stop the agent.
write-open-folder-done = Folder opened
write-open-folder-failed = The folder was not opened
write-open-folder-doing = Open the folder.
why-empty-name = The name cannot be empty.
why-folder-gone = The folder no longer exists.
why-no-app = This program is not installed on the computer where Moe runs.
why-not-a-chat = Only an ordinary conversation can become the orchestrator.
why-orchestrator = The project already has an orchestrator.
why-worktree = This is an agent's working folder, not a project.

# The board on GitHub (MOE-1160)
gh-changed = from GitHub, @{ $who }: { $what }
gh-comment = from GitHub, @{ $who } commented: { $what }
gh-comment-ignored = from GitHub: @{ $who } commented, but is not one of the people who may change this board
gh-stranger-issue = { $what }: @{ $who } is not one of the people who may change this board, so it does not become a card
gh-not-listed = from GitHub: ignored, @{ $who } is not one of the people who may change this board: { $what }
gh-held = from GitHub: @{ $who } asked for { $what }, but someone is working on this card in Moe; nothing changed
gh-waits = from GitHub: @{ $who }: { $what }. Someone is working on this card in Moe; it is looked at again when the card is free
gh-both-moe = changed on both sides: Moe's is newer and stays; on GitHub, @{ $who } had put { $what }
gh-both-github = changed on both sides: GitHub's, by @{ $who }, is newer and stays; in Moe it was { $what }
gh-private-text = from GitHub: @{ $who } changed the text there; this card's spec is private and did not change: { $what }
gh-private-title = nothing went to GitHub: the title has { $x }
gh-private-spec = the spec did not go to GitHub: it has { $x }
gh-assign-ignored = from GitHub: the issue was assigned to @{ $who }, but by or to someone who may not change this board; ignored
gh-person = with @{ $who }, who took it on GitHub
gh-person-gone = given back: @{ $who } no longer has the issue
gh-person-waits = from GitHub: @{ $who } wants this card, but someone is working on it in Moe; it goes to them when it is free
gh-not-planned = not planned
gh-pull = pull request { $n } was merged
gh-failed = did not go to GitHub: { $error } (next try in { $wait } s)
gh-title = title “{ $x }”
gh-text = text “{ $x }”
gh-lane = column { $x }
gh-urgent = urgent
gh-not-urgent = not urgent
gh-out-count = { $n } cards become issues
gh-out-project = create the GitHub Project with Moe's columns
gh-out-create = create the issue { $title } ({ $what })
gh-out-change = { $title }: { $what }
gh-out-spec = public spec
gh-out-block = Moe's block of the text
gh-out-text = the issue's text put right
gh-back-new = issue { $n } becomes a card: { $title }
private-address = a private network address
private-machine = the name of a private machine
private-email = an e-mail address
private-home = a person's home folder
private-word = a word of your private list
card-person = with { $who }
card-person-tip = This person took the card on GitHub. No worker starts on it.
card-public-spec = Public spec (goes to the issue)
gh-set-title = Board on GitHub
gh-set-hint = Cards become issues and a GitHub Project shows the board, both ways. Off by default. Specs and notes stay here unless you mark a card's spec as public.
gh-set-setup = Set up
gh-set-repo = Repository (owner/repo)
gh-set-number = Number of the GitHub Project (empty: Moe creates one)
gh-set-number-bad = The number of the GitHub Project is only digits.
gh-set-people = People who may change the board from GitHub, besides the owner of the repository
gh-set-preview = See what would go
gh-set-turn-on = Switch on
gh-set-turn-off = Switch off
gh-set-out = From Moe to GitHub
gh-set-back = From GitHub to Moe
gh-set-held = Stays where it is
gh-set-nothing = Nothing
gh-set-wait = Asking GitHub…
gh-set-off = Off. Moe sends nothing of this board.
gh-set-first = On. The first round is on its way.
gh-set-synced = On and up to date.
gh-set-problem = On, but the last round failed: { $error }
why-repository = Write the repository as owner/repo.
why-person = One of the people is not a GitHub user name.
why-private-list = The list of private words is missing. Create the file private-words.txt in Moe's data folder, one word per line, so that nothing private goes out.
why-card-with-person = Somebody took this card on GitHub. It comes back when the issue is no longer assigned to them.
gh-set-reading = Reading how this board goes to GitHub…
gh-set-failed = GitHub or Moe did not answer.
act-no-project = Open a conversation of a project first.
act-github-not-here = This is only changed on the computer where Moe runs.
act-conversation-github = Board on GitHub
act-conversation-github-help = Makes the cards of this project issues of a repository, and shows first what would go.
write-github-done = Board on GitHub: saved
write-github-failed = The board on GitHub was not saved
write-github-doing = The choices for GitHub were sent.
