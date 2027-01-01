# Ver o que está acontecendo no projeto

Aprovado em 2027-01-01.

**O que mudou:** o desenho agora está no FigCraft, no lugar do que eu tinha feito à parte. O resto do plano é o mesmo.

## O que eu entendi
Você quer bater o olho e saber o que cada agente está fazendo, sem abrir conversa por conversa, e se alguém precisa de você.

## O que muda para você
- **Uma linha sempre à vista**, em cima da conversa e embaixo do nome do projeto: "2 trabalhando · 1 espera por você". Hoje a lista só diz "trabalhando".
- **Um toque abre a Visão geral ao lado da conversa.** Ela mostra, nesta ordem: o que precisa de você, o que cada agente faz agora, o plano em andamento e o que foi entregue hoje.
- **Cada agente diz em uma frase o que está fazendo:** "Estou testando a tela em colunas", e há quanto tempo.
- No ultrawide ela já começa aberta. No celular é uma página. Se você fechar, continua fechada.

O desenho está no FigCraft, ligado à MOE-1584: no Mac e no celular, no claro e no escuro. A letra ainda não é a do Moe, porque o FigCraft não a tem.

## Passos
- [ ] **1. Cada agente diz o que está fazendo** (MOE-1583). Eu faço, e começo assim que você aprovar. Pronto quando um agente do Claude, um do Codex e um do Antigravity escreverem a frase deles.
- [ ] **2. A linha e a Visão geral ao lado** (MOE-1584). Um agente forte faz, quando o Wren entregar as colunas. Pronto quando der para dizer, sem abrir nada, quem trabalha em quê e quem espera por você.

## Impacto
- **Quem sente:** você, no Mac, na web e no celular. Nenhum outro app muda.
- **Dá para voltar atrás?** Sim. Nada do que está salvo muda. Só se guarda a mais a frase de cada conversa e se a Visão geral está aberta.
- **O que pode dar errado, e o que eu faço:**
  - As duas tarefas mexem nas telas que o Wren está mudando. Por isso a segunda espera por ele, e a primeira não toca em tela.
  - A frase pode ficar velha, se o agente esquecer de trocar. Ela mostra desde quando vale, e depois de 10 minutos diz "sem novidade há 11 min".
  - É muita tela para revisar: claro, escuro, ultrawide e celular. Eu confiro os desenhos antes de publicar.

## Fica de fora
- Aviso no celular quando um plano espera por você. Vem depois.
- Juntar todos os projetos numa Visão geral só. Isso a Início já faz, do jeito dela.

## Você decide
- **Começar aberta no ultrawide?** Eu recomendo que sim: lá sobra espaço, e é onde você mais olha várias coisas ao mesmo tempo.

## Para os agentes
- Passo 1: uma ferramenta pequena no `moe-mcp`, guardada na sessão do `moe-host`; campo novo e opcional em `SessionPlace`, ao lado de `doing`; instruções de todos os papéis. Conferir com os testes de exemplo do protocolo e uma tela antiga sem o campo.
- Passo 2: o que já chega às listas basta (`place`, cartões, `Plan.cards`). Estados e ordem em [a pessoa no controle](../specs/2027-01-01-the-person-in-control.md), "The project at a glance".
