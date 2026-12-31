# Codegraph on Moe's own source

Card MOE-1444. The person asked if Codegraph would help Moe, and then said yes to a trial. It led to [ADR 0210](../adr/0210-the-map-of-symbols-is-made-by-a-pinned-codegraph-for-the-per.md) and to [the spec](../specs/2026-12-29-a-map-of-symbols.md).

## What was tried

[Codegraph](https://github.com/colbymchenry/codegraph) 1.6.7 (MIT), in a folder apart, on copies of this repository, with its statistics off and without its installer, so no configuration of any agent changed.

## Evidence

The index, on a Mac with Apple silicon:

- 746 files, 26,091 symbols, 126,088 links, in 6.8 s, with 1.4 GB of memory at the peak. It takes 132 MB of disk, and the program about 300 MB more.
- Reading what changed takes 1.1 to 2 s.
- Many links are only a guess: two things with one name. With the rule in `code_map::graph` for what is sure, 98.4 % of the uses that were checked by another way are there as sure ones.

An agent with it and without it: Sonnet 5.6, the same four questions, twice each, sixteen runs. The numbers are the average of two.

| Question | Without | With |
|---|---|---|
| Who calls a function whose name is common | 12 s, 0.04 USD | 9 s, 0.12 USD |
| Who calls one method | 14 s, 0.05 USD | 5 s, 0.02 USD |
| The path of a press, from the button to the disk | 50 s, 0.18 USD | 27 s, 0.21 USD |
| The path of a click, from a guest's browser to the engine | 30 s, 0.19 USD | 29 s, 0.25 USD |

It was 34 % faster and about 30 % more expensive, and in one of the questions about a path it left out a step that the search had found.

## What went wrong in the trial

- The first measure was thrown away: two of its servers in one folder waited for each other. After that each run had a copy of its own.
- Its check for updates wrote a file in the home folder. Moe turns that check off.

## Decision

- Agents are not given it. Faster, dearer and with a step missed is not a gain, and a tool that is always there costs in every conversation.
- The person is: the impact panel compared words, and this knows who uses what. Moe runs the program itself, reads its index, and says which uses are sure and which are a guess.

## Learned

- A map is worth what it says of its doubts: with every link taken as sure, a method called `new` has every `new` of the project.
- The question to measure was not only "is it faster" but "does the answer have everything".

## 2026-12-31: agents have it after all

The person asked for the map to come and to follow the files by itself, and for a search of symbols in the script (MOE-1507). The decision above stood on two things that are not so any more. A tool was there in every message, and a function of a script costs only its answer. And what agents did in its place was measured in MOE-1504: to find where a line of a diff was made and who used it took four text searches, one of them with 90 lines about the word "missing". The step that was missed in the trial is still a risk, so the answer says what is only a guess, and that macros are not seen.

Found on the way: the id Codegraph gives to a symbol has the line in it. An agent that writes above a symbol changed its id, and the page somebody had open would have said that the symbol is gone. The id is Moe's now: the file and the name.

