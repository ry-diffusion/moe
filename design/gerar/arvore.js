// Lê a árvore que o desenhador de telas escreve (--tree) e devolve as camadas aninhadas, só com o que se vê.
// Uso num script do Moe: const A = new Function('file', await file('design/gerar/arvore.js').text())(file);
const limpo = (h) => !h || h.endsWith('00');
const cruza = (a, b) => a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3];
const corta = (a, b) => { const x = Math.max(a[0], b[0]), y = Math.max(a[1], b[1]); return [x, y, Math.min(a[0] + a[2], b[0] + b[2]) - x, Math.min(a[1] + a[3], b[1] + b[3]) - y]; };

async function ler(caminho) {
  const t = JSON.parse(await file(caminho).text());
  const por = new Map(), raiz = { rect: [0, 0, ...t.viewport], filhos: [], path: '' };
  for (const e of t.elements) {
    const pai = por.get(e.path.slice(0, e.path.lastIndexOf('/'))) ?? raiz;
    const n = { ...e, filhos: [], pai };
    n.nome = e.key ?? '';
    por.set(e.path, n); pai.filhos.push(n);
  }
  return { raiz, tela: t.viewport };
}
const pinta = (n) => !limpo(n.fill) || !limpo(n.borderColor) || (n.shadows ?? []).some((s) => !limpo(s.color)) || n.role === 'icon' || (n.text ?? '') !== '';
const opaco = (n) => (n.opacity ?? 1) * (n.layerOpacity ?? 1);

// Tira o que está fora da tela, o que é transparente e as caixas que só embrulham uma outra do mesmo tamanho.
function enxuga(n, vista) {
  const v = n.clips ? corta(vista, n.rect) : vista;
  n.filhos = n.filhos.filter((f) => opaco(f) > 0.01 && (cruza(f.rect, v) || f.filhos.length)).map((f) => enxuga(f, v)).filter(Boolean);
  if (!n.filhos.length && (!pinta(n) || !cruza(n.rect, vista)) && n.role !== 'icon') return n.logo ? n : null;
  return n;
}
const traco = (n) => [n.fill && !limpo(n.fill) ? 'f' + n.fill.slice(1) : '', n.borderColor && !limpo(n.borderColor) ? 'b' + n.borderColor.slice(1) : '', n.radius ? 'r' + n.radius : '', n.color && (n.text || n.role === 'icon') ? 'c' + n.color.slice(1, 7) : '', n.textStyle && n.text ? [n.textStyle.size, n.textStyle.weight, n.textStyle.lineHeight].join('/') + ((n.textStyle.family ?? '').includes('Mono') ? 'm' : '') : '', n.shadows ? 'S' : '', n.clips ? 'clip' : '', opaco(n) < 1 ? 'o' + opaco(n).toFixed(2) : ''].filter(Boolean).join(' ');
function esboco(n, fundo = 0, sai = []) {
  let m = n;
  while (!pinta(m) && m.filhos.length === 1 && !m.key) m = m.filhos[0];
  sai.push(' '.repeat(fundo) + (m.role === 'group' ? '' : m.role[0] === 't' && m.role !== 'text' ? m.role + ' ' : { icon: 'I ', text: 'T ', button: 'B ' }[m.role] ?? m.role + ' ') + (m.nome || '·') + ' ' + m.rect.map((x) => +x.toFixed(1)).join(',') + ' ' + traco(m) + (m.text ? ' "' + m.text.slice(0, 40).replace(/\n/g, '⏎') + '"' : ''));
  for (const f of m.filhos) esboco(f, fundo + 1, sai);
  return sai;
}
return { ler, enxuga, esboco, pinta, limpo, opaco, cruza, corta };
