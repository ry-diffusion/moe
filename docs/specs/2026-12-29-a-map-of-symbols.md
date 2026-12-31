# A map of the symbols of a project

Cards: MOE-1444, MOE-1508 (the page of a symbol), MOE-1507 (it makes itself, and agents have it). The decisions are [ADR 0210](../adr/0210-the-map-of-symbols-is-made-by-a-pinned-codegraph-for-the-per.md) and [ADR 0217](../adr/0217-the-map-of-symbols-makes-itself-and-follows-the-files-and-an.md), the trial before it is [in the logbook](../logbook/2026-12-29-codegraph-on-moe.md), and the states are in [code-map](../state-machines/code-map.md).

Status: built. The person asked for it on 2026-12-29, after the trial: to see how Dune shows it, do it in Moe and make that screen better.

## The problem

The person accepts changes that agents make. Before that they ask one thing: what else can this break? The impact panel answered with the files that have the same words as what changed. A short name is in dozens of files that have nothing to do with it, so the answer was read and then ignored.

## What it does

- A project may have a map of its symbols: its functions, methods, types and values, and who uses each. It is made the first time somebody needs it, project by project: the page, or an agent. One that the person deleted stays deleted, and a folder with no git waits for the button.
- **Símbolos** is a page of the project, under Código. It lists the symbols, the most used first, and looks for a name or a file, of one kind or of all.
- A symbol says how far a change of it goes before anything else: how many uses may break, in how many files, how many are tests, and how many only have the same name. All of them are counted. The parts of the project they are in are a choice that leaves only that part.
- Then who uses it, by file, in this order: for sure, in the tests, who may use it (only the name is the same), and last what it uses itself. Each goes to its own page or to its line in the source, and back.
- With a map, the impact panel goes by symbol: each name that changed, with who uses it and was not changed too. The files that use it for sure and are not tests make the risk. Without a map it goes on comparing words, says so, and has the way to the map.
- It follows the files. The page looks again every 8 seconds while it is open, and the symbol that is open too.
- An agent has it in a script, by the name of a thing (MOE-1535): `graph.find` says where it is, `graph.users` who uses it and what is only a guess, `graph.read` gives all of its text, and `graph.rename` changes the name there and on every line it is used on for sure, all or none; the same word elsewhere is told and not touched. Measured on Moe on 2026-12-31: of 11 987 names that are used, 11 936 had every use on the line the map says, and most of the others are lines that say `Self`. In two days of about 8 000 scripts `symbols` was asked 31 times and `grep` 3 533, a third of them for where something is declared: so the words that teach the tools name `graph` first, and a script that looks for a declaration with `grep` is told once.
- The report that goes to a reviewer, and the consequences of a card, are made from the same map.

What each state says and offers:

| State | What the person reads | What they can do |
|---|---|---|
| Off: deleted, or no git | what it is for, that a program is downloaded once, how much disk it takes, that the code does not leave the computer | make it |
| Downloading, reading | how far it is, and that the page can be left | cancel |
| Failed | what went wrong, in words, and what to look at | try again |
| Not for this computer | that there is no version tried on this system | |
| Ready | the names | look for one, open one, delete the map |
| Ready, behind the files | the same, with a line that says so | |

## What it does not do

- No drawing of the whole project as a graph. Dune lists too; with thousands of names a drawing does not answer "who uses this".
- No path from one symbol to another, and no users of users. One step at a time, with a way back.
- A worktree has no map of its own. What changed in it is looked for in the map of the project, by line where the file is the same and by name where it is not.
- Uses inside of macros, and the ones put together at run time, may be missing. The page of a symbol says so.

## How anybody checks it

- The tests `code_map` of `moe-host`, `blast_radius` of `moe-core` and `symbols` of `moe-rune`.
- With the network, the ignored test `the_real_program_makes_a_map` of `moe-host`: it downloads the program and makes a real map.
- The scenes `source-symbols`, `source-symbol`, `source-symbol-many`, `source-map-off`, `source-map-getting`, `source-map-failed`, `source-map-none`, `changes-blast` and `changes-impact` of `moe-rune-fixture`.
