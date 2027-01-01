# FigCraft dentro do Moe, com o visual de hoje

Aprovado em 2027-01-01.

## O que eu entendi
Você quer que os agentes desenhem no FigCraft que roda na web, dentro do Moe, sem programa à parte. E quer o visual atual do Moe lá, para desenhar as próximas telas a partir dele.

## O que muda para você
- **Você vê o agente desenhando.** Hoje ele desenha por fora e você só vê depois de salvo. Com o desenho aberto numa View, cada mudança aparece na hora, no Mac e no celular, e você pode mexer junto.
- **Qualquer agente desenha**, do Claude, do Codex ou do Antigravity, sem instalar nem configurar nada.
- **O arquivo de design volta a servir.** O de hoje é de 18 de dezembro, antes do visual atual. O novo tem as cores, os componentes e as telas principais, no claro e no escuro.

## Passos
- [x] **1. O agente desenha dentro do Moe** (MOE-1585). Um agente forte faz, e começa assim que você aprovar. Pronto quando um agente desenhar e a mudança aparecer no seu Mac e no seu celular sem reabrir.
- [ ] **2. O visual de hoje no FigCraft** (MOE-1586). Um agente forte de design faz, quando o Wren entregar as colunas, que mudam algumas medidas. Pronto quando cada tela principal for comparada com a do Moe, e mudar uma cor num lugar mudar todas.

## Impacto
- **Quem sente:** você e os agentes que desenham. Nenhum outro app muda.
- **Dá para voltar atrás?** Sim. O jeito de hoje continua funcionando até o novo passar no Mac e no celular, e o arquivo antigo fica guardado em `design/antigo`.
- **O que pode dar errado, e o que eu faço:**
  - Vocês dois mexerem na mesma coisa. Testo os dois ao mesmo tempo, e o desfazer do agente não desfaz o seu.
  - Um agente alcançar o que não é dele. A página fica isolada do resto do Moe, e cada agente só abre desenhos do próprio projeto. Essa é a parte que eu mais vou revisar.
  - A letra do Moe não existir no FigCraft da web. É a primeira coisa a conferir. Se faltar algo lá, eu digo o que é antes de seguir.

## Fica de fora
- Mudar o visual do Moe. Isto só copia o que existe.
- As cerca de 300 telas de teste, se não der para gerar sozinho. Aí ficam as principais.

## Você decide
- **Posso instalar a letra do Moe no seu Mac?** Ela é livre e gratuita. Com ela, os desenhos já saem certos no FigCraft do Mac enquanto o passo 1 não fica pronto. Eu recomendo que sim. Dá para remover depois.

## Para os agentes
- Passo 1: decisão em ADR antes do código. `moe-daemon/src/design/mod.rs` (a página, `?control`, `window.figcraft`), o motor de Views e uma ferramenta no `moe-mcp`; ADR 0196 e 0204. `figcraft-cli` fica como reserva. Conferir: isolamento da página, duas pessoas ao mesmo tempo, desfazer separado, contrato de arquivos, letra.
- Passo 2: `moe-kit/src/values.rs` para as variáveis, `moe-ui-fixture --snap` para comparar; números das diferenças no log do card.
