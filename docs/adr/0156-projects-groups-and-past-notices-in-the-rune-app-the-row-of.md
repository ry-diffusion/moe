# Projects, groups and past notices in the Rune app: the row of a project is its orchestrator

Status: accepted
Date: 2026-12-24
Card: MOE-1152

## Context

Stage 2d of the Rune app brings what is done to projects and groups (S19 to S25, S28, S29 of the actions map) and the list of past notices (M3). The commands exist (ADR 0141), the registry and its menus exist (ADR 0153), and the look is the one of the current app (ADR 0149). Open points: what a click on a project does, since it folded the row until now; how a menu that every row has fits a registry whose paths are fixed; and what replaces the submenus.

## Decision

1. The row of a listed project is its orchestrator, as in the current app: a click opens it, and starts it when there is none. The orchestrator has no row of its own, and the project's row is the selected one while it is open. The caret is a button that folds; the arrows fold too. A folder that is in no list still folds with a click.
2. Each action is one entry of `actions.rs`. The ⋯ of a row, a right click and Shift+F10 open the same entries. For a menu that each row has, the path in the registry is the start of the key: `project-more-<folder>`, `group-more-<place>`.
3. An action is about the project or the group of the menu it is in, or else of the row the keyboard was on, or else the project of the open session.
4. A sheet takes the place of a submenu: where to put a project, and the branches. The branch is also on the row, under the pointer or the keyboard; it is read the first time the row is looked at, and again when the sheet opens.
5. What can be known before saving is said before saving: a code that is wrong or belongs to another listed project, a group name that is taken. The Host still decides.
6. Taking a project off the list asks first and says that the folder and the sessions stay. Deleting a group does not ask: its projects stay in the list.
7. What only the Host's computer can do is dimmed with the reason on a remote connection (ADR 0153, item 2).
8. The past notices are read each time their list opens, because no event tells of one. The open ones can be answered and dismissed there.

## Options considered

Keeping the click that folds: the orchestrator would be one step further than today. A row of its own for the orchestrator: the current app has none, and the project would be there twice. Undo for a project taken off the list: adding it again would not bring back its group, name and code. A new event for notices: a change of protocol for all clients; left for when something else needs it.

## Consequences

Differences from the current app that stay: the ⋯ of a project and of a group is always on screen, because what only the pointer finds is hidden (the branch and the "+" still wait for it); removing a project asks first; "Move" and "Switch branch" are sheets; the "+" also creates a group; adding a folder has no shortcut, because ⌘O opens a session here. The picture of a project can be changed but is not shown: the protocol does not send it. Not there yet: board, Finder, workers at once, models, base branch and migrate in the project's menu (later stages), and "Idea" in the "+". Groups are named by their place, so two windows that change them in the same instant can act on the wrong one.
