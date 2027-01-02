# Moe — English

composer-placeholder = Describe a task or ask a question
composer-placeholder-short = Message the agent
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
queue-starting = Waiting for the agent to start
queue-joining = Joins after this step
queue-asleep = Goes at { $at }, when the limit is back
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
this-mac = This Mac
machine-where = Where it runs
machine-both = { $owner } · tasks on { $tasks }
session-owner = Session owner
session-here = { $agent } runs here
tasks-place = Tasks and builds
tasks-here = Builds and tests of the whole project
tasks-far = Can only be changed on that computer
tasks-gone = Not on the list any more
machine-connecting = Connecting…
machine-disconnected = No connection now
machine-list-failed = Its list did not come
set-of-which = Settings of
computer-away = { $name } is not connected. On it, check that Moe is open and that the private network (such as Tailscale) is on.
upload-progress = { $sent } of { $total } · part { $part } of { $parts }
upload-sent = { $size } · sent
upload-cap = up to { $size } per file
web-scope-control = Control
web-scope-read = Read
web-host-up = connected to { $host }
web-host-down = no link to { $host }
review = Review
subagents = Mates · { $n }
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
set-grp-flow = Issues and autopilot
set-general = General
set-about = About
set-appearance = Appearance
set-appearance-system = System
set-appearance-light = Light
set-appearance-dark = Dark
set-chat-style = Style
set-chat-style-hint = How the chat of a session is drawn. Antigravity is rounder and roomier. Moe shows each step in a box of its own, with the code and the output in sight.
set-chat-style-claude = Claude
set-chat-style-antigravity = Antigravity
set-chat-style-moe = Moe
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
set-push-hint = Off while empty. Sends only "MOE-7 short title — precisa de você" (the issue's code, with the project's letters, then its title, cut at 60 characters) for issues that need you, and one line a day on how many landed; never spec, code or notes.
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
lane-older = { $n } older issues are not shown here
archived-n = Archived · { $n }
bar-name = Open conversation
bar-notices = What Moe has to say
bar-tools = Tools of this page
bar-plugins = Plugins
changed-n = { $n ->
    [one] 1 file changed
   *[other] { $n } files changed
}
changed-review = Review
art-note = Comment on this
art-note-send = Send the comment to the agent
art-note-said = About "{ $title }": { $note }
art-go = Go ahead
art-go-help = Tells the agent that this is approved. What is written goes with it.
art-go-said = I approve "{ $title }". Go ahead.
art-go-with = I approve "{ $title }". Go ahead, with this: { $note }
# A plan: nothing of it starts before the person answers.
art-plan = Plan
art-plan-waits = Waits for you
art-plan-approved = Approved
art-plan-later = Left for later
art-plan-replaced = Changed
art-plan-change = Change something or ask
art-plan-issue = Issue { $code }
art-plan-issue-open = Open the issue
card-parts = Parts
art-plan-recommended = Recommended
art-plan-picked = What I picked:
art-plan-unpicked = (I did not pick)
art-plan-nothing-yet = Nothing starts before your yes.
art-plan-start = Start
art-plan-start-issue = Start { $code }
art-plan-start-help = The work starts, and you accept what the plan says under Impact. What is written goes with it.
art-plan-start-said = Start{ $what }.
art-plan-start-with = Start{ $what }. With this: { $note }
art-plan-no = Not now
art-plan-no-help = Nothing of this plan starts. You can approve it later.
art-plan-no-said = Not now{ $what }. Start nothing of this plan.
art-plan-no-with = Not now{ $what }. Start nothing of this plan. { $note }
art-plan-newer = This plan changed after this version.
art-plan-newer-open = See the new version
art-plan-was-approved = You approved it at { $time }.
art-plan-was-approved-said = You approved it at { $time }, in these words: "{ $said }"
art-plan-was-later = You left it for later at { $time }. Nothing of it started.
art-plan-was-later-said = You left it for later at { $time }, in these words: "{ $said }". Nothing of it started.
# What stays on the card when the person accepts its consequences.
card-accepted = You accepted the consequences.
draft-parts-done = Every part is done.
plan-accepted = You approved the plan "{ $title }".
plan-accepted-said = You approved the plan "{ $title }" in these words: "{ $said }"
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
    [one] called { $n } Mate
   *[other] called { $n } Mates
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
sum-interrupted = { $n } interrupted
sum-unanswered = { $n } with no answer
perm-default = Manual
perm-acceptEdits = Accept edits
perm-plan = Plan
perm-auto = Auto
perm-bypassPermissions = Bypass permissions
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
verb-wrote = Wrote
verb-wrote-live = Writing
verb-wrote-failed = Failed to write
# What came of a step, at the end of its line (style Moe).
step-lines = { $n ->
    [one] 1 line
   *[other] { $n } lines
}
step-files = { $n ->
    [0] Nothing found
    [one] 1 file
   *[other] { $n } files
}
step-found = { $files ->
    [0] Nothing found
    [one] { $n } in 1 file
   *[other] { $n } in { $files } files
}
step-more-lines = { $n ->
    [one] Show 1 more line
   *[other] Show { $n } more lines
}
step-began = Began
step-lost = No answer
step-lost-hint = It stopped answering before its end. Nobody knows how it ended.
step-interrupted = Interrupted
step-waits = Waits for you
step-turn = working for { $time }
verb-ran = Ran
verb-typed = In the terminal
term-open-tab = Open this tab in the Terminal
verb-ran-live = Running
verb-ran-failed = Failed to run
verb-agent = Mate ended
verb-agent-live = Mate at work on
verb-agent-failed = Mate failed at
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
compacting-leaving = Writing down all that { $to } needs to go on…
compacted-leaving = The whole context was written down for { $to }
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
lane-draft = Draft
card-part-of = Part of { $of }
lane-inbox = Inbox
lane-building = Building
lane-validating = Validating
lane-needs_you = Needs you
lane-paused = Paused
lane-ready = Ready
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
consequences-gate-tip = An issue whose consequences score 4 or 5 on any axis, or that cannot be undone, waits in Needs you before a worker starts.
card-move = Move to
card-click-open = Click to open
m-board = Project Board
m-restart = Restart Moe
sys-orchestrator = Orchestrator instructions
sys-worker = Card brief
board-empty = No issues yet
board-empty-hint = Ask in your own words, in the bar of this page. The orchestrator makes issues of it, puts agents to work and calls you only when it must.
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
lane-empty-paused = Put an issue here to set it aside. Nothing starts it again by itself.
lane-empty-done = Merged and verified.
worker-starting = starting
worker-working = working
worker-working-for = working for { $m } min
worker-idle = stopped
worker-minutes = { $m } min
worker-hours = { $h } h
worker-days = { $d } d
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
orch-empty-sub = Tell it what you want in this project. It plans the work, splits it into issues and puts agents on them.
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
orch-agent-next = Applies the next time the orchestrator starts
orch-restart = Restart orchestrator now
orch-workers = Executors
orch-lean = Lean agents (Moe's MCPs only)
orch-reviewers = Reviewers
role-worker = Executor
role-reviewer = Reviewer
review-adversary = Adversary
review-not-kept = The round of the review could not be saved, so nobody was called. Move the issue to validating again.
review-nobody = Nobody could review the change: two reviewers ended with no verdict. Move it to validating to try again, or read it yourself.
review-round-ended = Round { $n } of the review ended: { $how }
review-end-approved = approved
review-end-changes = changes were asked for
review-end-refused = the way was refused, and the issue is a draft again
review-end-person = no agreement, it is your decision now
review-end-failed = nobody could review it
review-two-sides = { $n } rounds of review ended with no agreement, and it is your decision.
    The review says: { $review }
    Who made it says: { $made }
review-said-nothing = nothing was said
review-adversary-asked = The next round also has an adversary, asked for by an agent
review-ask-member = I want { $member } in the review of this issue: { $why } Mark it on the issue if you agree. With no answer the common review goes on.
set-default-engine = Agent for new chats
set-default-engine-hint = The agent a new chat starts with.
set-grades = What each profile means
set-grades-hint = Change a model here and everything that uses the profile changes with it.
set-grades-same = On { $engine } the four profiles use the same model.
grade-spare = reserve
grade-spare-none = none
grade-lite = Lite
grade-lite-hint = Searches and reads.
grade-normal = Normal
grade-normal-hint = Does what is already well explained.
grade-hard = Hard
grade-hard-hint = Delicate work and design.
grade-extreme = Extreme
grade-extreme-hint = What Hard did not solve.
set-cli-status = Installed agents (CLI)
set-cli-found = Installed
set-cli-missing = Not found
set-account-none = Not signed in
set-account-add = Add account
set-account-signin = Sign in
set-account-remove = Remove
set-account-default = Default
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
err-agent-exited = The agent closed before it finished.
err-limit-back = Back at { $at }.
sel-count = { $n ->
    [one] 1 selected
   *[other] { $n } selected
    }
sel-clear = Clear selection
set-copy-cmd = Copy command
set-perm-ui = UI
set-perm-board = Issues
set-perm-copy = Clipboard
set-perm-read = Read
set-perm-mcp = MCP
set-perm-open = Open
set-perm-exec = Runs programs as you (full access)

owner-scm = Repository
toast-more = +{ $n } more
# Moe's own tools as cards in the conversation
mc-board_add = Issue {$n} created
mc-board_add-live = Creating issue…
mc-board_move = {$n} moved
mc-board_move-live = Moving {$n}…
mc-board_comment = Comment on {$n}
mc-board_comment-live = Commenting on {$n}…
mc-board_decide = Decision on {$n}
mc-board_decide-live = Logging decision on {$n}…
mc-board_list = Board read
mc-board_list-live = Reading the board…
mc-board_list-card = Read issue {$n}
mc-board_list-card-live = Reading issue {$n}…
mc-board_list-all = Read the whole board
mc-board_list-all-live = Reading the whole board…
mc-spawn_worker = Executor started on {$what}
mc-spawn_worker-live = Starting an Executor on {$what}…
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
mc-name-board_add = add issue
mc-name-board_move = move issue
mc-name-board_comment = comment
mc-name-board_decide = log decision
mc-name-board_list = read board
mc-name-spawn_worker = start an Executor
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
} Their issues stay where they are; the leases will expire.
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
m-migrate-workers = Active Executors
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
br-title = Blast Radius
br-risk-low = Low risk
br-risk-med = Medium risk
br-risk-high = High risk
br-callers = { $n ->
    [one] 1 file has the same words as what changed
   *[other] { $n } files have the same words as what changed
    }
br-no-callers = No other file has the same words as what changed.
br-users = { $n ->
    [one] 1 other file uses what changed, not counting tests
   *[other] { $n } other files use what changed, not counting tests
    }
br-no-users = Tests aside, no other file uses what changed, as far as the map sees.
br-words = This compares words and may point to files that have nothing to do with it. The map of symbols shows who really uses it.
br-map = Open the map of symbols
br-used = { $name } is used by
br-rest = And { $n } more (tests: { $tests }, maybe: { $maybe })
br-free = Nobody else uses: { $names }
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
design-refresh = Refresh
design-preview = Preview prototype
design-send = Send to agent
design-comments = Comments
design-loading = Loading…
design-files = Design files
design-no-files = This project has no .figcraft file.
design-file-open = Open
design-save = Save to project
design-save-copy = Save a copy
design-drawn-by = { $who } draws · { $file }
design-whole = Open in Views, on the whole page
design-download = Download the editor ({ $mb } MB)
design-no-server = FigCraft has no server for an Intel Mac or for this system.
design-no-door = Turn on remote access on this computer, or open Moe in a browser.
write-design-install-done = Editor downloaded
write-design-install-failed = The editor was not downloaded
write-design-install-doing = Downloading the editor.
write-design-open-done = Design opened
write-design-open-failed = The design did not open
write-design-open-doing = Opening the design.
write-design-save-done = Saved to the project
write-design-save-failed = Not saved
write-design-save-doing = Saving the design.
why-design-changed = The file changed on disk after the editor opened it. Nothing was written.
why-design-app-newer = The FigCraft installed here is newer than the editor. Save a copy.
why-design-editor = The design editor is not complete on this computer.
why-design-through = Designs do not open through another computer yet.
design-empty-page = This page has no top-level layers.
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
res-remove-open = The issue is not done yet
res-remove-title = Remove this worktree?
res-remove-body = The checkout of issue { $card } is deleted, including its build folder. Refused if it has uncommitted changes.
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
autopilot-tip = Autopilot: Moe integrates ready issues, with the queue on, starts the next issue when a worker slot frees and, for Moe's own project, rebuilds and restarts the app at a quiet moment. It only calls you when something needs you. Issues with high friction or irreversible impact wait for you before a worker starts.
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
integrate-landed = Issue { $n } integrated
integrate-failed = Issue { $n } was not integrated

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
set-remote = Remote access
set-remote-page = Remote access
set-remote-hint = Lets paired devices reach this Moe through a port on this machine only (127.0.0.1): use an SSH tunnel or Tailscale. It is off every time Moe starts and turns on only after Touch ID or your password.
set-remote-warning = A device with the Control scope can run commands on this machine. Pair only devices you trust.
set-remote-pair = Pair device…
set-remote-conn = Connections
set-remote-accept = Accept connections
set-remote-state-on = Open on { $addr }, only to a device already paired
set-remote-state-off = Only on this computer (127.0.0.1) and only to a device already paired
set-remote-asking = Waiting for Touch ID or your password…
set-through-trying = Connecting…
set-through-problem = This computer does not reach { $machine }. Check that { $machine } is on and that the private network here (Tailscale, for example) is active. Moe tries again by itself. Detail: { $why }.
set-through-stopped = Stopped: { $why }. Turn it off and on to pair again.
set-remote-was-on = It was on before the last restart. It stays off until you turn it on again.
set-remote-no-device = No device is paired. Pair a device first, then turn it on again.
set-remote-cancelled = Authentication was cancelled. Nothing was turned on.
set-remote-auth-failed = Authentication failed ({ $why }). Nothing was turned on.
set-remote-bind-failed = The port could not be opened ({ $why }). Nothing was turned on.
set-remote-unavailable = Not available in this build yet: it waits for the token in the Keychain and the browser checks.
set-remote-already-on = Already on.
set-remote-devices = Paired devices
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
set-remote-revoke = Remove
set-remote-revoked = Removed { $name }. Its connection was closed.
set-remote-revoked-last = Removed { $name }. It was the last device, so connections were turned off.
set-remote-revoke-failed = Could not remove { $name }.
set-remote-granted = { $name } now has the { $scope } scope.
set-remote-grant-failed = Could not change the scope of { $name }.
set-remote-pair-failed = Pairing could not open ({ $why }).
set-remote-origins = Origins allowed in the browser
set-remote-origins-d = closed by default: with no origin in the list, no browser gets in
set-remote-origins-none = No origin: no browser gets in.
set-remote-origins-edit = Read only here: the list comes from web.conf in Moe's data folder and from MOE_WEB_ORIGINS.
set-pair-what = What the device can do
set-pair-open = Point the phone's camera, or open the address, and type the code
set-phone-title = On a phone
set-phone-hint = It needs Tailscale, with the same account, on this computer and on the phone. Nobody outside of your network gets here, and Tailscale encrypts the way.
set-phone-1 = 1. In this computer's Terminal, only once:
set-phone-2 = 2. Paste the address it showed:
set-phone-3 = 3. Pair a device, up here, and turn on "Accept connections". On the phone's page, "Add to Home Screen" makes Moe an app.
set-phone-at = Address of this Moe on the phone
set-phone-use = Use this address
set-pair-point = On the device, point the camera or type the code
set-pair-copy = Copy the code
set-pair-expires = expires in { $left }
set-pair-name = Device name
set-pair-name-d = the device gives its own name when it joins
set-pair-none-yet = No device joined yet
set-pair-waiting = waiting for the code
set-pair-done = { $name } joined with the { $scope } scope.
set-pair-expired = The code expired and nothing was paired. Make another code.
set-pair-later = To take the access away later: Settings › Devices › Remove.
set-pair-cancel = Cancel
set-pair-again = Make another code

# Bots (card #616, ADR 0083)
bot-badge = Bot
agent-badge = Agent
bot-moe-about = Code and orchestrator: hands "implement this" to the project's orchestrator, which files the issue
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
set-bot-board-hint = Lets the bot send requests to the project's orchestrator, which decides the issues. Off: it only talks.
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

    Moe already created the project in { $folder }: a Rojo project for Roblox Studio with Luau code in src/ and a README that explains how to open it. It is a git repository on main with one commit, and these first issues are already open on the board:

    { $cards }

    Take it from here: start on the first issue. The user does not know how to program, so talk in plain words, and when something depends on them outside Moe (installing Roblox Studio, turning on the Rojo plugin, testing in the game) say exactly what to click.
brief-generic = I want to create this: { $idea }

    Moe already created the project in { $folder } as a git repository on main, and these first issues are open on the board:

    { $cards }

    Take it from here: start on the first issue. The user does not know how to program, so talk in plain words.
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
plain-done = { $n ->
    [one] { $n } issue done
   *[other] { $n } issues done
}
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
set-connect-hint = Shows the sessions and the board of a Moe running on another machine. Use the address of an SSH tunnel or a Tailscale port. To run builds and tests on another machine, add it above.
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
set-connect-notfound = That session or issue is not on the host.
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
ui-reply-drop = Cancel the reply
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
turn-cut = The agent stopped in the middle of this answer: Moe or the computer closed suddenly. Send another message, and it goes on from here.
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
bundle-join = Bundle selected issues
bundle-join-n = Bundle { $n } issues
bundle-join-max = Bundle (up to { $max } issues)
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
bundle-select-tip = Ctrl/⌘-click selects issues to bundle
# Files the agent presents in the chat (card #699)
present-open = Open
present-download = Download
present-download-all = Download all
view-steps = { $n ->
    [one] { $n } step
   *[other] { $n } steps
}
view-passed = { $n } passed
view-failed = { $n } failed
view-reported = { $who } reports this; Moe did not run it
view-step-passed = Passed
view-step-failed = Failed
present-missing = File not found
present-remote = Open and download need this computer to hold the file; connect to the host that owns it to use them here.
present-remote-short = Not available from a remote connection
present-saved = Saved to { $where }
present-save-failed = Could not save { $name }: { $why }
present-open-failed = Could not open { $name }: { $why }
present-loading = Loading…
bundle-refused = Could not change the bundle
bundle-refused-other-bundle = Issue { $id } is already in bundle { $other }; take it out of that one first.
bundle-refused-other-project = Issue { $id } cannot join bundle { $pack }: it is in another project.
bundle-refused-is-bundle = Issue { $id } cannot join bundle { $pack }: it is a bundle itself.
bundle-refused-member = Issue { $id } is already a member of bundle { $pack }.
bundle-refused-not-free = Issue { $id } cannot join bundle { $pack }: only issues in the inbox with no worker join a bundle.
bundle-refused-parked = Issue { $id } cannot join bundle { $pack }: it waits in needs_you for something other than the consequences gate; answer it or move it to the inbox first.
web-read-only = This device can only look. Ask for the control scope on the host to send, attach or move issues.
web-too-many = A message carries at most 8 pictures.
web-bad-picture = Only PNG, JPEG, GIF and WebP pictures up to 8 MB can be attached.
web-bad-file = Files up to 8 MB each and 16 MB in all can be attached; empty files cannot.
web-uploading = A picture is still uploading; try again in a moment.
web-close-screen = Back to the conversation
months-short = jan feb mar apr may jun jul aug sep oct nov dec
weekdays = Monday Tuesday Wednesday Thursday Friday Saturday Sunday
day-today = Today
day-yesterday = Yesterday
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
set-grp-talks = Conversations
set-move-conversations = Move conversations to another computer
set-move-conversations-hint = A conversation goes whole, or with a summary, to another computer of your account that has the same project, and goes on there. Off, none leaves this one or comes to it; what already moved stays where it is.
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
tasks-why-same-card = Waiting for another task of this issue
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
set-script-only = Claude and Codex with only the script
set-script-only-hint = The agent works with a single tool, the script, and each file read, edit and command shows as a step. Its own shell and edits are gone. With Claude, connectors on the internet or of the claude.ai account do not work. With Codex, its sandbox is gone: Moe asks for permission, by the mode of the conversation. A conversation that already exists passes to the script with its next message, and its own menu (⋯) changes only that one.

# Settings → Machines (card #917): the computers that run tasks over SSH
set-machines-page = Machines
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
set-machines-workers = Executors at once · { $n } running now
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

# The new interface (crates/moe-ui, ADR 0135)
ui-sessions = Sessions
ui-pick = Pick a session to open its conversation.
ui-empty = This conversation is still empty.
ui-filter-none = No session here with this filter.
ui-wait-sessions = Still waiting for the list of sessions.
ui-wait-conversation = Still waiting for this conversation.
ui-failed-sessions = The sessions did not load.
ui-failed-conversation = The conversation did not load.
ui-older = Loading older messages…
ui-older-failed = The older messages did not load
ui-picture = Image { $n }
ui-unreadable = The answer has a shape this version cannot read: { $why }
ui-this-computer = This computer
ui-absent = Moe is not open on this computer. This window connects by itself when it opens.
ui-opening-moe = Opening Moe…
act-more = More actions
act-cancel = Cancel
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
act-conversation-latest = Go to the end
act-conversation-latest-help = Goes down to the newest message.
act-conversation-reload = Reload the conversation
act-conversation-reload-help = Asks for the messages of the open conversation again.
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
act-not-refused = The connection was not refused.
act-not-closed = Moe is already open, or is on another computer.
ui-projects = Projects
ui-actions = Actions
ui-in-talks = In conversations
ui-pinned = Pinned
ui-ungrouped = No group
ui-elsewhere = Other folders
ui-group-empty = No project in this group.
ui-archived = archived
ui-failed-mark = failed
ui-saving = saving
ui-mark-waiting = needs you
ui-mark-working = working
ui-mark-finished = finished
ui-mark-quiet = idle
ui-tab-waiting = { $name } ({ $n })
ui-filter = Choose what the list shows
ui-only-waiting = Waiting
ui-only-running = Running
ui-only-idle = Idle
ui-only-archived = Archived
ui-chats-none = No chats outside the projects.
ui-waiting-none = Nothing is waiting for you.
ui-wait-projects = Still waiting for the list of projects.
ui-failed-projects = The projects did not load. The sessions are listed by folder.
ui-offline = Not connected to Moe. Reconnecting…
ui-search-busy = Searching the conversations…
ui-search-slow = The search in the conversations is taking long.
ui-search-failed = The search in the conversations failed. Try again
ui-search-offline = Not connected: the search goes on when the connection is back.
ui-peek-step = Now: { $step }
ui-peek-files = { $n ->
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
act-only-claude = Only a conversation with Claude or Codex has the script.
act-only-one =It can only be done to one session at a time.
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
ask-stops = Stop what runs in the background?
ask-stops-lost = The agent left this running, and it stops when its tools change:
ask-stops-yes = Stop and change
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
ui-more-actions = More actions
ui-icon-hint = The icon shows in the current app. Here the project still shows its initial.
proj-code = Issue code
proj-code-hint = 2 to 5 letters, like EXA in EXA-12. The issues keep their numbers.
ui-branches-wait = Reading the branches of the folder.
ui-branches-failed = The branches were not read
ui-branches-none = This folder has no branches.
ui-notices-wait = Reading the notices.
ui-notices-failed = The notices were not read
ui-notices-none = No notices yet.
ui-notice-close = Dismiss the notice
act-group-project = Projects and groups
act-project-new = New project (open a folder)
act-project-new-help = Picks a folder, puts it in the list and opens its orchestrator.
act-project-add = Add existing folder
act-project-add-help = Puts a folder in the list, without starting anything in it.
act-project-move = Move to group…
act-project-move-help = Picks the part of the list the project is in, as dragging does.
act-project-edit = Edit project…
act-project-edit-help = Changes the name, the icon and the issue code.
act-project-branch = Switch branch…
act-project-branch-help = Picks another branch of the project's folder.
act-project-orchestrator = Open orchestrator
act-project-orchestrator-help = Shows the project's orchestrator, and starts it when it is off.
act-project-stop = Stop orchestrator
act-project-stop-help = Stops the orchestrator and keeps its conversation with the archived ones.
act-project-remove = Remove from list
act-project-remove-help = Takes the project off the list. The folder and the sessions stay.
act-group-new = New group…
act-group-new-help = Creates a group to keep projects together in the list.
act-group-rename = Rename group
act-group-rename-help = Changes the name of the group picked in the list.
act-group-up = Move group up
act-group-up-help = Trades places with the group above.
act-group-down = Move group down
act-group-down-help = Trades places with the group below.
act-group-delete = Delete group
act-group-delete-help = Its projects stay in the list, with no group.
act-notices = Notices
act-notices-help = Shows the last notices, also the ones that already left the screen.
act-no-listed = Pick a project in the list first.
act-no-group = Pick a group in the list first.
act-first-group = This group is already the first.
act-last-group = This group is already the last.
act-no-orchestrator = The orchestrator of this project is off.
ask-remove-project = Remove “{ $name }” from the list?
ask-remove-project-lost = The folder and the sessions stay on the computer. To have the project back, add the folder again.
write-add-project-done = Project in the list
write-add-project-failed = The folder was not added
write-add-project-doing = Add the folder to the list.
write-new-project-done = Project opened
write-new-project-failed = The new project was not opened
write-new-project-doing = Open the new project.
write-orchestrator-done = Orchestrator open
write-orchestrator-failed = The orchestrator did not start
write-orchestrator-doing = Start the orchestrator.
write-orchestrator-off-done = Orchestrator off
write-orchestrator-off-failed = The orchestrator was not stopped
write-orchestrator-off-doing = Stop the orchestrator.
write-edit-project-done = Project saved
write-edit-project-failed = The project was not saved
write-edit-project-doing = Save the project.
write-remove-project-done = Project off the list
write-remove-project-failed = The project was not removed
write-remove-project-doing = Remove the project from the list.
write-branch-done = Branch switched
write-branch-failed = The branch was not switched
write-branch-doing = Switch the branch.
write-notice-done = Notice answered
write-notice-failed = The notice was not answered
write-notice-doing = Answer the notice.
write-group-new-done = Group created
write-group-new-failed = The group was not created
write-group-new-doing = Create the group.
write-group-rename-done = Group renamed
write-group-rename-failed = The group was not renamed
write-group-rename-doing = Rename the group.
write-group-delete-done = Group deleted
write-group-delete-failed = The group was not deleted
write-group-delete-doing = Delete the group.
write-group-move-done = Group moved
write-group-move-failed = The group was not moved
write-group-move-doing = Move the group.
why-branch-gone = This branch does not exist anymore.
why-notice-gone = This notice is already gone.
why-name-taken = There is already a group with this name.
why-code-invalid = A code has 2 to 5 letters, from A to Z.
why-code-taken = Another project already uses this code.
why-code-taken-by = { $code } is already the code of { $project }.
why-icon-gone = The icon's file does not exist anymore.
why-needs-window = This only works in the window of the current app.
write-suggestion-done = Suggestion sent
write-suggestion-failed = The suggestion was not sent
write-suggestion-doing = Send the suggestion.
write-plan-done = Answer sent
write-plan-failed = Your answer to the plan was not sent
write-plan-doing = Answer the plan.
composer-label = Message
queue-leaving = Sending
write-answer-done = Answer sent
write-answer-failed = The answer was not sent
write-answer-doing = Answer the agent.
write-model-done = Model changed
write-model-failed = The model was not changed
write-model-doing = Change the model.
write-mode-done = Mode changed
write-mode-failed = The mode was not changed
write-mode-doing = Change the permission mode.
write-migrate-done = Migrating the conversation
write-migrate-failed = The conversation was not migrated
write-migrate-doing = Migrate the conversation to another agent.
# Where the new conversations of a project that is on more than one machine run, and what waits for the one that is off.
act-project-runs-on = Where it runs…
act-project-runs-on-help = Picks the machine where the new conversations of the project start.
act-one-machine = The project is on one machine only
runs-on = New conversations run on
runs-on-hint = The conversations that exist already stay where they are.
write-run-here-done = The new conversations of the project changed machine
write-run-here-failed = The machine of the project was not changed
write-run-here-doing = Change the machine of the project.
waits-title = Waiting for the machine
waits-for = Waits for { $name }
waits-failed-short = Did not start
waits-going = Starting
waits-off = { $name } is not connected
waits-off-about = The new conversations of { $project } run on { $name }. Write what you want: the conversation starts by itself when the connection is back.
waits-failed = The conversation did not start on { $name }
waits-failed-about = What you wrote for { $project } is still here. Try again on { $name }, or run it on another machine.
waits-words = What do you want to ask for?
waits-wait = Wait
waits-again = Try again
waits-here = Run here
waits-on = Run on { $name }
waits-forget = Discard
write-waited-done = The machine is back, and the conversation that waited has started
write-places-done = Task machine changed
write-places-failed = The task machine was not changed
write-places-doing = Change where tasks run.
write-wake-done = Agent awake
write-wake-failed = The agent was not woken
write-wake-doing = Wake the agent.
write-send-done = Message sent
write-send-failed = The message was not sent
write-send-doing = Send the message.
write-start-chat-done = Conversation started
write-start-chat-failed = The conversation was not started
write-start-chat-doing = Start the conversation.
write-create-project-done = Project created
write-create-project-failed = The project was not created
write-create-project-doing = Create the project.
write-cancel-done = Turn interrupted
write-cancel-failed = The turn was not interrupted
write-cancel-doing = Interrupt the turn.
write-clear-done = Conversation cleared
write-clear-failed = The conversation was not cleared
write-clear-doing = Clear the conversation.
write-remember-done = Saved to .moe/memory.md
write-remember-failed = The rule was not saved
write-remember-doing = Save the rule in the project's memory.
ui-offers-commands = Commands
ui-offers-names = Who or what to mention
ui-names-wait = Searching…
ui-names-failed = The search failed: { $why }
ui-map-wait = Reading the symbols of the folder…
ui-map-failed = The symbol map did not come
attach-remove = Remove { $name }
attach-reading = Reading…
write-attach-done = Attached
write-attach-failed = It was not attached
write-attach-doing = Attach it to the message.
why-attach-unreadable = this computer could not read it.
why-attach-empty = the file is empty.
why-attach-large = it has more than 8 MB, the most that goes to another computer.
why-attach-folder = a folder cannot go to another computer. Attach its files.
why-attach-full = the message has all it can carry: 8 files and 16 MB in all, or 32 pictures.
act-attach = Attach files
act-attach-help = Puts files, folders or pictures in the message. Dragging or pasting them does the same.
write-queue-edit-done = Message back in the box
write-queue-edit-failed = The message is still in the queue
write-queue-edit-doing = Bring the message back to the box.
write-queue-remove-done = Message deleted
write-queue-remove-failed = The message was not deleted
write-queue-remove-doing = Delete the queued message.
write-queue-now-done = Message sent
write-queue-now-failed = The message was not sent now
write-queue-now-doing = Send the message into the current turn.
why-queued-gone = It already left the queue.
why-agent-refused = The agent already has it.
why-suggestion-gone = This suggestion was sent already, or is gone.
why-plan-gone = This plan was answered already, or changed. See the new version.
queue-files = { $n ->
    [one] [File]
   *[other] [{ $n } files]
    }

# The board on GitHub (MOE-1160)
gh-changed = from GitHub, @{ $who }: { $what }
gh-comment = from GitHub, @{ $who } commented: { $what }
gh-comment-ignored = from GitHub: @{ $who } commented, but is not one of the people who may change this board
gh-stranger-issue = { $what }: @{ $who } is not one of the people who may change this board, so it does not become an issue
gh-not-listed = from GitHub: ignored, @{ $who } is not one of the people who may change this board: { $what }
gh-held = from GitHub: @{ $who } asked for { $what }, but someone is working on this issue in Moe; nothing changed
gh-waits = from GitHub: @{ $who }: { $what }. Someone is working on this issue in Moe; it is looked at again when the issue is free
gh-both-moe = changed on both sides: Moe's is newer and stays; on GitHub, @{ $who } had put { $what }
gh-both-github = changed on both sides: GitHub's, by @{ $who }, is newer and stays; in Moe it was { $what }
gh-private-text = from GitHub: @{ $who } changed the text there; this issue's spec is private and did not change: { $what }
gh-private-title = nothing went to GitHub: the title has { $x }
gh-private-spec = the spec did not go to GitHub: it has { $x }
gh-assign-ignored = from GitHub: the issue was assigned to @{ $who }, but by or to someone who may not change this board; ignored
gh-person = with @{ $who }, who took it on GitHub
gh-person-gone = given back: @{ $who } no longer has the issue
gh-person-waits = from GitHub: @{ $who } wants this issue, but someone is working on it in Moe; it goes to them when it is free
gh-not-planned = not planned
gh-pull = pull request { $n } was merged
gh-failed = did not go to GitHub: { $error } (next try in { $wait } s)
gh-title = title “{ $x }”
gh-text = text “{ $x }”
gh-lane = column { $x }
gh-urgent = urgent
gh-not-urgent = not urgent
gh-out-count = { $n } issues go to GitHub
gh-out-project = create the GitHub Project with Moe's columns
gh-out-create = create the issue { $title } ({ $what })
gh-out-change = { $title }: { $what }
gh-out-spec = public spec
gh-out-block = Moe's block of the text
gh-out-text = the issue's text put right
gh-back-new = issue { $n } of GitHub comes here: { $title }
private-address = a private network address
private-machine = the name of a private machine
private-email = an e-mail address
private-home = a person's home folder
private-word = a word of your private list
card-person = with { $who }
card-person-tip = This person took the issue on GitHub. No worker starts on it.
card-public-spec = Public spec (goes to the issue)
gh-set-title = Issues on GitHub
gh-set-hint = The issues here become issues of GitHub and a GitHub Project shows the board, both ways. Off by default. Specs and notes stay here unless you mark the spec of one as public.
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
why-card-with-person = Somebody took this issue on GitHub. It comes back when the one on GitHub is no longer assigned to them.
why-card-draft = This issue is a draft. It starts when you approve it.
why-card-has-parts = This issue is made of parts, and each part starts by itself.
gh-set-elsewhere = { $repo } is public and is not the repository of this folder. Everybody would see the issues of this project, so nothing was sent. Use the project's repository or a private one.
gh-set-reading = Reading how this board goes to GitHub…
gh-set-failed = GitHub or Moe did not answer.
act-no-project = Open a conversation of a project first.
act-github-not-here = This is only changed on the computer where Moe runs.
act-conversation-github = Board on GitHub
act-conversation-github-help = Takes the issues of this project to a repository of GitHub, and shows first what would go.
act-conversation-renew = Update the agent
act-conversation-renew-help = The agent of this conversation started in an earlier version of Moe and lacks what changed since. It starts again and keeps its history; the next message reads the whole conversation again, once.
act-agent-is-new = The agent of this conversation is up to date.
agent-renewed = From here on, the agent uses Moe { $to }
act-conversation-script = Use only the script
act-conversation-script-help = The agent trades its own tools for the script, or goes back to them, and keeps its history. The next message reads the whole conversation again, once.
script-from-here = From here on, the agent uses only the script
script-until-here = From here on, the agent uses its own tools
script-stopped = { $said }. Stopped: { $what }
write-script-done = The agent's tools changed
write-script-failed = The agent's tools were not changed
write-script-doing = Change the agent's tools.
write-github-done = Board on GitHub: saved
write-github-failed = The board on GitHub was not saved
write-github-doing = The choices for GitHub were sent.
detail-menu = Detail
act-no-message = There is no message of yours here for that.
act-no-live-run = No task of this conversation is running.
act-no-run = No task of this conversation has a log to read.
act-no-plan = This conversation has no plan and no chapters yet.
act-no-artifact = There is no artifact in the loaded messages.
act-no-picture = There is no picture in the loaded messages.
act-picture-waits = The picture is not here yet.
act-no-file = There is no delivered file in the loaded messages.
act-no-watch = This session waits for no pull request.
act-conversation-find = Find in the conversation or the file
act-conversation-find-help = Looks for the words in what is on the screen, the conversation or a file of the code, and goes from one to the next: Enter goes on, Shift+Enter goes back.
act-conversation-plan = Plan and chapters
act-conversation-plan-help = Shows the agent's steps and takes you to each chapter.
act-detail-normal = Normal detail
act-detail-normal-help = Thoughts and steps stay closed until you open them.
act-detail-thinking = Show thoughts
act-detail-thinking-help = Thoughts stay open and steps stay closed.
act-detail-verbose = Show everything
act-detail-verbose-help = Thoughts and groups of steps stay open.
act-detail-scripts = Show scripts
act-detail-scripts-help = The code of each script and its answer, in place of the steps.
act-message-fork = Fork from here
act-message-fork-help = Opens a copy of the conversation up to this message and leaves the original alone.
act-message-rewind = Rewind to here
act-message-rewind-help = Takes this message and the ones after it out of the conversation; it asks first, and can bring the files back too.
act-message-retry = Try again
act-message-retry-help = Sends the same message to the agent once more.
act-message-edit = Edit message
act-message-edit-help = Copies the message to the text box, for you to change and send.
act-run-output = See the end of the log
act-run-output-help = Shows the last lines of the task, kept up to date while it runs.
act-run-cancel = Cancel task
act-run-cancel-help = Stops the task, or takes it out of the queue.
act-watch-cancel = Stop waiting for the PR
act-watch-cancel-help = The session is no longer told when the pull request changes.
act-artifact-open = Open artifact
act-artifact-open-help = Opens the page or the drawing in the browser.
act-file-open = Open file
act-file-open-help = Opens the file the agent delivered in the system's own program.
act-file-save = Download file
act-file-save-help = Asks where to save the file the agent delivered.
act-files-save = Download all
act-files-save-help = Saves everything the agent delivered together in the Downloads folder.
act-picture-open = See the picture large
act-picture-open-help = Shows the picture over the whole window; the arrows go to the others.
act-picture-copy = Copy picture
act-picture-copy-help = Puts the picture in the clipboard.
act-picture-save = Download picture
act-picture-save-help = Asks where to save the picture.
act-picture-app = Open the picture in another program
act-picture-app-help = Opens the picture in the system's own program.
write-rewind-done = The conversation went back
write-rewind-failed = The conversation did not go back
write-rewind-doing = Take the conversation back.
write-retry-done = Message sent again
write-retry-failed = The message was not sent again
write-retry-doing = Send the message again.
write-edit-done = Message in the text box
write-edit-failed = The message did not come to the text box
write-edit-doing = Bring the message to the text box.
write-artifact-done = Artifact opened
write-artifact-failed = The artifact was not opened
write-artifact-doing = Open the artifact.
write-task-cancel-done = Task cancelled
write-task-cancel-failed = The task was not cancelled
write-task-cancel-doing = Cancel the task.
write-watch-cancel-done = The session no longer waits for the PR
write-watch-cancel-failed = The session still waits for the PR
write-watch-cancel-doing = Stop waiting for the PR.
write-file-open-done = File opened
write-file-open-failed = The file was not opened
write-file-open-doing = Open the file.
write-file-save-done = File saved
write-file-save-failed = The file was not saved
write-file-save-doing = Save the file.
write-picture-copy-done = Picture copied
write-picture-copy-failed = The picture was not copied
write-picture-copy-doing = Copy the picture.
why-message-gone = That message is no longer in the conversation.
why-turn-running = The agent is working. Wait for it to finish, or stop the turn.
why-in-background = The agent left something running in the background, and it would stop with the change. Try again from the menu of the conversation.
why-no-checkpoint = There is no saved copy of the files for this message. Nothing changed; you can still take only the conversation back.
why-artifact-gone = That artifact no longer exists.
why-artifact-kind = Only HTML pages and SVG drawings open in the browser.
why-task-gone = That task is no longer in the list.
why-task-over = That task has ended, or it is one of Moe's own checks.
why-watch-gone = The session was not waiting for that PR any more.
ask-rewind-lost = This message and the ones after it leave the conversation. Its text goes back to the text box.
ask-rewind-files = “Rewind chat and files” also puts the folder back as it was before the message. Moe first keeps a copy of how it is now, and leaves ignored files and the branch history alone.
watch-waiting = Waiting for { $what }
find-before = Previous
find-next = Next
find-failed = The search failed
output-failed = The log did not come
output-cut = The log is longer: this is only its end.
plan-chapters = Chapters
plan-chapters-older = The chapters of older messages show up once those are loaded.
zoom-out = Zoom out
zoom-in = Zoom in
zoom-fit = Fit to the window
act-group-board = Board
act-no-board = Open the board of a project first.
act-no-card = Choose an issue of the board first.
act-card-no-session = No session works on this issue.
act-board-open = Open the board
act-board-open-help = Shows the lanes and the issues of this project.
act-board-details = Details
act-board-details-help = Shows or hides how many workers work, wait and check.
act-board-paused = Open or fold what is paused
act-board-paused-help = The lane of the issues kept for later takes little room while it is folded.
act-card-open = Open the issue
act-card-open-help = Shows what is asked, the notes, the decisions, the consequences and the checks.
act-card-session = Open the session
act-card-session-help = Goes to the conversation of who works on this issue.
board-title = Issues
board-full = { $n ->
    [one] The only slot is in use
   *[other] All { $n } slots are in use
} { $you ->
    [0] {""}
    [one] · 1 waits for you
   *[other] · { $you } wait for you
}
board-stopped = { $n ->
    [one] The queue stopped: its only slot holds an issue that waits for you
   *[other] The queue stopped: its { $n } slots hold issues that wait for you
}
board-limits = { $n }/{ $max } working · { $waiting } in line · { $gates } checking
ui-wait-cards = Still waiting for the issues.
ui-failed-cards = The issues did not load.
ui-wait-card = Still waiting for the rest of this issue.
ui-failed-card = The rest of this issue did not load.
ui-wait-card-log = Still waiting for what happened to this issue.
ui-failed-card-log = What happened to this issue did not load.
card-spec = Request
card-no-spec = No description.
card-note = Note
card-checks = Checks
card-no-checks = No checks yet.
card-decisions = Decisions
card-no-decisions = No decisions yet.
card-history = History
card-no-history = Nothing happened yet.
card-log-gate = Check
card-log-pass = Check
card-log-error = Failure
card-log-decision = Comment
card-log-council = Council
card-log-ack = Consequences accepted
card-log-move = Changed state
card-log-note = Note
card-log-wait = Waiting
card-log-draft = Draft
card-log-created = Created in { $lane }
card-log-edited = You edited the issue.
card-draft-waits = It waits for your yes.
card-draft-approved = You approved it.
card-draft-later = You left it for later.
write-card-move-done = Issue moved
write-card-move-failed = The issue was not moved
write-card-move-doing = Move the issue.
write-card-start-done = Worker starting
write-card-start-failed = The issue did not start
write-card-start-doing = Start the issue.
write-card-held-done = The issue waits for you to accept its consequences
write-card-held-failed = The issue did not start
write-card-held-doing = Start the issue.
write-card-queued-done = Issue in line: it starts when there is room
write-card-queued-failed = The issue did not go in line
write-card-queued-doing = Put the issue in line.
write-card-queue-done = Place in line changed
write-card-queue-failed = The issue kept its place in line
write-card-queue-doing = Change the issue's place in line.
write-card-stop-done = Worker stopped, issue back in the Inbox
write-card-stop-failed = The worker was not stopped
write-card-stop-doing = Stop the worker and give the issue back.
write-card-edit-done = Issue saved
write-card-edit-failed = The issue was not saved
write-card-edit-doing = Save the issue.
write-card-decide-done = Decision recorded
write-card-decide-failed = The decision was not recorded
write-card-decide-doing = Record the decision.
write-card-comment-done = Comment published
write-card-comment-failed = The comment was not published
write-card-comment-doing = Publish the comment.
write-card-talk-retry-done = Asked again
write-card-talk-retry-failed = It could not be tried again
write-card-talk-retry-doing = Try again.
write-card-mark-done = Council mark changed
write-card-mark-failed = The council mark did not change
write-card-mark-doing = Change the council mark.
write-card-accept-done = Consequences accepted
write-card-accept-failed = The consequences were not accepted
write-card-accept-doing = Accept the consequences.
write-card-integrate-done = Integration started
write-card-integrate-failed = The issue was not integrated
write-card-integrate-doing = Integrate the issue.
write-card-refuse-done = Issue refused
write-card-refuse-failed = The issue was not refused
write-card-refuse-doing = Refuse the issue.
write-card-public-done = Issue saved
write-card-public-failed = The issue was not saved
write-card-public-doing = Change whether the request shows on GitHub.
write-card-design-done = Design linked to the issue
write-card-design-failed = The design was not linked to the issue
write-card-design-doing = Link the design to the issue.
write-card-design-seen-done = Design change dealt with
write-card-design-seen-failed = The design change is still open
write-card-design-seen-doing = Mark the design change as dealt with.
write-bundle-new-done = Bundle made
write-bundle-new-failed = The bundle was not made
write-bundle-new-doing = Put the issues in a bundle.
write-bundle-edit-done = Bundle changed
write-bundle-edit-failed = The bundle did not change
write-bundle-edit-doing = Change the issues of the bundle.
why-card-gone = This issue is gone.
why-card-lane = The lane the issue is in does not allow it.
why-card-bundled = This issue is in a bundle. The bundle is what moves.
why-card-deps = One of the dependencies does not exist, is the issue itself or makes a circle.
why-report-pending = Moe is still working out the consequences of this issue. Try again in a moment.
why-orchestrator-only = Only the orchestrator can record this.
why-engine-unknown = This Moe has no such agent.
why-nothing-changed = Nothing changed.
why-no-design = The issue has no linked design.
why-design-closed = Moe only shows the design here. To edit it or comment on it, open the file in Views.
why-card-blocked = Another issue has to finish first.
why-card-has-worker = The issue already has an Executor.
why-card-no-worker = The issue has no Executor.
why-no-room = Every worker place is taken.
why-disk-low = The disk is almost full. Free some space and try again.
why-no-base = The project has no base branch yet. Talk to the orchestrator.
why-queue-off = The line of this project is off.
why-model-engine = Choose the agent of this model too.
why-integrating = Another issue is being integrated. They go one at a time.
why-no-branch = The issue has no branch to integrate.
why-needs-read = This issue is sensitive: the orchestrator has to read the changes first.
why-review-missing = The last review did not approve this issue: it needs another round, or you take it as it is.
why-comments-open = A comment of the review is still open.
why-tests-missing = The tests of this issue did not pass yet.
why-merge-conflict = The changes of this issue conflict with what is already there.
why-checkout = The project's folder is on another branch or has uncommitted changes.
act-board-orchestrator = Open the orchestrator
act-board-orchestrator-help = Shows the conversation of who runs this board, and starts it when it is off.
act-board-ask = Ask for work
act-board-ask-help = Sends what you wrote to the orchestrator, which makes the issues.
board-ask-hint = Ask in your own words: "make it pretty", "login is slow"…
board-ask-hint-short = What needs to be done?
act-card-start = Start
act-card-start-help = Puts a worker on this issue now, or in line when there is no room.
act-card-integrate = Integrate
act-card-integrate-help = Merges the work of this issue into the base branch, after the checks.
act-card-next = Next in line
act-card-next-help = This issue is the first to start when there is room.
act-card-last = End of the line
act-card-last-help = Puts this issue in line, after the others.
act-card-urgent = Urgent
act-card-urgent-help = An urgent issue is at the top of its lane.
act-card-edit = Edit…
act-card-edit-help = Changes the title, the request, the dependencies and the model.
act-card-decide = Comment
act-card-decide-help = Publishes a comment on this issue. Who works on it reads it, and @Conselho calls the council.
act-card-move = Move to…
act-card-move-help = Opens the issue with a button for each lane.
act-card-public = Public request on GitHub
act-card-public-help = The request of this issue goes to the one on GitHub.
act-card-accept = Accept the consequences
act-card-accept-help = The issue stops waiting for you and can start.
act-card-retry = Run the checks again
act-card-retry-help = The last ones did not pass. Runs them all again on the same work.
act-card-stop = Stop and give back
act-card-stop-help = Stops the Executor and gives the issue back to the Inbox.
act-card-no-start = Only an issue in Inbox, Building or Needs you starts, with no worker and in no bundle.
act-card-not-ready = The issue is not ready to integrate.
act-card-no-retry = There is no work of this issue to check now.
act-card-accepted = This issue does not wait for that.
act-card-done = The issue is done.
act-card-not-in-line = The issue is not in line, or is the first already.
act-card-not-inbox = Only an issue of the Inbox goes in line.
act-card-no-issue = This issue has none on GitHub.
ask-card-accept = Accept the consequences of { $code }?
ask-card-accept-lost = The issue stops waiting for you and can start. That you accepted stays recorded on it.
ask-card-stop = Stop the worker of { $code }?
ask-card-stop-lost = What it is doing stops now, and the issue goes to { $lane }.
ask-card-integrate = Integrate { $code }?
ask-card-integrate-lost = The work goes into the base branch after the checks. The lane of the issue says how it ended.
card-title = Title
card-depends = Waits for
card-agent = Agent
card-default = The one of the project
card-edit-fixed = The title and the request do not change now: a worker read them, or the issue is no longer waiting.
card-decide-hint = Comment. @ calls the council
act-card-design = Link a design…
act-card-design-help = Picks a frame of the open design for this issue.
act-card-design-seen = Design change handled
act-card-design-seen-help = Marks that the issue already follows the design as it is now.
act-card-pick = Select
act-card-pick-help = Picks this issue to put together with others in a bundle. ⌘⇧ (or Ctrl+Shift) and a click do the same.
act-card-bundle = Put in a bundle
act-card-bundle-help = Puts this issue and the selected ones together: one worker does them all.
act-card-join = Add the selected ones
act-card-join-help = Puts the selected issues in this bundle.
act-card-take-out = Take out of the bundle
act-card-take-out-help = The issue goes on its own again, in the Inbox.
act-card-no-join = Only an issue in the Inbox, with no worker and in no other bundle, joins a bundle.
act-card-no-bundle = Only a bundle in the Inbox takes issues.
act-card-no-member = The issue is not in a bundle.
act-card-none-picked = Select the issues that go in first.
act-card-bundle-full = A bundle has at most 6 issues.
why-bundle = Only an issue in the Inbox, with no worker and in no other bundle, joins a bundle that is in the Inbox. A bundle has at most 6 issues.
ui-frames-wait = Reading the frames from the design program.
ui-frames-failed = The design program is not open or did not answer

# Panels beside the conversation in the new app (MOE-1221)
write-process-end-done = Process ended
write-process-end-failed = The process did not end
write-process-end-doing = End the process.
write-worktree-done = Worktree removed
write-worktree-failed = The worktree was not removed
write-worktree-doing = Remove the worktree.
write-view-done = Result deleted
write-view-failed = The result was not deleted
write-view-doing = Delete the result.
write-side-done = Message sent beside
write-side-failed = The message beside was not sent
write-side-doing = Send the message beside.
write-comment-done = Comment added
write-comment-failed = The comment was not added
write-comment-doing = Add the comment.
write-comment-reply-done = Reply sent
write-comment-reply-failed = The reply was not sent
write-comment-reply-doing = Send the reply.
write-comment-resolve-done = Comment changed
write-comment-resolve-failed = The comment did not change
write-comment-resolve-doing = Change whether the comment is resolved.
write-prototype-done = Prototype opened
write-prototype-failed = The prototype did not open
write-prototype-doing = Open the prototype.
write-plugin-act-done = The plugin did it
write-plugin-act-failed = The plugin did not do it
write-plugin-act-doing = Press the button of the plugin.
write-port-done = Port open on this computer
write-port-failed = The port did not open
write-port-doing = Open the port on this computer.
write-port-close-done = Port closed
write-port-close-failed = The port did not close
write-port-close-doing = Close the port.
write-process-count = { $done } of { $of } ended
why-process-gone = The process already ended.
why-process-not-ours = Moe did not start this process, or it ends another way: stop its session or close its tab.
why-worktree-gone = The issue has no worktree on this computer any more.
why-card-not-done = Only the worktree of a finished issue can be removed.
why-worktree-dirty = The worktree has changes without a commit.
why-document-gone = This document is no longer open in the design program.
why-plugin-stopped = The plugin is off or stopped after an error.
why-plugin-action-gone = This button is no longer on the plugin's screen.
why-view-gone = The plugin no longer shows this screen.
why-agent-stopped = The agent of this conversation is not running.
why-side-busy = The conversation beside is still answering.
why-empty-message = Write something first.
# MOE-1220: the panes beside the conversation.
act-group-panel = Panels
panels-open = Panels
panels-resize = Resize the panels
act-no-panel = No panel is open.
act-one-panel = Open one more panel first.
act-panel-terminal = Terminal
act-panel-terminal-help = Opens or closes the terminals of this conversation.
act-panel-changes = Changes
act-panel-changes-help = Shows the changed files and what changed in each.
act-panel-tasks = Tasks
act-panel-tasks-help = Shows the tasks of this conversation and of the project.
act-panel-activity = Activity
act-panel-activity-help = Shows what the agent did and used in this conversation.
act-panel-hide = Hide panels
act-panel-hide-help = Puts the panels away without closing any. Again, they come back.
act-panel-dock = With the others
act-panel-dock-help = Puts the panel in the tabs beside the conversation.
act-panel-tile = In its own column
act-panel-tile-help = Puts the panel in a column of its own.
act-panel-popup = Floating
act-panel-popup-help = Lets the panel float over the conversation, to move and resize.
act-panel-split = See all at once
act-panel-split-help = Shows one panel under the other instead of tabs. Again, the tabs come back.
act-panel-close = Close panel
act-panel-close-help = Closes the panel used last.
term-tabs = Terminal tabs
term-screen = Terminal
term-none = No terminal is open in this conversation.
term-failed = The terminal did not come
term-wait = The terminal is taking long.
changes-failed = The changes did not come
changes-wait = Git is taking long to say what changed.
changes-diff-failed = The lines did not come
changes-diff-wait = The lines are taking long.
changes-diff-cut = This diff is longer: only its start is here.
changes-cut = There are more files than these.
changes-message = Commit message
changes-many = { $n ->
    [one] { $n } file
   *[other] { $n } files
}
changes-line = Line { $n }
changes-pick = Choose a file to see what changed in it.
changes-stage = Put { $path } in the next commit
changes-untracked = New file, which git does not follow yet
ask-commit-base = Commit to { $branch }?
ask-commit-base-lost = This is the base branch: the commit goes straight to it, with no review.
br-off = Blast Radius is off. When on, it looks for what uses the code that changed.
br-failed = The impact did not come
br-wait = Looking for who uses what changed.
ask-close-tab = Close { $name }?
ask-close-tab-lost = Whatever runs in this terminal is ended, and this cannot be undone.
ask-close-tab-task = This terminal follows a task. The task goes on, but anything else that runs in it is ended.
ask-run-task = Run { $name }?
ask-run-task-lost = The project asks for a yes before this task, because what it does may not be undone.
task-run = Run
task-args = Arguments, if any
task-on = Runs on { $machine }
tasks-failed-read = The tasks did not come
tasks-wait = The tasks are taking long.
tasks-log = Show the end of the log
tasks-project = Project tasks
tasks-project-failed = The project tasks did not come
tasks-project-none = This project has no tasks.
tasks-file-wrong = The task file has an error, so only the default tasks are listed: { $why }
tasks-file-hint = This is the project's .moe/tasks.toml file.
tasks-file-differ = The tasks file changed while you were writing. Saving replaces the new one with what is here.
tasks-file-theirs = Use the project's
activity-failed = The summary of the conversation did not come
activity-wait = The summary of the conversation is taking long.
connectors-none = Connectors show up when the agent starts to work.
files-more = { $n } more files
act-no-terminal = No terminal in sight.
act-no-term-words = The terminal has no text.
act-no-changes-pane = Open the changes first.
act-changes-busy = Git is still doing what you asked.
act-no-git-branch = This folder is not on a branch.
act-no-git-site = Only a GitHub or GitLab repository has that page.
act-no-diff = Open a changed file first.
act-no-blast = Open Blast Radius first.
act-no-project-tasks = Open the tasks of a project first.
act-term-new = New terminal tab
act-term-new-help = Opens one more terminal in the folder of this conversation.
act-term-close = Close terminal tab
act-term-close-help = Ends the terminal in sight.
act-term-copy = Copy from the terminal
act-term-copy-help = Copies what is selected, or all that is in sight in the terminal.
act-changes-commit = Commit
act-changes-commit-help = Commits the checked files with the message you wrote.
act-changes-suggest = Suggest message
act-changes-suggest-help = Asks the agent for a commit message.
act-changes-stage-all = Check all
act-changes-stage-all-help = Puts all files in the next commit. Again, takes them all out.
act-changes-push = Push
act-changes-push-help = Sends the commits of this branch to the remote repository.
act-changes-pr = Open PR
act-changes-pr-help = Opens the pull request (GitHub) or merge request (GitLab) page of this branch in the browser.
act-changes-select = Select text
act-changes-select-help = Makes the lines only for reading and selecting. Again, they take comments.
act-changes-copy = Copy diff
act-changes-copy-help = Copies the changes of the open file, as git writes them.
act-changes-blast = Blast Radius
act-changes-blast-help = Shows what else the changes may affect.
act-changes-blast-on = Turn on Blast Radius
act-changes-blast-on-help = Turns on the scan that looks for what uses the code that changed.
act-changes-audit = Ask the agent to review
act-changes-audit-help = Puts a request in the message box for the agent to check what may be affected.
act-tasks-edit = Edit tasks
act-tasks-edit-help = Opens the file with the tasks of the project.
write-term-open-done = Terminal opened
write-term-open-failed = The terminal did not open
write-term-open-doing = Open a terminal.
write-term-task-done = Task opened in the terminal
write-term-task-failed = The task did not open in the terminal
write-term-task-doing = Open the task in the terminal.
write-term-input-done = Text sent to the terminal
write-term-input-failed = The terminal did not get what was typed
write-term-input-doing = Send what was typed.
write-term-size-done = Terminal resized
write-term-size-failed = The terminal did not change its size
write-term-size-doing = Resize the terminal.
write-term-close-done = Terminal closed
write-term-close-failed = The terminal did not close
write-term-close-doing = Close the terminal.
write-task-run-done = Task started
write-task-run-failed = The task did not start
write-task-run-doing = Run the task.
write-tasks-file-done = Tasks saved
write-tasks-file-failed = The tasks were not saved
write-tasks-file-doing = Save the tasks.
write-stage-done = Files checked
write-stage-failed = Git did not check the files
write-stage-doing = Check the files.
write-commit-done = Commit made
write-commit-failed = The commit was not made
write-commit-doing = Make the commit.
write-git-push-done = Push sent
write-git-push-failed = The push was not made
write-git-push-doing = Send the push.
write-review-done = Comments sent to the agent
write-review-failed = The comments were not sent
write-review-doing = Send the comments.
write-pr-done = PR page opened
write-pr-failed = The PR page did not open
write-pr-doing = Open the PR page.
write-blast-done = Blast Radius is on
write-blast-failed = Blast Radius did not change
write-blast-doing = Turn on Blast Radius.
write-code-map-done = Map of symbols changed
write-code-map-failed = The map of symbols did not change
write-code-map-doing = Change the map of symbols.
why-tab-gone = This terminal is gone.
why-tab-ended = This terminal has ended.
why-task-unknown = The project no longer has that task.
why-task-approval = This task needs a yes first.
why-tasks-off = Tasks are off in the settings.
why-no-repository = This folder is not a git repository.
why-confirm-base = The branch changed: confirm again before the commit.
why-file-unchanged = This file has no changes any more.
why-not-pushed = Push the branch first.
why-site-unknown = The repository is not on GitHub or GitLab.
why-git = Git refused
why-tasks-file = The file is not valid
act-panel-design = Design
act-panel-design-help = Show the frames of the design of the project
act-card-compare = Compare with the design
act-card-compare-help = Open the linked frame large, to compare it with what was made
design-failed = The design could not be read.
design-slow = The design is taking long to come.
design-frame-gone = This frame is not in the design any more.
design-left = { $n } more on this page. Open the design to see them all.
design-pin = Comment { $n }: { $said }
act-panel-plugin = Plugins
act-panel-plugin-help = Show the screens of the plugins
plugin-failed = The plugin did not answer.
plugin-slow = The plugin is taking long to answer.
plugin-cut = The plugin has more than is shown here.
web-address = Search or type an address
web-give = Give back
web-close-page = Close the agent's page
web-taken = You are using this page, so the agent does nothing on it until you give it back. It can still read what is here, and whatever you sign in to stays signed in for it.
web-did-open = The agent opened { $what }
web-did-read = The agent read the page
web-did-console = The agent read the page's warnings
web-did-click = The agent clicked { $what }
web-did-type = The agent typed in { $what }
web-did-press = The agent pressed the { $what } key
web-did-select = The agent chose an option in { $what }
web-did-wait = The agent waited for the page
web-back = Back
web-forward = Forward
web-reload = Reload
web-outside = Open in the browser of the system
web-failed = The page did not open: { $why }
web-silent = { $at } did not answer. Check the address and that the server is on.
web-again = Try again
web-opening = Opening the page
port-open = Open
web-ports = Local servers
act-panel-artifact = Artifact
act-panel-artifact-help = Show what the agent made beside the conversation
art-none = No artifact was made in this conversation yet.
art-others = Others
act-panel-manager = Task manager
act-panel-manager-help = Shows what Moe, its agents and the terminals use on this computer, and the folders they leave on the disk.
use-failed = Could not see what is running
use-slow = Looking at what is running is taking long.
use-disk-failed = Could not measure the folders
act-panel-side = Conversation beside
act-panel-side-help = Opens a second conversation that knows this one and does not interrupt it.
side-failed = The conversation beside did not come
side-slow = The conversation beside is taking long to come.
# The settings of the new interface (MOE-1106).
act-settings = Settings
act-settings-help = Opens the settings of this Moe.
act-devices = Devices
act-devices-help = Shows the devices that reach this Moe, and pairs a new one.
set-back = Back
set-search-none = No setting has these words.
set-read-failed = The settings did not load.
set-read-slow = Still waiting for the settings.
set-number-bad = Use a whole number from { $min } to { $max }.
set-notice-minutes = Minutes between batches of notices
set-notice-minutes-hint = How long the routine notices of an orchestrator wait before they arrive together.
set-cli-install = Install it in the terminal of this computer, then open this page again.
set-rules-none = There is no rules file to show.
set-rules-text = Text of the file
set-rules-changed = Changed here and not saved yet.
set-permissions-tool = Tool
set-permissions-pattern = Pattern (empty: the whole tool)
set-permissions-answer = Answer
set-permissions-scope = Where it applies
set-plugins-none = No plugins yet.
set-plugins-folder = Folder of your plugins
set-plugin-approves = Turning it on allows everything listed here.
set-plugin-new = New plugin
set-plugin-new-hint = Moe writes the starting code in the plugins folder. The plugin appears here after you build it.
set-plugin-name = Name of the new plugin
set-plugin-name-bad = Use only lowercase letters, numbers and dashes, up to 64.
set-plugin-create = Create
set-push-address = Topic address
set-push-on = On. The address is kept and is not shown again.
set-push-off = Off. No address was saved.
set-connect-kept = The token is kept on this computer.
set-connect-no-token = There is no token for it. Pair it again.
set-connect-none = No other Moe yet.
set-scope-control = Allow control
set-scope-read = Read only
set-pair-qr = QR code to pair a device
set-revoke-all = Remove all
set-web = Web client
set-web-title = Browser access
set-web-hosts = Allowed host names
set-web-fixed = Always allowed by this computer's own configuration: { $all }
set-history = History
set-history-hint = What the devices did here, the newest first.
set-history-none = No device did anything yet.
set-workers-hint = Each Executor takes care of an issue on this machine. 0 is no limit.
set-workers = Executors at work at once
set-cores = { $n } cores
set-heavy-slots = Builds and tests at once
set-heavy-slots-hint = What the agents ask to build and test. It is another line: waiting in it keeps no worker from starting.
set-gate-slots = Checks at once
set-gate-slots-hint = The checks an issue goes through before it is ready.
set-build-cores = Cores for builds
set-build-cores-hint = How many cores the builds share. 0 leaves it to Moe.
set-setup = Prepare
set-setup-hint = Run these commands on that machine to have Moe there. Moe runs none of them.
set-setup-install = Install Moe
set-setup-service = Start it as a service
set-setup-linger = Keep it running after you log out
set-setup-done = Already done
set-ask-remote-off = Turn remote access off?
set-ask-remote-off-lost = Every device that is connected now is cut off. The paired devices stay paired.
set-ask-revoke = Remove { $name }?
set-ask-revoke-lost = Its connection closes, and it needs to be paired again to come back.
set-ask-revoke-all = Remove every device?
set-ask-revoke-all-lost = Every connection closes, and each device needs to be paired again.
set-ask-account = Remove the account { $name }?
set-ask-account-lost = Moe stops using it here. To have it back, sign in again.
set-ask-machine = Remove { $name } from the list?
set-ask-machine-lost = Nothing is deleted on that machine.
set-ask-connection = Forget { $name }?
set-ask-connection-lost = Its token is deleted from this computer. To connect again, pair again.
set-ask-bot = Delete the bot { $name }?
set-ask-bot-lost = Its instructions are deleted with it.
why-file-changed = The file changed since you opened it.
why-file-large = The file is too large to edit here.
why-file-gone = This file is not in the list any more.
why-symbol-gone = This symbol is not in the map any more. Its name or its file may have changed.
why-file-unreadable = Moe cannot read the file, so it was left as it is.
why-permission-gone = This rule changed or was already removed.
why-value = This version of Moe does not take this value.
why-number = The number is outside what is allowed.
why-one-account = This agent has one account only.
why-account-gone = This account is not here any more.
why-bot-gone = This bot is not here any more.
why-name = This name has something that is not allowed.
why-too-many = There is no room for another one.
why-plugin-gone = This plugin is not here any more.
why-remote = This Moe cannot turn remote access on: it has no window to confirm in.
why-address = This address does not work. Check how it is written; http only works inside your own network.
why-connection-gone = This connection is not here any more.
why-unreachable = Nobody answered at this address. See if the machine is on.
write-push-off-done = Phone notices turned off
write-push-off-failed = The phone notices were not turned off
write-push-off-doing = Turn the phone notices off.
write-push-done = Address saved
write-push-failed = The address was not saved
write-push-doing = Save the address of the phone notices.
write-setting-done = Setting changed
write-setting-failed = The setting was not changed
write-setting-doing = Change a setting.
write-account-remove-done = Account removed
write-account-remove-failed = The account was not removed
write-account-remove-doing = Remove an account.
write-account-done = Finish signing in on the screen of the computer where Moe runs
write-account-failed = The sign-in did not open
write-account-doing = Open the sign-in of an account.
write-bot-delete-done = Bot deleted
write-bot-delete-failed = The bot was not deleted
write-bot-delete-doing = Delete a bot.
write-bot-done = Bot saved
write-bot-failed = The bot was not saved
write-bot-doing = Save a bot.
write-permission-done = Permission rule changed
write-permission-failed = The permission rule was not changed
write-permission-doing = Change a permission rule.
write-rule-file-done = File saved
write-rule-file-failed = The file was not saved
write-rule-file-doing = Save a rules file.
write-remote-on-done = Remote access is on
write-remote-on-failed = Remote access was not turned on
write-remote-on-doing = Turn remote access on.
write-remote-off-done = Remote access is off
write-remote-off-failed = Remote access was not turned off
write-remote-off-doing = Turn remote access off.
write-through-on-done = This computer opens through the other machine
write-through-on-failed = This computer does not open through the other machine
write-through-on-doing = Open this computer through the other machine.
write-through-off-done = This computer no longer opens through the other machine
write-through-off-failed = The access through the other machine was not turned off
write-through-off-doing = Turn off the access through the other machine.
write-pair-done = Code created
write-pair-failed = The pairing did not open
write-pair-doing = Create a pairing code.
write-pair-stop-done = Pairing closed
write-pair-stop-failed = The pairing did not close
write-pair-stop-doing = Close the pairing.
write-revoke-done = Device removed
write-revoke-failed = The device was not removed
write-revoke-doing = Remove a device.
write-revoke-all-done = Every device was removed
write-revoke-all-failed = The devices were not removed
write-revoke-all-doing = Remove every device.
write-scope-done = Access of the device changed
write-scope-failed = The access of the device was not changed
write-scope-doing = Change what a device may do.
write-web-done = Browser access changed
write-web-failed = The browser access was not changed
write-web-doing = Change the browser access.
write-connection-remove-done = Connection forgotten
write-connection-remove-failed = The connection was not forgotten
write-connection-remove-doing = Forget a connection.
write-connection-done = Connection saved
write-connection-failed = The connection was not saved
write-connection-doing = Save a connection.
write-connection-test-done = It works: the other Moe answered
write-connection-test-failed = The other Moe did not take the connection
write-connection-test-doing = Test a connection.
write-machine-remove-done = Machine removed from the list
write-machine-remove-failed = The machine was not removed
write-machine-remove-doing = Remove a machine.
write-machine-done = Machine saved
write-machine-failed = The machine was not saved
write-machine-doing = Save a machine.
write-machine-limit-done = Limit changed
write-machine-limit-failed = The limit was not changed
write-machine-limit-doing = Change a limit of a machine.
write-machine-test-done = The machine answered
write-machine-test-failed = The machine did not pass the test
write-machine-test-doing = Test a machine.
write-machine-setup-done = Commands ready
write-machine-setup-failed = The commands did not come
write-machine-setup-doing = See what is missing on a machine.
write-plugin-done = Plugin changed
write-plugin-failed = The plugin was not changed
write-plugin-doing = Turn a plugin on or off.
write-plugins-folder-done = Folder opened
write-plugins-folder-failed = The folder did not open
write-plugins-folder-doing = Open the plugins folder.
write-plugin-new-done = Plugin created. Build it in the plugins folder
write-plugin-new-failed = The plugin was not created
write-plugin-new-doing = Create a plugin.
# The group chat and a new app, in the Rune app (MOE-1225).
why-folder-exists = A folder with this name is already there. Choose another place or change the idea.
why-no-bot = No bot was called: start with @, its name and what to do.
act-no-group-chat = Only a group chat has it.
act-chat-bot = Talk to a bot…
act-chat-bot-help = Starts a conversation by calling a bot; in the list of chats, in a group chat.
act-group-members = Members
act-group-members-help = Shows or hides who is in the group chat.
act-create-app = Start from an idea
act-create-app-help = Creates a new project from what you want to make.
bot-title = Talk to a bot
bot-message = Message
bot-place-group = It goes to a new group chat.
bot-place-project = It goes to a new conversation in { $project }.
bot-send = Send
bot-none = No bot.
bots-failed = The bots did not come
group-members-failed = The members did not come
group-members-alone = Call a project with @ to bring it in.
create-planning = Making the plan…
create-plan-failed = The plan did not come
setup-failed = The steps did not come
create-made = { $name } was created
create-offline = No connection: Moe goes on when it is back.
# The sheets of the board in the new app (MOE-1219)
act-board-decisions = Decisions
act-board-decisions-help = Everything the council and the project decided. The ones of an issue are on it too.
act-board-queue = Settings
act-board-queue-help = What is of this project: starting by itself, its machine, its limits, its team and its rules.
act-board-queue-toggle = Start issues by itself
act-board-queue-toggle-help = When a worker is free, it takes the first issue in the queue. Off, work starts only when you or the orchestrator says so.
act-board-team = Team
act-board-team-help = Picks the engine and the profile of the orchestrator, the executors, the reviewers and the council.
act-board-autopilot = Autopilot
act-board-autopilot-help = What Moe does by itself in this project and what waits for you.
act-board-autopilot-toggle = Autopilot
act-board-autopilot-toggle-help = Integrates what is ready and calls you only when it has to. What has a high impact or cannot be undone waits for your answer.
act-board-gate = Consequences gate
act-board-gate-help = An issue with a high impact, or that cannot be undone, waits for you before it starts. It is for every project.
act-board-council = The council decides
act-board-council-help = Three agents (product, engineering and risk) answer the questions that would wait for you. What cannot be undone stays with you.
act-board-rules = Rules
act-board-rules-help = The checks and the integration steps of the project.
act-board-base = Base branch
act-board-base-help = Picks where the work starts from and where it goes back to.
act-board-watch = Watch PR
act-board-watch-help = Tells the orchestrator when something happens in a pull request.
act-project-migrate = Migrate…
act-project-migrate-help = Takes the work of the project to another agent and another model.
act-no-settings = The settings of the board were not read yet.
page-close = Back to the conversation
project-place = Where it runs
set-project-open = Set up
team-queued = { $n } queued
team-agents = { $limit ->
    [0] { $n ->
        [one] { $n } agent
       *[other] { $n } agents
    }
    [1] { $n } of 1 agent
   *[other] { $n } of { $limit } agents
}
team-more = { $n } more
card-activity = Comments and activity
comment-by-you = You
comment-by-agent = An agent
comment-by-unknown = Author not kept
comment-by-council = { $role } council
comment-thinking = Thinking…
comment-failed = It could not answer.
comment-retry = Try again
comment-lacks = Answered without the skill { $skill }, which is not on this computer.
comment-none = No comment yet. Write @Conselho/UX to call the council.
comment-offline = No connection: new comments arrive when it is back.
comment-older = { $n ->
    [one] Show 1 earlier exchange
   *[other] Show { $n } earlier exchanges
}
comment-marks-about = Who is marked comments on the draft and on the check.
comment-mark-help = With { $role } marked, it comments when the issue becomes a draft and when it goes to checking.
impact-thinking = Thinking about the impact
impact-failed = The impact of this issue could not be thought about.
council-role-ux = UX
team-about-ux = Looks at how it is to use.
team-skill = Skill always loaded: { $skill }
team-skill-none = No skill
team-skill-of = Skill of { $role }
team-skill-ph = Name of another skill
team-skill-back = Back to the skill it starts with
team-asks = Agents may ask the council
team-asks-help = Off, only you call the council in the comments.
ui-failed-card-talk = The comments could not be read
ui-wait-card-talk = The comments are taking long
project-work = Work
project-about = Project
card-props = Properties
card-state = State
card-who = Who does it
card-now = Now
card-who-none = Nobody yet
card-who-all = See all of { $name }
project-machine = Machine
issues-all = All
issues-active = Active
issues-waiting = Waiting for you
issues-urgent = Urgent
issues-none = No issue with this filter or these words.
issues-clear = Show all
issues-keys = J and K move · Enter opens · S changes the state · U marks urgent · X selects · C asks for something new
card-before = Previous issue (K)
card-after = Next issue (J)
card-new = New
board-splitting = The orchestrator is turning your request into issues…
inbox = Inbox
inbox-asks = Agents waiting for you
inbox-cards = Issues that need you
inbox-failed = Went wrong
inbox-ended = Ended, and you have not read it
inbox-answer = Answer
inbox-read = Read
inbox-none = Nothing waits for you
inbox-none-hint = Questions from agents, stopped issues and errors of this project show here.
side-docs = Docs
shelf-decisions = Definitions (ADR)
shelf-logbook = Log book
shelf-state-machines = Diagrams
shelf-source = Source code
shelf-skills = Skills
shelf-decisions-about = What holds for the whole project, in docs/adr. The newest is first.
shelf-logbook-about = What happened, day by day, in docs/logbook.
diary-search = Search the log book
diary-kinds = What happened
diary-people = Who did it
diary-done = Done
diary-started = Started
diary-waits = Waits for you
diary-paused = Paused
diary-decision = Decision
diary-record = Record
diary-n = { $n ->
    [one] { $n } event
   *[other] { $n } events
    }
diary-none = Nothing in the log book with that.
diary-empty = Nothing happened yet. What the cards go through, the decisions and the texts of docs/logbook show here by themselves.
diary-more = Show more
diary-old = What is older is in the cards and in the files.
diary-failed = The log book did not come
diary-wait = Reading the log book
shelf-state-machines-about = The states of each part of the project, drawn from docs/state-machines.
shelf-source-about = The files git knows. What it ignores is not here.
shelf-skills-about = What agents know how to do in this project, in .moe/skills.
files-nothing = Nothing here yet
files-pick = Pick a file
files-search = Find a file
files-none = No file with these words.
files-empty = There is nothing in { $folder } yet. The first document makes the folder.
files-failed = The files did not come
files-wait = Reading the files of the project
file-failed = The file did not open
file-wait = Opening the file
file-cut = Only the first { $n } lines are shown here.
issues-list = Show as a list
issues-columns = Show as columns
issues-search = Search issues
ui-settings-wait = Reading the settings of the board.
ui-settings-failed = The settings of the board were not read
ui-machines = Workers on each machine
ui-machines-later = Over every project that runs on the machine.
ui-machines-wait = Reading the limits of the machines.
ui-machines-failed = The limits of the machines were not read
ui-machine-less = One worker less on { $machine }
ui-machine-more = One worker more on { $machine }
ui-team-roles = Who works
ui-engines-wait = Reading the models of each agent.
ui-engines-failed = The models were not read
ui-rules-hint = Saving writes the file and commits it on the base branch.
ui-rules-empty = This project has no rules yet.
ui-rules-wait = Reading the rules of the project.
ui-rules-failed = The rules were not read
ui-rules-differ = The rules of the project changed while you were writing. Saving replaces the new ones with what is here.
ui-rules-theirs = Use the project's
ui-base-hint = The work of the issues starts from this branch and goes back to it.
ui-base-none = Nobody picked the base branch yet.
ui-watch-url = Pull request
ui-watchers = Watched PRs
ui-watchers-none = No PR is watched in this project.
ui-watchers-wait = Reading the watched PRs.
ui-watchers-failed = The watched PRs were not read
ui-watch-remove = Stop watching
ui-watch-session = A session waits for it, not the board.
ui-migrate-who = Who moves
ui-migrate-to = Where to
ui-migrate-all = Everyone
ui-migrate-follow = Each session goes on where it is, with the new agent. The next workers follow the same choice.
ui-migrate-one = Only the orchestrator moves. The next workers stay as they are.
ui-migrate-yes = Migrate
ui-council-wait = Reading the decisions of the council.
ui-council-failed = The decisions of the council were not read
ui-council-overturned = Overturned
ui-council-overturn-help = The question comes back to you and the worker waits.
why-watch-empty = Paste the address of the PR first.
why-watch-trigger = Pick at least one reason to be told.
why-watch-sending = The PR before this one is still being sent.
why-watch-many = Too many PRs are watched already. Stop watching one of them first.
why-pull-request = That is not a GitHub PR. Use its address or owner/repository#number.
why-role = This Moe does not know that role.
why-decision-gone = That decision is not there any more.
why-decision-overturned = That decision was overturned already.
why-adr-gone = The project does not have that decision any more.
why-machine-gone = That machine left the list.
why-rules = The rules have a mistake:
write-start-queue-done = Start by the queue changed
write-start-queue-failed = The start by the queue did not change
write-start-queue-doing = Change the start by the queue.
write-limit-done = Worker limit changed
write-limit-failed = The worker limit did not change
write-limit-doing = Change the worker limit.
write-team-done = Team changed
write-team-failed = The team did not change
write-team-doing = Change the team.
write-autopilot-done = Autopilot changed
write-autopilot-failed = The Autopilot did not change
write-autopilot-doing = Change the Autopilot.
write-gate-done = Consequences gate changed
write-gate-failed = The consequences gate did not change
write-gate-doing = Change the consequences gate.
write-council-done = Council changed
write-council-failed = The council did not change
write-council-doing = Change the council.
write-base-done = Base branch changed
write-base-failed = The base branch did not change
write-base-doing = Change the base branch.
write-rules-done = Rules saved
write-rules-failed = The rules were not saved
write-rules-doing = Save the rules.
write-watch-done = PR watched
write-watch-failed = The PR is not being watched
write-watch-doing = Watch the PR.
write-watch-pause-done = Watch changed
write-watch-pause-failed = The watch did not change
write-watch-pause-doing = Pause or resume the watch.
write-watch-remove-done = PR not watched any more
write-watch-remove-failed = The PR is still watched
write-watch-remove-doing = Stop watching the PR.
write-overturn-done = Decision overturned
write-overturn-failed = The decision was not overturned
write-overturn-doing = Overturn the decision.
write-migrate-all-done = Migration started
write-migrate-all-failed = The sessions did not move
write-migrate-all-doing = Migrate the sessions.

# What holds a worker back, said by moe-core (card MOE-1233)
machine-state-unused = Free: no project uses { $machine }.
machine-state-idle = { $limit ->
    [0] Free: no worker now, no limit.
   *[other] Free: no worker now, the limit is { $limit }.
}
machine-state-full = { $n ->
    [one] Full: { $n } worker, the limit is { $limit }. No new one starts.
   *[other] Full: { $n } workers, the limit is { $limit }. No new one starts.
}
machine-state-cpu = Processor at its most: more workers only make the line longer.
machine-state-project = It has room, but { $why }.
machine-state-room = { $n ->
    [one] Room for more: { $n } worker, { $limit ->
        [0] no limit.
       *[other] the limit is { $limit }.
    }
   *[other] Room for more: { $n } workers, { $limit ->
        [0] no limit.
       *[other] the limit is { $limit }.
    }
}
machine-hold-project = { $project } is at its own limit, { $n } of { $limit }
machine-hold-machine = { $machine } is at its limit, { $n } of { $limit }
machine-effect-starts = { $n ->
    [one] { $n } more worker starts.
   *[other] { $n } more workers start.
}
machine-effect-over = { $n ->
    [one] No new one starts: there is { $n } worker already, and the limit becomes { $limit }. The one at work goes on.
   *[other] No new one starts: there are { $n } workers already, and the limit becomes { $limit }. The ones at work go on.
}
machine-effect-none = Nothing changes now: { $why }.
machine-effect-unused = no project uses { $machine }
machine-effect-nobody = no issue is waiting for a place
machine-tasks-line = { $n ->
    [0] { $waiting ->
        [0] Nothing running
       *[other] Nothing running, { $waiting } in line
    }
   *[other] { $waiting ->
        [0] { $n } running
       *[other] { $n } running, { $waiting } in line
    }
}
machine-wait-tasks = They wait for the limit of builds and tests.
machine-wait-checks = They wait for the limit of issue checks.
machine-wait-processor = They wait for the processor to calm down.
machine-wait-memory = They wait for free memory.
machine-wait-disk = They wait for free disk space.
machine-wait-card = They wait for another task of the same issue.
machine-wait-approval = They wait for your approval.
machine-this-mac = this Mac
machine-this-computer = this computer
machine-waits = Waiting for a place: { $why }
set-machines-others = Other projects ({ $n })
set-machines-elsewhere = Projects on another machine ({ $n })
set-machines-tasks = Builds and tests: { $line }
set-machines-usage = Processor { $cpu }% · { $free } of { $total } GB of memory free
set-machines-usage-disk = { $gb } GB free on the disk
set-project-workers = { $n } of { $limit } workers{ $waiting ->
    [0] {""}
    [one] , { $waiting } issue waits
   *[other] , { $waiting } issues wait
}
set-project-limit-hint = How many agents work on this project at once.
set-ask-place = Change where { $name } runs?
set-ask-place-lost = { $n ->
    [one] { $n } worker is at work. It does not stop, it counts on { $machine } from now on, and its next builds and tests run there.
   *[other] { $n } workers are at work. They do not stop, they count on { $machine } from now on, and their next builds and tests run there.
}
set-ask-place-yes = Change
act-card-limit = See the limit
act-card-limit-help = Opens the settings at the limit that holds this issue.
act-card-not-held = No limit holds this issue.
machine-tasks-starts = { $n ->
    [one] { $n } more starts now.
   *[other] { $n } more start now.
}
machine-tasks-fewer = What runs goes on; the limit is for the next ones.
machine-tasks-nobody = nothing waits for this limit
side-talks = Workers
side-code = Code
side-tools = Project
project-set-up = Settings of the project
team-none = Nobody is working now
team-free = Free
team-tasks = { $n ->
    [one] { $n } task running
   *[other] { $n } tasks running
}

# The start of the app (MOE-1273).
home-hello = Home
home-morning = Good morning, { $name }
home-afternoon = Good afternoon, { $name }
home-evening = Good evening, { $name }
home-looking = Looking for what waits for you…
home-unknown = Could not see what waits for you
home-now = { $waits ->
    [0] Nothing waits for you
    [one] 1 thing waits for you
   *[other] { $waits } things wait for you
} · { $works ->
    [0] nobody at work now
    [one] 1 agent at work
   *[other] { $works } agents at work
}
home-waits = Waiting for you
home-works = At work now
home-ended = Ended
home-chats = Recent conversations
home-projects = Projects
home-first = Start with the first project
welcome-title = Welcome to Moe
welcome-about = Moe puts agents to work in your projects, on your computer, with the account you already have. There is little left to begin.
welcome-engine = Choose the engine
welcome-engine-why = It is what thinks and writes the code. You can change it later, even from one conversation to another.
welcome-ready = Ready
welcome-no-account = Not signed in
welcome-missing = Not installed
welcome-install = To install { $name }, run this in the terminal of the computer where Moe is:
welcome-sign-in = { $name } is installed, and you have to sign in. Run this in the terminal of the computer where Moe is:
welcome-watching = You can leave this open: the page sees when it is done.
welcome-copy = Copy
welcome-copied = Copied
welcome-engines-failed = Could not see what is installed
welcome-project = Open a project
welcome-project-far = Open Moe on the computer to add the folder.
welcome-phone = Use it on the phone too
welcome-phone-why = With an account of Moe, the phone follows the agents of this computer and answers them. It is optional.
welcome-start = Start
welcome-later = Do it later
act-welcome = Welcome
act-welcome-help = Shows again how to begin: the engine of the agents, the first project and the phone.
home-first-why = A project is a folder of your computer. The agents work inside of it, and its issues are together here.
home-open-unknown = the issues did not come yet
home-open = { $n ->
    [0] no open issue
    [one] 1 open issue
   *[other] { $n } open issues
}
home-calls = { $n ->
    [one] 1 waits for you
   *[other] { $n } wait for you
}

# The places at the foot of a phone (MOE-1278).
nav-list = Conversations
projects-now = { $n ->
    [0] No agent is working now.
    [one] 1 project has agents working.
   *[other] { $n } projects have agents working.
}
computers-set = Set up computers
projects-new = New conversation
projects-boss = Orchestrator
projects-boss-none = Press to start it and talk
projects-issues-calls = { $n ->
    [one] 1 open
   *[other] { $n } open
} · { $calls ->
    [one] 1 waits for you
   *[other] { $calls } wait for you
}
projects-docs = Documents
projects-docs-about = Decisions, the logbook and diagrams
projects-views-about = What is open now, live
projects-settings-about = Agents, limits, rules and machine
nav-search = Search
nav-up = Back

# The code in the search (MOE-1277).
ui-symbols = Code
home-ask = Ask for work

# The copies of a project (MOE-1264).
shelf-symbols = Symbols
shelf-symbols-about = Functions, types and values of the project, with who uses each one.
map-off = This project has no map of symbols yet
map-off-why = The map shows who uses each function, type and value, so you can see what a change may break before you accept it.
map-off-cost = The first time, Moe downloads Codegraph, an open source program: 60 MB, about 300 MB on disk. The map stays in the project's folder, out of git, and can pass 100 MB. Your code does not leave Moe's computer.
map-make = Make the map
map-again = Try again
map-making = Making the map
map-getting = Downloading Codegraph: { $done } of { $total } MB
map-getting-about = Only the first time. Then it reads the project. You can leave this page: it goes on by itself.
map-reading = Reading the project
map-reading-about = It takes seconds, or minutes in a very large project. You can leave this page: it goes on by itself.
map-not-made = The map was not made
map-why-download = The download did not finish. Check the internet of the computer where Moe runs.
map-why-changed = The file that came is not the expected one. Moe threw it away and installed nothing.
map-why-disk = It could not be saved on the computer where Moe runs. Check if there is free space.
map-why-reading = Codegraph stopped before it had read the whole project. Nothing was left in the folder.
map-none = The map does not work on this computer
map-none-about = Codegraph has no tested version for the system where Moe runs.
map-old = The last changes were not read: the map may be behind.
map-remove = Delete the map
map-failed = The map did not come
map-wait = Reading what changed in the project since the last time.
map-limits = The map reads the code without running it. Uses inside macros, or put together at run time, may be missing.
symbols-search = Search a name or a file
symbols-pick = Pick a symbol
symbols-n = { $n }
symbols-none = No symbol with these words.
symbols-empty = Codegraph found no symbols here. It may not know the language of this project.
symbols-cut = These are the first { $n }. Type to find the others.
symbols-of-all = All
symbols-of-function = Functions
symbols-of-method = Methods
symbols-of-struct = Structs
symbols-of-class = Classes
symbols-of-enum = Enums
symbols-of-trait = Traits
symbols-of-interface = Interfaces
symbols-of-type = Types
symbols-of-value = Values
symbol-function = Function
symbol-method = Method
symbol-struct = Struct
symbol-class = Class
symbol-enum = Enum
symbol-trait = Trait
symbol-interface = Interface
symbol-type = Type
symbol-value = Value
symbol-users = { $n ->
    [0] unused
    [one] 1 user
   *[other] { $n } users
    }
symbol-source = Open the code
symbol-line = Open { $at }
symbol-used = Used by · { $n }
symbol-maybe = Maybe used by · { $n }
symbol-maybe-why = Only the name is the same: it may be something else.
symbol-tests = In tests · { $n }
symbol-uses = What it uses · { $n }
symbol-nobody = Nobody uses it, as far as the map sees.
symbol-only-tests = Outside the tests, nobody uses it for sure.
symbol-only-maybe = Nobody uses it for sure.
symbol-rest = Show { $n } more
symbol-cut = There is more than fits here: these are the first 2000 of each side.
symbol-reach-head = If this changes
symbol-reach = { $n ->
    [one] 1 use may break
   *[other] { $n } uses may break
    }, in { $files ->
    [one] 1 file
   *[other] { $files } files
    }
symbol-reach-tests = { $n } { $n ->
    [one] is a test
   *[other] are tests
    }
symbol-reach-maybe = { $n } more with only the same name
symbol-part-root = Root
symbols-order-used = The most used first.
symbols-order-words = The best matches first.
symbol-of-file = Outside of functions
symbol-failed = The symbol did not open
symbol-wait = Looking for who uses it.
code-copy-own = The project's files
code-copy-pick = Choose whose copy is shown here
code-talk = Show the conversation beside it
code-talk-close = Hide the conversation
code-talk-none = This project has no conversation yet.
code-tabs = Open files
code-tab-close = Close { $name }
code-new = new
code-changed = changed
code-gone = deleted
code-foot = State of the code
code-files = { $n ->
    [one] 1 file changed
   *[other] { $n } files changed
}
code-works = { $n ->
    [0] Nobody at work
    [one] 1 at work
   *[other] { $n } at work
}
code-people = Who is in the code
code-follow = Go to { $name } and follow
code-follow-stop = Stop following { $name }
code-ask = { $n ->
    [one] Ask about line { $from }
   *[other] Ask about lines { $from } to { $to }
    }
code-compare = See what changed
code-diff-added = line { $n }, new: { $text }
code-diff-gone = line { $n }, gone: { $text }
code-diff-same = line { $n }, the same: { $text }
code-diff-no-end = No line break at the end
code-diff-equal = { $n ->
    [one] { $n } line the same
   *[other] { $n } lines the same
    }
code-diff-show = { $n ->
    [one] Show { $n } line
   *[other] Show { $n } lines
    }
code-away = in another copy
code-find = Search in this file
# The number of the line comes after these two.
code-fold-open = Open the block of line
code-fold-shut = Fold the block of line
code-follow-any = Follow
code-follow-everyone = Follow all
code-follow-all = Follow the agents' work
code-following-all = Following all the agents
code-following-waits = The next edit of any of them shows here.
code-following = Following { $name }
contract-line = { $kind } · may change { $files }
contract-name = { $kind } · contract
contract-files = May change: { $files }
contract-no-file = no file
contract-every-file = all of its own copy
contract-held = Held: Moe refuses to edit or write anywhere else, in every permission mode.
contract-told = The system holds the commands of the shell to the same files, or Moe refuses them. Only told: what a task of the project changes.
contract-told-all = Only told: this agent has tools of its own, and Moe does not hold what it does.
contract-never = Never: { $rule }
contract-asks = To change something, you or who made it says which files.
kind-mate = Mate
kind-executor = Executor
contract-change = Change the contract
contract-title = What { $name } may change
contract-field = Files and folders
contract-hint = Separate with commas, from the folder of the project. A dot (.) is everything. Empty, it changes no file. It holds from the next step on.
contract-not-a-file = One of them is not a file or folder of the project.
act-conversation-contract = Change the contract…
act-conversation-contract-help = Says which files and folders this agent may change. It counts more than what who made it said.
act-no-contract = This agent has no contract.
act-code-save = Save
act-code-save-help = Writes to the disk what you wrote in the open file of the source code.
act-no-unsaved = The open file has nothing to save.
code-unsaved = not saved
code-raw = Edit the text
code-clash = This file changed while you were writing
code-clash-why = An agent, or somebody else, changed the same lines as you. What you wrote is in red, and what the file has is in green. Choose what stays in those lines; the other changes are put together by themselves. Nothing is written until you save.
code-keep-mine = Keep mine
code-keep-theirs = Keep the file's
code-keep-both = Keep both
ask-code-shut = Close “{ $name }” without saving?
ask-code-shut-lost = What you wrote in this file is lost. The file on the disk stays as it is.
ask-code-shut-yes = Close without saving
write-source-done = File saved
write-source-failed = The file was not saved
write-source-doing = Save the file.
write-contract-done = Contract changed
write-contract-failed = The contract was not changed
write-contract-doing = Change the contract.
why-files-taken = Another agent is at work and may change this:
helper-waits = waits for you
helper-done = done
code-caret = Line { $line }, column { $letter }
trees-failed = The copies of the project were not read
tree-main = project
tree-loose = no issue
why-picker = macOS did not open its window to choose files. Drag the file here, or try again in a while.
app-fell = Moe closed by itself at { $at }
app-fell-kept = What happened was kept in the logs folder. The agents go on from where they were.
shelf-mcp = MCP servers
shelf-mcp-about = The outside tools the agents use here. They show after an agent starts to work.
servers-none = No MCP servers here
servers-failed = How the servers are was not read
servers-from = As they were in "{ $title }", the last conversation that used them.
mcp-connected = connected

# The settings in one look (MOE-1290)
set-general-about = How Moe looks and what it does on the computer.
set-work-about = What conversations show and how far Moe goes on its own.
set-engines-about = Who works for you, and with which accounts.
set-bots-page-about = Helpers you call by name in a conversation.
set-rules-about = What agents read before they work.
set-plugins-about = Extras that add to what Moe does.
set-connections-about = Where the issues and notices go.
set-devices-page = Devices
set-devices-page-about = Your computers and phones, and which opens which.
account-title = Account
account-about = With the account, this computer opens on any device of yours, with no code and no private network. Whoever controls the account controls this computer too.
account-join = Sign in to the account
account-confirm = Say yes in the browser. If it did not open, use the button.
account-open = Open the browser
account-on = This computer opens on any device of your account.
account-stopped = The account took this computer off. Sign out and sign in again.
account-problem = No link to the account. Moe tries again by itself. Detail: { $why }.
account-leave = Sign out of the account
share-view = Share
share-on = { $n ->
    [0] Shared
    [one] Shared · 1 person
   *[other] Shared · { $n } people
    }
share-on-short = { $n ->
    [0] Shared
   *[other] { $n } here
    }
share-title = Share this view
share-why = Whoever has the link sees this view live and can touch it and type in it, with no account. They see nothing else of your computer. The link is good for 24 hours.
share-yes = Create link
share-until = Whoever has the link sees and uses this view. It is good until { $at }.
share-nobody = Nobody came in yet.
share-copy = Copy link
share-end = Stop sharing
share-no-account = To share, this computer has to be in your account: that is how the link gets here.
account-guest = Guest
account-guest-far = This computer is in no account. To put it in yours, open Moe on it and press here.
account-mine = Your account
account-guest-why = Sign in to open this computer on any of your devices.
account-hello = Hi, { $name }!
account-leave-title = Sign this computer out of the account?
account-leave-body = Your other devices no longer open this computer until you sign in again. Nothing is deleted.
act-account-page = Manage account
act-account-page-help = Open the page of the account: name, photo, devices and computers
act-account-join = Sign in
act-account-join-help = Put this computer in your account
act-account-leave = Sign out
act-account-leave-help = Take this computer out of the account
act-no-account = This computer is in no account
act-has-account = This computer is in an account already
act-account-not-here = This can only be changed at the computer itself
mesh-account = Opens on any device of your account.
mesh-title = Your devices
mesh-switch = This computer in the mesh
mesh-on = In the mesh: it opens on any device that enters { $machine }.
mesh-off = Out of the mesh. Turn it on to open this computer on the devices that enter { $machine }. Whoever controls { $machine } will control this computer too.
mesh-alone = It opens only here. Add a server to open this computer on your phone.
mesh-far = You are looking at this computer from another device.
mesh-by = Enters by
mesh-hub = The centre of the mesh, and runs builds and tests. { $address }
mesh-runs = Runs builds and tests. { $address }
mesh-both = Opens here, and runs builds and tests. { $address }
mesh-peer = In the mesh now
mesh-peer-away = Disconnected. On it, check that Moe is open and that the private network (such as Tailscale) is on.
mesh-limits = Limits and projects
mesh-add = Add a device
mesh-add-phone = Phone or tablet
mesh-pair-by = It enters by { $machine }, and opens this computer from there too.
mesh-pair-open = On the device, open the Moe of { $machine } and type this code:
mesh-pair-done = { $name } is paired. It is in the list of { $machine }.
mesh-add-computer = Computer or server
mesh-add-computer-about = With a name and an SSH address. Only you change this list; the agents do not.
mesh-pair-here = Pair directly with this computer
mesh-add-do = Add
mesh-pair = Pair
mesh-pair-as = What the device may do
mesh-pair-control = Controls
mesh-pair-read = Only follows
mesh-pair-control-about = Talks, sends files and runs commands on this computer. The code is good for 2 minutes.
mesh-pair-read-about = Only sees the conversations and the issues. The code is good for 2 minutes.
mesh-open = Open
mesh-open-about = Shows the phones that enter by this one, to see or remove them.
mesh-ways = Other ways to connect
mesh-ways-open = This computer is accepting direct connections. Open the list above to turn that off.
set-permissions-page-about = What agents may do without asking.
set-advanced-about = Tools, recovery from stumbles and notices.
project-work-about = How much Moe does on its own, and where.
project-about-about = Change it, move it to another agent or take it off the list.
project-grp-how = How it works
project-grp-code = Code
project-grp-this = This project
project-grp-start = On its own
team-about-orchestrator = Takes your requests and splits the work.
team-about-worker = Do each issue.
team-about-reviewer = Check what was done before it gets in.
team-about-product = Looks at whether it helps who uses it.
team-about-engineering = Looks at whether it is well made.
team-about-risk = Looks at what can go wrong.
set-less = Decrease: { $name }
set-more = Increase: { $name }
gh-set-what = The issues here and the ones on GitHub stay together, both ways.
gh-set-private = Specs and notes stay here unless you mark an issue's spec as public.
set-grp-browser = Views
set-browser-engine = Chromium engine for Views
set-browser-engine-hint = The pages you and the agents open in Views run on Chromium, in a program apart. Off, or with the engine not downloaded, Views do not open and the agents use the system's web view.
set-browser-engine-files = Chromium engine
set-browser-engine-absent = Downloads { $download } MB and takes about { $disk } MB on the disk.
set-browser-engine-download = Download
set-browser-engine-getting = Downloading: { $done } of { $total } MB. Unpacking follows.
set-browser-engine-there = Installed, CEF { $version }.
set-browser-engine-remove = Remove
set-browser-engine-failed = It was not installed: { $why }.
set-browser-engine-again = Try again
set-browser-engine-none = There is no engine for this system yet.
set-browser-engine-bare = This copy of Moe was built without the engine's programs.
web-gone = The browser engine stopped. The page is lost.
web-restart = Start it again
web-refused = Moe opens only web addresses here (http and https).
web-denied = The page asked for the camera, microphone, location or notifications. Moe does not give them yet.
web-page = Web page
web-files = Choose the file for the page
web-files-failed = The file was not chosen
web-download-done = Saved to Downloads
web-download-failed = The download did not finish

# The Hub (ADR 0198)
hub-name = Hub
hub-old-chats = Old conversations
hub-old-none = There are no old conversations.
hub-new = New
hub-waits = Waiting for you
hub-answered = Answered: { $answer }
hub-settled = Settled
hub-open-talk = Open conversation
hub-accept = I read the consequences, go on
hub-empty = News of your projects lands here. Call one with @ to ask for something.
act-hub-open = Open the Hub
act-hub-open-help = The general conversation with every project.
act-hub-old-chats = Old conversations
act-hub-old-chats-help = The conversations from before the Hub.
hub-more = { $n ->
    [one] 1 more message
   *[other] { $n } more messages
}
hub-placeholder = Message the Hub
hub-many-wait = { $rest ->
    [0] { $n } issues wait for you: { $codes }.
   *[other] { $n } issues wait for you: { $codes } and { $rest } more. All of them are in Home.
}
act-views = Views
act-views-help = The pages Moe has open, to look at and to touch.
view-computer = Computer
view-phone = Phone
view-size = Screen size
view-ratio = Aspect ratio
view-resolution = Resolution
view-size-free = Free
view-size-free-about = Follows the window
view-design = Design
view-of-kind = { $name } ({ $kind })
view-served = { $name } opened a page
view-served-needs = To see it here, Moe has to download the browser.
view-needs = This page opens in Moe's browser, which is not on this computer yet.
view-engine-off = Moe's browser is off on this computer.
view-engine-on = Turn on
view-new = New tab
view-new-hint = Type the address of a site that runs on Moe's computer, like localhost:3000.
view-new-any = Type an address or a search. Sites of the internet open with your sign-ins and stay on this computer only.
view-no-engine = It did not open: the computer where Moe runs has no browser. Download it there, in Settings, General.
results-title = Results
results-all = All the results
results-about = What the tests and the agents kept
view-title = Views
view-none = No tab open. Open one with +, or wait: when an agent opens a page, it is here, live.
view-waiting = Waiting for the picture of the page…
view-trouble = It did not open: { $why }
view-refused = A View opens only addresses of the computer where Moe runs, like localhost:3000.
view-untitled = Untitled
view-agent = the agent is using it
view-person = you are using it
view-all = All the tabs
view-ran = Moe ran this test
view-all-of = All the results ({ $n })
view-reading = Getting the steps…
view-lost = This View is not kept any more.
view-part-none = No tab open
view-open-talk = Open the conversation
view-remove = Delete
view-remove-title = Delete this result?
view-remove-body = “{ $title }” leaves the list, with its pictures. This cannot be undone.
view-type = Type in the page
view-erase = Delete

# The person's account, in the app (MOE-1387).
set-own = Account
set-own-about = Your name, how you sign in and where your account is open.
own-again = Try again
own-who = Profile
own-name = Your name
own-photo = Change the photo
own-photo-none = Remove the photo
own-ways = How you sign in
own-ways-about = Any of these opens your account.
own-ways-one = This is the only way in. Add another, so that you are not locked out if you lose it.
own-ways-none = You came in with a code. Add a way to sign in, to come back without it.
own-finger = Face ID or Touch ID
own-add = Add { $what }
own-made = added { $when }
own-remove = Remove
own-computers = Computers
own-computers-about = All of your devices open the computers that are on.
own-computers-none = None yet. In Moe on the computer, open the menu of your name and press Sign in to the account.
own-on = On
own-off = Off. Seen { $when }.
own-devices = Devices
own-devices-about = Where your account is open. Remove what you no longer use.
own-here = This device
own-used = Used { $when }
own-out = Sign out
own-people = Accounts of this server
own-people-about = A user made here is ready: who types the code is in it.
own-person-name = Name of the new user
own-person-new = Create user
own-person-owner = Owner
own-person-never = Never came in
own-person-erase = Delete account
own-person-title = Delete this account?
own-person-lost = { $name } loses the account, its computers and its codes. This cannot be undone.
own-invites = Invites
own-invites-about = An invite is good for one new account.
own-invite-new = Create invite
own-invite-waits = Invite not used
own-code-new = Create code
own-code-end = Cancel code
own-code-link = Copy link
own-code-days = Code good for { $n } more days
own-code-hours = Code good for { $n } more h
own-code-person = Keep it now: it is not shown again. It can be used more than once for 7 days.
own-code-invite = Keep it now: it is not shown again. It works once, for 7 days.
own-computer-title = Remove this computer from the account?
own-computer-lost = { $name } leaves your devices and the link to it falls at once. To bring it back, somebody has to sign in at that computer.
own-no-refused = The confirmation was cancelled.
own-no-taken = That already opens another account of Moe.
own-no-passkey = That could not be confirmed. Try again or add another way.
own-no-last = It is the only way in. Add another before you remove this one.
own-no-big = The photo is too big.
own-no-photo = That file is not a JPEG, PNG or WebP photo.
own-no-name = Enter a name.
own-no-gone = That is not there any more.
own-no-net = No connection to the account server. Check the internet and try again.
own-no-broken = The account server failed. Try again.
write-own-done = Account changed
write-own-failed = The account did not change
write-own-doing = Change your account.

# The menu of a picked text and of the fields (MOE-1389).
edit-cut = Cut
edit-paste = Paste
edit-select-all = Select all
edit-undo = Undo
edit-redo = Redo
edit-open-link = Open link
edit-copy-link = Copy link

# The menu bar of the Mac (MOE-1562). The name of the app comes after about, hide and quit.
bar-file = File
bar-edit = Edit
bar-view = View
bar-project = Project
bar-window = Window
bar-help = Help
bar-filter = Show in the list
bar-detail = Detail of the conversation
bar-folder = Open the folder in
bar-about = About
bar-hide = Hide
bar-quit = Quit
bar-services = Services
bar-hide-others = Hide others
bar-show-all = Show all
bar-minimize = Minimize
bar-zoom = Zoom
bar-close = Close
bar-to-front = Bring all to front
bar-dictation = Start dictation…
bar-emoji = Emoji and symbols

# How the others are in a shared view (MOE-1390).
share-mode = How they are in it
share-together = Together
share-together-about = Everybody sees the same screen and everybody touches it.
share-turns = Presentation
share-turns-about = Everybody sees the same screen, and only who has the turn touches it. The others ask for a turn and wait in line.
share-each = Separate
share-each-about = The app opens in the browser of each person, with their own way through it and their own sign-in. Whoever has the link reaches everything of that development server.
share-more = More options
share-direct = Direct connection
share-direct-about = Faster: whoever comes in connects straight to this computer, with no server between. Whoever has the link can see the IP of this computer.
share-you = you
share-turn = Has the turn: { $name }.
share-line = In line: { $names }.
share-next = Pass to { $name }
share-back = Take the turn

# The page of a result (MOE-1402).
result-steps = Steps
result-step = Step { $n } of { $all }
result-before = Step before
result-after = Next step
result-failed-at = Failed at step { $n } of { $all }
result-failed-more = { $more ->
    [one] Failed at step { $n } and at 1 more
   *[other] Failed at step { $n } and at { $more } more
}
result-no-checks = Nothing was checked
result-checks = { $n ->
    [one] 1 check
   *[other] { $n } checks
}
result-no-picture = No picture of this step
result-why = Why it failed
result-why-old = The reason was not kept in this result. The next tests keep it.
result-why-none = Whoever saved it did not say why.
result-copy = Copy the reason

# A tab holds a conversation or any other place of a project (ADR 0234).
bar-columns = Tabs
column-placeholder = Message { $name }
column-close = Close this tab
view-rests = Live only in the tab you are in. Select this one to see it here
columns-resize = Resize the tabs
columns-hidden = { $n ->
    [one] 1 tab waits for a wider window
   *[other] { $n } tabs wait for a wider window
}
write-column-failed = The tab was not opened
act-columns-phone = There are no tabs in a window this narrow.
act-columns-this = It is the conversation in front of you.
act-columns-full = Eight tabs is the most. Close one first.
act-columns-none = There is only this tab.
act-columns-left = There is no tab at the left.
act-columns-right = There is no tab at the right.
act-columns-shown = All the tabs are in sight.
act-session-beside = Open in a new tab
act-session-beside-help = Opens the conversation in a tab of its own, and keeps the one you are in.
act-project-beside = Open in a new tab
act-project-beside-help = Opens the project's orchestrator in a tab of its own, and keeps the one you are in.
act-card-beside = Open the session in a new tab
act-card-beside-help = Opens the conversation of who works on this issue in a tab of its own.
act-panel-terminal-beside = Terminal in a new tab
act-panel-terminal-beside-help = Opens the terminal of this conversation in a tab of its own.
act-panel-changes-beside = Changes in a new tab
act-panel-changes-beside-help = Opens the changes of this conversation in a tab of their own.
act-panel-tasks-beside = Tasks in a new tab
act-panel-tasks-beside-help = Opens the tasks of this conversation in a tab of their own.
act-column-left = Go to the tab at the left
act-column-left-help = The tab at the left is the active one, and has the keyboard.
act-column-right = Go to the tab at the right
act-column-right-help = The tab at the right is the active one, and has the keyboard.
act-column-move-left = Move the tab to the left
act-column-move-left-help = Changes places with the tab at the left.
act-column-move-right = Move the tab to the right
act-column-move-right-help = Changes places with the tab at the right.
act-column-even = Equal tabs
act-column-even-help = Gives every tab the same width.
act-column-hidden = Show a tab that waits
act-column-hidden-help = Goes to a tab that had no room in this window.
act-column-only = Only this tab
act-column-only-help = Closes the other tabs. Their conversations go on.
act-column-close = Close the tab
act-column-close-help = Closes this tab. Nothing that is in it ends, and it is in the list.

## Who does the work (MOE-1587)

pick-engine = Engine
pick-profile = Profile
pick-auto = Automatic
pick-own = default
pick-by-effort = By the effort of each issue
pick-effort-who = The Orchestrator picks it, and you can change it on the issue.
pick-today = Today: { $what }
pick-reserve = with { $engine } as the reserve
pick-spent = because { $engine } is at { $n }% of its plan
pick-missing = { $engine } is not installed on this computer.
pick-dropped = The Executors used { $model } before. Their profile now comes from the effort of each issue.
pick-dropped-ok = Got it
ui-team-hint = Pick the engine and the profile. The model of each profile is picked once, in Settings, and holds everywhere.
set-auto = When the engine is Automatic
set-auto-hint = Who goes first, and who takes over when the first plan is running out. With nobody picked, the first is the engine of whoever asks.
grade-spare-between = and, above { $n }% of the plan,
card-effort = Effort
impact-breaking = May break something that works
impact-ux = Changes what you use
impact-coordination = Meets another task
impact-review = Hard to check
impact-rollback = Hard to undo
impact-back-no = Cannot be undone
impact-none = It should get in the way of nothing.
impact-can-go-back = It can be undone.
impact-hard-to-go-back = Undoing it takes work.
impact-cannot-go-back = It cannot be undone.
impact-report-show = See the report
impact-report-hide = Hide the report
art-plan-steps = The steps, in this order: { $steps }. What is not here I took out of the plan.
act-card-step-up = Move up in the plan
act-card-step-up-help = This step comes before the one above it.
act-card-step-down = Move down in the plan
act-card-step-down-help = This step comes after the one below it.
act-card-step-out = Take out of the plan
act-card-step-out-help = The step leaves the plan and stays in a draft of its own, for later.
act-card-no-step = The issue is not a step of a plan that waits for you.
act-card-step-first = It is the first step already.
act-card-step-last = It is the last step already.
write-card-steps-done = Steps of the plan changed
write-card-steps-failed = The steps of the plan did not change
write-card-steps-doing = Change the steps of the plan.
card-steps-ordered = You put the steps in this order: { $steps }
card-step-taken = You took it out of { $of }, for later.
place-tab = Open in a new tab
place-here = Open here
act-card-tab = Open in a new tab
act-card-tab-help = The page of the issue gets a tab of its own, and the one you are in stays.
tab-new = New tab
tab-new-ask = Conversation, page, file or project
tab-pages = In { $name }
tab-recent = Opened lately
act-tab-new = New tab
act-tab-new-help = Opens a tab that asks what: a page of the project, a conversation or another project.
act-tab-back = Reopen the closed tab
act-tab-back-help = Brings back the last tab you closed, in its place.
act-tab-none-closed = No tab was closed since Moe opened.
tab-many = { $n } open tabs
ask-tabs-full = Close "{ $name }" to open this one?
ask-tabs-full-lost = There are eight tabs, the most there can be. That one is the oldest where nobody waits for you. What is in it goes on, and ⌘⇧T brings it back.
ask-tabs-full-yes = Close and open

# What goes on in a project: the line that is always in sight, and its page (MOE-1584).
shelf-overview = Overview
shelf-overview-about = What goes on in the project now.
overview-waits = { $n ->
    [one] 1 waits for you
   *[other] { $n } wait for you
}
# The same in the bar of a conversation with less room.
overview-waits-short = { $n ->
    [one] 1 waits
   *[other] { $n } wait
}
overview-sleep = { $n ->
    [one] 1 waits for the plan limit
   *[other] { $n } wait for the plan limit
}
overview-quiet = Nobody at work
overview-as-of = as it was { $ago }
# The same where there is less room.
overview-seen = seen { $ago }
overview-lt-min = less than 1 min ago
overview-open = { $what }. Open the Overview
overview-needs = Needs you
overview-agents = Now
overview-agents-was = Who was at work
overview-plans = Plan under way
overview-today = Delivered today
overview-last = Last delivery
overview-plan-name = Plan: { $title }
overview-steps = { $n ->
    [one] 1 step
   *[other] { $n } steps
}
overview-review = Review
overview-later = Not now
overview-silent = last heard { $ago }
overview-asleep = Waits for the plan limit. Back at { $hour }.
overview-of = { $done } of { $of }
overview-left = Left: { $what }
overview-more = Show { $n } more
act-overview = Overview
act-overview-help = Shows who works on this project, what waits for you and what was delivered today.
act-no-overview = Open a conversation of a project, or turn the Overview on in the settings.
set-overview = Project overview
set-overview-hint = The line that says who works and what waits for you, and the page it opens.

## The page of an issue in parts (MOE-1592)

act-card-approve = Accept as it is
act-card-approve-help = Accepts it as it is, over the reviewer.
act-card-ask-change = Ask for a change
act-card-ask-change-help = Sends it back to who made it, with what you write and the comments on the lines.
act-card-refuse = Refuse
act-card-refuse-help = The way is wrong: the issue is a draft again.
act-card-no-review = There is no review of this issue to answer now.
act-card-no-approve = Nothing of the review of this issue is missing.
act-issue-parts = Issue in tabs: conversation, code and review
act-issue-parts-help = Shows an issue with a review like a pull request.
ask-card-approve = Accept { $code } as it is?
ask-card-approve-lost = You go over the reviewer: the open comments are closed.
ask-card-refuse = Refuse { $code }?
ask-card-refuse-why = Why is this way wrong?
ask-card-refuse-lost = The issue is a draft again and who made it stops.
issue-part-talk = Conversation
issue-part-code = Code
issue-part-review = Review
issue-turn-you = Your turn
issue-turn-of = { $who }'s turn
issue-turn-nobody = Nobody has to act
issue-turn-moe = Moe's turn
issue-turn-reviewers = The reviewers' turn
issue-head-done = Done. Nothing is missing.
issue-head-landed = It is in { $base }. Nothing is missing.
issue-head-merging = Merging and testing.
issue-head-refused = Refused. It is a draft again.
issue-head-draft = It is a draft and waits for your yes.
issue-head-no-agreement = No agreement. You decide.
issue-head-needs-you = Waiting for you.
issue-head-ready = All is well. Only your integrating is missing.
issue-head-ready-lacks = Ready, but things are missing to integrate: { $n }.
issue-head-merge-failed = The integration failed.
issue-head-building = { $who } is on it.
issue-head-fixing = { $who } is fixing { $open } of { $all } comments.
issue-head-checking = Checking.
issue-head-tests = Running the tests.
issue-and = { $a } and { $b }
issue-said-approved = { $who } approved
issue-said-changes = { $who } asked for a change
issue-said-refused = { $who } refused it
issue-said-failed = { $who } could not review it
issue-said-reading = { $n ->
    [one] { $who } is still reviewing
   *[other] { $who } are still reviewing
}
issue-open-talk = Open { $who }'s conversation beside
issue-reviewer = Reviewer
issue-adversary = Adversary
issue-verdict-approved = Approved
issue-verdict-changes = Asked for a change
issue-verdict-refused = Refused
issue-verdict-failed = Failed
issue-verdict-reading = Reviewing
issue-verdict-silent = Did not answer
issue-test-passed = Passed
issue-test-failed = Failed
issue-test-running = Running
issue-test-queued = Queued
issue-test-cancelled = Cancelled
issue-test-old = Old
issue-secs = { $n } s
issue-minutes = { $m } min { $s } s
issue-log-show = See the log
issue-log-hide = Close the log
issue-log-waiting = Reading the log…
issue-log-gone = What this test wrote is not here any more.
issue-log-cut = Only the end of the log.
issue-retry = Run again
issue-no-tests = This project has no tests.
issue-round-approved = Approved
issue-round-changes = { $who } asked for a change
issue-round-refused = { $who } refused
issue-round-tests = A test failed
issue-round-person = No agreement: you decide
issue-round-failed = The review failed
issue-round-moved = The work changed
issue-round-skipped = Not reviewed
issue-round-stopped = Stopped
issue-round-open = Going on
issue-round = Round { $n }
issue-round-now = Round { $n }, the current one
issue-commit = commit { $c }
issue-tests-passed = Tests passed: { $n }
issue-tests-failed = Tests failed: { $n }
issue-check-ready = Done
issue-check-missing = Missing
issue-check-tests = Tests
issue-check-review = Reviews
issue-check-comments = Comments
issue-check-conflict-name = Conflict with the base
issue-check-read = The orchestrator's reading
issue-check-impact = Impact
issue-check-bundle = Bundle
issue-check-lane = End of the checks
issue-check-blocked = Blocked
issue-check-busy = Another integration
issue-check-branch = Branch
issue-check-tests-wait = Not passed yet.
issue-check-tests-later = The integration runs them.
issue-check-review-no = Did not approve: { $who }.
issue-check-review-wait = Still to answer: { $who }.
issue-check-review-none = Nobody approved this commit.
issue-check-review-yes = Approved: { $who }.
issue-check-review-ok = Nothing is missing.
issue-check-comments-open = Open: { $n }.
issue-check-comments-closed = Closed: { $n }.
issue-check-comments-none = None.
issue-check-conflicts = It conflicts with { $base }.
issue-check-no-conflict = None.
issue-check-read-wait = The orchestrator has not read the change.
issue-check-read-ok = Nothing is missing.
issue-check-impact-wait = The report of this commit is being made.
issue-check-impact-ok = The report of this commit is made.
issue-check-bundle-no = It is part of a bundle: integrate the bundle.
issue-check-lane-no = The issue is not ready yet.
issue-check-blocked-no = It waits for another issue.
issue-check-busy-no = Another integration is running.
issue-check-branch-no = There is no branch to merge.
issue-lacks = To integrate, missing: { $what }.
issue-lacks-title = { $n ->
    [one] { $n } thing is
   *[other] { $n } things are
} missing to integrate
issue-ready-title = Ready to integrate
issue-merge-failed = The integration failed: { $why }
issue-integrate-does = Merges the change into the base and runs the tests on it.
issue-merging = Integrating
issue-offline = No connection.
issue-opinion = Your say
issue-opinion-over = Accepting takes it as it is and closes the comments. Refusing makes it a draft.
issue-change-label = What to change
issue-change-hint = Write what to change. The comments on the lines go along.
issue-change-send = Send
issue-version = Version
issue-commit-name = Commit
issue-landed-at = Integrated { $when }
issue-undo = Undo
issue-undo-hint = Writes the request to the orchestrator, and you send it.
issue-undo-ask = Undo { $code }, which came in at commit { $commit }.
issue-how = How it got here
issue-code-waiting = Reading the code…
issue-code-none = This issue has no code yet.
issue-comment-line = Comment on line { $n }
issue-comment-hint = What about this line?
issue-comment-send = Comment
issue-commented-line = { $who } commented on line { $n }
issue-line-moved = This line changed
issue-mark-open = Open
issue-mark-fixed = Fixed
issue-mark-disagreed = Disagreed
issue-mark-closed = Closed

## A conversation that moves to another computer (MOE-1610)
act-session-move-to = Move to…
act-session-move-to-help = The conversation goes on at another computer that has the same project.
act-move-off = The other computer with this project is off. Turn it on and open Moe on it.
act-move-barred = On the other computer, turn on “Move conversations” in the advanced settings. If it has no window, run on it: moe-daemon moves on
move-elsewhere = another computer
move-mark-goes = moving
move-mark-stuck = stopped
move-mark-came = arrived
move-mark-went = goes on at { $name }
inbox-move = Finish the move

move-to-title = Move conversation to…
move-to-off-there = Moving conversations is off on it
move-to-looks = Looking at what goes along…
move-to-goes = Goes along
move-to-goes-said = What was said
move-to-goes-code = The code as it is now
move-to-goes-code-about = Even what was not saved to the history yet.
move-to-goes-memory = What the agent remembers
move-to-goes-memory-about = With the instructions it was given.
move-to-goes-memory-asks = The account there may be another one: you choose next.
move-to-goes-words = Only a summary for the agent
move-to-goes-words-about = What it remembers does not go. You see why next.
move-to-stays = { $n ->
    [one] 1 item stays here
   *[other] { $n } items stay here
}
move-to-stays-about = They are not part of the saved code, or are too large. Copy yourself what you need there.
move-to-size = About { $size }
move-to-go = Move
move-to-begins = Starting…
move-to-next = Continue
move-to-no-project = { $name } has no project with this code. Open the project on it and try again.
move-lost-line = The connection with one of the computers was lost. Nothing changed. Try again.

move-waits = It cannot move yet
move-waits-about = Finish what is going on. This screen updates by itself.
move-waits-left = { $n ->
    [one] 1 thing left to finish.
   *[other] { $n } things left to finish.
}
move-waits-turn = The agent is answering
move-waits-turn-about = Wait for the answer to end, or stop the agent.
move-waits-message = A message is waiting in line
move-waits-message-about = Wait for it to go, or take it out of the line.
move-waits-question = A question has no answer
move-waits-question-about = Answer the agent in the conversation.
move-waits-task = A task is running
move-waits-task-about = Wait for it or stop it.
move-waits-terminal = A terminal is open
move-waits-terminal-about = Close the terminal of this conversation.
move-waits-watch = The agent is watching something
move-waits-watch-about = Wait for it to end, or cancel it in Activity.
move-waits-helper = A helper is working
move-waits-helper-about = Wait for it to finish, or stop it.
move-waits-loading = The conversation is opening
move-waits-loading-about = It takes only a moment.
move-waits-unknown = Something of the conversation is going on
move-waits-unknown-about = Wait for it to end. If it takes long, update Moe on this computer.

move-account = At { $name } the account is another one
move-account-about = Whoever manages that account will be able to read what goes.
move-account-unsure = At { $name } the account may be another one
move-account-unsure-about = The two accounts could not be compared. If it is another one, whoever manages it will be able to read what goes.
move-account-here = the account you use now
move-account-other = another account
move-account-unknown = could not be told
move-account-at-here = Here: { $who }
move-account-at = At { $name }: { $who }
move-to-words = Take only a summary
move-to-words-about = The agent there gets a summary. What was said can still be read in Moe at { $name }.
move-to-whole = Take the whole conversation
move-to-whole-about = The account there gets all that was said and the instructions the agent was given.
move-to-not = Do not move

move-no-engine = { $name } does not have { $agent }
move-no-engine-about = A summary goes. At { $name }, you choose which agent goes on.
move-no-file = What { $agent } remembers was not found
move-no-file-about = At { $name }, { $agent } starts again from a summary.
move-lost = What is lost
move-lost-details = The details of the conversation
move-lost-details-about = The agent there knows only what the summary says.
move-lost-memory = What { $agent } remembers
move-lost-memory-about = What it read and learned does not go.
move-lost-note = What was said stays on the screen. The code goes as it is now.
move-to-with-words = Move with a summary

move-goes = Moving to { $name }
move-goes-other = Another window of Moe is taking the conversation.
move-goes-about = The conversation is leaving this computer.
move-packing = Preparing the conversation
move-carrying = Taking it to { $name }
move-arriving = Arriving at { $name }
move-ending-about = This computer already handed the conversation over.
move-giving-up = Bringing it back
move-giving-up-about = The conversation stays on this computer.
move-step-pack = Preparing
move-step-carry = Taking
move-step-arrive = Arriving
move-stop = Give up
move-locked = You cannot write while the conversation moves to another computer.
move-locked-short = Locked while the conversation moves.
move-locked-came = You write here once the other computer lets it go.
move-locked-stuck = You cannot write until the move ends.
move-locked-went = You cannot write here: the conversation goes on at another computer.
move-came = The conversation arrived
move-came-about = Waiting for the other computer to let it go. Nothing to do: it opens by itself.
move-went = Goes on at { $name }
move-went-about = Here it is only to be read.
move-went-off = Here it is only to be read. To open it, turn on { $name } and Moe on it.
move-open = Open at { $name }
move-stuck = The move stopped in the middle
move-stuck-left = Nobody is taking the conversation now. Nothing was lost.
move-stuck-alone = The other computer is not here. Open Moe on it to finish. Nothing was lost.
move-stuck-away = The connection with { $name } was lost. Nothing was lost. When it is back, the move goes on by itself.
move-stuck-lost = The two computers do not say the same of the move. Nothing was lost. Try to finish it again.
move-stuck-nobody = Until it ends, nobody answers in this conversation, neither here nor there.
move-stuck-closed = It cannot come back any more: this computer already handed the conversation over. { $name } still has to open it.
move-stuck-closed-here = It cannot go back any more: { $name } already handed the conversation over. This computer still has to open it.
move-finish = Finish the move
move-finish-words = Finish with only a summary
move-back = Bring it back
move-back-there = Leave it where it was
move-needs-both = It needs the connection with { $name }.
write-move-to-done = The conversation moved to another computer
write-move-to-failed = The conversation did not move to another computer
write-move-back-done = The conversation is back. A changed folder stayed on the other computer

why-move-off = Moving conversations is off on one of the computers. Turn it on in its advanced settings. If it has no window, run on it: moe-daemon moves on
why-move-busy = This move is still going on. Wait a little and try again.
why-move-led = Another window of Moe is taking this conversation. Finish there, or close it and try again.
why-move-already = This conversation is moving already, or has moved. Go on with it where it is.
why-move-stays = This conversation does not move. Only your own conversations do, and not the ones of an issue, of a group or of an orchestrator.
why-move-waits = Something of this conversation has just started. Wait for it to end and try again.
why-move-other-account = The agent there uses another account. Choose whether the whole conversation goes, or only a summary.
why-move-unknown-account = It could not be told whether the account there is the same. Choose whether the whole conversation goes, or only a summary.
why-move-folder = The code of this conversation is not ready to go. Finish the merge that was left in the middle, or save what changed, and try again.
why-move-other-project = The project there does not have the same code. Open the same project on it and try again.
why-move-not-for-here = The conversation was prepared for another computer. Bring it back and move it again.
why-move-damaged = What arrived there was damaged. Try to finish: it is taken again.
why-move-no-room = The disk of the other computer has no room. Free some space on it and try again.
why-move-engine-file = The agent there already has a conversation by the same name. Finish with only a summary, or bring it back.
why-move-proof = The two computers do not agree about this move. Try to finish it again.
why-move-step = This move is past that step. Wait for the screen to update and try again.
composer-lacks = This computer does not have { $agent }. Choose who goes on with the conversation.
composer-lacks-choose = Choose
move-to-gone = { $name } has no connection now. When it is back, the question is asked again.
