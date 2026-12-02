# Task Manager samples process trees with sysinfo, only while visible

Status: accepted
Date: 2026-12-02
Card: #138

## Context

The user wants to manage Moe's resource use. Agents run as process trees (ACP holder → agent CLI → MCP servers, builds), terminals spawn shells, and FigCraft can run next to Moe. Worker worktrees with APFS-cloned target dirs have filled the disk before. Moe runs on macOS and Windows.

## Decision

Add a Task Manager pane. It groups CPU and RAM by session process tree (pid/ppid table → tree, a pure tested function) and adds Moe, terminals and FigCraft. Sampling uses the sysinfo crate on a background thread every 2 s, only while the pane is visible. Worktree disk use is the apparent size, computed on demand and cached. Stopping a session reuses stop_agent and the existing archive path. Killing a stray child or removing the worktree of a done card asks for confirmation first.

## Options considered

Per-platform calls (libc proc_pidinfo / Windows toolhelp): fewer deps but two code paths for little gain. Shelling out to ps/footprint: slow, macOS-only, parsing fragile. Always-on sampling for badges: constant CPU cost for a view seldom open. Exact disk use with APFS clone accounting: no cheap public API; apparent size labelled as such is honest enough.

## Consequences

New dependency sysinfo. Disk numbers overstate when clones share blocks (labelled). No history or alerts outside the pane. Later options: a sidebar badge for sessions over a threshold, and kill-on-limit policies per worker.
