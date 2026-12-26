// What Moe runs in the agent's page: the body of a function of `arg` ({ op, ... }), in a content world of Moe's own. It returns JSON.
// shortcut: roles and names are an approximation of ARIA, and only same-origin frames and open shadow roots are read.
const clean = (s, n = 200) => {
  s = String(s ?? '').replace(/\s+/g, ' ').trim();
  return (s.length > n ? s.slice(0, n) + '…' : s).replace(/\p{Surrogate}/gu, '\uFFFD');
};
const tags = { BUTTON: 'button', SUMMARY: 'button', SELECT: 'combobox', TEXTAREA: 'textbox', NAV: 'navigation', MAIN: 'main', FORM: 'form',
  UL: 'list', OL: 'list', LI: 'listitem', TABLE: 'table', TR: 'row', TH: 'columnheader', TD: 'cell', DIALOG: 'dialog', IMG: 'img',
  OPTION: 'option', H1: 'heading', H2: 'heading', H3: 'heading', H4: 'heading', H5: 'heading', H6: 'heading' };
const inputs = { button: 'button', submit: 'button', reset: 'button', image: 'button', checkbox: 'checkbox', radio: 'radio',
  range: 'slider', number: 'spinbutton', search: 'searchbox' };
const named = ['button', 'link', 'heading', 'option', 'tab', 'menuitem'];
const role = (el) => el.getAttribute('role')
  || (el.tagName === 'A' ? (el.hasAttribute('href') ? 'link' : '')
    : el.tagName === 'INPUT' ? inputs[el.type] || 'textbox'
    : tags[el.tagName] || (el.isContentEditable && !el.parentElement?.isContentEditable ? 'textbox' : ''));
const name = (el, r) => {
  const by = (el.getAttribute('aria-labelledby') || '').split(/\s+/).map((id) => id && el.ownerDocument.getElementById(id)?.textContent).filter(Boolean).join(' ');
  return clean(el.getAttribute('aria-label') || by || [...(el.labels || [])].map((l) => l.textContent).join(' ') || el.getAttribute('alt')
    || (el.tagName === 'INPUT' && r === 'button' ? el.value : '') || el.getAttribute('placeholder') || (named.includes(r) ? el.innerText : '')
    || el.getAttribute('title'));
};
const secret = (el) => el.type === 'password' || /password|cc-|one-time-code/.test(el.getAttribute('autocomplete') || '');
const lines = [];
const found = [];
const max = arg.max ?? Infinity;
let size = 0;
let truncated = false;
const add = (depth, line) => {
  line = '  '.repeat(Math.min(depth, 20)) + line;
  if (truncated || size + line.length + 1 > max) truncated = true;
  else { lines.push(line); size += line.length + 1; }
};
const walk = (node, depth, said) => {
  if (truncated) return;
  if (node.nodeType === 3) {
    const text = said ? '' : clean(node.textContent);
    if (text) add(depth, 'text ' + JSON.stringify(text));
    return;
  }
  if (node.nodeType !== 1 || /^(SCRIPT|STYLE|NOSCRIPT|TEMPLATE|HEAD)$/.test(node.tagName) || node.getAttribute('aria-hidden') === 'true') return;
  const style = node.ownerDocument.defaultView.getComputedStyle(node);
  if (style.display === 'none') return;
  let inside = said;
  const r = style.visibility === 'hidden' || node.type === 'hidden' ? '' : role(node);
  if (r) {
    const n = name(node, r);
    found.push({ node, role: r, name: n });
    let line = r + (n ? ' ' + JSON.stringify(n) : '') + ' [ref=e' + found.length + ']';
    if (r === 'heading') line += ' [level=' + (node.getAttribute('aria-level') || node.tagName[1]) + ']';
    if (node.checked || node.getAttribute('aria-checked') === 'true') line += ' [checked]';
    if (node.disabled || node.getAttribute('aria-disabled') === 'true') line += ' [disabled]';
    if (/^(INPUT|TEXTAREA|SELECT)$/.test(node.tagName) && !['button', 'checkbox', 'radio'].includes(r) && node.value) {
      line += secret(node) ? ' value=(hidden)' : ' value=' + JSON.stringify(clean(node.value));
    }
    add(depth, line);
    depth += 1;
    if (named.includes(r) && n) inside = true;
  }
  if (node.tagName === 'TEXTAREA') return;
  if (node.tagName === 'IFRAME') {
    const inner = node.contentDocument?.body;
    if (inner) walk(inner, depth + 1, false);
    else add(depth, 'iframe (of another origin, not read)');
    return;
  }
  const children = node.tagName === 'SLOT' && node.assignedNodes().length ? node.assignedNodes() : (node.shadowRoot || node).childNodes;
  for (const child of children) walk(child, depth, inside);
};
if (document.body) walk(document.body, 0, false);
const url = () => clean(location.href, 2000);
if (arg.op === 'snapshot') {
  window.__moeRefs = found.map((f) => f.node);
  return JSON.stringify({ url: url(), title: clean(document.title), lines, truncated });
}

const visible = (n) => n.getClientRects().length > 0 && n.ownerDocument.defaultView.getComputedStyle(n).visibility !== 'hidden';
const failed = (error) => ({ error });
// The elements a target names: by the ref of the last snapshot, or by role and name.
const matches = (target) => {
  if (target.ref !== undefined) {
    const node = window.__moeRefs?.[Number(String(target.ref).slice(1)) - 1];
    return node?.isConnected ? [node] : [];
  }
  const name = clean(target.name);
  return found.filter((f) => f.role === target.role && f.name === name).map((f) => f.node);
};
// Exactly one element, with the {role, name, nth} that finds it again.
const one = (target) => {
  const all = matches(target);
  if (target.ref !== undefined && !all.length) return failed('stale ref ' + target.ref + ': the page changed or the element left it; take a new snapshot');
  if (!all.length) return failed('no element with role ' + JSON.stringify(target.role) + ' and name ' + JSON.stringify(target.name));
  if (all.length > 1 && target.nth === undefined) return failed(all.length + ' elements match; give nth (0 to ' + (all.length - 1) + ')');
  const node = all[target.nth ?? 0];
  if (!node) return failed('nth ' + target.nth + ' is past the ' + all.length + ' that match');
  const r = role(node);
  const n = name(node, r);
  const nth = found.filter((f) => f.role === r && f.name === n).findIndex((f) => f.node === node);
  return { node, used: { role: r, name: n, nth: Math.max(nth, 0) } };
};
const usable = (node) => {
  if (!visible(node)) return 'the element is hidden';
  if (node.matches(':disabled') || node.closest('[aria-disabled="true"]')) return 'the element is disabled';
  return '';
};
// Whether `hit`, what is on top at a point, belongs to `node`.
const within = (hit, node) => {
  if (hit.closest?.('label')?.control === node) return true;
  for (let at = hit; at; at = at.assignedSlot || at.parentNode || at.host) if (at === node) return true;
  return false;
};
// The engine's pages (ADR 0194) say where to click and what to type, and the input is real.
const real = globalThis.__moeReal === true;
const click = (node) => {
  node.scrollIntoView({ block: 'center', inline: 'center', behavior: 'instant' });
  const box = node.getBoundingClientRect();
  const x = box.left + box.width / 2;
  const y = box.top + box.height / 2;
  const hit = node.getRootNode().elementFromPoint(x, y);
  if (!hit) return 'the element is outside what can be seen';
  if (!within(hit, node)) {
    const r = role(hit) || hit.tagName.toLowerCase();
    return 'the element is covered by ' + r + ' ' + JSON.stringify(name(hit, r) || clean(hit.textContent, 80));
  }
  if (real) {
    let [px, py] = [x, y];
    for (let w = node.ownerDocument.defaultView; w.frameElement; w = w.parent) {
      const frame = w.frameElement.getBoundingClientRect();
      px += frame.left + w.frameElement.clientLeft;
      py += frame.top + w.frameElement.clientTop;
    }
    return { at: [px, py] };
  }
  const at = { bubbles: true, cancelable: true, composed: true, clientX: x, clientY: y, button: 0 };
  node.dispatchEvent(new PointerEvent('pointerdown', at));
  if (node.dispatchEvent(new MouseEvent('mousedown', at))) node.focus?.({ preventScroll: true });
  node.dispatchEvent(new PointerEvent('pointerup', at));
  node.dispatchEvent(new MouseEvent('mouseup', at));
  if (node.click) node.click();
  else node.dispatchEvent(new MouseEvent('click', at));
  return '';
};
const changed = (node, kind) => node.dispatchEvent(new Event(kind, { bubbles: true, composed: true }));
const focused = () => {
  let at = document.activeElement;
  for (;;) {
    const inner = at?.shadowRoot?.activeElement || (at?.tagName === 'IFRAME' && at.contentDocument?.activeElement);
    if (!inner) return at || document.body;
    at = inner;
  }
};
// The keys a script can send do nothing by themselves: what a browser would do is done here.
const press = (key) => {
  const at = focused();
  const how = { key, code: key, bubbles: true, cancelable: true, composed: true };
  let did = 'sent the key to the page';
  if (at.dispatchEvent(new KeyboardEvent('keydown', how))) {
    const field = at.tagName === 'INPUT' || at.tagName === 'TEXTAREA';
    if (key === 'Enter') {
      if (at.tagName === 'TEXTAREA' && !at.readOnly) {
        at.setRangeText('\n', at.selectionStart, at.selectionEnd, 'end');
        changed(at, 'input');
        did = 'added a line';
      } else if (at.tagName === 'BUTTON' || at.tagName === 'A' || (at.tagName === 'INPUT' && ['button', 'submit', 'reset'].includes(at.type))) {
        at.click();
        did = 'clicked the focused element';
      } else if (at.tagName === 'INPUT' && at.form) {
        at.form.requestSubmit();
        did = 'asked the form to submit';
      }
    } else if (key === 'Tab') {
      const all = [...at.ownerDocument.querySelectorAll('a[href], button, input, select, textarea, [tabindex]')]
        .filter((n) => !n.disabled && n.type !== 'hidden' && n.tabIndex >= 0 && visible(n));
      const next = all[(all.indexOf(at) + 1) % all.length];
      next?.focus();
      did = next ? 'moved the focus' : 'nothing to focus';
    } else if (key === 'Backspace' && field && !at.readOnly) {
      const end = at.selectionEnd ?? at.value.length;
      let from = at.selectionStart ?? end;
      if (from === end && from > 0) from -= 1;
      at.value = at.value.slice(0, from) + at.value.slice(end);
      try { at.setSelectionRange(from, from); } catch { /* a field with no caret */ }
      changed(at, 'input');
      did = 'deleted';
    }
  }
  at.dispatchEvent(new KeyboardEvent('keyup', how));
  return did;
};

const typable = ['text', 'search', 'email', 'url', 'tel', 'password', 'number'];
const act = () => {
  if (arg.op === 'wait') {
    let met;
    if (arg.text !== undefined) met = !!document.body?.innerText.includes(arg.text);
    else if (arg.text_gone !== undefined) met = !document.body?.innerText.includes(arg.text_gone);
    else if (arg.url !== undefined) met = location.href.includes(arg.url);
    else met = matches(arg.target).some(visible);
    return { met };
  }
  if (arg.op === 'press') return real ? { press: arg.key, did: 'pressed the key' } : { did: press(arg.key) };
  const target = one(arg.target);
  if (target.error) return target;
  const { node, used } = target;
  const no = usable(node);
  if (no) return failed(no);
  if (arg.op === 'click') {
    const why = click(node);
    if (typeof why === 'object') return { used, ...why };
    return why ? failed(why) : { used };
  }
  if (arg.op === 'type') {
    const field = node.tagName === 'TEXTAREA'
      || (node.tagName === 'INPUT' && !['button', 'submit', 'reset', 'checkbox', 'radio', 'file', 'image', 'range', 'color', 'hidden'].includes(node.type));
    if (!field && !node.isContentEditable) return failed('the element does not take text');
    if (node.readOnly) return failed('the element is read only');
    node.focus();
    if (real && (node.tagName === 'TEXTAREA' || node.isContentEditable || typable.includes(node.type))) {
      if (field) node.select();
      else node.ownerDocument.getSelection().selectAllChildren(node);
      return { used, insert: arg.text, submit: arg.submit === true };
    }
    // Set from this world, so a framework that watches the page's own setter sees a change.
    if (field) node.value = arg.text;
    else node.textContent = arg.text;
    changed(node, 'input');
    changed(node, 'change');
    if (field && arg.text && !node.value) return failed('the field did not take that text (its type is ' + node.type + ')');
    return arg.submit ? { used, did: press('Enter') } : { used };
  }
  if (arg.op === 'select') {
    if (node.tagName !== 'SELECT') return failed('the element is not a select; click its options instead');
    if (arg.values.length > 1 && !node.multiple) return failed('this select takes one value');
    const options = [...node.options];
    const chosen = arg.values.map((v) => options.find((o) => o.value === v) || options.find((o) => clean(o.label) === v));
    if (chosen.some((o) => !o || o.disabled)) return failed('not an option that can be chosen; there are ' + JSON.stringify(options.slice(0, 50).map((o) => clean(o.value, 80))));
    for (const o of options) o.selected = chosen.includes(o);
    changed(node, 'input');
    changed(node, 'change');
    return { used, selected: chosen.map((o) => clean(o.value)) };
  }
  return failed('unknown operation');
};
return JSON.stringify({ ...act(), url: url() });
