# O plano vira a própria issue, em rascunho

Aprovado em 2027-01-01: os passos 1 e 2. **O passo 3 espera o seu sim:** é a sua ideia dos comentários e do conselho, que entrou depois.

## O que eu entendi
Hoje o plano é uma coisa e a issue é outra, e as duas falam do mesmo trabalho. Você quer uma só: o plano **é** a issue em **rascunho**, ela abre ao lado, e aprovar é o que a põe para rodar.

## Faz sentido?
Sim. A issue já tem texto, impacto, partes e histórico. Com duas coisas, uma fica velha: hoje mesmo eu mudei um plano e tive que repetir a mudança na issue.

## O que muda para você
- **Ao lado da conversa abre a issue**, com as opções, **Pode começar**, **Mudar algo** e **Agora não**.
- **Em Issues aparece "Rascunho"**, no começo, com o que espera por você primeiro.
- **Um agente Leve pensa no impacto e comenta na issue.** Enquanto pensa, ela diz "Pensando no impacto", e não "Falha", como você viu hoje.
- **O conselho responde na issue quando é chamado.** Você ou um agente escreve `@Conselho/UX como deixo isto bom?`, e ele comenta com a skill de UX sempre carregada. Também dá para marcar a issue com o conselho de UX, e aí ele comenta sozinho.
- **A aba Planos some.**
- **Nada em rascunho começa sozinho**, nem com o piloto automático ligado.
- **Um trabalho grande** é uma issue com partes dentro. Você aprova a de cima, e vê cada parte andando nela.

## Passos
- [ ] **1. O rascunho e a aprovação, na base** (MOE-1588). Um agente Forte faz, porque mexe no que está salvo. Pronto quando nenhum caminho consegue começar um rascunho sem você.
- [ ] **2. As telas** (MOE-1589). Um agente Normal faz, depois das colunas do Wren. Pronto quando o plano de hoje e a issue em rascunho fizerem as mesmas coisas.
- [ ] **3. Comentários e o conselho pelo nome** (MOE-1590). Um agente Normal faz, depois do passo 1. Pronto quando um agente perguntar ao `@Conselho/UX`, a resposta ficar na issue e chegar a ele.

## Impacto
- **Quem sente:** você e os Orquestradores de todos os projetos, que passam a escrever o plano na issue.
- **Dá para voltar atrás?** Sim. O rascunho é uma marca a mais na issue. Um celular com a versão antiga vê a issue como as outras.
- **O que pode dar errado, e o que eu faço:**
  - Um rascunho começar por um caminho esquecido. Todos os caminhos são testados, um por um.
  - O conselho gastar muito, ou ficar conversando sozinho. Um membro não chama outro, e depois de 3 perguntas seguidas a dúvida vem para você.
  - Tratar um comentário do conselho como aprovação. Só você aprova, e um teste prova isso.
  - Perder o que você já respondeu. As respostas de hoje continuam aparecendo nas conversas.
  - O plano e a especificação deixarem de ficar no repositório. Ficam no Moe, e quem publica as issues no GitHub continua publicando. Os arquivos só são apagados depois que cada um virou issue e foi conferido, e continuam na história do git.

## Fica de fora
- Definições (ADR), Diário e Diagramas: contam o que foi decidido e o que aconteceu, e não o que vai ser feito.

## Você já decidiu
- As Especificações saem da lista junto com os Planos, e o que elas dizem passa para a issue.
- Os planos que existem viram issues, e os arquivos são apagados. Os que já terminaram viram issues terminadas, para a história não se perder.

## Você decide
- **Quando o conselho de UX comenta?** Cada comentário é um agente trabalhando.
  - (x) Quando alguém chama, ou quando a issue está marcada com ele
  - ( ) Também em toda issue que muda uma tela, sem marcar

## Para os agentes
- `moe-db` (campo aditivo e migração), `moe-host/src/{plan,mcp_board}.rs`, `orchestra/{spawn,queue,autopilot,cards,prompts}.rs`, `moe_core::docs::RULES`; depois `moe-ui/src/{artifacts,files,tree}.rs`, `view/{card,board}.rs`, `view/talk/artifact.rs`.
