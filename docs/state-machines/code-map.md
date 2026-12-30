# The map of the symbols of a project

Card MOE-1444. In the code: `moe_host::code_map` (`start`, `remove`, `read`, `fresh`), `moe_proto::MapState`, and on the screen `moe_rune::view::symbols`.

Each project has its own. The program that makes it is one for all of them.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| off | the person asks for it | getting | the program is not on the computer | it is downloaded; other projects that ask wait for the same download |
| off | the person asks for it | reading | the program is there | |
| getting | the program came | reading | its SHA-256 is the expected one | it is put in its place, whole |
| getting | the download stops | failed | | what came is thrown away |
| getting | another file came | failed | | it is thrown away, and nothing is installed |
| reading | the project was read | ready | | |
| reading | it stops, or takes more than 20 minutes | failed | | what it wrote in the project is thrown away |
| getting, reading | the person cancels | off | | the program is ended, and what it wrote in the project goes |
| getting, reading | Moe closes | off | | what was half done is not a map, and is done again from the start |
| failed | the person asks again | getting | | |
| ready | a file changed | ready | | the next one who asks waits while what changed is read, a second or two |
| ready | a file changed and it could not be read | ready | | the map says it may be behind |
| ready | the person deletes it | off | | its folder goes; the program goes too when no project has a map |
| any | | unavailable | there is no version tried on this system | nothing is offered |

## What does not fit

- Asking for a map that is there, or on its way, changes nothing.
- Nobody looks at the files while nobody asks: there is no watcher and no process that stays.
- Files are looked at again two seconds after the last time at the earliest, or fifteen where git does not say what changed.
- An index that is not whole is never read as a map. `failed` is only in memory: after a restart it is `off`.
- A folder called `.codegraph` is of the person, and is not touched. Moe's is `.codegraph-moe`, and git ignores it because of a file inside of it.
- A change in another repository inside of the project is not in the map: its impact goes by words.
