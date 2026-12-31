# The map of the symbols of a project

Cards MOE-1444, MOE-1507. In the code: `moe_host::code_map` (`want`, `start`, `remove`, `read`, `fresh`), `moe_proto::MapState`, and on the screen `moe_rune::view::symbols`.

Each project has its own. The program that makes it is one for all of them.

| State | Event | Goes to | Condition | What else happens |
|---|---|---|---|---|
| off | somebody opens the symbols, an agent looks for one, or the person asks for it | getting | the program is not on the computer | it is downloaded; other projects that ask wait for the same download |
| off | the same | reading | the program is there | |
| getting | the program came | reading | its SHA-256 is the expected one | it is put in its place, whole |
| getting | the download stops | failed | | what came is thrown away |
| getting | another file came | failed | | it is thrown away, and nothing is installed |
| reading | the project was read | ready | | |
| reading | it stops, or takes more than 20 minutes | failed | | what it wrote in the project is thrown away |
| getting, reading | Moe closes | off | | what was half done is not a map, and is done again from the start |
| failed | the person asks again | getting | | |
| ready | a file changed | ready | | what changed is read once somebody asks. Who asks waits two seconds for it from its start, and then gets the map from before, which says it is behind; an impact radius waits for all of it, since it goes by the lines; an open page asks every 8 seconds, and the symbol that is open is read again |
| ready | a file changed and it could not be read | ready | | the map says it may be behind |
| ready | the person deletes it | thrown away | | the map goes; the program goes too when no project has one |
| getting, reading | the person cancels | thrown away | | the program is ended, and what it wrote in the project goes |
| thrown away | the person asks for it | getting | | |
| any | | unavailable | there is no version tried on this system | nothing is offered |

## What does not fit

- `thrown away` is shown as `off`. It is a file called `off` in the project's folder of the map, and nobody but the person takes it out of there: neither a page nor an agent makes the map again.
- A project that is in no git repository is `off` until the person asks: it may be a home folder.
- What failed is not tried again by itself until Moe starts again.
- Asking for a map that is there, or on its way, changes nothing.
- Nobody looks at the files while nobody asks: there is no watcher and no process that stays.
- Files are looked at again two seconds after the last time at the earliest, or fifteen where git does not say what changed.
- An index that is not whole is never read as a map. `failed` is only in memory: after a restart it is `off`.
- A folder called `.codegraph` is of the person, and is not touched. Moe's is `.codegraph-moe`, and git ignores it because of a file inside of it.
- A change in another repository inside of the project is not in the map: its impact goes by words.
