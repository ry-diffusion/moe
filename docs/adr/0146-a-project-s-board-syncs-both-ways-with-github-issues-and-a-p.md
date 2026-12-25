# A project's board syncs both ways with GitHub issues and a Project, by polling with gh, off by default, and private text never leaves

Status: accepted
Date: 2026-12-24
Card: MOE-1160

## Context

The user wants a project's board on GitHub so that other people can work on it: first a private repository with one invited collaborator, later public ones (MOE-1160 and its three decisions). Cards hold specs, notes and decisions that often name hosts, addresses, companies or people. Moe runs on a personal machine with no public address, is offline at times, and already reads GitHub through the logged-in `gh` (ADR 0022, ADR 0070). A setting is changed only at the host (ADR 0064, ADR 0144). The board has seven lanes and no `wontdo`.

## Decision

1. Off by default, per project. `SetGithubBoard` (LocalOnly) keeps the switch, `owner/repo`, the GitHub Project's number (none: Moe creates one) and the people who may change the board from GitHub. A project that is off makes no request. `PreviewGithubBoard` (LocalOnly) is the dry run: it reads, plans with the same code as a real round, and lists what would go, what would come back and what is held. It writes nothing on either side and works while the switch is off.

2. What goes. One issue for each card that is not done; a card that was done before it had an issue never gets one, so switching on does not publish old work, and one that gets to done later has its issue closed. The issue has: title `MOE-123 title`, the labels `moe:<lane>` (written with `-`, as in `moe:needs-you`) and `moe:urgent`, closed when the card is done; a body with the code, the lane, the codes it depends on and the repository's address; and one Project item in the column of the lane. Labels Moe did not make are left alone.

3. What never goes. Notes, decisions, logs, branches, worktrees, sessions, consequences and files of the project. The spec goes only when a person marked the card public (`SetCardPublic`, LocalOnly). Every text that leaves, titles too, passes one function, `moe_core::private::find`: private, link-local and Tailscale addresses, `*.ts.net` names, e-mails, home folders, and the words of `private-words.txt` in Moe's data folder (companies, private folders such as `/.lab/`). A hit in the spec holds the spec, one in the title or the block holds the whole card; the text already on GitHub stays as it was, and Moe says the kind of what was found, never the text, in the card's log. The words file stays out of every repository. Without it nothing is sent and the board cannot be switched on: a missing list must not read as "nothing is private". A private repository changes none of this.

4. What comes back. An open issue by a listed person becomes a card, also one that was open before the switch. Title, lane (label, Project column, or open and closed), urgency and public text change the card. A comment becomes a note in its log. A merged pull request into the base branch that names a card's code finishes it, when a listed person merged it, whatever Moe did to the card since the merge. Moe keeps the last text both sides had, so that a change it refuses does not end the sharing. Text that came from GitHub and was not changed in Moe keeps following GitHub without the card being public; the opposite way still needs the mark. For any other card the text under Moe's block belongs to GitHub: Moe keeps it there.

5. Who. The listed people are the repository's owner and the ones the user adds. Each change is judged by its author as GitHub reports it. An unlisted or unknown author changes nothing: the card's log says who asked for what, and the next push puts GitHub back as the card is, the text too when card and issue share it. A text that is not shared is left as it is. The words of an unlisted commenter are not copied, because agents read the log.

6. A person has the card. An issue assigned by and to listed people sets `cards.person`. No worker starts on it, from Autopilot, the queue, `spawn_worker` or the board; Autopilot does not integrate it, its lane does not expire, and moving it to validating runs no gates, since the work is not in a branch of Moe. Taking the assignment away gives it back, to the inbox when it was in progress. No code of a fork is fetched or run.

7. Conflicts. For each field Moe keeps the last value both sides agreed on. Changed on one side: it goes to the other. Changed on both: the later change wins, by the times of GitHub's events and of the card's log, and the loser is written in the card's log. What a worker reads does not change under it, as on the board: title, text and urgency do not change from GitHub while a session has the card. The card does not move while somebody is at it: in building or validating with a session, or with a session that is working now. A session that is idle on a card in ready or needs_you does not hold its lane. The request is logged once and GitHub goes back to the card, except for two that wait until they can count: a new text, which stays there meanwhile, and a merged pull request. A person gets the card only when it has no session at all.

8. How. Every 30 s, on the tick of the watchers, off the Host's actor: one GraphQL query of the issues updated since the last round and the merged pull requests, one of the Project's items, then the plan, then the writes. No webhook. Changes within a round go together. Everything runs through `gh api` with the body on stdin: Moe never sees, stores or logs a token.

9. Offline and failures. A round that cannot read backs off, 30 s doubling to 1 h, and the board works as always. A write that fails leaves a note on its card and that card waits the same way; three in a row end the round. A round creates at most 10 issues, under GitHub's limit of 80 new things a minute. The issue's number is saved before anything else is written to it. An issue whose number was lost (a timeout after GitHub created it) carries the card's code in its body and is adopted, if Moe's own account wrote it, before any is created.

10. `wontdo`. An issue closed as "not planned" (or as a duplicate) puts the card in done, with the note "não planejada" and the reason kept, so Moe never turns it into "completed". The board has no other lane for it.

11. Storage, migration 14, additive: `cards.issue`, `cards.person`, `cards.public_spec` (all empty for existing cards), `github_cards` (what both sides last agreed) and `github_boards` (settings and progress).

## Options considered

Webhook: needs a public address for a personal machine, or a relay that sees private repositories. Polling costs about 600 of the 5000 points an hour.
REST with ETag: it does not say who changed a title or a label without one more request per issue, and `gh` reports a 304 as a failure.
A trait or a plugin for trackers in general: nothing asks for a second one.
Sending each move as it happens: more requests, no joining of quick moves, and a second path to keep right after being offline.
Redacting private text instead of refusing: a half-removed name still leaks, and nobody notices.
A `wontdo` lane: it changes the database, the protocol, both apps and every agent's prompt, for one state that a note tells.
Adding Moe's columns to a Project the user already has: GitHub replaces the whole list of options and items can lose theirs, so Moe refuses one that lacks them and offers to create its own.
An issue for the cards that were already done: a thousand closed issues do not help a collaborator and publish more than they need. There is no option to bring them in.

## Consequences

Turning it off stops every request at once and leaves GitHub as it is. To remove what was published, with `R=owner/repo`:
- close the issues: `for l in inbox building validating needs-you paused ready; do gh issue list -R $R --label "moe:$l" --state open --limit 1000 --json number -q '.[].number' | xargs -n1 -I{} gh issue close {} -R $R; done` (`gh issue delete` removes one for good, and needs admin);
- delete the Project: `gh project delete <number> --owner <owner>`;
- delete the labels: `gh label list -R $R --search moe: --json name -q '.[].name' | xargs -I{} gh label delete {} -R $R --yes`.
GitHub keeps the history of a text that was published by mistake: deleting the issue is the only way to remove it.

`gh` needs the `project` scope once: `gh auth refresh -s project`.
A change made on GitHub in the second between Moe's read and its write of the same field can be overwritten; GitHub's own timeline still shows it.
A pull request that only mentions a card's code also finishes that card when it lands.
A private word that is not in the file is not caught in a card marked public or in a title: the preview is the place to look before switching on.
