# The map of symbols makes itself and follows the files, and an agent asks it with symbols()

Status: accepted
Date: 2026-12-31
Supersedes: ADR 0210
Card: MOE-1507

## Context

ADR 0210 made a map only when the person pressed a button, and kept it from the agents: in the trial an agent with Codegraph's own server was 34 % faster and 30 % dearer, and once it missed a step. Two things changed. The agents of Moe work by a script now (ADR 0213), so a search is a function that costs its answer and not a tool that is there in every message; and 2548 scripts were read (MOE-1504), where the way to find a definition and its users was a text search with several names in it, whose answer was mostly noise. The person asked for the map to come by itself, to follow the files by itself, and to be in the script.

## Decision

The Host makes the map of a project the first time somebody needs it: the page of the symbols, or an agent that calls symbols. Nobody presses. It downloads the same pinned and checked program as before. It does not do so where the person threw the map away (a file in its folder says so), where it failed since Moe started, nor in a folder that is in no git repository, which may be the home of the person. While the page is open it asks again every 8 seconds, and the Host reads only what changed; a symbol that is open is asked for again when the map was read again. The id of a symbol is of Moe, its file and its name, since Codegraph's changes with the line. Agents have the MCP tool symbols, and symbols(name, {uses}) in a script: where each is, how many use it and, when it is asked for by its name, who and what. An answer keeps what is sure apart from what only has the same name. The first call waits up to two minutes for the map.

## Options considered

Keep the button: the person asked for the opposite, and a map nobody made helps no one. Make the map of every project when Moe starts: 130 MB of disk and over 1 GB of memory for a moment, for projects nobody opens. Watch the files: a process that stays, for something that is asked for a few times an hour and is read again in a second or two. Give agents Codegraph's own server: its answers are words without what is sure, and it is one more tool in every message. A map for each worktree: the same disk and time for each; the answer says that it is of the project's own checkout.

## Consequences

A project that is looked at gets a folder of up to some hundred megabytes that git ignores, and the first use downloads 60 MB, with no question. A device that may only read starts it too, by opening the page. In a worktree the lines of what the agent changed there are not right, and the answer says so. What Codegraph does not see (macros, names put together at run time) is not in it, so grep stays the way to be complete.
