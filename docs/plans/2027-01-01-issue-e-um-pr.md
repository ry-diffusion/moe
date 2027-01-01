# A issue é um PR interno

Aprovado em 2027-01-01.

## O que eu entendi
A issue vira o lugar do trabalho inteiro: o que foi pedido, o código, os comentários e a revisão. Quem faz fica nela até o fim, os revisores comentam e podem recusar, e você acompanha numa coluna ao lado.

## Faz sentido?
Sim, e metade já existe, escondida. Hoje um revisor lê o código e devolve com uma nota, e quem fez arruma na mesma conversa. Foi assim que a revisão pegou hoje o X das colunas do Wren. Só que a nota some na rodada seguinte, e você nunca vê a conversa.

## O que muda para você
- **A issue abre numa coluna**, com Conversa, Código e Revisão. Uma linha no topo diz em que pé está: "Wren está arrumando 2 de 5 comentários".
- **Os comentários ficam na linha do código**, e quem fez responde em cada um: arrumei, ou discordo e por quê.
- **O conselho revisa quando você quer.** O Orquestrador pergunta a você, na issue, se ela precisa do conselho, e diz qual membro ele chamaria e por quê. Com o seu sim, `@Conselho/Engenharia`, `@Conselho/Risco` ou `@Conselho/UX` olham cada um pelo seu lado, sem ver a opinião dos outros antes.
- **Revisão adversarial:** um revisor tenta quebrar a mudança e tem que provar a falha. Sem prova, é só um comentário.
- **Os testes aparecem na issue**, um por linha, como no GitHub: passou, falhou ou rodando, quanto demorou, e o que falhou a um toque.
- **Uma caixa no fim diz se dá para integrar:** testes, revisões e conflitos, cada um com o seu estado, e o botão **Integrar**. Se algo impede, ela diz o que é e o que fazer.
- **Recusar** devolve a issue a rascunho, com o motivo, e você decide.

## Passos
- [ ] **1. A revisão vira conversa, na base** (MOE-1591). Um agente Forte faz, porque mexe no que decide se um código entra. Depois dos comentários (MOE-1590).
- [ ] **2. A issue numa coluna, com o código** (MOE-1592). Um agente Normal faz, por último.

## Impacto
- **Quem sente:** você e todos os agentes que fazem issues. Uma issue pode demorar mais para entrar.
- **Dá para voltar atrás?** Sim. A revisão de hoje continua valendo enquanto a nova não passar em tudo.
- **O que pode dar errado, e o que eu faço:**
  - Gastar demais com revisores. Cada um é um agente trabalhando: por isso a adversarial não é em todas.
  - Revisor e autor ficarem discutindo sem fim. Depois de 3 rodadas, vem para você com os dois lados em uma frase cada.
  - Alguém aprovar algo no seu lugar. Revisor aprova código. Impacto, só você.

## Fica de fora
- Mandar isso para o GitHub como PR de verdade. Quem publica as issues lá continua igual.

## Você já decidiu
- A revisão adversarial é só nas issues de impacto alto, ou quando alguém pedir.
- Os revisores dão o sim final para o código entrar. O Orquestrador pergunta se precisa do conselho.

## Para os agentes
- `moe-host/src/orchestra/{spawn,prompts,cards,gates}.rs` (`spawn_reviewer`, `reviewer_prompt`), `moe-db` (rodadas e comentários), `moe_core::council`; tela em `view/card.rs`, `view/panel/changes.rs` e `view/columns.rs` (do MOE-1572).
