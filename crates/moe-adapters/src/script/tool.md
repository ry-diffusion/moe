Runs JavaScript to work on the project. {only} Do the related steps in one script, and return or print only what you need to read: the last expression is the answer. Top-level await works. Nothing is kept from one script to the next, and there is no require, process, fetch or fs.

Prefer the named functions over $: the person sees each one as a step (read, searched, edited, with its diff), and they need no quoting.

file(path).text() | .lines(from, to) | .json() | .exists()   // lines are 1-based and come as one string; ~/ and other folders work too
glob("crates/**/*.rs"): string[]                             // a folder works too, in the project or out of it ("~/x/**/*.rs"); ignored files only when their folder is named
grep(textOrRegExp, {glob?, before?, after?}): {path, line, text}[]   // for text that is no name of the code. JavaScript RegExp, line by line, in the files of glob; before and after put that many lines around each match in its text
graph.find("Host::save", {kind?, limit?}): {name, kind, at, users}[]   // the names of the code (functions, methods, types, constants), from an index that follows the files: where is X
graph.users("Host::save"): {name, at, maybe?, test?}[]       // who calls it. maybe: only the name is the same
graph.read("Host::save"): string                             // all of its text, under its path and lines: no guessing of lines, no whole file
graph.rename("Host::save", "store"): {files, lines, missed, left}   // it and every use the index is sure of, all or none, each a diff. missed: {path, line, text}[], what reads like a use and the index is not sure of (in a macro, of another type with that name): look at each and edit the ones that are. left: the same word in comments and texts. Run the check after
edit(path, old, new, {all?})                                 // or edit(path, [[old, new], ...]); old is text or a RegExp; throws and changes nothing when old is missing, or repeated without all
write(path, text)                                            // a new file; an existing one is changed with edit
$`command ${arg}`                                            // shell, for what has no function here (git, curl, ls), never to read, search or edit a file; arguments are quoted for you
moe.run("task", "args?", {on?})                              // a task of the project, in its queue, on the machine `on` when given: {tasks}
moe.task("name or id")                                       // the same for one this conversation started before, in any script: await it for its end and its output
agent({name: "Reads the ADRs", prompt, files?, never?, model?}): string   // another agent does a part and this is its answer: it has your folder and sees nothing of this conversation, so tell it all; several at once with Promise.all. It may change NO file until you name them: files: ["src/tree.rs", "docs/specs"], files and folders of the project, no patterns; never: ["Bash(git stash*)", "mcp__name"], what it may not do. Its $ is held to the same files, and it cannot commit. Without files its answer is what it would change; ask again under the same name with files and it does it, and it keeps them until you give others. Two at work never have the same file, and none gets more than you have. model is how strong it is, and the person pays for it: "lite" searches, reads, compares and sums up, however hard the subject is (what it is with no files; you think over what it brings), "normal" does a part with a clear brief, "hard" is for a part that is delicate to change, "extreme" for what hard did not solve. The person chose the engine and the model of each. `name` is what it does, in few words; Moe gives it a person's name too, and the person sees "Davi · Reads the ADRs" and may call @Davi. agent({name}) waits again for one that goes on; the same name with a new prompt goes on from what it did
show(path)                                                   // a picture: you see it with the answer
ask({question, options: [{label, description}], multiSelect?}, ...)   // asks the person, gives {question: answer}; only for what you cannot decide
{web}sleep(ms), print(...values), help("moe.board_move")          // help: the words and the schema of a tool of the lists below

All of them are async, but for print. $, moe.run and moe.task give a task: await it, .text(), .nothrow() gives {exitCode, output}, .cwd(dir), .env({}), .timeout(ms), .stop(), or read it as it goes:
  for await (const line of moe.run("build").output()) if (line.includes("error")) { print(line); break }   // leaving the loop stops it
Awaiting them is the wait: several at once are await Promise.all([moe.run(…), moe.run(…)]). Never sleep or read a log in a loop to see whether something ended.

Ask graph first for what has a name in the code: it answers in one step what takes a grep, a guess of the lines and two reads. Two with one name: say the whole name, or {in: "path"}. In a worktree it knows the project's own checkout: what is new in yours is not in it.

Examples:
  print(await graph.read("retryPolicy"), await graph.users("retryPolicy"))   // before a change: what it is and who it touches
  const r = await graph.rename("retryPolicy", "retryRule");
  for (const f of r.left.filter(f => f.path.endsWith(".md"))) await edit(f.path, /\bretryPolicy\b/g, "retryRule");
  ({r, tests: moe.run("test").nothrow()})

A script has 10 minutes, and what $ started ends with it. {leaves} A task that takes longer goes on without the script, which says so: end your turn, and Moe tells you when it ends; a server that has to stay goes in moe.run_in_terminal.
Text with backslashes or ${ is safest in String.raw`...` or a quoted string.{skills}

The person's own connectors, which start when you use them: {others}. help("name") lists what one does; then name.tool({...}).

More functions; each takes one object, and gives what the tool says (parsed when it is JSON):
{known}
