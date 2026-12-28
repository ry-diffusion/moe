// One View per test (title, steps, the last picture of each) from the trace Playwright writes, for `moe browser` (card MOE-1318).
// Added with PW_TEST_REPORTER, which keeps the project's own reporters. It never fails a run.
const fs = require('fs'), path = require('path'), zlib = require('zlib'), crypto = require('crypto');
const out = process.env.MOE_VIEWS;
const STEPS = 200, TITLE = 120, SHOWN = ['pw:api', 'expect', 'test.step'];

// Just enough of zip: the central directory, stored or deflated. Names are only keys of a map, never paths.
function unzip(file) {
  const b = fs.readFileSync(file), all = new Map();
  let e = b.length - 22;
  while (e >= 0 && b.readUInt32LE(e) !== 0x06054b50) e--;
  if (e < 0) return all;
  let p = b.readUInt32LE(e + 16);
  for (let i = 0; i < b.readUInt16LE(e + 10); i++) {
    const deflated = b.readUInt16LE(p + 10) === 8, size = b.readUInt32LE(p + 20), n = b.readUInt16LE(p + 28), at = b.readUInt32LE(p + 42);
    const start = at + 30 + b.readUInt16LE(at + 26) + b.readUInt16LE(at + 28), raw = b.subarray(start, start + size);
    all.set(b.toString('utf8', p + 46, p + 46 + n), () => deflated ? zlib.inflateRawSync(raw) : raw);
    p += 46 + n + b.readUInt16LE(p + 30) + b.readUInt16LE(p + 32);
  }
  return all;
}

// The frames of the screen in time, by the clock on the wall.
function frames(zip) {
  const found = [];
  for (const [name, read] of zip) {
    if (!name.endsWith('.trace')) continue;
    let offset = null;
    for (const line of read().toString().split('\n')) {
      if (!line) continue;
      const ev = JSON.parse(line);
      if (ev.type === 'context-options' && ev.wallTime) offset = ev.wallTime - ev.monotonicTime;
      if (ev.type !== 'screencast-frame') continue;
      const wall = ev.frameSwapWallTime ?? (offset === null ? null : ev.timestamp + offset);
      if (wall) found.push({ wall, file: ev.file || 'resources/' + ev.sha1 });
    }
  }
  return found.sort((a, b) => a.wall - b.wall);
}

// What is typed may be a password, and an address may carry a key: they are not written.
const words = title => title.replace(/^(Fill|Type|Press sequentially) "[^]*"/i, '$1 "…"').replace(/\x1b\[[0-9;]*m/g, '');
const name = s => words(s.title) + (s.subtitle ? ' ' + s.subtitle.replace(/\?.*$/, m => /^(\/|\w+:)/.test(s.subtitle) ? '?…' : m) : '');
const failed = s => Boolean(s.error) || s.steps.some(failed);

// What went wrong, in the words of the test: the expected and the received, and not the lines of its code. Colours and frames go, and what is typed too.
const LINES = 12;
const reason = error => {
  const said = (error?.message ?? String(error?.value ?? '')).replace(/\x1b\[[0-9;]*m|[\u2500-\u257f]/g, '').replace(/(https?:\/\/[^\s?"']+)\?[^\s"']*/g, '$1?…');
  // After it comes each try, which says the same.
  return said.split(/^\s*Call log:/m)[0].split('\n').map(l => words(l.trim())).filter(l => l.trim()).slice(0, LINES).join('\n');
};
const place = at => at?.file ? `${path.relative(process.cwd(), at.file)}:${at.line}` : undefined;

function view(test, result) {
  let zip = new Map(), all = [];
  const trace = result.attachments.find(a => a.name === 'trace' && a.path);
  try { if (trace) { zip = unzip(trace.path); all = frames(zip); } } catch { /* the steps go without pictures */ }
  const steps = [];
  // Opening and closing the browser is not what is tried, unless it is what failed.
  const walk = list => {
    for (const s of list) {
      if (s.category === 'fixture' && !failed(s)) continue;
      if (SHOWN.includes(s.category)) steps.push(s);
      walk(s.steps);
    }
  };
  walk(result.steps);
  const shot = wall => {
    const frame = all.filter(f => f.wall <= wall).pop(), read = frame && zip.get(frame.file);
    if (!read) return undefined;
    const data = read(), name = crypto.createHash('sha256').update(data).digest('hex') + '.jpeg';
    fs.writeFileSync(path.join(out, name), data);
    return name;
  };
  // A step that fails in a test that passes was meant to, or was tried again.
  const passed = test.expectedStatus === result.status;
  const said = steps.map(s => ({
    label: name(s),
    picture: shot(s.startTime.getTime() + Math.max(s.duration, 0) + 100),
    ok: s.error ? (passed ? undefined : false) : s.category === 'expect' ? true : undefined,
    ms: Math.max(Math.round(s.duration), 0),
    // A step that holds the one that failed says the same: once is enough.
    ...(s.error && !passed && !s.steps.some(failed) ? { why: reason(s.error), at: place(s.error.location ?? s.location) } : {}),
  }));
  // A test may fail outside of any step.
  if (!passed && !said.some(s => s.ok === false)) {
    const why = (result.error?.message || result.status).split('\n')[0];
    said.push({ label: words(why), picture: shot(Infinity), ok: false, why: reason(result.error), at: place(result.error?.location ?? test.location) });
  }
  if (!said.length) said.push({ label: result.status, ok: passed });
  // The end says how it went: that is what stays of a very long one.
  return { title: called(test), steps: said.slice(-STEPS) };
}

const called = test => {
  const title = test.titlePath().filter(Boolean).join(' › ');
  return title.length > TITLE ? '…' + title.slice(1 - TITLE) : title;
};

// What runs now, for who looks: Moe shows the frames Playwright writes there (`moe-daemon/src/tests_live.rs`, card MOE-1356).
function now(said) {
  if (!out) return;
  try {
    fs.mkdirSync(out, { recursive: true });
    fs.appendFileSync(path.join(out, 'live.jsonl'), JSON.stringify(said) + '\n');
  } catch { /* nobody looks */ }
}
const id = (test, result) => `${test.id}-${result.retry}`;

module.exports = class {
  printsToStdio() { return false; }
  onTestBegin(test, result) {
    const all = test.parent.project()?.outputDir;
    if (all) now({ begins: id(test, result), title: called(test), at: Date.now(), frames: path.join(all, `.playwright-artifacts-${result.workerIndex}`, 'traces', 'screencast') });
  }
  onTestEnd(test, result) {
    now({ ends: id(test, result) });
    if (!out || result.status === 'skipped') return;
    try {
      fs.mkdirSync(out, { recursive: true });
      fs.appendFileSync(path.join(out, 'views.jsonl'), JSON.stringify(view(test, result)) + '\n');
    } catch (e) { console.error('moe browser: a View was not written: ' + e.message); }
  }
};
