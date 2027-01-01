// Node puro, sem dependência. Dois usos:
//   node imagem.mjs icones <pasta das árvores> <pasta dos PNG> <saída.json>   diz qual ícone há em cada lugar
//   node imagem.mjs compara <a.png> <b.png> [x y l a]                          diz em que as duas diferem, em números
import fs from 'node:fs'; import zlib from 'node:zlib'; import path from 'node:path'; import { execFileSync } from 'node:child_process';

export function png(onde) {
  const b = Buffer.isBuffer(onde) ? onde : fs.readFileSync(onde); let i = 8, w, h, tipo; const partes = [];
  while (i < b.length) { const n = b.readUInt32BE(i), t = b.toString('latin1', i + 4, i + 8), d = b.subarray(i + 8, i + 8 + n); i += 12 + n;
    if (t === 'IHDR') { w = d.readUInt32BE(0); h = d.readUInt32BE(4); tipo = d[9]; if (d[8] !== 8 || d[12]) throw Error('só PNG de 8 bits sem entrelaçar'); } else if (t === 'IDAT') partes.push(d); }
  const c = { 0: 1, 2: 3, 4: 2, 6: 4 }[tipo]; if (!c) throw Error('tipo de cor ' + tipo);
  const r = zlib.inflateSync(Buffer.concat(partes)), L = w * c, s = Buffer.alloc(L * h);
  for (let y = 0; y < h; y++) { const f = r[y * (L + 1)], o = y * (L + 1) + 1;
    for (let x = 0; x < L; x++) { const a = x >= c ? s[y * L + x - c] : 0, u = y ? s[(y - 1) * L + x] : 0, q = x >= c && y ? s[(y - 1) * L + x - c] : 0; let p = 0;
      if (f === 1) p = a; else if (f === 2) p = u; else if (f === 3) p = (a + u) >> 1; else if (f === 4) { const e = a + u - q, da = Math.abs(e - a), du = Math.abs(e - u), dq = Math.abs(e - q); p = da <= du && da <= dq ? a : du <= dq ? u : q; }
      s[y * L + x] = (r[o + x] + p) & 255; } }
  const px = (x, y) => { const k = (y * w + x) * c; return c >= 3 ? [s[k], s[k + 1], s[k + 2], c === 4 ? s[k + 3] : 255] : [s[k], s[k], s[k], c === 2 ? s[k + 1] : 255]; };
  return { w, h, px };
}
const cor = (h) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));

function icones(arvores, fotos, saida) {
  const raiz = new URL('../../assets/', import.meta.url).pathname, lado = 96, moldes = [];
  for (const pasta of ['icons/phosphor', 'agents']) for (const f of fs.readdirSync(raiz + pasta)) if (f.endsWith('.svg')) {
    const svg = fs.readFileSync(raiz + pasta + '/' + f, 'utf8').replaceAll('currentColor', '#000');
    const im = png(execFileSync('rsvg-convert', ['-w', lado, '-h', lado, '-a', '-f', 'png'], { input: svg, maxBuffer: 1 << 24 }));
    const a = new Float32Array(lado * lado); for (let y = 0; y < Math.min(lado, im.h); y++) for (let x = 0; x < Math.min(lado, im.w); x++) a[y * lado + x] = im.px(x, y)[3] / 255;
    moldes.push({ nome: (pasta === 'agents' ? 'agente-' : '') + f.slice(0, -4), a }); }
  const N = 16, media = (ler, n) => { const r = new Float32Array(N * N); for (let y = 0; y < N; y++) for (let x = 0; x < N; x++) { let s = 0, k = 0; for (let j = 0; j < n; j++) for (let i = 0; i < n; i++) { s += ler((x + (i + 0.5) / n) / N, (y + (j + 0.5) / n) / N); k++; } r[y * N + x] = s / k; } return r; };
  for (const m of moldes) m.r = media((u, v) => m.a[Math.floor(v * lado) * lado + Math.floor(u * lado)], 6);
  const res = {};
  for (const f of fs.readdirSync(arvores).filter((f) => f.endsWith('-dark.json'))) {
    const foto = path.join(fotos, f.replace('.json', '.png')); if (!fs.existsSync(foto)) continue;
    const t = JSON.parse(fs.readFileSync(path.join(arvores, f))), im = png(foto), e = im.w / t.viewport[0], cena = f.replace('-dark.json', ''); res[cena] = {};
    for (const n of t.elements) { if (n.role !== 'icon') continue; const [x, y, w, h] = n.rect; if (x < 0 || y < 0 || (x + w) * e > im.w || (y + h) * e > im.h) continue;
      const fundo = im.px(Math.floor(x * e), Math.floor(y * e)), tinta = cor(n.color), den = tinta.reduce((s, c, i) => s + (c - fundo[i]) ** 2, 0) || 1;
      const cob = media((u, v) => { const X = (x + u * w) * e - 0.5, Y = (y + v * h) * e - 0.5, i = Math.max(0, Math.floor(X)), j = Math.max(0, Math.floor(Y)), fx = X - i, fy = Y - j; let s = 0;
        for (const [a, b, q] of [[i, j, (1 - fx) * (1 - fy)], [i + 1, j, fx * (1 - fy)], [i, j + 1, (1 - fx) * fy], [i + 1, j + 1, fx * fy]]) { const p = im.px(Math.min(im.w - 1, a), Math.min(im.h - 1, b)); s += q * Math.min(1, Math.sqrt(p.slice(0, 3).reduce((z, c, k) => z + (c - fundo[k]) ** 2, 0) / den)); } return s; }, 3);
      const pico = Math.max(...cob) || 1; let melhor = { erro: 9 }; for (const m of moldes) { let s = 0; for (let i = 0; i < N * N; i++) s += (cob[i] / pico - m.r[i] / 1) ** 2; s /= N * N; if (s < melhor.erro) melhor = { nome: m.nome, erro: s }; }
      res[cena][n.path] = pico < 0.15 ? null : melhor.erro < 0.05 ? melhor.nome : '?' + melhor.nome + ' ' + melhor.erro.toFixed(3); } }
  fs.writeFileSync(saida, JSON.stringify(res)); const c = {}; for (const s of Object.values(res)) for (const v of Object.values(s)) c[v] = (c[v] || 0) + 1; console.log(JSON.stringify(c));
}

// Parte dos pontos que muda de cor, a maior diferença, e o quanto é preciso mover a segunda para as duas casarem melhor.
function compara(a, b, caixa) {
  const A = png(a), B = png(b), [x0, y0, w, h] = caixa ?? [0, 0, Math.min(A.w, B.w), Math.min(A.h, B.h)];
  const conta = (dx, dy, passo) => { let fora = 0, soma = 0, n = 0; for (let y = Math.max(y0, -dy); y < y0 + h; y += passo) for (let x = Math.max(x0, -dx); x < x0 + w; x += passo) { if (x + dx >= B.w || y + dy >= B.h) continue; const p = A.px(x, y), q = B.px(x + dx, y + dy), d = Math.max(Math.abs(p[0] - q[0]), Math.abs(p[1] - q[1]), Math.abs(p[2] - q[2])); n++; soma += d; if (d > 24) fora++; } return { fora: fora / n, soma: soma / n }; };
  const c = conta(0, 0, 1); let melhor = { soma: 1e9 }; for (let dy = -4; dy <= 4; dy++) for (let dx = -4; dx <= 4; dx++) { const r = conta(dx, dy, 3); if (r.soma < melhor.soma) melhor = { ...r, dx, dy }; }
  console.log(JSON.stringify({ a: [A.w, A.h], b: [B.w, B.h], pontosDiferentes: +(c.fora * 100).toFixed(2), media: +c.soma.toFixed(2), mover: [melhor.dx, melhor.dy] }));
}
const [, , uso, ...resto] = process.argv;
if (uso === 'icones') icones(...resto); else if (uso === 'compara') compara(resto[0], resto[1], resto.length > 2 ? resto.slice(2).map(Number) : null);
