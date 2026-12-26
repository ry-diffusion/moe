// The text tree of the page (browser_snapshot). The body of a function of `max`, run in a content world of Moe's own.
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
const refs = [];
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
    refs.push(node);
    let line = r + (n ? ' ' + JSON.stringify(n) : '') + ' [ref=e' + refs.length + ']';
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
window.__moeRefs = refs;
return JSON.stringify({ url: clean(location.href, 2000), title: clean(document.title), lines, truncated });
