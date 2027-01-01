# O visual do Moe no FigCraft

Medido em 1 de janeiro de 2027 contra o desenhador de telas da 2027.1.7.

| Arquivo | O que tem |
|---|---|
| `moe.figcraft` | as variáveis, os componentes e 22 telas no Mac (1440x900). **É daqui que se parte.** |
| `telas-celular.figcraft` | as mesmas 22 no celular (390x844), com cópias das variáveis e dos componentes |
| `telas-mais-1` a `telas-mais-5` | as outras 294 cenas do desenhador, no Mac, pelo nome da cena no código, também com cópias. Ficam fora do git (10 MB): o gerador os refaz |
| `antigo/moe-2026-12-18.figcraft` | o arquivo de antes |
| `gerar/` | o que faz esses arquivos |

São cópias porque um agente não pode publicar nem ligar biblioteca (`library.*` é recusado). Mudou uma cor em `moe.figcraft`, os outros não sabem: rode o gerador.

## Como usar

- **Abrir:** em Views, abra `design/moe.figcraft`, ou no FigCraft 0.21 ou mais novo (a 0.19 recusa o arquivo). Começa em "Telas no Mac".
- **Claro:** escolha a tela (ou a página) e, na coleção `Cores`, o modo "Claro". Não há cópia das telas no claro.
- **Tela nova:** duplique a mais parecida e troque as peças. Cada camada tem o nome da chave no código (`composer`, `card-at-14`).
- **Variáveis:** `Cores` (Escuro e Claro), `Espaços`, `Cantos`, `Letra` e `Medidas`, com os nomes de `crates/moe-kit/src/values.rs`. `kit/…` vem de rune-kit; `outro/…` e `outra/…` é valor que o código calcula e não nomeia.
- **Estados:** sob o ponteiro, apertado, desligado e com foco foram montados com as variáveis `hover`, `pressed`, `acc` e a opacidade 0,5. Não foram comparados com o Moe: uma imagem parada não os mostra.

## Quanto difere do Moe

"Pontos" é a parte da imagem, a 2x, em que alguma cor muda mais de 24 em 255 (escuro / claro). "95%" e "pior" são os pixels entre onde cada texto está e onde o Moe o põe, no escuro.

| Tela | Mac: pontos % | 95% | pior | Celular: pontos % | 95% | pior | O que mais difere |
|---|---|---|---|---|---|---|---|
| Início (`ready`) | 1,71 / 1,62 | 1 | 2,9 | 2,1 / 2,03 | 0,4 | 0,9 |  |
| Conversa (`conversation`) | 3,25 / 3,17 | 1,1 | 2,9 | 6,86 / 6,58 | 0,9 | 0,9 | letra do código, negrito |
| Conversa com o plano ao lado (`plan-review`) | 3,52 / 3,38 | 2,9 | 3 | 3,04 / 2,82 | 0,6 | 0,6 | negrito; o plano desce até 3 px |
| Issues (`board`) | 2,18 / 2,11 | 1,3 | 2,9 | 2,63 / 2,55 | 3,4 | 3,4 | letra dos códigos EXA |
| Uma issue em rascunho (`card-draft`) | 2,71 / 2,61 | 1,1 | 2,9 | 7,12 / 6,97 | 2,6 | 2,6 | negrito; no celular, 2,6 px para baixo |
| Colunas (`columns`) | 3,56 / 3,52 | 4,8 | 11,5 | 6,11 / 6,04 | 5,8 | 11,5 | letra e cores do código |
| Uma issue (`board-card`) | 1,86 / 1,79 | 1,1 | 2,9 | 4,5 / 4,42 | 1,4 | 1,4 |  |
| Alterações (`changes-open`) | 2,06 / 1,99 | 1,8 | 2,9 | 4,35 / 4,21 | 1,2 | 2 | letra do código |
| Terminal (`terminal`) | 0,95 / 0,9 | 1,1 | 2,9 | 0,3 / 0,31 | 0 | 0 | cor do nome e cursor |
| Código (`source`) | 1,39 / 1,34 | 1,7 | 2,9 | 1,4 / 1,36 | 0,8 | 0,8 | cores do código |
| Views (`views`) | 1,34 / 1,13 | 1 | 2,9 | 1,59 / 0,96 | 0 | 0 | as miniaturas não estão |
| Ajustes (`settings-general`) | 1,44 / 1,36 | 2,5 | 3,3 | 1,22 / 1,16 | 0,2 | 0,2 |  |
| Caixa de entrada (`inbox`) | 1,07 / 1,01 | 0,9 | 2,9 | 1,71 / 1,66 | 0,9 | 0,9 |  |
| Boas-vindas (`welcome`) | 1,63 / 1,58 | 0,9 | 2,9 | 4,5 / 4,36 | 0,7 | 0,7 |  |
| Hub (`hub`) | 0,88 / 0,86 | 0,5 | 0,6 | 3,11 / 3,02 | 0,7 | 0,7 |  |
| Máquinas (`machines-free`) | 2,42 / 2,33 | 0,8 | 0,8 | 1,22 / 1,16 | 0,2 | 0,2 |  |
| Equipe (`sheet-team`) | 1,2 / 1,13 | 1,7 | 1,7 | 0,82 / 0,77 | 0,2 | 0,2 |  |
| Ajustes, motores (`settings-engines`) | 1,57 / 1,48 | 0,9 | 1,4 | 1,22 / 1,16 | 0,2 | 0,2 |  |
| Conversa no estilo Moe (`moe-style`) | 2,86 / 2,8 | 5,5 | 11,5 | 6,11 / 6,04 | 5,8 | 11,5 | letra e cores do código |
| Issues com rascunhos (`board-drafts`) | 2,3 / 2,24 | 1,3 | 2,9 | 2,71 / 2,66 | 0,4 | 0,4 | letra dos códigos EXA |
| Projeto (`project`) | 3,51 / 3,38 | 0,9 | 2,9 | 2,6 / 2,37 | 0,2 | 0,5 | letra do código, negrito |
| Pedido de permissão (`permission`) | 1,46 / 1,44 | 1,1 | 2,9 | 1,68 / 1,58 | 0,9 | 0,9 |  |

No celular, Ajustes, Máquinas e "Ajustes, motores" são a mesma imagem (o menu), e Colunas é igual a "Conversa no estilo Moe": é o que essas cenas mostram ali.

O que difere em todas:
- **Letra de código.** O FigCraft dentro do Moe não tem nenhuma de largura fixa. Está marcada como SF Mono e aparece em Inter. Trocar `família/mono` arruma tudo de uma vez.
- **Negrito no meio da frase, cores do código e código com fundo:** a árvore do desenhador não conta.
- **Altura do texto:** o FigCraft arredonda para cima (25,2 vira 26), e uma pilha de textos desce até 3 px.
- **Imagens, gráficos, páginas vivas e miniaturas** não vêm: o lugar delas fica vazio.
- **O pontinho de "trabalhando"** está cheio; no Moe ele pulsa.

As outras 294 cenas, só no escuro e só por pontos: mediana 1,91%, 263 em até 4%, 25 acima de 5%. As piores são as que mostram uma imagem ou uma página viva (`view-live` 57%, `design-wide` 49%).

## Provas

- Trocar `acc` por azul mudou 21 das 22 telas do Mac e 13 das 22 do celular. As outras não têm essa cor no Moe.
- Sem valor solto nas telas: 4.543 cores e os espaços, cantos e letras de 7.467 camadas vêm de variável ou estilo. Fora disso, só o texto transparente embaixo de um código numa frase.
- `m3/primary_container` e os outros papéis não mudam junto com `acc`: no código também são valores à parte.
- Abrir levou de 1,7 a 4,5 s (`moe` e `telas-celular`) e de 1,2 a 2,8 s (`telas-mais`), pela ferramenta dos agentes. Com a máquina muito carregada por outro trabalho levou de 21 a 54 s, e um arquivo pequeno também ficou mais lento. Não foi medido na janela da pessoa.

## Gerar de novo

**Apaga o que foi desenhado à mão nesses arquivos.** Desenhe o que é novo em outro arquivo.

1. Árvores e imagens, com o `moe-ui-fixture` em `$DES`:

```sh
T=/tmp/moe-desenho/trees; mkdir -p $T
for c in ready conversation moe-style plan-review columns board board-drafts card-draft board-card changes-open terminal source views settings-general settings-engines inbox welcome hub machines-free sheet-team project permission session-menu notices; do
  for a in mac:1440x900 celular:390x844; do for t in dark light; do
    $DES --scene $c --theme $t --at 3 --size ${a#*:} --tree $T/$c-${a%:*}-$t.json --snap $T/$c-${a%:*}-$t.png
  done; done
done
node design/gerar/imagem.mjs icones $T $T $T/../icones.json
```

2. Num script do Moe, num arquivo novo. Um script tem 10 minutos: salve e siga em outro.

```js
const AF = Object.getPrototypeOf(async () => {}).constructor, ARQ = 'design/novo.figcraft';
await moe.design_run({ path: ARQ, create: true });
const P = await new AF('file', 'moe', 'ARQ', await file('design/gerar/passos.js').text())(file, moe, ARQ);
await P.base();                       // variáveis, estilos e ícones
const ids = await P.pecas();          // componentes; guarde os ids, os próximos scripts precisam
await P.conjuntos(ids); await P.variaveis();
for (const k of P.q.ordem) P.q.P[k].id = ids[k];
let i = 0; for (const n of Object.keys(P.PRINCIPAIS)) { const t = await P.tela(n, 'mac', ids, i++); print(n, JSON.stringify(await P.mede(t.id, n, 'mac', 'dark')), JSON.stringify(await P.posicoes(t.id, n, 'mac'))); }
await moe.design_save({ path: ARQ });
```

As outras cenas: `gerar/outras.js`, com cerca de 54 por arquivo, que levam uns 4 minutos. `P.base()` vai sempre antes das telas: com 50 telas no arquivo ela passa dos 60 s que a ferramenta espera.

Para trocar um arquivo inteiro, desenhe num nome novo e mova por cima. Apagar e criar com o mesmo nome traz de volta a cópia que o servidor guardou.
