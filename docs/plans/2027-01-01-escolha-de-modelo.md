# Um jeito só de escolher quem trabalha

Aprovado em 2027-01-01, com uma mudança sua: nos Executores, o perfil vem do esforço de cada tarefa. Ninguém fica fixo em Forte.

## O que eu entendi
Você quer escolher o **motor** (Claude Code, Codex, Antigravity) e depois o **perfil** (Leve, Normal, Forte, Extremo), do mesmo jeito em todo lugar, em vez de uma lista de modelos.

## O que achei de errado hoje
- **A sua escolha às vezes não vale.** Você põe "Executores: Opus", mas o Orquestrador chama cada agente pelo perfil, e o perfil vence. A tela não avisa.
- **A mesma coisa tem quatro nomes:** "Padrão", "Escolha do orquestrador", "Igual ao orquestrador" e "O de quem chama".
- **Trocar de motor é trocar em vários lugares.**

## O que muda para você
- **Em Quem trabalha**, cada papel tem duas linhas: Motor e Perfil. Embaixo aparece o que isso é agora: "Hoje: Opus".
- **Em Configurações**, uma tabela diz qual modelo é o Leve, o Normal, o Forte e o Extremo de cada motor. Mudou ali, muda em todo lugar.
- **O motor Automático** usa o que você puser primeiro para cada perfil, e a reserva quando o plano passar de 80%.
- **Nos Executores você escolhe só o motor.** O perfil vem do esforço da tarefa: cada issue mostra o seu (Leve, Normal, Forte ou Extremo), o Orquestrador põe quando a cria, e você pode trocar ali.

O desenho está no FigCraft, ligado à MOE-1587.

## Passos
- [x] **1. A regra, as duas telas e a tabela** (MOE-1587). Um agente Normal faz, quando o Wren entregar as colunas: o que fazer está bem definido. Pronto quando trocar um modelo na tabela mudar o que todos usam, e a linha "Hoje" disser exatamente o que vai rodar.

## Impacto
- **Quem sente:** você, em Configurações e na Equipe de cada projeto. Os próximos agentes podem rodar em outro modelo, porque a sua escolha passa a valer de verdade.
- **Dá para voltar atrás?** Sim. O que está salvo não é apagado. "Opus" aparece como "Forte", e um modelo que não é de nenhum perfil aparece com o nome dele até você trocar.
- **O que pode dar errado, e o que eu faço:**
  - Gastar mais do que a tarefa pede. Por isso o esforço fica escrito na issue, e todo Orquestrador é ensinado a usar o menor perfil que dá conta: ler e pesquisar é sempre Leve.
  - No Codex e no Antigravity, os quatro perfis começam iguais, se o Moe não souber qual modelo é mais forte. A tela avisa, e eu te mostro o que sugiro para cada um antes de pôr.

## Fica de fora
- A escolha de modelo dentro de uma conversa sua. Continua com o nome do modelo.
- O Antigravity no conselho, que hoje só usa Claude e Codex.

## Você decide
- Nos Executores, quem decide é o esforço da tarefa (você, em 2027-01-01). O Orquestrador e os Revisores têm um perfil escolhido por você, e os Revisores continuam em Normal até você mudar.

## Para os agentes
- `moe-host/src/orchestra/{picks,model_pick,spawn,mod}.rs` (`role_pick`, `choose_worker_model`, `Host::grade`), `helper.rs` (`strength`); `moe-ui/src/view/sheets.rs` (`member`) e `view/settings/engines.rs` (`roles`, `grades`) passam a usar a mesma peça. ADR que emenda a 0226. Conferir: a tabela da regra, linha por linha, e `settings_1224`, `spawn_745`, `board_1125`.
