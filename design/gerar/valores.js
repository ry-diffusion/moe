// As variáveis do desenho, lidas de crates/moe-kit/src/values.rs com os mesmos nomes. Nada aqui repete um número que o código tem, fora as
// misturas de cor que o código faz em função (`painted`, `pill`, `on_glass`): essas estão em DERIVADAS.
const fonte = await file('crates/moe-kit/src/values.rs').text();
const hex = (n) => '#' + n.toString(16).padStart(6, '0').toUpperCase();
const num = {};
for (const [, nome, expr] of fonte.matchAll(/pub const ([A-Z0-9_]+): f32 = ([^;{]+);/g)) {
  const js = expr.replace(/\bz\(/g, '1.2*(').replace(/[A-Z][A-Z0-9_]+/g, (k) => num[k] ?? 'NaN');
  if (/^[-\d.\s()*+/NaN]+$/.test(js)) { const v = new Function('return ' + js)(); if (Number.isFinite(v)) num[nome] = +v.toFixed(3); }
}
const grupo = (k) => /^(SP_|.*GAP$|TAB_PAD)/.test(k) ? 'Espaços' : /^RAD_|RADIUS/.test(k) ? 'Cantos' : /^(TXT_|LEAD_)/.test(k) ? 'Letra' : /^(ROW_|SMALL_H|IC_|GLYPH|DOT|BAR_H|SIDEBAR_W|GCOL_W|GCOL_TILE|TALK_W|BUBBLE_W|ISSUE_H|ISSUE_SIDE|LIST_W|SET_NAV_W|SET_PAGE_W|TOAST_W|DIALOG_W|HOME_W|NAV_BAR_H|FACE|FOOTER_ROW_H)/.test(k) ? 'Medidas' : null;
const numeros = { 'Espaços': {}, Cantos: {}, Letra: {}, Medidas: {} };
for (const [k, v] of Object.entries(num)) { const g = grupo(k); if (g) numeros[g][k] = v; }
// Espaços que vêm de rune-kit ou de uma conta do código, e não têm nome lá.
Object.assign(numeros['Espaços'], { 'kit/0': 0, 'kit/1': 1, 'kit/3': 3, 'kit/4': 4, 'kit/6': 6, 'kit/7': 7.2, 'kit/10': 10, 'kit/14': 14, 'kit/16': 16.8, 'kit/20': 20 });
Object.assign(numeros.Cantos, { 'canto/kit/0': 0, 'canto/kit/2': 2.4, 'canto/kit/3': 4.8, 'canto/kit/6': 6, 'canto/kit/11': 11, redondo: 999 });

const cores = {}; // nome: [escuro, claro]; cada um '#RRGGBB' ou { de, op }
const bloco = fonte.slice(fonte.indexOf('pub fn colours('), fonte.indexOf('const HUES'));
for (const [, nome, d, l] of bloco.matchAll(/(\w+): c\(0x([0-9A-F]{6}), 0x([0-9A-F]{6})\)/g)) cores[(bloco.indexOf('m3: Roles') < bloco.indexOf(nome + ': c(0x' + d) ? 'm3/' : '') + nome] = ['#' + d, '#' + l];
const tintas = [...fonte.slice(fonte.indexOf('const INKS'), fonte.indexOf('pub const PROJECT_INKS: usize = 8')).matchAll(/\(0x([0-9A-F]{6}), 0x([0-9A-F]{6})\)/g)];
['Yellow', 'Green', 'Orange', 'Purple', 'Pink', 'Teal', 'Red', 'Cyan'].forEach((n, i) => { cores['hue/' + n] = ['#' + tintas[i][1], '#' + tintas[i][2]]; });
[...fonte.slice(fonte.indexOf('const GUESTS'), fonte.indexOf('GUEST_INK')).matchAll(/0x([0-9A-F]{6})/g)].forEach(([, h], i) => { cores['pessoa/' + i] = ['#' + h, '#' + h]; });
const hsl = (h, s, l) => { const a = s * Math.min(l, 1 - l), p = (n) => { const k = (n + h * 12) % 12; return Math.round((l - a * Math.max(-1, Math.min(1, k - 3, 9 - k))) * 255); }; return hex((p(0) << 16) | (p(8) << 8) | p(4)); };
[0.02, 0.08, 0.13, 0.33, 0.52, 0.6, 0.75, 0.9].forEach((h, i) => { cores['inicial/' + i] = [hsl(h, 0.55, 0.45), hsl(h, 0.55, 0.55)]; });
cores.agente = ['#D97757', '#D97757'];
const DERIVADAS = {
  line: ['ink', 0.10, 0.10], layer_03: ['ink', 0.10, 0.07], hover: ['ink', 0.08, 0.05], pressed: ['text', 0.16, 0.09], border_strong: ['ink', 0.40, 0.45],
  'success/bg': ['green', 0.16, 0.12], 'warning/bg': ['amber', 0.16, 0.12], 'danger/bg': ['red', 0.16, 0.12], 'info/bg': ['acc', 0.16, 0.12],
  'tint/green': ['green', 0.10, 0.10], 'tint/red': ['red', 0.10, 0.10], 'act_line/green': ['green', 0.08, 0.08], 'act_line/red': ['red', 0.08, 0.08], 'head/amber': ['amber', 0.08, 0.08],
  film: ['chrome', 0.55, 0.70], 'content/0': ['content', 0, 0], toolbar: ['m3/container_high', 0.88, 0.88], frosted: ['m3/container_high', 0.82, 0.82], 'off/subtle': ['subtle', 0.55, 0.55], 'off/fill': ['ink', 0.04, 0.025], 'off/acc': ['acc', 0.5, 0.5],
  'code/active_line': ['ink', 0.086, 0.055], 'pessoa/5/linha': ['pessoa/5', 0.05, 0.05], 'pessoa/5/marca': ['pessoa/5', 0.6, 0.6], sombra: ['ink_black', 0.36, 0.10],
};
['Yellow', 'Green', 'Orange', 'Purple', 'Pink', 'Teal', 'Red', 'Cyan'].forEach((n) => { DERIVADAS['code_pill/' + n] = ['hue/' + n, 0.16, 0.12]; });
Object.assign(cores, { branco: ['#FFFFFF', '#FFFFFF'], ink_black: ['#000000', '#000000'], 'vidro/muted': ['#D4D4D4', '#494949'], 'vidro/amber': ['#F4D069', '#5D4500'], 'chave/knob': ['#FAFAFA', '#FFFFFF'], layer_04: ['#575757', '#B2B2B2'], term_fill: ['#161616', '#161616'], term_ink: ['#F2F4F8', '#F2F4F8'], term_faint: ['#A2A9B0', '#A2A9B0'], exemplo: ['#2E7D46', '#2E7D46'] });
for (const [k, [de, d, l]] of Object.entries(DERIVADAS)) cores[k] = [{ de, op: d }, { de, op: l }];
cores.menu = [{ de: 'm3/container_highest', op: 0.9 }, { de: 'm3/container', op: 0.9 }]; cores.scrim = [{ de: 'ink_black', op: 0.3 }, { de: 'ink_black', op: 0.3 }]; cores.handle = [{ de: 'muted', op: 0.4 }, { de: 'muted', op: 0.4 }];
cores['vidro/muted/off'] = [{ de: 'vidro/muted', op: 0.55 }, { de: 'vidro/muted', op: 0.55 }];

const cheia = (v) => typeof v === 'string' ? v.toLowerCase() + 'ff' : cheia(cores[v.de][0]).slice(0, 7);
const valor = (k, m) => { const v = cores[k][m]; return typeof v === 'string' ? v.toLowerCase() + 'ff' : valor(v.de, m).slice(0, 7) + Math.round(v.op * 255).toString(16).padStart(2, '0'); };
const perto = (a, b) => [1, 3, 5, 7].every((i) => Math.abs(parseInt(a.slice(i, i + 2), 16) - parseInt(b.slice(i, i + 2), 16)) <= 2);
const ANTES = { tinta: ['text', 'muted', 'subtle', 'acc', 'button_ink', 'branco'], fundo: ['content', 'chrome', 'card', 'm3/container_high'], linha: ['line'] };
const semNome = {};
// O nome da variável que tem esta cor no escuro e no claro. Sem par no claro, vale a do escuro.
function nomeDaCor(uso, d, l) {
  const nomes = [...ANTES[uso], ...Object.keys(cores)];
  const r = nomes.find((k) => perto(valor(k, 0), d) && l && perto(valor(k, 1), l)) ?? (!l || l.slice(7) === '00' ? nomes.find((k) => perto(valor(k, 0), d)) : null);
  if (r) return r;
  semNome[uso + ' ' + d + ' ' + l] = (semNome[uso + ' ' + d + ' ' + l] ?? 0) + 1;
  const nome = 'outra/' + d.slice(1); cores[nome] = [d.slice(0, 7).toUpperCase(), (l ?? d).slice(0, 7).toUpperCase()]; return nome;
}
const foraDaEscala = {};
function nomeDoNumero(g, v) {
  let r = null; for (const [k, x] of Object.entries(numeros[g])) if (Math.abs(x - v) < 0.3 && (!r || Math.abs(x - v) < Math.abs(numeros[g][r] - v) - 0.01)) r = k;
  if (!r) { r = (g === 'Espaços' ? '' : g === 'Cantos' ? 'canto/' : 'letra/') + 'outro/' + (+v.toFixed(1)); numeros[g][r] = +v.toFixed(2); foraDaEscala[g + ' ' + r] = 0; }
  if (/outro\//.test(r)) foraDaEscala[g + ' ' + r]++; return r;
}
return { numeros, cores, nomeDaCor, nomeDoNumero, semNome, foraDaEscala, valor };
