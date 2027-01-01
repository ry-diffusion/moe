// Variáveis, estilos e ícones: cria o que falta e acerta o que mudou no código. Recebe G (rodar.js), file e ICONES (os nomes usados).
const { V, roda, lote } = G;
let [pags] = await roda([{ command: 'page.list' }]);
if (!pags.some((p) => p.name === 'Variáveis')) await roda([{ command: 'page.rename', params: { id: pags[0].id, name: 'Variáveis' } }]);
for (const name of ['Componentes', 'Telas no Mac', 'Telas no celular']) if (!pags.some((p) => p.name === name)) await roda([{ command: 'page.add', params: { name } }]);
[pags] = await roda([{ command: 'page.list' }]);
const [v] = await roda([{ command: 'variable.list' }]), falta = (n) => !v.collections.some((c) => c.name === n);
await lote([...(falta('Cores') ? [{ command: 'variable.createCollection', params: { name: 'Cores', modes: ['Escuro', 'Claro'] } }] : []), ...Object.keys(V.numeros).filter(falta).map((name) => ({ command: 'variable.createCollection', params: { name, modes: ['Valor'] } }))]);
for (const e of Object.values(G.estilos)) { V.nomeDoNumero('Letra', e.tam); V.nomeDoNumero('Letra', e.linha); }
const sobra = (v.variables ?? []).filter((x) => { const c = v.collections.find((k) => k.id === x.collection)?.name; return !(x.name in (c === 'Cores' ? V.cores : V.numeros[c] ?? {})) && !x.name.startsWith('família'); }); if (sobra.length) await lote(sobra.map((x) => ({ command: 'variable.delete', params: { variable: x.id } })));
const tem = new Set((v.variables ?? []).filter((x) => !sobra.includes(x)).map((x) => x.name)), val = (x) => typeof x === 'string' ? x : { alpha: { variable: x.de, opacity: x.op } };
const fundo = (k) => typeof V.cores[k][0] === 'string' ? 0 : 1 + fundo(V.cores[k][0].de), nomes = Object.keys(V.cores).sort((a, b) => fundo(a) - fundo(b));
const cmds = nomes.flatMap((name) => tem.has(name) ? ['Escuro', 'Claro'].map((mode, i) => ({ command: 'variable.set', params: { variable: name, mode, value: val(V.cores[name][i]) } })) : [{ command: 'variable.create', params: { collection: 'Cores', name, type: 'color', values: { Escuro: val(V.cores[name][0]), Claro: val(V.cores[name][1]) } } }]);
for (const [collection, o] of Object.entries(V.numeros)) for (const [name, value] of Object.entries(o)) cmds.push(tem.has(name) ? { command: 'variable.set', params: { variable: name, value } } : { command: 'variable.create', params: { collection, name, type: 'number', value, ...(/(kit|outro)/.test(name) ? { description: 'Sem nome no código: vem de rune-kit ou de uma conta.' } : {}) } });
for (const [name, value] of [['família', 'Atkinson Hyperlegible Next'], ['família/mono', 'SF Mono']]) if (!tem.has(name)) cmds.push({ command: 'variable.create', params: { collection: 'Letra', name, type: 'string', value } });
await lote(cmds);
const PESO = { 400: 'Regular', 500: 'Medium', 600: 'SemiBold', 700: 'Bold' }, [st] = await roda([{ command: 'style.list' }]), estilo = new Set(st.map((s) => s.name));
// O peso é do estilo: a letra tem só quatro.
await lote(Object.entries(G.estilos).flatMap(([nome, e]) => { const n = 'letra/' + nome, value = { font_family: e.mono ? 'SF Mono' : 'Atkinson Hyperlegible Next', font_style: PESO[e.peso] ?? 'Regular', font_size: e.tam, line_height: { unit: 'pixels', value: e.linha } };
  return [estilo.has(n) ? { command: 'style.update', params: { style: n, value } } : { command: 'style.create', params: { type: 'text', name: n, value } }, ...[['fontSize', V.nomeDoNumero('Letra', e.tam)], ['lineHeight', V.nomeDoNumero('Letra', e.linha)], ['fontFamily', e.mono ? 'família/mono' : 'família']].map(([field, variable]) => ({ command: 'style.bind', params: { style: n, field, variable } }))]; }));
const sombra = { value: [{ type: 'dropShadow', offset: [0, 4.8], radius: 24, spread: 0, color: '#0000005C' }] };
await roda([estilo.has('elevação/raised') ? { command: 'style.update', params: { style: 'elevação/raised', ...sombra } } : { command: 'style.create', params: { type: 'effect', name: 'elevação/raised', ...sombra } }, { command: 'style.bind', params: { style: 'elevação/raised', field: 'effects/0/color', variable: 'sombra' } }]);
// Os ícones: um componente para cada, com a cor numa variável; cada uso troca a cor e o tamanho.
await roda([{ command: 'page.select', params: { id: pags.find((p) => p.name === 'Componentes').id } }]);
const [cs] = await roda([{ command: 'component.list' }]), feito = new Set(cs.map((c) => c.name)); let n = cs.filter((c) => c.name.startsWith('Ícone/')).length;
for (const nome of [...ICONES].sort()) { if (feito.has('Ícone/' + nome)) continue;
  const x = (n % 16) * 56, y = Math.floor(n / 16) * 56; n++; let filhos, w = 256;
  if (nome === 'anel-de-uso') { w = 20; const arco = (v, sweep) => ({ type: 'ellipse', x: 1.2, y: 1.2, width: 17.6, height: 17.6, name: v === 'acc' ? 'usado' : 'janela', props: { fill: { $var: v }, arcStart: -90, arcSweep: sweep, arcInner: 0.73 } }); filhos = [arco('info/bg', 360), arco('acc', 90)]; }
  else if (nome === 'logo-de-exemplo') { w = 24; filhos = [{ type: 'vector', name: 'marca', x: 0, y: 0, path: 'M12 6.6L17.6 16.4H6.4Z', props: { fill: { $var: 'branco' } } }]; }
  else { const svg = await file(nome.startsWith('agente-') ? 'assets/agents/' + nome.slice(7) + '.svg' : 'assets/icons/phosphor/' + nome + '.svg').text(), vb = svg.match(/viewBox="([\d. -]+)"/)[1].split(' ').map(Number), traco = svg.match(/stroke-width="([\d.]+)"/); w = vb[2];
    filhos = [{ type: 'vector', name: 'forma', x: -vb[0], y: -vb[1], path: [...svg.matchAll(/<path[^>]*? d="([^"]+)"/g)].map((m) => m[1]).join(' '), props: traco ? { fill: null, stroke: { $var: 'agente' }, strokeWeight: +traco[1], strokeAlign: 'center', strokeCap: 'round' } : { fill: { $var: nome.startsWith('agente-') ? 'agente' : 'muted' } } }]; }
  for (const f of filhos) f.props.constraints = { horizontal: 'scale', vertical: 'scale' };
  const [feito1] = await roda([{ command: 'command.batch', params: { commands: [{ command: 'node.create', as: 'f', params: { type: 'frame', name: 'Ícone/' + nome, x, y, width: w, height: w, select: false, props: { clip: false, fill: nome === 'logo-de-exemplo' ? { $var: 'exemplo' } : null, ...(nome === 'logo-de-exemplo' ? { cornerRadius: 6.72 } : {}) }, children: filhos } }, { command: 'transform.scale', params: { ids: [{ $ref: 'f' }], factor: 24 / w } }, { command: 'component.create', params: { ids: [{ $ref: 'f' }] } }] } }]);
  if (nome === 'logo-de-exemplo') await roda([{ command: 'variable.bind', params: { ids: [(feito1.results ?? feito1)[0].id], field: 'cornerRadius', variable: V.nomeDoNumero('Cantos', 6.72) } }]);
  // Um traço não muda de grossura com a instância; em contorno, muda.
  if (filhos[0].props.strokeWeight) { const [o] = await roda([{ command: 'vector.outlineStroke', params: { ids: [(feito1.results ?? feito1)[0].children[0].id] } }]); const [g] = await roda([{ command: 'node.get', params: { id: (feito1.results ?? feito1)[0].id } }]); await roda([{ command: 'variable.bind', params: { ids: [g.children[0].id], field: 'fill', variable: 'agente' } }]); }
}
return [cmds.length, n];
