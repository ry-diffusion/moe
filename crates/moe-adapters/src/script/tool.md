Runs JavaScript to work on the project. {only} Do the related steps in one script, and return or print only what you need to read: the last expression is the answer. Top-level await works. Nothing is kept from one script to the next, and there is no require, process, fetch or fs.

Prefer the named functions over $: the person sees each one as a step (read, searched, edited, with its diff), and they need no quoting.

file(path).text() | .lines(from, to) | .json() | .exists()   // lines are 1-based and come as one string; ~/ and other folders work too
glob("crates/**/*.rs"): string[]                             // a folder works too, in the project or out of it ("~/x/**/*.rs"); ignored files only when their folder is named
grep(textOrRegExp, {glob?, before?, after?}): {path, line, text}[]   // JavaScript RegExp, line by line, in the files of glob; before and after put that many lines around each match in its text
symbols("Host::save", {uses?, kind?, limit?}): {name, kind, at, users, signature?, about?, used_by?, uses?}[]   // from an index of the code, so with no noise: "where is X" and, with uses, "who calls X" ({name, at, maybe?, test?}[]; maybe: only the name is the same). It has the project's own checkout, not a worktree
edit(path, old, new, {all?})                                 // or edit(path, [[old, new], ...]); old is text or a RegExp; throws and changes nothing when old is missing, or repeated without all
write(path, text)                                            // a new file; an existing one is changed with edit
$`command ${arg}`                                            // shell, for what has no function here (git, curl, ls), never to read, search or edit a file; arguments are quoted for you
moe.run("task", "args?", {on?})                              // a task of the project, in its queue, on the machine `on` when given: {tasks}
moe.task("name or id")                                       // the same for one this conversation started before, in any script: await it for its end and its output
agent({name: "Reads the ADRs", prompt, model?}): string        // another agent does a part and this is its answer: it has your folder and your permissions and sees nothing of this conversation, so tell it all; several at once with Promise.all, never on the same files. The person sees each by its name. agent({name}) waits again for one that goes on; the same name with a new prompt goes on from what it did
show(path)                                                   // a picture: you see it with the answer
ask({question, options: [{label, description}], multiSelect?}, ...)   // asks the person, gives {question: answer}; only for what you cannot decide
{web}sleep(ms), print(...values), help("moe.board_move")          // help: the words and the schema of a tool of the lists below

All of them are async, but for print. $, moe.run and moe.task give a task: await it, .text(), .nothrow() gives {exitCode, output}, .cwd(dir), .env({}), .timeout(ms), .stop(), or read it as it goes:
  for await (const line of moe.run("build").output()) if (line.includes("error")) { print(line); break }   // leaving the loop stops it
Awaiting them is the wait: several at once are await Promise.all([moe.run(…), moe.run(…)]). Never sleep or read a log in a loop to see whether something ended.

Example:
  const uses = await grep(/\bretryPolicy\b/, {glob: "src/**/*.ts"});
  for (const path of new Set(uses.map(u => u.path))) await edit(path, /\bretryPolicy\b/g, "retryRule");
  ({files: new Set(uses.map(u => u.path)).size, tests: moe.run("test").nothrow()})

A script has 10 minutes, and what $ started ends with it. If the person writes to you while one runs, it answers at once and goes on with a number: await result(number) in a later script gives what it gave. A task that takes longer goes on without the script, which says so: end your turn, and Moe tells you when it ends; a server that has to stay goes in moe.run_in_terminal.
Text with backslashes or ${ is safest in String.raw`...` or a quoted string.{skills}

The person's own connectors, which start when you use them: {others}. help("name") lists what one does; then name.tool({...}).

More functions; each takes one object, and gives what the tool says (parsed when it is JSON):
{known}
