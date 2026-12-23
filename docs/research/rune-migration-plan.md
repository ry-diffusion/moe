# Plano: a interface do Moe em Rune

Card #1089, 2026-12-23. Só o plano: nenhum código foi escrito. A decisão de usar o Rune é do usuário; este texto diz como chegar lá.

Fontes lidas: o código do Rune (`anomalyco/rune`, commit `7d60e888`), o OpenCode desktop (`anomalyco/opencode`, `packages/desktop`, commit `9f6d91d`)
e o código do Moe na versão 2026.12.143.1. Nada foi compilado nem medido para este plano. Os números de rolagem vêm
de outro app do autor, já em Rune: em release, 5 mil mensagens, 95% dos quadros em até 2,1 ms de CPU (o limite para 60 fps é 16,7 ms).

## Resumo

- Um app novo, `moe-rune`, cresce ao lado do atual, que continua funcionando até o novo fazer tudo.
- O app novo só fala com o Host por mensagens (`moe-proto`). Ele não enxerga o banco, o disco nem o `Host`, então não tem como esperar por eles.
- Todo dado que vem de fora tem um estado explícito: carregando, pronto, atualizando ou falhou.
- O Host, o daemon, o banco, o protocolo, os plugins e os textos ficam. Troca-se a camada de tela: cerca de 70 mil linhas em `moe`, `moe-ui`
  e `moe-web-app`, incluindo testes.

## O que o Rune já tem

| O Moe precisa de | No Rune | Situação |
|---|---|---|
| Markdown, código colorido, diff, mermaid | `rune-kit`, `rune-highlights`, `rune-mermaid` | existe |
| Conversa longa que segue o fim | `virtual_rows` + `stick_bottom` | existe |
| Trabalho fora da tela | `rune::task`, `Latest<T>`, `rune::machine` | existe |
| Esqueleto, spinner, menus, diálogos, toast, árvore | `rune-kit` | existe (ver a galeria antes de escrever qualquer componente) |
| Animação, desfoque, transform | `rune-motion` | existe; o OpenCode evita desfoque permanente porque gasta memória no macOS |
| Acentos e IME | `text_input` | existe; testar com teclado pt-BR |
| Bandeja, notificações, várias janelas | `rune-host`, `rune-notify` | existe; testar com o app assinado |
| Imagem da tela sem captura | modo headless (PNG, árvore de elementos, entrada por script) | existe; substitui o `moe-snapshot` |
| Terminal | não faz parte do Rune | o nosso `moe-term` cuida do estado; falta desenhar. O crate `terminal` do OpenCode (Ghostty) depende do `opencode-kit`: fica de referência |
| Navegador | WebGPU, com desenho por CPU quando não há | o próprio Rune chama de experimental |
| Linux e Windows | existem | não testados por nós |

O Rune é pré-release, de um só fornecedor, e não aceita pull request: uma falha vira issue. Por isso a versão fica presa a um commit, com cópia
própria do repositório, e cada atualização é uma decisão, com os testes rodando.

## Completamente assíncrono

O Moe de hoje já evita boa parte das esperas, mas por disciplina: a tela mora no mesmo crate que chama o Host, e ainda há chamadas que esperam a
resposta (`crates/moe/src/app/read.rs`, `host_door.rs`, `connect.rs`) e leituras de disco no crate do app. No app novo isso não compila.

1. **Fronteira.** `moe-rune` depende de `moe-proto`, `moe-core` e `moe-i18n`. Um teste recusa `moe-host`, `moe-db`, `std::fs`, `std::process` e
   `block_on` nele. O binário liga a tela ao Host pelo mesmo transporte que o cliente remoto usa. Consequência boa: este computador, o devbox e o
   navegador passam a ser o mesmo caminho.
2. **Um tipo para tudo que vem de fora.**

   ```rust
   enum Load<T> {
       Idle,
       Loading { attempt: Attempt },
       Ready(T),
       Refreshing { shown: T, attempt: Attempt },
       Failed { error: LoadError, shown: Option<T> },
   }
   ```

   `Attempt` descarta a resposta de um pedido antigo. A tela é obrigada a tratar cada caso, porque o `match` é exaustivo.
3. **Fluxos com fases são máquinas de estado**, como a regra do OpenCode: um `enum`, uma função `step(estado, evento) -> efeitos`, e os efeitos
   rodam fora. Vale para conexão, envio, fila, troca de sessão, permissão, integração e atualização do app.
4. **O que a pessoa vê:**
   - a janela aparece na hora, com a estrutura e os esqueletos; nada espera o banco;
   - o que já foi visto aparece do que está em memória, e atualiza por cima sem piscar;
   - o esqueleto só aparece se a resposta passar de cerca de 120 ms (valor inicial, a ajustar no uso), para não piscar;
   - um clique muda a tela na hora; se o Host recusar, volta e diz por quê;
   - depois de 10 s sem resposta, a tela diz o que está esperando e oferece tentar de novo;
   - falha fica no lugar do conteúdo, com o motivo e o botão, nunca só num toast.
5. **Prova.** Um Host de teste que atrasa, falha ou nunca responde. Cada tela tem imagens nos quatro estados, e um teste mede que nenhum quadro
   espera por ele.

## Etapas

Cada etapa é um ou mais cards, entra no `develop` e deixa o app atual funcionando.

| # | Etapa | Pronto quando |
|---|---|---|
| 0 | **Prova curta**: janela, lista de sessões e uma conversa real pelo protocolo | medidos em release: rolagem com 5 mil itens, memória, abertura, tempo de compilação, tamanho; acentos pt-BR; app assinado abre |
| 1 | **Base**: crate, tema, ícones, textos, `Load<T>`, transporte, Host de teste, imagens headless, regra da fronteira | a janela vazia passa nos quatro estados |
| 2 | **Moldura e barra lateral**: projetos, grupos, sessões, busca, atalhos | dá para achar e abrir qualquer sessão |
| 3 | **Conversa**: texto chegando ao vivo, ferramentas, diffs, imagens, tarefas, subagentes | uma sessão em andamento é igual à do app atual |
| 4 | **Compositor**: texto, anexos, `/`, menções, modelo, máquina, permissões, perguntas | dá para trabalhar um dia inteiro só no app novo |
| 5 | **Quadro**: colunas, card, consequências, fila, conselho, devboxes | o orquestrador inteiro cabe no app novo |
| 6 | **Painéis**: terminal, mudanças, inspetor, gerenciador de tarefas, plugins, Design | nenhum painel do app atual falta |
| 7 | **Ajustes e grupo**: todas as páginas, conexões, máquinas, chat em grupo, criar app | idem |
| 8 | **Sistema**: bandeja, notificações, várias janelas, reinício, Linux e Windows | o app novo é o padrão; o antigo abre por uma opção |
| 9 | **Navegador** | o cliente web é o mesmo código |
| 10 | **Tirar o GPUI** | `moe-ui`, `moe-snapshot` e as dependências do GPUI saem |

A partir da etapa 4 o app novo já serve para uso diário, com o antigo ao lado para o que faltar. As etapas 5, 6 e 7 podem andar em paralelo,
porque cada área fica na sua pasta e não conhece as outras (o OpenCode separa em crates `features/*`, e um script recusa dependência entre elas).

## O que se aproveita

- **Do Moe, sem mudar:** `moe-host`, `moe-db`, `moe-daemon`, `moe-acp`, `moe-mcp`, `moe-plugins`, os arquivos de texto e os ícones. O `moe-proto` ganha o que faltar para a tela
  local deixar de ler o Host direto.
- **Do Moe, levando as regras:** o que em `moe-ui` é cálculo e não desenho vai para `moe-core` com os seus testes, antes de cada etapa.
- **Dos testes:** os de regra continuam. Os que dependem do GPUI (438 usos de `gpui::test`) são reescritos por etapa sobre o modo headless.
- **Do OpenCode (MIT):** o desenho das pastas, as máquinas de estado, a disciplina de memória e a forma da conversa. O crate `session-view` tem
  111 mil linhas e usa o modelo de dados do OpenCode: serve para ler, não para depender. O OpenCode não tem teste automático; nisso não o seguimos.

## Riscos

| Risco | O que fazer |
|---|---|
| Dois apps para manter por muito tempo | tela nova só no app novo a partir da etapa 2; no antigo, só correção |
| O Rune muda todo dia | commit fixo, cópia própria, atualização deliberada |
| Falta algo no Rune e não aceitam código nosso | abrir issue; na pior hipótese, manter um fork pequeno |
| Navegador experimental | fica para a etapa 9; o cliente web atual segue no ar até lá |
| Muita compilação no Mac | compilar no devbox (cards #1085 e #1086) |
| A tela local passa pelo protocolo e fica mais lenta | medir na etapa 0; o transporte interno passa o dado sem serializar |

## Decisões do usuário

Tomadas em 2026-12-23:

1. **Aparência:** o visual atual fica. A migração não redesenha nada, e cada tela é comparada com a de hoje.
2. **Barra lateral nova:** nasce só no app novo. A partir da etapa 2, o app atual recebe só correções.

Em aberto: quando começar a etapa 0. Até lá, isto é só um plano.
