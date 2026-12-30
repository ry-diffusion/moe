# The Bash guard refuses a project file edited by hand in the shell

Status: accepted
Date: 2026-12-30
Card: MOE-1467

## Context

The person follows an agent by the diffs of its edits, and Moe draws them. In 9,807 shell lines of this project's own conversations, 788 edited one or more files of the project by hand (`sed -i`, `perl -pi`, `cat > file <<EOF`, `echo >> file`, a `python` heredoc that writes): none of them left a diff in the conversation. Claude's own Edit failed in 3 of 934 uses, so it is not the tool that is lacking. In the mode without permissions Claude Code itself tells the model it may edit through the shell, so an instruction alone loses. ADR 0116 already has a hook on Bash that refuses the project's tasks.

## Decision

The same hook reads each shell line and refuses it when it edits a file of the project by hand, naming the files and the tool to use (Edit, or Write for a new file). It has the same two switches as ADR 0116: only an agent Moe marked, and never with `enforce = false`. What it lets through: the same change over many files (a glob, a loop, `xargs`, four files or more in one command or one list), the output of a command sent to a file, and everything outside the project or in `target`, `node_modules`, `.git` and `dist`. The instructions of Moe's tools say it first. Only for Claude: Codex and AGY have no such hook, and read the instructions only.

## Options considered

Only an instruction: it lost to the one of the harness. Take Bash's write access away (a sandbox): builds and generators write too. Draw the diff from git after each command: it shows what changed but not which step did it when several run, and it costs a git call per command; it stays possible on top of this.

## Consequences

Every edit by hand has a diff in the conversation. A refused line costs the agent one turn. It reads the text of the line and is not a sandbox: a script kept in another file, or a name built from a shell variable, is not seen. A new form of editing gets a case in the tests of `tasks::by_hand`.
