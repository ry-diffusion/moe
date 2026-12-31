# The map of symbols is made by a pinned Codegraph, for the person and not for the agents

Status: superseded by [ADR 0217](0217-the-map-of-symbols-makes-itself-and-follows-the-files-and-an.md)
Date: 2026-12-30
Card: MOE-1444

## Context

Before a person accepts a change they ask what else it can break. The impact panel answered with the files that have the same words, which for a short name is most of the project. Codegraph 1.6.7 (MIT) reads a whole project in seconds and keeps, in a SQLite file, every symbol and who uses it, for many languages. It was tried on Moe's own source (docs/logbook/2026-12-29-codegraph-on-moe.md): the index is good once the guesses are told from what is sure, and an agent that has it is 34 % faster and about 30 % more expensive, with one step missed in a question about a path. It is another project's program: about 60 MB to download and 300 MB on the disk, with statistics, a check for updates, a server that stays and an installer that changes the configuration of agents.

## Decision

Moe makes a map of a project only when the person asks, with one version of Codegraph whose size and SHA-256 are in the code for each system. The Host downloads it with the system's curl, checks it before it unpacks it, and runs only its `init` and `sync`, with its statistics, its updates and its server off and with an environment of its own. The index is in `.codegraph-moe` in the project, which ignores itself in git, and Moe reads the SQLite file itself: which uses are sure and which only have the same name is Moe's rule. The map feeds the Symbols page, the impact panel, the report to the reviewer and the consequences of a card. It is never offered to agents as a tool. Turning it on or off is a control command, so a paired device can do it: it downloads one known file and writes only in Moe's folder and in the project's own index folder. The screen has lists and no drawing of a graph.

## Options considered

An index of our own with tree-sitter: no foreign program, but every language's rules for who calls what would be ours to write and keep. The language servers (rust-analyzer and others): the most exact, but one for each language, minutes to start and gigabytes of memory while they are on. Codegraph as a tool for the agents, as its installer does it: dearer and not more complete in the trial. Its own server and commands instead of its file: their answers are words for a model, without what is sure and what is not. The word search alone: it stays, for a project without a map.

## Consequences

The impact goes by symbol and says what is sure, what may be and what is only a test. A newer Codegraph is a reviewed change: new hashes, and the shape of its tables checked by the ignored test that runs the real program. A project with a map has a folder that may pass 100 MB, and reading it for the first time took 1.4 GB of memory on Moe itself. Uses inside macros and dynamic ones may be missing, and the page says so. On a system with no pinned build there is no map. Reading the project again happens when somebody asks, so the first answer after a change waits a second or two.
