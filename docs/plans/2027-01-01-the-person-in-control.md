# Você no controle do que os agentes fazem

Aprovado em 2027-01-01 ("Quando pesa", o plano ao lado, e todo Orquestrador sabendo disso). Especificação: [a pessoa no controle](../specs/2027-01-01-the-person-in-control.md).

## O que eu entendi

Os Orquestradores fazem, mas não deixam você conduzir. Você quer ver o plano antes, com as consequências em palavras, e enxergar o projeto inteiro sem abrir conversa por conversa.

## O que muda para você

- O que pesa chega como um plano ao lado da conversa e espera a sua resposta. O pequeno começa na hora.
- Todo plano fica guardado em Planos.
- Uma linha sempre à vista diz quantos trabalham e quantos esperam por você. Um toque nela abre a Visão geral ao lado.

## Passos

- [x] **1. O plano ao lado, e só você aceita as consequências** (MOE-1575). Eu fiz. Pronto quando um agente não consegue mais aceitar no seu lugar e todo Orquestrador recebe a regra, também os que já estavam abertos.
- [ ] **2. "Estou fazendo X", a linha sempre à vista e a Visão geral ao lado.** Depois das colunas (MOE-1572), que mexem no mesmo lugar. Pronto quando der para dizer o que cada agente faz sem abrir a conversa dele.
- [ ] **3. O impacto em palavras na issue e nas listas**, sem "Alto" sozinho, e tirar ou trocar a ordem de um passo do plano.
- [ ] **4. O celular avisa quando um plano espera por você.**

## Impacto

- **Quem sente:** você, em todos os projetos. Os agentes param mais vezes para perguntar.
- **Dá para voltar atrás?** Sim. Nada do que está salvo muda de forma.
- **O que pode dar errado:** perguntar demais, e você parar de ler. Por isso só espera o que pesa. E um agente pode entender como "sim" uma frase que não era: o Moe mostra no plano as palavras que valeram.

## Fica de fora

Pedir o plano sempre, ou nunca, por projeto.

## Para os agentes

- Passo 1: `moe-host/src/plan.rs`, `orchestra/prompts.rs` (`PLAN_RULE`), `moe-ui/src/artifacts.rs`, `view/talk/artifact.rs`; ADR 0229. Conferido por `headless_writes_634`, `send.rs` e `composer.rs`.
- Passo 2: `place.doing` já existe (`mcp.rs`, `doing`). Espera o que o MOE-1572 mudar em `panel.rs`.
