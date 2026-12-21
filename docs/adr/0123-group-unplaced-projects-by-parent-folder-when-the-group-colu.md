# Group unplaced projects by parent folder when the group column is enabled (amends ADR 0113)

Status: accepted
Date: 2026-12-21
Card: #896

## Context

The column can show only All and Pinned until someone sorts each project. The user wants automatic initial placement.

## Decision

At boot with the column enabled, when enabling it and when registering a project with it enabled, the Host places only projects absent from pinned, named groups and explicit ungrouped order. Use the parent basename, capitalizing the initial and displaying personal as Pessoal. Reuse names case-insensitively, including an existing Personal group. Skip internal chats and paths without a usable parent. Append in project order. Keep ordinary editable groups in sidebar_layout and keep the filter window-local.

## Options considered

Grouping at render time would make menus and drag targets disagree with stored positions. Reassigning all loose projects would undo manual moves.

## Consequences

Turning the column off stops future assignment and retains existing groups. Parents with the same display name share a group. Deleting a group keeps its projects explicitly ungrouped. No schema or protocol change.
