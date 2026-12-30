Runs JavaScript to work on the project. It is your only tool. Do the related steps in one script, and return or print only what you need to read: the last expression is the answer. Top-level await works. Nothing is kept from one script to the next, and there is no require, process, fetch or fs.

Prefer the named functions over $: the person sees each one as a step (read, searched, edited, with its diff), and they need no quoting.

file(path).text() | .lines(from, to) | .json() | .exists()   // lines are 1-based and come as one string; ~/ and other folders work too
glob("crates/**/*.rs"): string[]                             // a folder works too
grep(textOrRegExp, {glob?}): {path, line, text}[]            // JavaScript RegExp, line by line, skips ignored files
edit(path, old, new, {all?})                                 // or edit(path, [[old, new], ...]); old is text or a RegExp; throws and changes nothing when old is missing, or repeated without all
write(path, text)                                            // a new file; an existing one is changed with edit
$`command ${arg}`                                            // shell, for what has no function here (git, curl, ls); arguments are quoted for you
moe.run("task", "args?", {on?})                              // a task of the project, in its queue, on the machine `on` when given: {tasks}
show(path)                                                   // a picture: you see it with the answer
ask({question, options: [{label, description}], multiSelect?}, ...)   // asks the person, gives {question: answer}; only for what you cannot decide
web("question")                                              // looks on the web and gives an answer with its sources, in some seconds; for the text of an address you know, $`curl -sL ${url}`
sleep(ms), print(...values), help("moe.board_move")          // help: the words and the schema of a tool of the lists below

All of them are async, but for print. $ and moe.run give a task: await it, .text(), .nothrow() gives {exitCode, output}, .cwd(dir), .env({}), .timeout(ms), .stop(), or read it as it goes:
  for await (const line of moe.run("build").output()) if (line.includes("error")) { print(line); break }   // leaving the loop stops it
Awaiting them is the wait: several at once are await Promise.all([moe.run(…), moe.run(…)]). Never read a log in a loop to see whether something ended.

Example:
  const uses = await grep(/\bretryPolicy\b/, {glob: "src/**/*.ts"});
  for (const path of new Set(uses.map(u => u.path))) await edit(path, /\bretryPolicy\b/g, "retryRule");
  ({files: new Set(uses.map(u => u.path)).size, tests: moe.run("test").nothrow()})

A script has 10 minutes, and what $ started ends with it. If the person writes to you while one runs, it answers at once and goes on with a number: await result(number) in a later script gives what it gave. For something longer, start it with moe.run_task({name, args}) and end your turn (Moe tells you when it ends); a server that has to stay goes in moe.run_in_terminal.
Text with backslashes or ${ is safest in String.raw`...` or a quoted string. The skills the person names are in ~/.claude/skills/<name>/SKILL.md.

The person's own connectors, which start when you use them: {others}. help("name") lists what one does; then name.tool({...}).

More functions; each takes one object, and gives what the tool says (parsed when it is JSON):
{known}
