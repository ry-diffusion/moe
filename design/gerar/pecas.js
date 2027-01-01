// Os componentes: cada peça que as cenas repetem, na página "Componentes", com os estados que uma foto parada não mostra.
// Recebe G, file, q (G.pecas(cenas)) e devolve ids { nome: número }.
const { roda, lote, desenha, nomeDe, P = q.P } = G;
const [pags, feitos] = await roda([{ command: 'page.list' }, { command: 'component.list' }]);
const pagina = pags.find((p) => p.name === 'Componentes').id; await roda([{ command: 'page.select', params: { id: pagina } }]);
const ids = {}; for (const c of feitos) { ids[c.name] = c.id; }
const LARGO = 1100; let y = 320; const porC = {};
for (const k of q.ordem) { const p = q.P[k]; if (ids[k]) { p.id = ids[k]; continue; } (porC[p.c] ??= []).push(p); }
// Uma peça que tem outra dentro vem depois dela: a ordem de q já é de dentro para fora.
const altura = {}; let n = 0;
async function cria(k) { const p = q.P[k]; if (p.id) return;
  const dentro = new Set(); (function anda(s, raiz) { if (!raiz) { const d = G.ehPeca(s, q.P); if (d) { dentro.add(d.nome); return; } } s.filhos?.forEach((f) => anda(f)); })(p.S, true);
  for (const d of dentro) await cria(d);
  const s = { ...p.S, expande: true }, col = Object.keys(porC).indexOf(p.c); altura[p.c] ??= 0; s.ancora = [s.r[0] - 1400 * col, s.r[1] - 320 - altura[p.c]]; altura[p.c] += s.r[3] + 40; n++;
  s.nome = k; await desenha([s], q.P, ids); await roda([{ command: 'component.create', params: { ids: [s.id] } }, { command: 'node.set', params: { ids: [s.id], name: k } }]); p.id = ids[k] = s.id; }
for (const k of q.ordem) { if (n >= ate) break; await cria(k); }
// O que uma foto parada não mostra: `hover` e `pressed` por cima do fundo, `0.5` no desligado, e o contorno `acc` no foco.
const ESTADOS = { 'sob o ponteiro': (s) => ({ ...s, fundo: [...s.fundo, 'hover'] }), apertado: (s) => ({ ...s, fundo: [...s.fundo, 'pressed'] }), desligado: (s) => ({ ...s, op: 0.5 }), 'com foco': (s) => ({ ...s, linha: 'acc', peso: 2 }) };
const QUAIS = [[/^Botão \/ .*Altura=(38.4|30)/, ['sob o ponteiro', 'apertado', 'desligado', 'com foco']], [/^Botão de ícone \/ .*Tamanho=(33.6|43.2)/, ['sob o ponteiro', 'apertado', 'desligado']], [/^(Linha da lista|Item de menu|Linha de menu|Aba) \//, ['sob o ponteiro']], [/^Opção \//, ['sob o ponteiro']], [/^Campo \//, ['com foco']]];
if (n < ate) for (const k of q.ordem) for (const [re, es] of QUAIS) if (re.test(k) && k.includes('Estado=normal')) for (const e of es) { const novo = k.replace('Estado=normal', 'Estado=' + e); if (ids[novo]) continue;
  const p = q.P[k], col = Object.keys(porC).indexOf(p.c), s = { ...ESTADOS[e](p.S), expande: true, nome: novo }; altura[p.c] ??= 0; s.ancora = [s.r[0] - 1400 * col, s.r[1] - 320 - altura[p.c]]; altura[p.c] += s.r[3] + 40;
  await desenha([s], q.P, ids); await roda([{ command: 'component.create', params: { ids: [s.id] } }, { command: 'node.set', params: { ids: [s.id], name: novo } }]); ids[novo] = s.id; }
return ids;
