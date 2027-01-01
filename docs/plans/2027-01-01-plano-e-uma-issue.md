# O plano vira a própria issue, em rascunho

## O que eu entendi
Hoje o plano é uma coisa e a issue é outra, e as duas falam do mesmo trabalho. Você quer uma só: o plano **é** a issue em **rascunho**, ela abre ao lado, e aprovar é o que a põe para rodar.

## Faz sentido?
Sim. A issue já tem texto, impacto, partes e histórico. Com duas coisas, uma fica velha: hoje mesmo eu mudei um plano e tive que repetir a mudança na issue.

## O que muda para você
- **Ao lado da conversa abre a issue**, com as opções, **Pode começar**, **Mudar algo** e **Agora não**.
- **Em Issues aparece "Rascunho"**, no começo, com o que espera por você primeiro.
- **A aba Planos some.**
- **Nada em rascunho começa sozinho**, nem com o piloto automático ligado.
- **Um trabalho grande** é uma issue com partes dentro. Você aprova a de cima, e vê cada parte andando nela.

## Passos
- [ ] **1. O rascunho e a aprovação, na base** (MOE-1588). Um agente Forte faz, porque mexe no que está salvo. Pronto quando nenhum caminho consegue começar um rascunho sem você.
- [ ] **2. As telas** (MOE-1589). Um agente Normal faz, depois das colunas do Wren. Pronto quando o plano de hoje e a issue em rascunho fizerem as mesmas coisas.

## Impacto
- **Quem sente:** você e os Orquestradores de todos os projetos, que passam a escrever o plano na issue.
- **Dá para voltar atrás?** Sim. O rascunho é uma marca a mais na issue. Um celular com a versão antiga vê a issue como as outras.
- **O que pode dar errado, e o que eu faço:**
  - Um rascunho começar por um caminho esquecido. Todos os caminhos são testados, um por um.
  - Perder o que você já respondeu. As respostas de hoje continuam aparecendo nas conversas.
  - O plano deixar de ficar no repositório. Fica no Moe, e quem publica as issues no GitHub continua publicando.

## Fica de fora
- Definições (ADR), Diário e Diagramas: contam o que foi decidido e o que aconteceu, e não o que vai ser feito.

## Você decide
- **E as Especificações?** Elas dizem o que vai existir, e isso passa a estar no texto da issue em rascunho.
  - (x) Saem da lista junto com os Planos
  - ( ) Continuam como estão
- **E os planos que já existem?** São 11 arquivos.
  - (x) Ficam no repositório, e os que ainda têm passo por fazer viram issues
  - ( ) Ficam só no repositório

## Para os agentes
- `moe-db` (campo aditivo e migração), `moe-host/src/{plan,mcp_board}.rs`, `orchestra/{spawn,queue,autopilot,cards,prompts}.rs`, `moe_core::docs::RULES`; depois `moe-ui/src/{artifacts,files,tree}.rs`, `view/{card,board}.rs`, `view/talk/artifact.rs`.
