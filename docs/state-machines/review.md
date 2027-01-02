# The review of an issue

MOE-1591, ADR 0236. In the code: `moe-db/src/review.rs` (what is kept), `moe_host::review` (the rounds, the reviewers, the answers), `Host::integrate_missing` (what an issue lacks to go in). The lanes are in [card](card.md), what is said on an issue in [comment](comment.md).

A review is a round of an issue: a commit, the tests of it, who reads it and what each says. An issue has at most one open round, the last.

## A round

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| none | the issue goes to validating | testing | | a round with the commit of the branch, and its tests in line |
| testing | the code changes | testing | | the round is of the new commit; the tests that did not end are cancelled and run again |
| testing | the tests pass | reading | | who reviews is called: the common reviewer; the members the issue is marked with and the adversary, when the project has `review_council` |
| testing | the tests pass | skipped | the change is small in a project with the fast lane, nobody else is to read it and no review before has anything against it; or there is no copy to read | the issue is ready |
| testing | the tests fail | tests | | the worker gets the end of the log, as in [card](card.md) |
| reading | a reviewer gives its verdict, or fails | reading | another one did not answer yet | the reviewer hears how many are missing, and nothing of what they said |
| reading | a verdict comes and the branch moved since | moved | | the verdict is refused, and a round of the new commit begins with its tests |
| reading | the last one answers | refused | one of them refused | the issue is a draft again with the reason, and what the person answered to the old plan is gone |
| reading | the last one answers | changes | one asked for changes, and this is no disagreement (the next line) | the issue is building, and who made it gets every comment at once |
| reading | the last one answers | person | the same, and a comment of an earlier round is still not settled after 3 rounds in changes, or there were 6 in a row, each for something new. They are counted since the last agreement, or since it last went to the person | the issue is in needs_you, with each side in a sentence |
| reading | the last one answers | approved | the common reviewer approved, and nobody asked for more | every comment is closed; the issue is ready |
| reading | the last one answers | failed | the common reviewer failed twice | the issue is in needs_you: nobody judged the code |
| testing, reading | the issue leaves validating by another hand | stopped | | the tests that did not end are cancelled. It judges nothing: what a round before said still holds |
| none | the orchestrator moves the issue to ready | none | | its own comments are closed, and its own round of one comment with them. What a reviewer asked for still holds, and it is told so |
| none | the person moves the issue to ready | skipped | a round judged it and did not approve | every comment is closed: they take it as it is |
| none | the orchestrator sends the issue back with a note, from validating or ready | changes | | a round of one comment, the note. It moves the issue where it said, whatever the count |
| none | the person sends the issue back with a note, from validating or ready | changes | | a round of their note, and of what they wrote on lines of the code in the last rounds (MOE-1592) |
| none | the person sends the issue back with a note, from needs_you | changes | the last round ended in person or failed, or a line has a comment of theirs that nobody was asked to fix | the same, and who makes it reads it once. With neither, the note answers a question of who makes it: no round |
| any | the person refuses the issue, before it is done | stopped, when it was open | it has a reason, and is not in a bundle | the issue is a draft again with the reason, as when a reviewer refuses |

`skipped`, `tests`, `moved`, `refused`, `changes`, `person`, `approved`, `failed` and `stopped` are ends. A round that ended never opens again.

## A reviewer in a round

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| reading | it approves | approved | the commit it names is the one of the round | its comments are only remarks: they hold nothing |
| reading | it asks for changes | changes | the same | each comment is open. With no comment, its sentence is the comment |
| reading | it refuses | refused | the same, and it is not the adversary | |
| reading | the adversary asks for changes with no proof | reading | | nothing is kept, and it is told to give the proof or to approve |
| reading | its turn ends with no verdict, and nothing of it goes on | reading | the first time | it is asked once more |
| reading | its turn ends with no verdict, and nothing of it goes on | failed | the second time, or a member of the council | a common reviewer that failed is called again once |
| reading | its session is gone | failed | | |
| reading | Moe starts again | reading | | another one takes its place; who answered stays as it is |
| none | it is called after another one answered in the same round | reading | | it gets what earlier rounds left open, and nothing of what was said in this one |

The `board_move` of a reviewer is a verdict too: ready approves, building asks for changes with the note as the one comment.

## A comment of a round

| State | Event | Next | Condition | Effect |
| --- | --- | --- | --- | --- |
| open | who made it says it is fixed | fixed | the commit is in the branch | |
| open | who made it disagrees | disagreed | with a reason | the reason is an answer under the comment |
| fixed, disagreed | who made it answers again | fixed, disagreed | | the last answer is the one that counts |
| open, fixed, disagreed | who opened it closes it in a later round | closed | | |
| fixed, disagreed | who opened it asks for changes again and does not close it | open | | the next answer is still owed |
| open, fixed, disagreed | a round ends approved or refused, or the person moves the issue to ready | closed | | |

A comment with none of these states is a remark: it holds nothing. What the person writes on a line of the code is one, until they ask for changes. The next round begins by the ones that are not closed.

## What does not fit

- A verdict about another commit than the one of the round is refused and changes nothing.
- A second verdict of the same reviewer is refused.
- A verdict when no round is open, or by who was not called to it, is refused.
- An answer by who does not have the issue, or to a comment that is closed or is only a remark, is refused.
- No verdict accepts an impact or a plan: that is only the person's (ADR 0229).

## What an issue lacks to go in

`Host::integrate_missing` gives it, each with its reason, in this order. `integrate`, the batches and Autopilot refuse by it. `tests` and `conflict` are not in it: only the read for the screen (`GetCardReviews`) adds them, because they need git and the log of the gate. Neither opens a way in: an issue whose tests did not pass is not ready, and the integration runs them and the merge itself.

| What | Lacks it when |
| --- | --- |
| bundle | it is a member of one that is not done |
| lane | it is not ready |
| blocked | an issue it depends on is not done |
| busy | another one is going in |
| branch | it has none |
| impact | the report of this very change is not there |
| read | it is sensitive and the orchestrator did not say it read the change |
| tests | it is not ready, and the tests of the last round did not pass. Of a ready one the integration runs them on the whole |
| review | the last round that judged it did not approve it |
| comments | a comment is open, fixed or disagreed |
| conflict | the branch conflicts with the base. Only the read for the screen looks: the integration finds it by itself and tries to solve it |

## What the page of an issue says of its integration

The Host keeps no state for it: the screen reads it from the log of the issue (`pr::merge` of moe-ui, MOE-1592), from the last `gate` entry
`integrate started`. While it runs and the page is in sight, the log and the review are read again at most every 5 seconds, and when a
`CardChanged` arrives. Anything else in the log changes nothing.

| State | Event | Next state | Condition | Effect |
| --- | --- | --- | --- | --- |
| none | `integrate started` is noted | runs | | "Integrando", with the last note of the gate; the row of another integration is not shown |
| runs | another note of the gate | runs | | that note is the one shown |
| runs | `integrate finished` | none | no `integration failed` was noted | the page says where it went in |
| runs | `integrate finished` | failed | `integration failed` was noted | the first line of why, beside the button, which can be pressed again |
| failed | the issue moves | none | | the failure is no longer what stands |
| failed | `integrate started` is noted | runs | | |
