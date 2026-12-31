// The functions of a script (MOE-1466). `__now` asks the Host and waits; `__later` answers through `__came`. Both only take and give JSON.
(() => {
  const {__now: host, __later: later, __servers: servers} = globalThis
  delete globalThis.__now
  delete globalThis.__later
  delete globalThis.__servers
  const open = new Map()
  let last = 0

  // Half of an emoji is not text for the other side.
  const pack = args => JSON.stringify(args, (_, v) => typeof v === 'string' ? v.toWellFormed() : v)
  const say = (name, ...args) => {
    const said = JSON.parse(host(name, pack(args)))
    if (said.error !== undefined) throw new Error(said.error)
    return said.ok
  }
  const wait = (name, ...args) => new Promise((good, bad) => {
    const id = ++last
    open.set(id, said => {
      open.delete(id)
      said.error === undefined ? good(said.ok) : bad(new Error(said.error))
    })
    later(id, name, pack(args))
  })
  // What a command or a task gave. Alone it reads as its output; inside of something else, as {exitCode, output}.
  class Result {
    constructor(exitCode, output) { this.exitCode = exitCode; this.output = output }
    get stdout() { return this.output }
    toString() { return this.output }
  }
  const text = x => {
    if (typeof x === 'string') return x
    if (x instanceof Result) return (x.exitCode ? `exit ${x.exitCode}\n` : '') + x.output
    if (typeof x?.then === 'function') throw new Error('this is still to come: put await before it')
    return JSON.stringify(x) ?? String(x)
  }
  const print = (...all) => { say('print', all.map(text).join(' ')) }

  // A path pattern: * and ? stay in one folder, ** crosses them, {a,b} is either.
  const pattern = g => new RegExp('^' + g.replace(/[.+^$()|[\]\\]/g, '\\$&').replace(/\{([^}]*)\}/g, (_, a) => '(' + a.split(',').join('|') + ')').replace(/\*\*\/?|\*|\?/g, m => m === '*' ? '[^/]*' : m === '?' ? '[^/]' : m.endsWith('/') ? '(.*/)?' : '.*') + '$')
  const named = (g, list) => { const re = pattern(g); return list.filter(f => f === g || f.startsWith(g + '/') || re.test(f)) }
  // The project's files, as git knows them. Another folder, or one that git ignores, is looked in when a pattern names it.
  const files = globs => {
    const all = say('files')
    if (globs == null || globs === '.') return all
    return [...new Set([globs].flat().flatMap(g => {
      g = String(g)
      // A folder of Windows, by its letter.
      if (/^[a-z]:\\/i.test(g)) g = g.replaceAll('\\', '/')
      g = g.replace(/^\.\//, '').replace(/(.)\/$/, '$1')
      const away = /^(\/|~|\.\.(\/|$)|[a-z]:\/)/i.test(g), here = away ? [] : named(g, all)
      const at = g.search(/[*?{]/), dir = at < 0 ? g : g.slice(0, Math.max(0, g.lastIndexOf('/', at)))
      if (here.length || !dir && !away) return here
      // The Host looks more loosely, a folder of the path at a time.
      const rest = g.slice(dir.length), [full, list] = say('named', dir || '/', rest.replace(/\{[^}]*\/.*/, '**').replace(/\{[^}]*\}|\?/g, '*'))
      const base = away ? full.replace(/\/$/, '') : dir
      return named(base + rest, list.map(f => f ? base + '/' + f : base))
    }))]
  }

  const file = path => ({
    text: async () => say('read', path),
    lines: async (from = 1, to = null) => say('read', path, from, to),
    json: async () => JSON.parse(say('read', path)),
    exists: async () => say('exists', path),
  })
  const write = async (path, body, o) => say('write', path, text(body), !!o?.overwrite)
  const glob = async globs => {
    const found = files(globs)
    say('globbed', text(globs ?? '.'), found.length, found.slice(0, 20))
    return found
  }
  // Who looks for where a name is declared is told once in a script that the map has it.
  let taught = !servers.moe?.includes('symbols')
  const teach = what => {
    const name = /(?:^|[^\w\\])(?:fn|struct|enum|trait|class|def|function|interface|type|const|impl)(?: |\\s[+*]?)+(\w{3,})/.exec(what instanceof RegExp ? what.source : String(what))?.[1]
    if (taught || !name) return
    taught = true
    print(`(graph.read("${name}") gives all of it, and graph.users("${name}") who calls it, with no grep)`)
  }
  const grep = async (what, where) => {
    teach(what)
    const o = typeof where === 'string' || Array.isArray(where) ? {glob: where} : where ?? {}
    const list = files(o.glob ?? o.path ?? o.in), before = o.before ?? o.context ?? 0, after = o.after ?? o.context ?? 0
    const more = found => before || after ? around(found, before, after) : found
    if (!(what instanceof RegExp)) return more(say('grep', String(what), list))
    const re = new RegExp(what.source, what.flags.replace(/[gy]/g, '')), found = []
    for (const path of list) {
      const lines = say('peek', path)?.split('\n') ?? []
      for (let i = 0; i < lines.length; i++) if (re.test(lines[i])) found.push({path, line: i + 1, text: lines[i]})
    }
    say('grepped', String(what), found.length, new Set(found.map(f => f.path)).size, found.slice(0, 20))
    return more(found)
  }
  // Another agent of Moe that does a part, by a name the person sees, and what it answered.
  const agent = async (who, prompt) => wait('agent', typeof who === 'string' ? {name: who, prompt} : who)
  // From Moe's index of the code: where the ones with this name are and, with {uses: true}, who uses them.
  let noted = false
  const symbols = async (query, o) => {
    const said = await wait('tool', 'moe', 'symbols', {...o, query: text(query)})
    if (said.note && !noted) print(`(${said.note})`)
    noted ||= !!said.note
    return said.symbols
  }
  const own = name => name.split(/::|\./).at(-1)
  const place = at => { const i = at.lastIndexOf(':'); return [at.slice(0, i), +at.slice(i + 1)] }
  const word = name => new RegExp('(?<![\\p{L}\\p{N}_$])' + name.replace(/[$]/g, '\\$&') + '(?![\\p{L}\\p{N}_$])', 'gu')
  // The only one with this name. Of a whole name and the end of others, the whole one is meant.
  const one = async (name, {in: where, ...o} = {}) => {
    name = text(name)
    const all = (await symbols(name, {limit: 200, ...o})).filter(s => (s.name === name || own(s.name) === name) && (!where || s.at.startsWith(where)))
    const whole = all.filter(s => s.name === name), found = whole.length ? whole : all
    if (found.length === 1) return found[0]
    if (!found.length) throw new Error(`the map of the code has nothing called ${name}${where ? ' in ' + where : ''}. It has functions, methods, types and constants: for any other text use grep`)
    throw new Error(`${found.length} are called ${name}: ${found.slice(0, 12).map(s => `${s.name} (${s.at})`).join(', ')}. Say the whole name, or which with {in: "path"}`)
  }
  // The line with this name nearest to where the map has it: a file may have changed since, or be of another copy.
  const nearest = (lines, re, line) => {
    const has = n => lines[n - 1]?.search(re) >= 0
    for (let off = 0; off < 400; off++) for (const n of [line + off, line - off]) if (has(n)) return n
  }
  // The code by its names (MOE-1535).
  const graph = {
    find: (name, o) => symbols(name, o),
    users: async (name, o) => (await one(name, {...o, uses: true})).used_by ?? [],
    // All of one, under where it is.
    read: async (name, o) => {
      const s = await one(name, {...o, places: true}), [path, line] = place(s.at)
      const from = nearest(say('peek', path)?.split('\n') ?? [], word(own(s.name)), line)
      if (!from) throw new Error(`${s.name} was at ${s.at} and is not there any more`)
      const to = from + s.end - line
      return `${path}:${from}-${to}\n${say('read', path, from, to)}`
    },
    // The name of one, where it is and in every line the map is sure of: all of them, or none. The same word elsewhere is told, not touched.
    rename: async (name, to, o) => {
      if (!/^[\p{L}_$][\p{L}\p{N}_$]*$/u.test(to ?? '')) throw new Error(`graph.rename(name, to): ${JSON.stringify(to)} is no name. Give only the new last part: graph.rename("Host::save", "store")`)
      const s = await one(name, {...o, places: true}), was = own(s.name), re = word(was)
      if (was === to) throw new Error(`it is called ${to} already`)
      const there = (await symbols(s.name.slice(0, s.name.length - was.length) + to, {limit: 50})).find(x => x.name === s.name.slice(0, s.name.length - was.length) + to)
      if (there) throw new Error(`there is a ${there.name} already, at ${there.at}. Nothing was changed`)
      const sure = new Map(), lost = []
      for (const at of [s.at, ...s.places.filter(p => !p.maybe).map(p => p.at)]) {
        const [path, line] = place(at)
        sure.set(path, (sure.get(path) ?? new Set()).add(line))
      }
      const next = [], done = new Set()
      for (const [path, lines] of sure) {
        const before = say('peek', path), all = before?.split('\n') ?? [], at = new Set(), away = []
        for (const line of lines) {
          // A use that takes several lines is told by the first.
          let n = line
          while (n < line + 30 && all[n - 1] !== undefined && all[n - 1].search(re) < 0 && !/[;}]\s*$/.test(all[n - 1])) n++
          all[n - 1]?.search(re) >= 0 ? at.add(n) : away.push(`${path}:${line}`)
        }
        for (const n of at) { all[n - 1] = all[n - 1].replace(re, () => to); done.add(`${path}:${n}`) }
        // A line without the name says it otherwise (Self, another name it was given). With the name still in the file, it is the map that is behind.
        if (all.some(l => l.search(re) >= 0 && !/^\s*(\/\/|#|\*)/.test(l))) lost.push(...away)
        next.push([path, before, all.join('\n')])
      }
      if (lost.length) throw new Error(`${was} is not where the map has it: ${lost.slice(0, 8).join(', ')}. The files changed a moment ago, or this is another copy of the project. Nothing was changed: ask again, or use edit`)
      const made = []
      try {
        for (const [path, before, after] of next) { say('edit', path, say('before', path) === before ? before : (() => { throw new Error(`${path} changed meanwhile`) })(), after); made.push([path, before, after]) }
      } catch (e) {
        for (const [path, before, after] of made.reverse()) say('edit', path, after, before)
        throw new Error(`${e.message}. Nothing was changed`)
      }
      // The map does not see every use (one inside of a macro, or of a value whose type is not written): a line that reads like one comes apart
      // from the ones that only have the word.
      const as = was.replace(/[$]/g, '\\$&'), calls = new RegExp(`[.:]${as}(?![\\p{L}\\p{N}_$])|(?<![\\p{L}\\p{N}_$])${as}\\s*(?:\\(|!|::|<)`, 'u')
      const prose = path => /(^|\/)(\.|[^./]+$)|\.(md|mdx|txt|ftl|json|ya?ml|toml|lock|svg|csv|html)$/i.test(path)
      const missed = [], code = [], texts = []
      for (const f of say('grep', was, files())) {
        if (f.text.search(re) < 0 || done.has(`${f.path}:${f.line}`)) continue
        const uses = !/^\s*(\/\/|#|\*|--)/.test(f.text) && (!/function|method/.test(s.kind) || calls.test(f.text))
        ;(prose(f.path) ? texts : uses ? missed : code).push(f)
      }
      const left = [...code, ...texts], rest = Math.max(0, missed.length - 40) + Math.max(0, left.length - 20)
      return {files: next.length, lines: done.size, missed: missed.slice(0, 40), left: left.slice(0, 20), ...(rest && {more: rest})}
    },
  }
  // Each match with the lines around it; two that touch are one.
  const around = (found, before, after) => {
    const all = []
    let path, lines, end
    for (const f of found) {
      if (f.path !== path) [path, lines, end] = [f.path, say('peek', f.path).split('\n'), -1]
      const from = Math.max(0, f.line - 1 - before), to = Math.min(lines.length, f.line + after)
      if (from <= end) all.at(-1).text += lines.slice(end, to).map(l => '\n' + l).join('')
      else all.push({...f, text: lines.slice(from, to).join('\n')})
      end = Math.max(end, to)
    }
    return all
  }

  // Where the text of an edit that was not found almost is.
  const near = (all, old) => {
    const flat = l => l.replace(/\s+/g, ''), want = old.split('\n').map(flat).filter(Boolean), lines = all.split('\n')
    if (!want.length) return ''
    const at = lines.findIndex(l => flat(l) === want[0])
    if (at < 0) return ' No line of the file is like its first line; read the file again.'
    let same = 0, i = at
    for (; i < lines.length && same < want.length; i++) {
      const l = flat(lines[i])
      if (!l) continue
      if (l !== want[same]) break
      same++
    }
    return same === want.length
      ? ` Lines ${at + 1}-${i} are the same but for spaces: ${JSON.stringify(lines.slice(at, i).join('\n').slice(0, 400))}.`
      : ` It starts at line ${at + 1} but line ${i + 1} is ${JSON.stringify(lines[i]?.slice(0, 200))}.`
  }
  // What replaces the match `m`: the language's own rules for $1, $& and functions, told of one match only.
  const instead = (all, m, to) => {
    const said = RegExp.prototype[Symbol.replace].call({flags: '', exec: () => m}, all, to)
    return said.slice(m.index, said.length - (all.length - m.index - m[0].length))
  }
  // As Claude's own Edit: the old text exactly as it is, in one place only, all or nothing.
  const edit = async (path, from, to, o) => {
    const every = o === true || !!(o?.all ?? o?.replace_all ?? o?.replaceAll), before = say('before', path)
    const crlf = before.includes('\r\n') && !/(^|[^\r])\n/.test(before)
    const plain = s => crlf ? s.split('\r\n').join('\n') : s
    let body = plain(before), count = 0
    for (const [old, next] of Array.isArray(from) ? from : [[from, to]]) {
      const re = old instanceof RegExp
      if (!re && typeof old !== 'string') throw new Error('edit(path, old, new): the old text is missing')
      if (typeof next !== 'string' && !(re && typeof next === 'function')) throw new Error('edit(path, old, new): the new text is missing')
      const all = body, want = re ? old : plain(old), at = []
      if (re) at.push(...all.matchAll(new RegExp(old.source, old.flags.includes('g') ? old.flags : old.flags + 'g')))
      else if (want) for (let i = all.indexOf(want); i >= 0; i = all.indexOf(want, i + want.length)) at.push({0: want, index: i})
      const what = re ? String(old) : JSON.stringify(want.slice(0, 80)), line = i => all.slice(0, i).split('\n').length
      if (!at.length) throw new Error(`text not found in ${path}: ${what}.${re ? '' : near(all, want)} Nothing was changed`)
      if (at.length > 1 && !every && !(re && old.global)) throw new Error(`${at.length} matches in ${path}: ${what}, at lines ${at.slice(0, 8).map(m => line(m.index)).join(', ')}. Nothing was changed; use a longer text, or {all: true}`)
      let end = 0
      body = ''
      for (const m of at) {
        body += all.slice(end, m.index) + (re ? instead(all, m, next) : plain(next))
        end = m.index + m[0].length
      }
      body += all.slice(end)
      count += at.length
    }
    say('edit', path, before, crlf ? body.split('\n').join('\r\n') : body)
    return count
  }

  // Something that runs: a command or a task of the project. It starts when it is awaited or read.
  class Task {
    #begin; #set = {}; #id; #lines = []; #code; #wake = []; #calm = false; #name; #all
    constructor(name, begin) { this.#name = name; this.#begin = begin }
    #go() {
      return this.#id ??= (async () => {
        const id = ++last
        open.set(id, said => {
          if (said.line !== undefined) this.#lines.push(said.line)
          else { this.#code = said.end; open.delete(id) }
          this.#wake.splice(0).forEach(f => f())
        })
        try { await this.#begin(id, this.#set) } catch (e) { open.delete(id); throw e }
        return id
      })()
    }
    async *output() {
      await this.#go()
      try {
        for (let i = 0; ; i++) {
          while (i >= this.#lines.length && this.#code === undefined) await new Promise(f => this.#wake.push(f))
          if (i >= this.#lines.length) return
          yield this.#lines[i]
        }
      } finally { if (this.#code === undefined) this.stop() }
    }
    lines() { return this.output() }
    [Symbol.asyncIterator]() { return this.output() }
    result() {
      return this.#all ??= (async () => {
        for await (const _ of this.output());
        return new Result(this.#code, this.#lines.join('\n'))
      })()
    }
    async #good() {
      const r = await this.result()
      if (r.exitCode && !this.#calm) throw new Error(`exit ${r.exitCode}: ${this.#name}\n${r.output.slice(-1500)}`)
      return r
    }
    then(a, b) { return this.#good().then(a, b) }
    catch(b) { return this.#good().catch(b) }
    finally(f) { return this.#good().finally(f) }
    async text() { return (await this.#good()).output }
    async json() { return JSON.parse(await this.text()) }
    nothrow() { this.#calm = true; return this }
    quiet() { return this }
    cwd(dir) { this.#set.cwd = dir; return this }
    env(more) { this.#set.env = more; return this }
    timeout(ms) { this.#set.timeout = ms; return this }
    stop() { if (this.#code === undefined) this.#id?.then(id => say('stop', id), () => {}) }
    kill() { this.stop() }
  }
  const quoted = x => Array.isArray(x) ? x.map(quoted).join(' ') : /^[\w@%+=:,./-]+$/.test(x = String(x)) ? x : "'" + x.split("'").join("'\\''") + "'"
  const $ = (parts, ...values) => {
    const line = typeof parts === 'string' ? parts : parts.raw.reduce((all, part, i) => all + quoted(values[i - 1]) + part)
    return new Task(line, async (id, set) => say('spawn', id, line, set))
  }

  // A task of the project from its start, and one that this conversation started before.
  const run = (name, args = '', {on} = {}) => new Task(`moe.run(${name})`, id => wait('task', id, {name, args, on}, true))
  const task = what => new Task(`moe.task(${what})`, id => wait('task', id, {action: 'find', id: String(what)}, false))
  const none = (server, tool, tools) => {
    const like = tools.filter(t => t.split('_')[0] === tool.split('_')[0])
    return new Error(`no tool ${server}.${tool}. There are: ${(like.length ? like : tools).join(', ')}`)
  }
  const known = {}
  for (const [server, tools] of Object.entries(servers)) {
    const call = tool => (args = {}) => wait('tool', server, tool, args)
    const mine = Object.fromEntries((tools ?? []).map(t => [t, call(t)]))
    if (server === 'moe') Object.assign(mine, {run, task})
    // One that did not start yet has not said its tools: any name goes, and it answers.
    known[server] = new Proxy(mine, {get: (o, t) => t in o || typeof t !== 'string' || t === 'then' || t === 'toJSON' ? o[t] : tools ? async () => { throw none(server, t, tools) } : call(t)})
  }
  known.moe ??= {run, task}

  const settle = async v => {
    v = await v
    if (Array.isArray(v)) v = await Promise.all(v)
    else if (v && typeof v === 'object' && !(v instanceof Result)) {
      const all = {}
      for (const k of Object.keys(v)) all[k] = await v[k]
      v = all
    }
    return v === undefined || v === null ? '' : text(v)
  }
  const wrong = e => e instanceof Error ? `${e.name === 'Error' ? '' : e.name + ': '}${e.message}${/script\.js:\d+/.exec(e.stack ?? '')?.[0].replace('script.js:', '\n  at line ') ?? ''}` : text(e)
  Object.assign(globalThis, known, {
    file, write, edit, glob, grep, graph, symbols, agent, $, print,
    console: {log: print, error: print, warn: print, info: print},
    sleep: ms => wait('sleep', ms),
    ask: (...questions) => wait('ask', questions.flat()),
    show: async path => say('show', path),
    help: async name => {
      const [server, tool] = String(name).replace('()', '').split('.'), tools = servers[server]
      if (tool && tools && !tools.includes(tool)) throw none(server, tool, tools)
      return say('help', String(name))
    },
    web: question => new Task('web', async (id, set) => say('spawn', id, String(question), {...set, web: true})).text(),
    result: n => wait('result', n),
    __came: (id, json) => open.get(id)?.(JSON.parse(json)),
    // The main promise of a script gives {value}; `end(good, text)` tells the Host.
    __follow: (main, end) => { main.then(r => settle(r?.value)).then(t => end(true, t.toWellFormed()), e => end(false, wrong(e).toWellFormed())) },
  })
})()
