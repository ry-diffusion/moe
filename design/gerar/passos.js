// Os passos, cada um num script do Moe (ver LEIA-ME.md): 'base', 'pecas', 'telas'.
// const P = await new AF('file', 'moe', 'ARQ', await file('design/gerar/passos.js').text())(file, moe, 'design/moe.figcraft'); await P.base();
const AF = Object.getPrototypeOf(async () => {}).constructor, le = (n) => file('design/gerar/' + n).text();
const G = await new AF('file', 'moe', 'ARQ', await le('desenhar.js'))(file, moe, ARQ), PASTA = '/tmp/moe-desenho/trees';
const PRINCIPAIS = { ready: 'Início', conversation: 'Conversa', 'plan-review': 'Conversa com o plano ao lado', board: 'Issues', 'card-draft': 'Uma issue em rascunho', columns: 'Colunas', 'board-card': 'Uma issue', 'changes-open': 'Alterações', terminal: 'Terminal', source: 'Código', views: 'Views', 'settings-general': 'Ajustes', 'settings-engines': 'Ajustes, motores', inbox: 'Caixa de entrada', welcome: 'Boas-vindas', hub: 'Hub', 'machines-free': 'Máquinas', 'sheet-team': 'Equipe', 'moe-style': 'Conversa no estilo Moe', 'board-drafts': 'Issues com rascunhos', project: 'Projeto', permission: 'Pedido de permissão' };
const SO_PECAS = ['session-menu', 'notices'];
const figuras = JSON.parse(await file(PASTA + '/../icones.json').text());
const cenas = {}; for (const a of ['mac', 'celular']) for (const n of [...Object.keys(PRINCIPAIS), ...SO_PECAS]) cenas[n + '-' + a] = await G.cena(n, a, PASTA, figuras);
const q = G.pecas(Object.values(cenas));
const ICONES = new Set(['anel-de-uso', 'logo-de-exemplo', 'agente-codex', 'warning-circle', 'question', 'check', 'trash']); Object.values(cenas).forEach(function anda(s) { if (s.t === 'i') ICONES.add(s.nome); s.filhos?.forEach(anda); });
// Outras cenas, além das principais: lê as árvores e junta os ícones. Rodar base() depois, que cria o que elas têm de novo.
const carrega = async (nomes, pasta, fig, aparelho = 'mac') => { for (const n of nomes) { cenas[n + '-' + aparelho] = await G.cena(n, aparelho, pasta, fig); PRINCIPAIS[n] ??= n; (function anda(s) { if (s.t === 'i') ICONES.add(s.nome); s.filhos?.forEach(anda); })(cenas[n + '-' + aparelho]); } };
const pagina = async (nome) => { const [p] = await G.roda([{ command: 'page.list' }]); const id = p.find((x) => x.name === nome).id; await G.roda([{ command: 'page.select', params: { id } }]); return id; };
// Tira tudo das páginas, menos os ícones se `icones` for falso. O que foi desenhado à mão nelas vai junto.
const apaga = async (nomes, icones = true) => { for (const n of nomes) { await pagina(n); await G.roda([{ command: 'select.all' }]); if (!icones) { const [c] = await G.roda([{ command: 'component.list' }]); await G.roda([{ command: 'select.remove', params: { ids: c.filter((x) => x.name.startsWith('Ícone/')).map((x) => x.id) } }]); } await G.roda([{ command: 'edit.delete' }]).catch(() => {}); } };
const base = async () => new AF('G', 'file', 'ICONES', await le('base.js'))(G, file, ICONES);
const pecas = async (ate = 1e9) => new AF('G', 'file', 'q', 'ate', await le('pecas.js'))(G, file, q, ate);
const conjuntos = async (ids) => new AF('G', 'ids', 'feita', await le('conjuntos.js'))(G, ids, await pagina('Componentes'));
const variaveis = async () => new AF('G', 'file', 'feita', await le('variaveis.js'))(G, file, await pagina('Variáveis'));
// Cada tela é um componente, no escuro. Não há cópia no claro: o FigCraft guarda inteira cada camada de cada instância, e uma sessão aceita 64 MiB,
// contando o que já foi apagado nela. O claro é o modo "Claro" da coleção Cores, na página ou na tela.
async function tela(nome, aparelho, ids, lugar) {
  const s = cenas[nome + '-' + aparelho]; await pagina(aparelho === 'mac' ? 'Telas no Mac' : 'Telas no celular');
  const [, , w, h] = s.r; s.ancora = [-(lugar % 6) * (w + 80), -Math.floor(lugar / 6) * (h + 120)]; s.nome = 'Tela/' + PRINCIPAIS[nome] + ' · ' + (aparelho === 'mac' ? 'Mac' : 'celular');
  const r = await G.desenha([s], q.P, ids); await G.roda([{ command: 'component.create', params: { ids: [s.id] } }]);
  // O servidor recusa em silêncio o que passa do limite: pergunta se ficou.
  const [f] = await G.roda([{ command: 'node.get', params: { id: s.id } }]); if (f?.type !== 'COMPONENT') throw Error('a tela não ficou no documento');
  return { id: s.id, camadas: r.camadas };
}
// Tira a foto no tema pedido e diz o quanto difere da do desenhador de telas.
async function mede(id, nome, aparelho, tema, mostra) {
  const modo = (mode) => G.roda([{ command: 'variable.setMode', params: { ids: [id], collection: 'Cores', mode } }]); if (tema === 'light') await modo('Claro');
  let pic; try { pic = await moe.design_picture({ path: ARQ, ids: [id], scale: 2 }); } finally { if (tema === 'light') await modo(null); }
  const p = pic.path ?? JSON.parse(pic).path, meu = '/tmp/moe-desenho/meu-' + [nome, aparelho, tema].join('-') + '.png'; await $`mv ${p} ${meu}`;
  const o = String(await $`node design/gerar/imagem.mjs compara ${PASTA + '/' + [nome, aparelho, tema].join('-') + '.png'} ${meu}`); if (mostra) show(meu); return JSON.parse(o.match(/\{.*\}/)[0]);
}
// Quantos pontos cada texto desenhado está longe de onde o Moe o põe: a mediana, 95% deles, e o pior. Um código dentro de uma frase e a dica de
// um campo não têm lugar próprio na árvore, e ficam de fora.
async function posicoes(id, nome, aparelho) {
  const limpa = (s) => s.replace(/[\u2066-\u2069\u200b\u00a0\s]/g, '').slice(0, 40), [raiz] = await G.roda([{ command: 'node.get', params: { id, depth: 0 } }]), [f] = await G.roda([{ command: 'node.find', params: { root: id, type: 'text', limit: 5000 } }]), o = raiz.absoluteBounds, tx = [];
  for (let i = 0; i < f.ids.length; i += 150) tx.push(...await G.roda(f.ids.slice(i, i + 150).map((id) => ({ command: 'node.get', params: { id, depth: 0 } }))));
  const todos = JSON.parse(await file(PASTA + '/' + [nome, aparelho, 'dark'].join('-') + '.json').text()).elements, dicas = new Set(todos.filter((e) => e.role === 'textbox').map((e) => limpa(e.label ?? ''))), el = todos.filter((e) => (e.text ?? '').trim() && e.role !== 'link'), dif = [];
  for (const t of tx) { const c = limpa(t.characters), b = t.absoluteBounds; if (/^([A-Z]{3}-\d+|#\d+)$/.test(c) || dicas.has(c)) continue; const p = el.filter((e) => limpa(e.text) === c).map((e) => [Math.abs(b.x - o.x - e.rect[0]), Math.abs(b.y - o.y + b.height / 2 - e.rect[1] - Math.min(e.rect[3], e.textSize?.[1] || e.rect[3]) / 2)]).sort((a, b) => Math.hypot(...a) - Math.hypot(...b))[0]; if (p) dif.push([Math.max(...p), t.characters.trim().slice(0, 24)]); }
  dif.sort((a, b) => a[0] - b[0]); const em = (q) => G.r1(dif[Math.min(dif.length - 1, Math.floor(dif.length * q))]?.[0] ?? 0); return { textos: dif.length, meio: em(0.5), quase: em(0.95), pior: dif.length ? [G.r1(dif.at(-1)[0]), dif.at(-1)[1]] : null };
}
return { carrega, posicoes, G, q, cenas, PRINCIPAIS, ICONES, pagina, apaga, base, pecas, conjuntos, variaveis, tela, mede };
