# One place for the code, where everybody is seen

Cards: MOE-1505 (one page), MOE-1506 (who is where), MOE-1509 (the person writes too).

Status: agreed on 2026-12-31, with one change to what was proposed: it is laid out as VS Code is, and the agents are asked from inside of it. The person asked for the pages Worktrees and Source to be one, for a cursor of each agent that shows what each one is doing, for a decent code editor, and for agents one can ask by name ("@Roberto knows the design") that also talk to each other, all of it easy to look at.

## The problem

The code of a project is in two pages that do not know of each other: Source has the files of the project's own checkout, and Worktrees has a list of copies with no files in it. An agent works in a copy, so what it writes is in neither. And what an agent does right now is only words in its conversation: to see five agents one opens five conversations.

## What it does

**One page, Code**, in the place of the two, with the places people know from VS Code:

| Where | What |
|---|---|
| Left | the files as a tree, with a mark on what changed and a dot of who is in each. Over them, whose copy it is: the project's, or the one of an agent, by its name and its card |
| Middle, on top | a tab for each open file, with a dot when it is not saved; under them the way to the file, folder by folder |
| Middle | the file, with the number of each line, its colours, folds and search. A file that changed is read as it is or as what changed, side by side when there is room |
| Right | the conversation, which closes: the orchestrator, or whoever is called with "@" |
| Bottom | one line: the branch, how many are at work, the place of the caret |

On a phone each of these is a page of its own, and the tabs are a list.

- What Worktrees says today of a copy (its branch, what was done there last, whether it is loose) is in the choice of the copy.

**Everybody is seen.**

- Each agent that works has a colour and a name. In a file it is a cursor with the name on it: at the lines it reads, or at the ones it just wrote. It glides from one place to the next.
- What it wrote stays in its colour for a few seconds, line by line.
- In the list of the files its dot is on the file where it is, and on the closed folder that has it.
- Over the page, everybody who is at work: a press goes to where that one is, and **Follow** goes with it from file to file until the person scrolls or writes.
- An agent in a copy of its own is seen in the project's file too, at the line that is the same there, fainter, with "in its copy". A press opens its copy.

**One asks who knows.**

- "@Roberto, why is this blue?" on the right goes to Roberto with the file and the lines that are selected, and the answer comes there (MOE-1516).
- An agent of the project may be kept for what it knows: a name, a line that says what ("the design of this app"), and what it read so far. It is asked again days later and goes on from there. The person makes one by saying so in the conversation, or with a button beside the names.
- When one agent asks another, both messages are there, under their names, folded in one line until it is opened.

**The person writes too.**

- On the same page, with ⌘S to save. A dot says that there is something not saved.
- The file on the disk is what is true. When an agent changes the file while the person has not saved, what does not touch the person's lines comes in by itself. What does touch them is shown as a choice: mine, theirs, both.
- An agent never writes over what the person saved: `edit` finds the old text exactly or changes nothing, and reads again.

## Where it comes from

- **The editor is Rune's own `CodeEditor`**, of the version Moe has already: numbers, colours, folds, brackets, several carets, and places in the text that something can be tied to, which is what a cursor with a name needs. It draws the same on the Mac, on the web and on the phone.
- **Where an agent is** comes from its steps: a step that reads has the file and the lines, and an edit has them since MOE-1504. The Host keeps the last place of each session and tells who looks. Nothing is asked of the agents.
- **Two texts put together** is `moe_core::diff::between`, of MOE-1504.

Looked at and left out:

| What | Why not |
|---|---|
| Monaco, CodeMirror | They are web pages: an engine for a page inside of the window, that the phone and the web version cannot share |
| The view of OpenCode's desktop (MIT, in Rune too) | It only reads; people there still ask for an editor. Its map of the changes beside the scroll bar is a good idea to take later |
| Zed's editor | GPL, and it comes with the whole of Zed |
| A CRDT between the agents and the person | The agents write files, not a shared text. The disk already is the place where they meet |

## What it does not do

- No completion, no errors of the compiler, no going to a definition by the language's server. The page of the symbols says where a thing is and who uses it.
- No writing of two people at once in one file, letter by letter.
- A file over 1 MB is only read, as today.

## The order

1. One page that reads: files, tabs, the file, the conversation (MOE-1505).
2. Everybody is seen, and one asks who knows (MOE-1506).
3. The person writes (MOE-1509).

Each one is of use without the next.

Of the first one, these are there since v307: the page in the place of the two, the copies by who works in them, the tree with what changed, the tabs, the marks beside the lines, the conversation at the right and the line at the bottom. 

Of the second one, since v308: who is at work over the file, their lines in their colour, the dots in the tree, Follow, and a file that is read again when an agent wrote it. What is known of a place comes from the steps: Claude's own `Edit` and Codex's own tools say the file and not the lines (those of a script say both), and only the copies Moe made for the cards are told from the project.

Since v315: the search inside of a file, with ⌘F, which marks every place and goes from one to the next; and a question about the lines that are selected: a button puts the file and the lines in the box of the conversation beside it.

Since v316: a file as what changed of it, beside what it was where there is room for both and in one column where there is not. What did not change is folded. `GetSourceFile` sends the text from before for that, when lines of it changed.

Since v318: the blocks of a file close and open beside their numbers, by how far in the lines are, and stay closed when an agent writes in the file; and an agent in a copy of its own is seen in the project's file too, fainter and with "in another copy". It is at the number the line has in that copy, so it may be some lines away.

Since v320: the person writes. ⌘S saves, a dot in the tab says what is not saved, and closing such a tab asks first. Nothing goes to the disk before that. A save says what the file had when the person began: with anything else in it now the Host refuses, the page reads the file again, puts the two together line by line and saves that. Where both changed the same lines the page shows it and nothing is saved until the person says mine, the file's or both. An agent that is in the file the person saved is told of it. What is not saved is kept for the next run on the Mac; on the web it is there until the page is loaded again. A document is written as its text, with the pencil over it. What was done before somebody else's lines came in is not undone past that.

Not yet: who is kept for what they know.

## How anybody checks it

- With three agents at work, two of them in copies: the three are on the page at once, each with its name and at the line its conversation says.
- Follow one of them for a whole task without touching anything.
- The person changes line 10 and does not save, an agent changes line 200: both are there. The agent changes line 10: the person is asked.
- On the phone: the same page, one column at a time.

## Still open

- Whether what the person writes is saved by itself after a pause, in the place of ⌘S. It starts with ⌘S: a build that watches the files would run at half of a sentence.
- Whether the person may write in the copy of an agent that is working. It starts with yes, with the agent told of it.
