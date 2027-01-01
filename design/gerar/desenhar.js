// Da árvore do desenhador de telas para as camadas do FigCraft: as peças repetidas viram componentes, e as telas são feitas de instâncias delas.
// Ver design/LEIA-ME.md para rodar.
const fazer = async (corpo) => await new (Object.getPrototypeOf(async function () {}).constructor)('file', corpo)(file);
const A = await fazer(await file('design/gerar/arvore.js').text());
const V = await fazer(await file('design/gerar/valores.js').text());
const r1 = (x) => +x.toFixed(1), eq = (a, b, e = 0.7) => Math.abs(a - b) <= e;

// ---- o FigCraft ----
async function roda(comandos, mais = {}) {
  let t; try { t = await moe.design_run({ path: ARQ, commands: comandos, ...mais }); } catch (e) { throw new Error(String(e).slice(0, 1500)); }
  t = typeof t === 'string' ? t : JSON.stringify(t); const i = t.indexOf('\n['), f = t.lastIndexOf(']'); return i < 0 ? [] : JSON.parse(t.slice(i + 1, f + 1)).map((x) => x.result);
}
// Muitos comandos em lotes que cabem numa chamada; devolve os resultados em ordem.
async function lote(comandos, tam = 400) {
  const sai = []; for (let i = 0; i < comandos.length; i += tam) { const [r] = await roda([{ command: 'command.batch', params: { commands: comandos.slice(i, i + tam) } }]); sai.push(...(r.results ?? r)); } return sai;
}

// ---- da árvore para S: f = caixa, x = texto, i = ícone ----
const LIMPA = /[\u2066-\u2069\u200b]/g;
const ESTILO = { '16.8/400/25.2': 'ui', '16.8/500/25.2': 'ui_medium', '16.8/600/25.2': 'ui_semibold', '16.8/700/25.2': 'ui_bold', '16.8/400/21.6': 'ui_compact', '15.6/400/24': 'text_small', '15.6/600/24': 'text_small_semibold', '14.4/400/21.6': 'small', '14.4/500/21.6': 'small_medium', '14.4/600/21.6': 'small_semibold', '33.6/500/43.2': 'hello', '24/600/33.6': 'heading_1', '22.4/600/30.24': 'heading_2', '12/500/16': 'nav', '12/700/16': 'nav_badge', '14.4/700/24': 'inicial', '20.16/700/33.6': 'inicial_g', '15.6/400/24m': 'mono', '14.4/400/21.6m': 'mono_small', '15.6/400/24.96m': 'mono_block', '14.4/400/19.44m': 'mono_term' };
const estilos = {};
function estilo(t) {
  const m = (t.family ?? '').includes('Mono') || (t.family ?? '') === 'System Font', k = [t.size, t.weight, t.lineHeight].join('/') + (m ? 'm' : ''), nome = ESTILO[k] ?? 'outro/' + k.replace(/\//g, '-');
  estilos[nome] ??= { tam: t.size, peso: t.weight, linha: t.lineHeight, mono: m }; return nome;
}
const TEXTO_DO_CAMPO = { 'composer-text': 'Descreva uma tarefa ou faça uma pergunta', 'ask-text': 'Peça do seu jeito: "deixa lindo", "o login está lento"…' };
const pilula = (s, r, x, onde) => { const h = tomDoCodigo(s); return arruma({ t: 'f', nome: 'codigo', papel: 'group', r, op: 1, fundo: ['code_pill/' + h], raio: 'RAD_SM', filhos: [{ ...x, s, tinta: 'hue/' + h, modo: 'justo', marcas: [] }], regra: { c: 'Código', v: { Tom: h === 'Red' ? 'vermelho' : 'roxo', Onde: onde } } }); };
const CODIGO = /^[\u2066-\u2069\s]*([A-Z]{3}-\d+|#\d+)[\u2066-\u2069\s]*$/;
const tomDoCodigo = (s) => /PRB|#31/.test(s) ? 'Purple' : 'Red';

async function cena(nome, aparelho, pasta, icones) {
  const ler = async (tema) => A.ler(pasta + '/' + nome + '-' + aparelho + '-' + tema + '.json');
  const { raiz, tela } = await ler('dark'), claro = new Map(); { const { raiz: c } = await ler('light'); (function anda(n) { claro.set(n.path, n); n.filhos.forEach(anda); })(c); }
  const mapa = icones[nome + '-' + aparelho] ?? {};
  (function marca(n) { n.l = claro.get(n.path); if (n.role === 'group' && n.radius > 3 && Math.abs(n.radius / n.rect[2] - 0.28) < 0.01 && A.limpo(n.fill) && !n.filhos.length) n.logo = true; if (n.role === 'progressbar' && n.rect[2] < 30) n.logo = 'anel'; if (n.role === 'textbox' && n.label && !n.text) n.text = n.label; if (n.role === 'terminal' && !(n.text ?? '').trim()) Object.assign(n, { text: 'proj-a $', color: '#f2f4f8ff', textStyle: { size: 14.4, weight: 400, lineHeight: 19.44, family: '.SF NS Mono' }, textSize: null, inkBounds: null }); n.filhos.forEach(marca); })(raiz);
  A.enxuga(raiz, [0, 0, ...tela]);
  const titulos = {}; (function anda(n) { const c = n.path.match(/column-(s\d+)/); if (c && n.key === 'title' && n.text) titulos[c[1]] = n.text; n.filhos.forEach(anda); })(raiz);
  const ctx = { mapa, tela, cena: nome, aparelho, titulos };
  const s = conv(raiz, ctx); s.nome = nome; s.r = [0, 0, ...tela]; s.recorta = true; s.comp = null; return s;
}
const cor = (uso, n, k) => A.limpo(n[k]) ? null : V.nomeDaCor(uso, n[k], n.l?.[k]);

function conv(n, ctx) {
  let m = n, chave = m.key; const op = (x) => x.rect[2] < 12 ? 1 : (x.opacity ?? 1) * (x.layerOpacity ?? 1) / (x.pai?.layerOpacity || 1);
  while (!A.pinta(m) && !m.logo && m.filhos.length === 1 && !m.clips && !REGRA_FORTE.test(m.key ?? '') && !PECA.test(m.role)) { m = m.filhos[0]; chave = m.key ?? chave; }
  const r = m.rect.slice(), base = { nome: m.key ?? chave ?? '', papel: m.role, r, op: op(m) < 0.99 && m.role !== 'icon' && m.role !== 'text' ? r1(op(m) * 10) / 10 : 1 };
  if (m.logo === 'anel') return { ...base, t: 'i', nome: 'anel-de-uso', tinta: 'acc' };
  if (m.logo) return { ...base, t: 'i', nome: 'logo-de-exemplo', tinta: 'exemplo' };
  if (m.role === 'icon' && !m.filhos.length) { let q = ctx.mapa[m.path]; if (!q) q = null; if (q?.[0] === '?') q = q.slice(1).split(' ')[0]; return q ? { ...base, t: 'i', nome: q, tinta: q === 'agente-claude' ? 'agente' : cor('tinta', m, 'color') } : null; }
  const texto = (m.text ?? '').replace(/\n+$/, '');
  if (texto.trim() && m.textStyle && (!m.filhos.some((f) => A.pinta(f) && f.role !== 'link'))) {
    const limpo = texto.replace(LIMPA, ''), ts = m.textStyle, ib = m.inkBounds ?? r, tw = m.textSize?.[0] ?? r[2], campo = m.role === 'textbox';
    const campoNome = campo ? Object.keys(TEXTO_DO_CAMPO).find((k) => m.path.includes(k)) : null;
    const x = { ...base, t: 'x', s: campoNome === 'composer-text' && ctx.titulos[m.path.match(/column-(s\d+)/)?.[1]] ? 'Mensagem para ' + ctx.titulos[m.path.match(/column-(s\d+)/)[1]] : campoNome === 'composer-text' && ctx.aparelho === 'celular' ? 'Mensagem para o agente' : campoNome ? TEXTO_DO_CAMPO[campoNome] : limpo, estilo: estilo(ts), tinta: campo ? (campoNome ? 'vidro/muted' : 'subtle') : cor('tinta', m, 'color') ?? 'text', op: 1, marcas: [] };
    const th = m.textSize?.[1]; if (th && !campo && th < r[3] - 3) { if (/list-marker/.test(m.role) || m.pai?.role === 'listitem') r[3] = th; }
    x.linhas = Math.max(1, Math.round(r[3] / ts.lineHeight)); x.modo = campo ? 'flex' : x.linhas > 1 ? 'quebra' : m.textCut || tw > r[2] + 0.5 || r[2] > tw + 1.5 || (m.truncate && m.textCut) ? 'flex' : 'justo';
    const sobra = r[2] - ib[2]; x.alinha = sobra > 2 && !campo ? eq(ib[0] - r[0], sobra / 2, 1) ? 'center' : eq(ib[0] - r[0], sobra, 1) ? 'right' : 'left' : 'left';
    if (CODIGO.test(texto) && texto !== limpo) { return pilula(limpo, r, { ...x, r: [r[0] + 4.8, r[1], r[2] - 9.6, r[3]] }, 'na lista'); }
    const pedacos = [...texto.matchAll(/\u2068([^\u2069]*)\u2069|\u2066[^\u2069]*(https?:\/\/[^\u2069]+)\u2069/g)];
    const ligas = [...(m.pai?.filhos ?? []), ...m.filhos].filter((f) => f.role === 'link' && A.cruza(f.rect, r));
    for (const p of pedacos) { const c = (p[1] ?? p[2] ?? '').replace(LIMPA, ''); if (!c) continue; const L = ligas.find((f) => (f.text ?? '').replace(LIMPA, '') === c && !f.usada); if (L) L.usada = true; x.marcas.push({ c, r: L?.rect, url: /^http/.test(c), tom: tomDoCodigo(c) }); }
    // Um trecho de texto não guarda variável no FigCraft, só a cor: no texto o código fica transparente, e por cima vai uma peça com a cor presa.
    const pil = x.marcas.filter((q) => q.r);
    if (pil.length) { let de = 0; for (const q of pil) { if (q.url) { if (eq(q.r[0], r[0]) && q.r[1] > r[1] + 5) x.s = x.s.replace(' ' + q.c, '\n' + q.c); continue; } const i = x.s.indexOf(q.c, de); if (i < 0) continue; x.s = x.s.slice(0, i) + '\u00a0' + q.c + '\u00a0' + x.s.slice(i + q.c.length); de = i + q.c.length + 2; }
      const por = pil.map((q) => q.url ? { t: 'x', nome: 'link', s: q.c, estilo: x.estilo, tinta: 'acc', sublinha: true, modo: 'justo', alinha: 'left', linhas: 1, marcas: [], op: 1, r: q.r } : pilula(q.c, [q.r[0], q.r[1] + 1.3, q.r[2], 22.6], { ...x, estilo: 'ui_compact', r: [q.r[0] + 4.8, q.r[1] + 1.8, q.r[2] - 9.6, 21.6] }, 'na frase'));
      return { ...base, t: 'f', nome: 'texto com código', fundo: [cor('fundo', m, 'fill')].filter(Boolean), raio: raio(m), filhos: [{ ...x, modo: x.linhas > 1 || r[2] > tw + 1.5 ? 'quebra' : x.modo }, ...por], lay: null, regra: null }; }
    const fundo = cor('fundo', m, 'fill'); if (fundo) return arruma({ ...base, t: 'f', fundo: [fundo], raio: raio(m), filhos: [x], regra: null });
    return x;
  }
  const filhos = m.filhos.filter((f) => !(f.role === 'link' && m.filhos.some((t) => t !== f && t.text && A.cruza(t.rect, f.rect)))).map((f) => conv(f, ctx)).filter(Boolean);
  const f = { ...base, t: 'f', fundo: [cor('fundo', m, 'fill')].filter(Boolean), linha: cor('linha', m, 'borderColor'), raio: raio(m), sombra: (m.shadows ?? []).some((s) => s.blur > 10 && !A.limpo(s.color)), recorta: !!m.clips, filhos };
  // O primeiro irmão, sem nada dentro e do mesmo tamanho, é o fundo da caixa. Se não é o primeiro, está por cima: o véu de um diálogo.
  f.filhos = f.filhos.filter((c, i) => { if (i === 0 && c.t === 'f' && !c.filhos.length && !c.linha && [0, 1, 2, 3].every((i) => eq(c.r[i], r[i], 1)) && !(f.fundo.length && c.nome === 'film')) { if (!f.fundo.length) { f.fundo = c.fundo; f.raio = c.raio; return false; } } return !(c.nome === 'film'); });
  // A aba escolhida: o que corre por baixo dela é dela.
  if (m.role === 'tablist') f.filhos = f.filhos.filter((c) => { const a = !c.filhos?.length && f.filhos.find((d) => d !== c && eq(d.r[0], c.r[0], 1.5) && eq(d.r[2], c.r[2], 1.5)); if (!a || a.t !== 'f' && a.t !== 'x') return true; if (a.t === 'x') return true; a.fundo = c.fundo; a.raio = c.raio; return false; });
  if (r[1] < 0 || r[1] + r[3] > ctx.tela[1]) { const ys = f.filhos.map((c) => c.r); if (ys.length && !f.fundo.length) { const a = Math.min(...ys.map((q) => q[1])), b = Math.max(...ys.map((q) => q[1] + q[3])); r[1] = Math.max(r[1], a); r[3] = Math.min(m.rect[1] + m.rect[3], b) - r[1]; } }
  // A árvore diz um canto só, e um contorno só: numa caixa com contorno, o cabeçalho tem os de cima, e o corpo só a linha de cima.
  if (f.linha && f.raio === 'RAD_BASE') { const [c, ...resto] = f.filhos; if (c?.raio === 'canto/kit/11') { if (resto.length) c.raio = ['canto/kit/11', 'canto/kit/11', 'canto/kit/0', 'canto/kit/0']; if (c.regra?.c === 'Passo') c.regra.v.Corpo = resto.length ? 'com corpo' : 'sem corpo'; } (function anda(s) { for (const k of s.filhos ?? []) { if (k.linha && !k.raio) k.soCima = true; anda(k); } })(f); }
  if (f.linha && f.raio === 'redondo' && eq(r[2], 24, 1)) f.peso = 2;
  if (/^column-s/.test(m.key ?? '') && f.linha === 'muted') f.peso = 2;
  segmentos(f); f.regra = regra(f, m); return arruma(f);
}
function raio(m) { if (!m.radius) return null; const k = Math.min(m.radius, m.rect[2] / 2, m.rect[3] / 2); return k >= Math.min(m.rect[2], m.rect[3]) / 2 - 0.3 ? 'redondo' : V.nomeDoNumero('Cantos', k); }
// Linhas juntas, a 2 pontos uma da outra: a primeira tem os cantos de cima grandes, e a última os de baixo.
function segmentos(f) {
  const q = f.filhos.filter((c) => c.t === 'f' && (c.raio === 'RAD_XS' || c.raio === 'RAD_MD') && c.r[2] > 150); if (!q.some((c) => c.raio === 'RAD_XS')) return;
  for (const c of q) { const i = f.filhos.indexOf(c), antes = f.filhos[i - 1], depois = f.filhos[i + 1], cola = (a, b) => a && b && a.t === 'f' && a.r[2] > 150 && eq(b.r[1] - a.r[1] - a.r[3], 2, 0.6);
    const a = cola(antes, c), b = cola(c, depois); if (!a && !b) continue; c.raio = a && b ? 'RAD_XS' : a ? ['RAD_XS', 'RAD_XS', 'RAD_MD', 'RAD_MD'] : b ? ['RAD_MD', 'RAD_MD', 'RAD_XS', 'RAD_XS'] : 'RAD_MD'; c.lugar = a && b ? 'meio' : a ? 'último' : b ? 'primeiro' : 'só'; if (c.regra) c.regra = regraDoLugar(c); }
}

// ---- layout automático, tirado das posições ----
function arruma(f) {
  f.lay = null; const cs = f.filhos; if (!cs?.length) return f;
  for (const ax of ['h', 'v']) { const g = tenta(f, ax); if (g) { f.lay = g.lay; f.filhos = g.filhos; f.justoH = g.justoH; f.justoV = g.justoV; f.estica = g.estica; return f; } }
  return f;
}
const flexivel = (c) => c.t === 'x' ? c.modo === 'flex' || c.modo === 'quebra' : c.t === 'f' && !!c.estica;
function tenta(f, ax) {
  const i = ax === 'h' ? 0 : 1, j = 1 - i, R = f.r, cs = f.filhos, n = cs.length, ini = (c) => c.r[i], fim = (c) => c.r[i] + c.r[i + 2];
  if (ax === 'h' && n === 1 && cs[0].t === 'x' && cs[0].modo === 'quebra') return null;
  for (let k = 1; k < n; k++) if (ini(cs[k]) < fim(cs[k - 1]) - 0.7) return null;
  const p0 = ini(cs[0]) - R[i], p1 = R[i] + R[i + 2] - fim(cs[n - 1]); if (p0 < -0.7 || p1 < -0.7 && !f.recorta && ax === 'h') return null;
  const a = cs.map((c) => c.r[j] - R[j]), b = cs.map((c) => R[j] + R[j + 2] - c.r[j] - c.r[j + 2]); if (Math.min(...a) < -0.7) return null;
  const meio = a.every((x, k) => eq(x, b[k], 1.3)), topo = a.every((x) => eq(x, a[0])), pe = b.every((x) => eq(x, b[0])); if (!meio && !topo && !pe) return null;
  const temNome = (x) => x < 0.3 || Object.entries(V.numeros['Espaços']).some(([k, v]) => !k.startsWith('outro') && eq(v, x, 0.3));
  const vaos = cs.slice(1).map((c, k) => ini(c) - fim(cs[k])); let g = vaos.length ? Math.max(0, Math.min(...vaos)) : 0;
  const maior = vaos.indexOf(Math.max(...vaos)), filhos = [], flex = cs.filter((c) => ax === 'h' && flexivel(c)); let enche = false;
  if (vaos.some((v) => v - g > 0.7 && v - 2 * g < 0) || g > 40 || (ax === 'h' && g > 24 && !temNome(g))) g = 0;
  for (let k = 0; k < n; k++) { if (k) { const v = vaos[k - 1]; if (v - g > 0.7 || (g === 0 && v > 0.7)) { const e = k - 1 === maior && (!flex.length || v - g > 24) && ax === 'h' && p1 < 40; // um texto que crescesse não deixaria um vão desses: quem estica é o vão
      enche ||= e; filhos.push({ t: 'f', esp: true, nome: 'espaço', r: ax === 'h' ? [0, 0, v - 2 * g, 1] : [0, 0, 1, v - 2 * g], op: 1, fundo: [], filhos: [], sH: e ? 'fill' : 'fixed', sV: 'fixed' }); } } filhos.push(cs[k]); }
  const esp = (x) => x < 0.3 ? 'kit/0' : V.nomeDoNumero('Espaços', x);
  if (!meio && !temNome(topo ? a[0] : b[0]) && (topo ? a[0] : b[0]) > 24) return null;
  for (const c of cs) {
    if (ax === 'h') { c.sH = !enche && flex.length === 1 && flex[0] === c ? 'fill' : !enche && flex.length > 1 && flex.includes(c) && flex.every((d) => eq(d.r[2], flex[0].r[2], 1.5)) ? 'fill' : c.t === 'x' ? (c.modo === 'justo' ? 'hug' : 'fixed') : c.t === 'f' && c.justoH ? 'hug' : 'fixed'; }
    else c.sH = eq(c.r[2], R[2] - Math.min(...a) - Math.min(...b), 1.5) && (c.t !== 'x' || c.modo !== 'justo' || true) && c.t !== 'i' && !(c.t === 'f' && c.justoH && n === 1) ? 'fill' : c.t === 'x' ? (c.modo === 'justo' ? 'hug' : 'fixed') : c.t === 'f' && c.justoH ? 'hug' : 'fixed';
    c.sV = c.t === 'f' && c.justoV ? 'hug' : 'fixed';
  }
  // Centrado é só centrado: o recuo que sobra dos lados não é medida de ninguém.
  const longe = meio && (Math.min(...a) > 40 || ax === 'v' && Math.min(...a) > 12 && !temNome(Math.min(...a)) && !cs.some(flexivel)); if (longe && ax === 'v') for (const c of cs) if (c.sH === 'fill') c.sH = c.t === 'x' && c.modo === 'justo' ? 'hug' : 'fixed';
  const temFill = enche || cs.some((c) => c.sH === 'fill'), simetrico = eq(p0, p1); if (p0 > 24 && !temNome(p0) && !simetrico) return null; if (ax === 'h' && temFill && p1 > 24 && !temNome(p1)) return null;
  const fim1 = temNome(Math.max(0, p1)) || p1 < 24;
  const ini0 = Math.min(...a), fim0 = Math.min(...b); const pad = ax === 'h' ? [meio ? 0 : topo ? a[0] : 0, simetrico && p0 > 24 && !temNome(p0) ? 0 : simetrico || temFill || p1 < p0 ? p1 : p0, meio ? 0 : topo ? 0 : b[0], simetrico && p0 > 24 && !temNome(p0) ? 0 : p0] : [p0, longe ? 0 : temFill || fim0 <= 24 ? Math.max(0, fim0) : 0, fim1 ? Math.max(0, p1) : 0, longe ? 0 : ini0];
  return { filhos, lay: { ax, gap: vaos.length ? esp(g) : 'kit/0', pad: pad.map((x) => esp(Math.max(0, x))), main: ax === 'h' && !temFill && simetrico && p0 > 0 ? 'center' : 'min', cross: meio ? 'center' : topo ? 'min' : 'max' },
    estica: ax === 'h' ? temFill : cs.some(flexivel), justoH: ax === 'h' ? !temFill && p1 <= p0 + 0.7 && temNome(Math.max(0, p1)) && (p0 <= 24 || temNome(p0)) : !temFill && meio && !longe && fim0 <= 24, justoV: ax === 'v' && p1 >= -0.7 && fim1 && !cs.some((c) => c.t === 'f' && !c.justoV && c.recorta) };
}

// ---- que peça é esta ----
const PECA = /^(button|treeitem|tab|toolbar|menuitem.*|option|switch|radio|checkbox)$/;
const REGRA_FORTE = /^(composer|menu|toast)$/;
const textos = (s) => s.t === 'x' ? [s] : s.t === 'f' ? s.filhos.flatMap(textos) : [], icones = (s) => s.t === 'i' ? [s] : s.t === 'f' ? s.filhos.flatMap(icones) : [];
const TIPO = { acc: 'cheio', 'm3/secondary_container': 'tonal', 'm3/primary_container': 'primário', layer_03: 'neutro', hover: 'neutro claro', 'off/fill': 'desligado' };
const TOM = { 'info/bg': 'trabalhando', 'warning/bg': 'espera você', 'danger/bg': 'erro', 'success/bg': 'certo', layer_03: 'neutro' };
const regraDoLugar = (c) => ({ c: c.regra.c, v: { ...c.regra.v, Lugar: c.lugar ?? 'só' } });
function regra(s, m) {
  const t = textos(s), i = icones(s), k = m.key ?? '', [, , w, h] = s.r, fundo = s.fundo[0], tam = String(r1(h)), estado = s.op < 1 ? 'desligado' : 'normal';
  if (/^rail-\//.test(k) && m.role === 'button') return { c: 'Ladrilho de projeto', v: { Marca: t.length ? 'inicial' : 'imagem', Estado: fundo === 'layer_03' ? 'normal' : 'escolhido' } };
  if (m.role === 'button' && !t.length && i.length === 1 && eq(w, h, 1)) return { c: 'Botão de ícone', v: { Tipo: fundo ? TIPO[fundo] ?? fundo : 'sem fundo', Tamanho: tam, Estado: estado } };
  if (m.role === 'treeitem') { const tipo = /^section-|^part-/.test(k) ? 'seção' : /^project-/.test(k) ? 'projeto' : /^go-/.test(k) ? 'lugar' : h > 60 ? 'agente' : /^session/.test(k) ? 'conversa' : 'outra';
    return { c: 'Linha da lista', v: { Tipo: tipo, Mostra: resumo(s), Estado: fundo ? 'escolhida' : 'normal' } }; }
  if (m.role === 'tab') return { c: 'Aba', v: { Estado: fundo || t[0]?.tinta === 'm3/on_secondary_container' || h > 60 && s.filhos.some((c) => c.fundo?.length) ? 'escolhida' : 'normal', Altura: tam } };
  if (eq(h, 26.4, 0.3) && s.raio === 'redondo' && t.length === 1) return { c: 'Etiqueta', v: { Tom: TOM[fundo] ?? fundo ?? 'sem', Ícone: i.length ? 'sim' : 'não' } };
  if (k === 'composer' || k.startsWith('composer-s')) return { c: 'Caixa de escrever', v: { Mostra: i.map((x) => x.nome).join(' '), Altura: tam } };
  if (fundo === 'm3/said') { s.raio = ['RAD_BUBBLE', 'RAD_BUBBLE', 'RAD_XS', 'RAD_BUBBLE']; return { c: 'Balão', v: { Linhas: t.some((x) => x.linhas > 1) ? 'várias' : 'uma' } }; }
  if (/^(tool|thought|more|steps)-/.test(k)) return { c: 'Passo', v: { Tipo: k.split('-')[0] === 'thought' ? 'pensou' : k.split('-')[0] === 'tool' ? 'usou' : 'mais', Mostra: resumo(s), Corpo: 'sem corpo' } };
  if (/^card-at-/.test(k)) return { c: 'Cartão de issue', v: { Mostra: resumo(s), Lugar: 'só' } };
  if (/^issues-[a-z_]+$/.test(k) && m.role === 'button') return { c: 'Cabeçalho de estado', v: { Tom: fundo ? 'espera você' : 'normal', Número: resumo(s) } };
  if (/^home-project-/.test(k)) return { c: 'Cartão de projeto', v: { Estado: fundo === 'm3/container_high' ? 'espera você' : 'normal', Mostra: resumo(s) } };
  if (/^(home-talk|inbox-talk|projects-)/.test(k)) return { c: 'Cartão de conversa', v: { Mostra: resumo(s) } };
  if (/^artifact-\d+$/.test(k)) return { c: 'Artefato', v: { Mostra: resumo(s) } };
  if (m.role === 'toolbar') return { c: 'Barra', v: { Tipo: /name/.test(k) ? 'nome' : 'ferramentas', Mostra: resumo(s) } };
  if (m.role === 'menuitem' || m.role === 'menuitemradio' || m.role === 'menuitemcheckbox' || m.role === 'option') return { c: 'Item de menu', v: { Mostra: resumo(s), Estado: fundo ? 'escolhido' : estado } };
  if (m.role === 'menu') return { c: 'Menu', v: { Linhas: String(s.filhos.length > 1 ? s.filhos.length : textos(s).length) } };
  if (/^told-(?!go|close)/.test(k)) return { c: 'Aviso', v: { Mostra: resumo(s) } };
  if (/^panel-artifact/.test(k)) return { c: 'Plano', v: { Estado: t.some((x) => x.s === 'Pode começar') ? 'espera o sim' : 'lido' } };
  if (/^permission-\d+$/.test(k) && fundo) return { c: 'Pedido de permissão', v: { Mostra: resumo(s) } };
  if (m.role === 'dialog') return { c: 'Diálogo', v: { Mostra: resumo(s) } };
  if (m.role === 'switch') return { c: 'Chave', v: { Estado: m.selected || m.itemSelected || fundo === 'acc' ? 'ligada' : 'desligada' } };
  if (m.role === 'radio') return { c: 'Opção', v: { Estado: s.linha === 'acc' || fundo === 'm3/secondary_container' ? 'escolhida' : 'normal', Mostra: resumo(s) } };
  if (k === 'search' || (m.role === 'textbox' && fundo) || (fundo === 'm3/container_highest' && i[0]?.nome === 'magnifying-glass')) return { c: 'Campo', v: { Tipo: i.length ? 'busca' : 'texto', Mostra: resumo(s), Estado: 'normal' } };
  if (m.role === 'button' && t.length === 1 && h >= 24 && h <= 50 && i.length < 2 && t[0].linhas === 1) return { c: t[0].modo === 'flex' ? 'Linha de menu' : 'Botão', v: { Tipo: fundo ? TIPO[fundo] ?? fundo : 'texto', Altura: tam, Ícone: !i.length ? 'não' : i[0].r[0] < t[0].r[0] ? 'antes' : 'depois', Estado: estado } };
  return null;
}
const resumo = (s) => { const n = textos(s).length, i = icones(s).length; return n + (n === 1 ? ' texto' : ' textos') + (i ? ' e ' + i + (i === 1 ? ' ícone' : ' ícones') : ''); };
const MOSTRA = { 'Linha da lista': { '2 textos e 1 ícone': 'nome e hora', '3 textos e 1 ícone': 'nome, aviso e hora', '3 textos e 2 ícones': 'nome, limite e hora', '1 texto': 'só o nome', '1 texto e 1 ícone': 'nome', '1 texto e 2 ícones': 'nome e mais', '1 texto e 3 ícones': 'nome, marca e mais', '4 textos e 1 ícone': 'nome, nível, código e hora' }, Passo: { '2 textos e 1 ícone': 'uma linha', '3 textos e 2 ícones': 'caixa com número', '4 textos e 1 ícone': 'caixa com mudanças', '4 textos e 2 ícones': 'caixa que abre' }, Barra: { '3 textos e 1 ícone': 'projeto, título e mais', '3 textos': 'projeto e título', '1 texto': 'título', '1 texto e 1 ícone': 'título e mais', '1 texto e 5 ícones': 'conversa' }, 'Cartão de conversa': { '3 textos': 'título, resumo e estado', '2 textos': 'título e resumo', '1 texto': 'só o título' } };
const nomeDe = (g) => g.c + ' / ' + Object.entries(g.v).map(([a, b]) => a + '=' + (a === 'Mostra' ? MOSTRA[g.c]?.[b] ?? b : b).replace(/, /g, ' + ')).join(', ').replace(/ \/ $/, '');

// ---- o que é igual ao componente, e o que muda em cada uso ----
const num1 = (a) => Array.isArray(a) ? a.join(',') : a;
function forma(s, P, raiz = true) {
  if (!raiz && s.regra && P[nomeDe(s.regra)]?.ok && P[nomeDe(s.regra)].forma === forma(s, P)) return 'C:' + nomeDe(s.regra);
  if (s.t === 'i') return 'i' + r1(s.r[2]); if (s.t === 'x') return 'x' + s.estilo + (raiz ? '' : s.sH) + (s.modo === 'quebra' ? 'q' : '') + (s.marcas.length ? 'm' + s.s : '') + (s.alinha === 'left' || s.sH === 'hug' ? '' : s.alinha);
  return 'f' + (s.esp ? 'e' + s.sH : '') + (raiz ? '' : s.sH ?? '') + (s.lay ? s.lay.ax + s.lay.gap + s.lay.pad + s.lay.main + s.lay.cross : 'livre' + s.filhos.map((c) => c.r.map((x, i) => Math.round(x - (i < 2 ? s.r[i] : 0)))).join(';')) + num1(s.raio) + (s.linha ? 'b' : '') + (s.fundo.length ? 'p' : '') + '(' + s.filhos.map((c) => forma(c, P, false)).join(' ') + ')';
}
function pecas(cenas, min = 2) {
  const P = {}, ordem = [];
  const anda = (s, c) => { if (s.t !== 'f') return; s.filhos.forEach((f) => anda(f, c)); if (s.regra) { const k = nomeDe(s.regra); (P[k] ??= { nome: k, usos: [], c: s.regra.c }).usos.push(s); if (!ordem.includes(k)) ordem.push(k); } };
  cenas.forEach((c) => anda(c, c));
  const fora = {};
  for (const k of ordem) { const p = P[k], conta = {}; for (const s of p.usos) { const f = forma(s, P); (conta[f] ??= []).push(s); } const [f, us] = Object.entries(conta).sort((a, b) => b[1].length - a[1].length)[0]; p.forma = f; p.S = us[0]; p.ok = us.length >= min || FORCA.test(k); p.iguais = us.length; if (us.length < p.usos.length) fora[k] = p.usos.length - us.length; }
  return { P, ordem: ordem.filter((k) => P[k].ok), fora };
}
const FORCA = /^(Plano|Pedido|Diálogo|Caixa de escrever|Balão|Passo|Menu|Aviso|Artefato|Campo|Chave|Opção|Cabeçalho|Cartão)/;
const ehPeca = (s, P) => { const p = s.regra && P[nomeDe(s.regra)]; return p?.ok && p.forma === forma(s, P) ? p : null; };
const camadas = (s, P) => s.t === 'x' ? 1 + (s.marcas.length ? 0 : 0) : s.t === 'i' ? (FORMAS_DO_ICONE[s.nome] ?? 2) : 1 + s.filhos.reduce((a, c) => a + camadas(c, P), 0);
const FORMAS_DO_ICONE = { 'anel-de-uso': 3, 'logo-de-exemplo': 2 };

// ---- desenhar ----
const G0 = { estilos }, FOLGA = 1.8; // o espaço duro do FigCraft é mais estreito que o recuo da pílula no Rune
const um = (o, k, v) => (o[k] ??= []).push(v);
const novoPlano = () => ({ cmds: [], depois: [] });
const CAMPO = { gap: 'gap', pad: ['paddingTop', 'paddingRight', 'paddingBottom', 'paddingLeft'], canto: ['topLeftRadius', 'topRightRadius', 'bottomRightRadius', 'bottomLeftRadius'] };
// Põe no plano os comandos que criam s dentro de pai; o que precisa do número da camada vai para `depois`.
function emite(s, P, pai, R, plano, ids, expande = false) {
  const livre = !pai.lay, xy = livre ? { x: +(s.r[0] - R[0]).toFixed(2), y: +(s.r[1] - R[1]).toFixed(2) } : {}, n = plano.cmds.length, as = 'n' + n, p = pai.as ? { parent: { $ref: pai.as } } : pai.id ? { parent: pai.id } : {};
  const sH = livre ? (s.justoH || s.modo === 'justo' ? 'hug' : 'fixed') : s.sH, sV = livre ? (s.justoV ? 'hug' : 'fixed') : s.sV, W = +Math.max(0.1, s.r[2]).toFixed(2), H = +Math.max(0.1, s.r[3]).toFixed(2);
  const peca = expande ? null : s.t === 'i' ? { id: ids['Ícone/' + s.nome], icone: true } : s.esp ? null : ehPeca(s, P);
  if (peca) {
    if (!peca.id) throw Error('sem componente: ' + (peca.nome ?? s.nome));
    plano.cmds.push({ command: 'instance.create', as, params: { component: peca.id, ...p, ...xy } });
    const prop = {}; if (peca.icone || !s.justoH) { if (peca.icone || sH !== 'fill') prop.width = W; else prop.sizingH = 'fill'; } if (peca.icone || (!s.justoV && !eq(s.r[3], peca.S.r[3], 0.3))) prop.height = H; if (!peca.icone && s.nome && s.nome !== peca.S.nome) prop.name = s.nome;
    if (Object.keys(prop).length) plano.cmds.push({ command: 'node.set', params: { ids: [{ $ref: as }], ...prop } });
    plano.depois.push({ as, n, s, peca }); return;
  }
  if (s.t === 'x') {
    const auto = s.modo === 'justo' ? 'widthAndHeight' : s.modo === 'quebra' ? (G0.estilos[s.estilo].mono ? 'none' : 'height') : 'truncate';
    plano.cmds.push({ command: 'node.create', as, params: { type: 'text', name: (s.nome && !/^(#|b\d)/.test(s.nome) ? s.nome : s.s.slice(0, 30)) || 'texto', characters: s.s, ...p, ...xy, select: false, props: { textAutoResize: auto, ...(s.modo === 'justo' ? {} : { width: W }), ...(auto === 'truncate' || auto === 'none' ? { height: H } : {}), ...(s.alinha !== 'left' ? { textAlign: s.alinha } : {}), ...(s.sublinha ? { textDecoration: 'underline' } : {}), ...(livre || sH !== 'fill' ? {} : { sizingH: 'fill' }) } } });
  } else {
    const L = s.lay, e = V.numeros['Espaços'], c = V.numeros.Cantos;
    plano.cmds.push({ command: 'node.create', as, params: { type: 'frame', name: s.nome || (s.esp ? 'espaço' : L ? (L.ax === 'h' ? 'linha' : 'coluna') : 'caixa'), ...p, ...xy, width: W, height: H, select: false, props: { clip: !!s.recorta, fill: null, ...(s.op < 1 ? { opacity: s.op } : {}), ...(s.raio ? { cornerRadius: Array.isArray(s.raio) ? s.raio.map((k) => c[k]) : c[s.raio] } : {}), ...(s.fundo.length === 1 ? { fill: { $var: s.fundo[0] } } : {}), ...(s.fundo.length > 1 ? { fills: s.fundo.map(() => '#888888') } : {}), ...(s.linha ? { stroke: { $var: s.linha }, strokeAlign: 'inside', ...(s.soCima ? { strokeTopWeight: 1, strokeRightWeight: 0, strokeBottomWeight: 0, strokeLeftWeight: 0 } : { strokeWeight: s.peso ?? 1 }) } : {}),
      ...(L ? { layout: L.ax === 'h' ? 'horizontal' : 'vertical', gap: e[L.gap], padding: L.pad.map((k) => e[k]), mainAlign: L.main, crossAlign: L.cross, strokesIncluded: false } : {}), ...(livre ? (L ? { sizingH: sH, sizingV: sV } : {}) : { sizingH: sH ?? 'fixed', ...(L ? { sizingV: sV ?? 'fixed' } : {}) }) } } });
    for (const f of s.filhos) emite(f, P, { as, lay: L }, s.r, plano, ids);
  }
  plano.depois.push({ as, n, s });
}
// O que muda numa instância: anda pelas camadas na ordem em que o FigCraft as numera.
function trocas(a, b, id, T, P, raiz = true) {
  if (b.t === 'x') { if (a.s !== b.s) T.set.push({ command: 'node.set', params: { ids: [id], characters: b.s } }); if (a.tinta !== b.tinta) um(T.tinta, b.tinta, id); return id + 1; }
  if (b.t === 'i') { if (a.nome !== b.nome) { um(T.icone, b.nome + '|' + (b.tinta !== 'agente' ? b.tinta : ''), id); um(T.lado, String(+b.r[2].toFixed(2)), id); } else if (a.tinta !== b.tinta && !FORMAS_DO_ICONE[b.nome]) um(T.tinta, b.tinta, id + 1); return id + (FORMAS_DO_ICONE[a.nome] ?? 2); }
  if (!raiz && !a.esp && a.sH === 'fixed' && b.sH === 'fixed' && !eq(a.r[2], b.r[2], 0.5)) T.set.push({ command: 'node.set', params: { ids: [id], width: +b.r[2].toFixed(2) } });
  if (a.fundo[0] !== b.fundo[0] && b.fundo[0]) um(T.tinta, b.fundo[0], id); if (a.linha !== b.linha && b.linha) um(T.linha, b.linha, id); if (a.op !== b.op) T.set.push({ command: 'node.set', params: { ids: [id], opacity: b.op } });
  let k = id + 1; a.filhos.forEach((c, i) => { k = trocas(c, b.filhos[i], k, T, P, false); }); return k;
}
async function desenha(raizes, P, ids, pai = {}) {
  const plano = novoPlano(); for (const s of raizes) emite(s, P, pai, s.ancora ?? [0, 0], plano, ids, s.expande);
  // Um lote só enxerga as referências dele: cada raiz grande vai inteira numa chamada.
  const res = (await roda([{ command: 'command.batch', params: { commands: plano.cmds } }]))[0], lista = res.results ?? res, T = { set: [], tinta: {}, icone: {}, linha: {}, lado: {} }, est = {}, num = {}, sombra = [], faixas = [], barras = [];
  for (const d of plano.depois) { const id = lista[d.n].id, s = d.s; s.id = id;
    if (d.peca?.icone) { const q = ids.padrao?.[s.nome]; if (!FORMAS_DO_ICONE[s.nome] && s.tinta !== 'agente' && s.tinta !== 'muted') um(T.tinta, s.tinta, id + 1); continue; }
    if (d.peca) { trocas(d.peca.S, s, id, T, P); continue; }
    if (s.t === 'x') { um(est, s.estilo, id); um(T.tinta, s.tinta, id); let de = 0; for (const q of s.marcas) { const i = s.s.indexOf(q.c, de); if (i < 0 || !q.r) continue; de = i + q.c.length; faixas.push({ id, start: i, end: de, url: q.url, cor: q.url ? 'acc' : 'hue/' + q.tom }); } continue; }
    if (s.fundo.length > 1) s.fundo.forEach((v, i) => um(num, 'fills/' + i + '/color|' + v, id)); if (s.nome === 'bar' && !s.fundo.length) barras.push(id); if (s.sombra) sombra.push(id); if (s.lay) { if (V.numeros['Espaços'][s.lay.gap]) um(num, 'gap|' + s.lay.gap, id); s.lay.pad.forEach((k, i) => { if (V.numeros['Espaços'][k]) um(num, CAMPO.pad[i] + '|' + k, id); }); }
    if (Array.isArray(s.raio)) s.raio.forEach((k, i) => um(num, CAMPO.canto[i] + '|' + k, id)); else if (s.raio) um(num, 'cornerRadius|' + s.raio, id); }
  const c2 = [...Object.entries(est).map(([style, ids]) => ({ command: 'style.apply', params: { ids, style: 'letra/' + style } })), ...Object.entries(T.icone).flatMap(([k, l]) => [{ command: 'instance.swap', params: { ids: l, component: ids['Ícone/' + k.split('|')[0]] } }]), ...Object.entries(T.lado).map(([l, ids]) => ({ command: 'node.set', params: { ids, width: +l, height: +l } })), ...T.set,
    ...Object.entries(T.tinta).map(([variable, ids]) => ({ command: 'variable.bind', params: { ids, field: 'fill', variable } })), ...Object.entries(T.linha).map(([variable, ids]) => ({ command: 'variable.bind', params: { ids, field: 'stroke', variable } })), ...Object.entries(num).map(([k, ids]) => ({ command: 'variable.bind', params: { ids, field: k.split('|')[0], variable: k.split('|')[1] } })), ...(sombra.length ? [{ command: 'style.apply', params: { ids: sombra, style: 'elevação/raised' } }] : [])];
  await lote(c2);
  // O ícone trocado tem uma forma nova: pergunta o número dela para pintar.
  const trocados = Object.entries(T.icone).filter(([k]) => k.split('|')[1]).flatMap(([k, l]) => l.map((id) => [id, k.split('|')[1]])); if (trocados.length) { const g = await lote(trocados.map(([id]) => ({ command: 'node.get', params: { id } })), 300), por = {}; g.forEach((x, i) => { const f = x.children?.[0]?.id; if (f) um(por, trocados[i][1], f); }); await lote(Object.entries(por).map(([variable, ids]) => ({ command: 'variable.bind', params: { ids, field: 'fill', variable } }))); }
  await lote(faixas.flatMap((f) => [{ command: 'text.style', params: { id: f.id, start: f.start, end: f.end, textFills: [{ type: 'solid', color: '#00000000' }] } }, ...(f.url ? [f.start - 1] : [f.start - 1, f.end]).filter((i) => i >= 0).map((i) => ({ command: 'text.style', params: { id: f.id, start: i, end: i + 1, letterSpacing: f.url ? 4 : FOLGA } }))]));
  if (barras.length) await lote(barras.flatMap((id) => [{ command: 'node.set', params: { ids: [id], fills: [{ type: 'linearGradient', from: [0.5, 0], to: [0.5, 1], stops: ['#161616', '#16161600'] }] } }, { command: 'variable.bind', params: { ids: [id], field: 'fills/0/stops/0/color', variable: 'content' } }, { command: 'variable.bind', params: { ids: [id], field: 'fills/0/stops/1/color', variable: 'content/0' } }]));
  return { camadas: lista.filter((x) => x?.id).length, faixas, trocas: c2.length };
}
return { desenha, emite, trocas, novoPlano, um, MOSTRA, A, V, roda, lote, cena, pecas, forma, ehPeca, nomeDe, camadas, estilos, textos, icones, FORMAS_DO_ICONE, eq, r1 };
