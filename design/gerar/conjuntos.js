// Junta cada família de componentes num conjunto de variantes e arruma a página: um título e o conjunto, em três colunas. Recebe G, ids e feita (o id da página).
const { roda, lote } = G, porC = {}; for (const [k, id] of Object.entries(ids)) if (!k.startsWith('Ícone/')) { const [c, v] = k.split(' / '); (porC[c] ??= []).push([v, id]); }
await roda([{ command: 'page.select', params: { id: feita } }, { command: 'page.setBackground', params: { id: feita, color: { $var: 'content' } } }]);
// Pode parar no meio e rodar de novo: o conjunto que já existe só é posto no lugar.
const [todos, velhos] = await roda([{ command: 'component.list' }, { command: 'node.find', params: { name: 'título', type: 'text', limit: 500 } }]), pronto = Object.fromEntries(todos.filter((x) => x.type === 'COMPONENT_SET').map((x) => [x.name, x.id]));
if (velhos.ids.length) await roda([{ command: 'edit.delete', params: { ids: velhos.ids } }]);
const raias = [0, 0, 0], LARGO = 1180, ordem = Object.keys(porC).sort((a, b) => a.localeCompare(b, 'pt')), titulos = [];
for (const c of ordem) { const l = porC[c]; await roda(l.map(([v, id]) => ({ command: 'node.set', params: { ids: [id], name: l.length > 1 ? v : c } })));
  let id = pronto[c] ?? l[0][1]; if (l.length > 1 && !pronto[c]) { const [r] = await roda([{ command: 'component.combineVariants', params: { ids: l.map((x) => x[1]) } }]); id = r.id; await roda([{ command: 'node.set', params: { ids: [id], name: c } }, ...l.map(([, i], n) => ({ command: 'node.reorder', params: { id: i, index: n } }))]); }
  const [g] = await roda([{ command: 'node.get', params: { id } }]), i = raias.indexOf(Math.min(...raias)), y = 340 + raias[i];
  const [t] = await roda([{ command: 'node.create', params: { type: 'text', name: 'título', characters: c, x: i * LARGO, y, select: false } }, { command: 'node.set', params: { ids: [id], x: i * LARGO, y: y + 48 } }]); titulos.push(t.id); raias[i] += g.height + 48 + 72; }
await roda([{ command: 'style.apply', params: { ids: titulos, style: 'letra/heading_1' } }, { command: 'variable.bind', params: { ids: titulos, field: 'fill', variable: 'text' } }]);
return ordem;
