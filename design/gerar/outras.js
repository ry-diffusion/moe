// Um arquivo com outras cenas do desenhador. Antes: um arquivo só com a base e as peças, copiado para ARQ, e os ids delas.
// Recebe P (passos.js), moe, ids, nomes, pasta (das árvores) e fig (icones.json dela). Devolve o que fez e o que falhou.
const { G, pagina } = P; for (const k of P.q.ordem) P.q.P[k].id = ids[k];
await P.carrega(nomes, pasta, fig); await P.base(); const [cl] = await G.roda([{ command: 'component.list' }]); for (const c of cl) if (c.name.startsWith('Ícone/')) ids[c.name] = c.id;
const pg = await pagina('Telas no Mac'), [pl] = await G.roda([{ command: 'page.list' }]), x = pl.find((p) => p.name === 'Telas no celular'); if (x && !x.children) await G.roda([{ command: 'page.delete', params: { id: x.id } }]);
await G.roda([{ command: 'page.setBackground', params: { id: pg, color: { $var: 'm3/container_highest' } } }, { command: 'page.setOpening', params: { id: pg } }]);
const ruins = []; let feitas = 0; for (const n of nomes) { try { await P.tela(n, 'mac', ids, feitas); feitas++; } catch (e) { ruins.push(n + ' ' + String(e).slice(0, 200)); if (ruins.length > 5) break; } }
await moe.design_save({ path: ARQ }); return { feitas, ruins };
