# Settings, devices, machines, plugins, the group chat and a new app over the protocol: one typed write for the settings, no secret in a read, and what stays with the client (amends ADR 0125, 0086 and 0064)

Status: accepted
Date: 2026-12-25
Card: MOE-1224

## Context

Stage 7 of the Rune app (ADR 0135) needs J1 to J10, R1 to R5, X1 to X8, F7, F11, G2 and G3 of the actions map. The current app did most of it in its window: it wrote the settings file, held the only remote listener, and wrote the list of machines from the desktop crate so that no protocol command could (ADR 0125, item 2). ADR 0086 made a project on the Host's thread and added no command. ADR 0064 says plugins are not in the protocol. ADR 0049 section 7.12 forbids a paired device to write any of this.

## Decision

1. Settings are one read (`get_preferences`) and one write of one typed value (`set_preference`); lists have their own edit (`edit_accounts`, `edit_bots`, `edit_permissions`, `set_rule_file`). A value the setting does not take is refused with a reason and writes nothing. The settings file keeps its format. The window hears of a client's change by a UI effect, or it would write its old value back.

2. No read returns a secret: the push address and the tokens of other Moes are only said to be set or not. A type whose Debug is redacted (`SecretText`) carries them in. The pairing code is only in the answer of `pair_device`; the state of a pairing has no code.

3. Reads that name accounts, folders, devices, addresses, machines or plugins need control (as ADR 0143). Every write is LocalOnly, including `revoke_all_devices`, `test_machine` and `get_machine_setup`. `revoke_device` and `grant_scope` stay as they were: a device with control may use them.

4. The daemon crate answers for devices, connections and machines, each command on a thread of its own, through the one `Remote` of the process; the Host does not know them. A Moe with no window cannot turn remote access on, because nobody is there to confirm: it is opened by `--listen`. It can turn it off. Connecting to another Moe stays in development builds until its security review.

5. Amends ADR 0125, item 2: the function that writes `task-hosts.toml` moved to the daemon crate and a LocalOnly command calls it. What that item protected is kept: the Host and its MCP tools cannot depend on that crate, so no agent tool writes the list. The write never moves to `moe-host` or `moe-mcp`, and a test fails when one of them depends on `moe-daemon`. Only a gesture of the person on the screen sends `edit_machines`: no client sends it by itself or for an agent. Only a machine on the list is connected to, with BatchMode, a limit of 30 seconds, off the actor, and the address after `--`.

6. X8 shows: `get_machine_setup` looks at what is there and gives the command of each step. Moe runs and installs nothing.

7. Amends the sentences of ADR 0064 and 0144 that plugins are not in the protocol: `list_plugins` needs control, and turning on or off, opening the folder and creating are LocalOnly. Turning one on approves the permissions the list shows (ADR 0015). A new plugin is the source of the template in the plugins folder; it loads after it is built.

8. The group: `get_group` gives the members and who is at work, which is also "is typing"; the rule is one function in moe-proto that the current app uses too. `reply_in_group` names the message by its index and the Host writes the quote. `start_chat` starts a conversation by calling a bot in a project, or a group chat.

9. Amends ADR 0086: an app from an idea has commands. `plan_project` writes nothing; `create_project` takes back the idea and the folder the person saw, refuses a folder that exists, and does the disk and git off the actor's thread. The current app uses the same function.

10. Stays with the client: copying text, drawing the QR code, asking to confirm, "I did it" of a setup step, choosing a folder, running a setup command (`term_open`), and opening a member's session. Sending notices to the phone stays with the window of the current app.

## Options considered

One command for each setting: some thirty commands for the same act. One untyped key and value: the client could write anything and a wrong value would be found when it is read. Keeping the writer of the machines in the desktop crate: the Rune app only speaks the protocol (ADR 0135), so it could never manage them. Running the setup of a machine from Moe: a click would install software on another computer. A field on `send` for the reply: it changes a command every client builds. Asking the client to repeat the plan whole in `create_project`: it could then write any text as cards.

## Consequences

The Rune app can build its settings, connections, group and new app screens with no access to the Host. Everything is additive: an older client reads a new answer or a new reason as unknown and goes on. A program running as the user can send the local commands, as it could already edit the files. A daemon with no window does not send notices to the phone yet, and connecting to another Moe in release builds waits for the review. The task `proto-fixtures` writes the fixtures of new commands and leaves the old ones untouched.
