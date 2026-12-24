# Plano: a interface do Moe em Rune

Card #1089, 2026-12-23. O usuário aprovou a reescrita completa neste mesmo dia; o trabalho começa pela etapa 0. A decisão de usar o Rune é dele; este texto diz como chegar lá.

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

## Liquid Glass

O Rune já tem o vidro; não precisamos escrever shader. São três caminhos, e a diferença entre eles é **o que fica atrás do vidro**.

| Caminho | O que o vidro mostra | Onde usar no Moe | Custo |
|---|---|---|---|
| **1. Vidro da Apple**: `.system_material(SystemMaterial::Glass)` | o que está atrás da **janela** (mesa, outros apps). É o `NSGlassEffectView` real, no macOS 26 ou mais novo | janelas soltas: menu da bandeja, avisos, janela rápida; a barra lateral pode usar `Sidebar` | 0,8 a 2 ms de CPU por quadro **só enquanto se move ou muda de tamanho**; limite padrão de 4 por janela |
| **2. Lente**: `LensParams` do `rune-fx` num `El::effect` com `effect_backdrop(true)` | o conteúdo do **próprio app**: dobra a imagem na borda, separa cores, brilha no contorno e funde duas formas | o que flutua sobre a conversa: compositor, botão de ir ao fim, ilha de progresso, menus | 0,4 a 0,65 ms de GPU para uma área de 960 mil pixels |
| **3. Fosco**: `.backdrop_blur(14.0).fill(cor)` | o conteúdo do próprio app, só desfocado | reserva do 2 em máquina fraca, Linux e navegador | libera a memória com a janela parada |

Os custos são medições do próprio Rune (`research/26-system-material-sync.md`, `demo/fx/timings.md`), não nossas.

O ponto que engana: o vidro da Apple fica **atrás** do que o Rune desenha. Num menu sobre a conversa ele mostraria a mesa, não a conversa.
Para esse caso o caminho é a lente.

```rust
// Janela solta: vidro da Apple. A janela precisa ser transparente.
el().radius(20.0).system_material(SystemMaterial::Glass).child(menu)

// Flutuando sobre a conversa: a lente, com um véu para o texto continuar legível.
LensParams { frost: 0.6, veil: 0.35, tint: fundo_do_tema, bevel: 14.0, ..Default::default() }
```

Os números da lente são ponto de partida, a acertar olhando.

**Regras para o Moe**

1. Vidro só no que **flutua**. Conversa, código, diff e quadro ficam em fundo sólido, porque ali se lê.
2. Nunca vidro sobre vidro, e no máximo 4 superfícies por janela.
3. Um componente só, `Superficie::Flutuante`, escolhe entre lente, fosco e sólido. Nenhuma tela chama o efeito direto.
4. Com "Reduzir transparência" ligado, vira cor sólida (`cx.system_reduced_transparency()`). O fosco do Rune já obedece; na lente, o componente
   é que garante. O Moe atual já respeita esse ajuste.
5. O vidro aparece pela lente crescendo (`presence` de 0 a 1), não por transparência. Com "Reduzir movimento", aparece direto.
6. Contraste do texto de pelo menos 4,5:1, conferido sobre fundo claro, escuro e colorido.

**Limites conhecidos**

- O vidro da Apple em movimento não chega a 120 quadros por segundo no Rune (perto de 80 num MacBook Pro), e em cerca de 2% dos quadros anda um quadro
  à frente do conteúdo. Parado, não há esse custo. Por isso ele não vai em painel que se arrasta ou redimensiona.
- No Windows 11 o caminho 1 vira Acrylic (opcional na compilação); no Linux, desfoque do Wayland. Fora disso, cor sólida.
- As imagens headless não mostram o vidro da Apple, só a reserva. A lente é desenhada pelo Rune, mas falta confirmar que sai nessas imagens.
- O OpenCode não usa nenhum dos dois vidros: só o fosco, em dois lugares. Aqui não há referência pronta para seguir.

**Onde entra:** a etapa 0 mede uma lente sobre a conversa rolando. O componente nasce na etapa 1, e cada tela o usa na sua etapa. A decisão de
manter o visual continua valendo: trocar o fundo dos flutuantes por vidro é a exceção proposta aqui, e pode ficar atrás de um ajuste.

## Animação em tudo

Pedido do usuário em 2026-12-23: o Moe está sério demais; no app novo tudo se anima, com base no `m3-svelte` (Material 3 Expressive) e no que o
Velvet já tem. As cores e a disposição continuam as de hoje. O que muda é que a tela responde, estica e quica.

**De onde vem cada parte**

| Parte | Fonte | O que levar |
|---|---|---|
| Personalidade | `m3-svelte` (commit `2d17562`, Apache 2.0) | molas, o botão que muda de forma, a onda do clique, o carregador que vira outras formas, a barra ondulada, um elemento que cresce e vira outro |
| Motor | `rune-motion` | molas que podem ser interrompidas sem pulo, entrada e saída, lista que se reacomoda, forma que vira outra (`rune-vector`) |
| Gestos e regras | Velvet (`velvet-app/src/motion.rs`) | elástico no limite, velocidade do dedo, voltar arrastando, brilho de carregamento, qual eixo usar em cada troca de tela |

O Velvet tem os mesmos números de mola do `m3-svelte`, e já roda em Rune (`velvet-rune`). **Não** levar os valores que o Velvet copiou do WhatsApp:
são a cara de outro produto, e o Moe é público. O código do `m3-svelte` é CSS e Svelte: levamos os números e as formas, com o crédito da licença.

**As molas (rigidez / amortecimento)**

| Nome | Valor | Para |
|---|---|---|
| `mover_rapido` | 800 / 0,6 | botão, chave, aba, seleção. Quica |
| `mover` | 380 / 0,8 | menu, card, painel. Quica pouco |
| `mover_devagar` | 200 / 0,8 | tela inteira, janela grande |
| `cor_rapida`, `cor`, `cor_devagar` | 3800, 1600, 800 / 1 | cor e transparência. Nunca quicam |

**O que cada coisa faz**

| Onde | Animação |
|---|---|
| Botão | aperta e os cantos ficam mais retos; solta e volta quicando; onda a partir do ponto do clique |
| Chave, caixa, abas, seleção da barra lateral | a marca desliza e estica até o novo lugar |
| Menu e diálogo | crescem a partir do que foi clicado e voltam para ele |
| Lista e sessões | entram em cascata curta; ao mudar de ordem, cada linha anda até o lugar novo |
| Card do quadro | levanta ao pegar, inclina com a velocidade, cai quicando na coluna; as outras abrem espaço |
| Card concluído | comemoração curta, uma vez |
| Mensagem | a sua sai do compositor e vira balão; a do agente aparece por trechos, sem animar letra por letra |
| Compositor | cresce com o texto; enviar vira parar por mudança de forma |
| Ferramenta | o ícone vira certo ou erro; o detalhe abre por altura |
| Agente trabalhando | o carregador que muda de forma |
| Progresso | barra ondulada enquanto anda, reta quando termina |
| Números (tokens, tempo, contagem) | os dígitos rolam (`RollingText` do `rune-kit`) |
| Esqueleto | o brilho passa, e o conteúdo toma o lugar sem piscar |
| Erro | tremida curta, uma vez |

**Regras, para ser divertido sem atrapalhar**

1. A ação acontece na hora; a animação só mostra. Nada espera uma animação terminar, e um clique no meio dela vale.
2. Texto que se está lendo não se mexe: conversa, código e diff só animam ao entrar.
3. Quem se repete muito é curto. Troca de sessão e atalho de teclado: no máximo 150 ms.
4. O que quica se move; cor e transparência nunca quicam.
5. Parou, custa zero. Só o agente trabalhando e o progresso podem ficar em laço, e só se estiverem visíveis. Hoje a barra de progresso
   chega a 64 a 75% de um núcleo no app atual: "em tudo" sem esta regra gastaria a bateria.
6. Com "Reduzir movimento", tudo vira um esmaecer curto. O `rune-motion` já faz isso (0,18 s); a onda, o tremor e a comemoração somem.
7. Um ajuste em Aparência: **Animado** (padrão) ou **Discreto**, que troca as molas por versões sem quique.

**Prova:** as molas são fórmula fechada, então um teste para no instante que quiser e compara a imagem. Cada componente tem imagens do começo, meio e
fim, e um teste confere que a janela parada não pede nenhum quadro.

## Tudo componente

Pedido do usuário em 2026-12-23. A animação mora **dentro** do componente: uma tela nunca escreve cor, medida, mola ou duração. É isso que torna possível
"animação em tudo" sem repetir código em cada tela.

| Camada | Crate | Contém |
|---|---|---|
| 1. Valores | `moe-kit` | cores, medidas, letras, cantos, molas. Entram no `Kit` do Rune, com o que é só nosso em `KitExt` |
| 2. Peças | `moe-kit` | botão, chave, abas, campo, menu, diálogo, aviso, etiqueta, esqueleto, progresso, carregador, superfície flutuante (vidro) |
| 3. Conjuntos | `moe-kit` | linha de lista, card, cabeçalho, estado vazio, estado de erro, bloco de código, diff, e `Carregavel`, que desenha os estados de `Load<T>` |
| 4. Áreas | `moe-rune` | barra lateral, conversa, compositor, quadro, painéis. Só montam as camadas de cima e ligam os dados |

1. **Primeiro o `rune-kit`.** Ele já tem botão, menu, diálogo, lista, tabela, diff, editor, linha do tempo e outros. O componente do Moe é o do
   `rune-kit` com os nossos valores; só se escreve um novo quando falta (onda do clique, carregador, barra ondulada).
2. **Apareceu em dois lugares, vira componente.** Usado uma vez só, fica na tela: componentizar antes disso cria opção que ninguém usa.
3. **Componente não conhece o Host.** Recebe dados e devolve eventos, então a galeria e os testes o desenham sem app.
4. **Galeria viva:** uma tela com cada componente em todos os estados, claro e escuro, com um controle para passar a animação devagar. É também a
   fonte das imagens de teste.
5. **Um teste recusa** cor, medida, duração ou mola escrita fora do `moe-kit`. O Moe já faz isso para animação (`scripts/check-motion.sh`).

## Etapas

Cada etapa é um ou mais cards, entra no `develop` e deixa o app atual funcionando.

| # | Etapa | Pronto quando |
|---|---|---|
| 0 | **Prova curta**: janela, lista de sessões e uma conversa real pelo protocolo | medidos em release: rolagem com 5 mil itens, memória, abertura, tempo de compilação, tamanho; uma lente sobre a conversa rolando; um botão e um menu com as molas; acentos pt-BR; app assinado abre |
| 1 | **Base**: crates `moe-kit` e `moe-rune`, valores, molas, peças básicas, galeria, ícones, textos, `Load<T>`, transporte, Host de teste, imagens headless, regra da fronteira | a galeria mostra as peças animadas em todos os estados, e a janela parada não pede quadro |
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
| Animação em tudo cansa ou gasta bateria | regras da seção de animação, ajuste Discreto, e medir a CPU de cada etapa |
| Navegador experimental | fica para a etapa 9; o cliente web atual segue no ar até lá |
| Muita compilação no Mac | compilar e testar no devbox (ver "Onde compilar e testar") |
| A tela local passa pelo protocolo e fica mais lenta | medir na etapa 0; o transporte interno passa o dado sem serializar |

## Decisões do usuário

Tomadas em 2026-12-23:

1. **Aparência:** o visual atual fica. Cores e disposição são comparadas com as de hoje, com a tela parada. O movimento é novo (item 3).
2. **Barra lateral nova:** nasce só no app novo. A partir da etapa 2, o app atual recebe só correções.
3. **Animação em tudo**, com base no `m3-svelte` e no motor do Velvet: o Moe estava sério demais.
4. **Componentizar tudo o que for possível.**

5. **Reescrita aprovada por inteiro**, da etapa 0 à 10.
6. **Código no modo ponytail** (nível full), em todas as etapas: a menor mudança que resolve tudo; primeiro o que já existe no Moe, depois a biblioteca
   padrão e o `rune-kit`, e só então código novo; nada de opção ou abstração que ninguém pediu. Nunca corta tratamento de erro, segurança,
   acessibilidade nem estado de carregamento.
7. **Tudo no devbox até terminar.** As conferências no Mac (fluidez, quadros por segundo, vidro, acentos, app assinado, medidas em release, clippy e
   testes do Mac) ficam juntas no fim, antes de publicar. Nenhuma etapa espera por elas, nem a etapa 1 pelas medidas da etapa 0. O risco aceito:
   um problema que só aparece no Mac é descoberto tarde.
8. **O orquestrador conduz a migração inteira sozinho**, da etapa 0 à 10: divide as etapas, abre os agentes, decide o que for técnico e registra. Trocar o
   app padrão e tirar o antigo só acontecem depois das conferências no Mac.
9. **O foco do app novo é a experiência de uso**, e o visual pode melhorar junto. Isto ajusta o item 1: cores e disposição de hoje são o ponto de partida, e
   mudam quando a tela fica mais fácil de usar.
10. **Tudo a no máximo dois cliques.** Toda operação do Moe tem lugar na interface e texto de ajuda. O mapa das ações diz o que falta e qual etapa entrega;
    um registro único de ações alimenta menus, busca de comandos, atalhos e ajuda, e um teste recusa ação sem lugar ou sem ajuda.
11. **Códigos de projeto como no Jira** (`MOE-123` no lugar de `#123`), coloridos no chat e clicáveis. Quebra compatibilidade de propósito.

Adiado pelo usuário: o vidro nos flutuantes só se decide depois que a reescrita terminar. Até lá, as superfícies flutuantes são sólidas por padrão, e o
vidro fica num componente só, atrás de um ajuste desligado.

## Onde compilar e testar

| Onde | O que |
|---|---|
| Máquina Linux da lista do usuário (`on = "devbox"`) | compilar, testes de regra, árvore de elementos e imagens headless |
| Mac | fluidez, quadros por segundo, vidro, acentos no teclado, app assinado, e as medidas em release da etapa 0 |

O Rune gera a árvore (`--tree`) e a imagem (`--snap`) sem janela, e desenha no processador quando não há placa de vídeo. Efeitos que só existem na
placa, como a lente, saem simplificados: imagem feita no Linux não prova o vidro. As imagens de referência são geradas sempre na mesma máquina,
porque letras e bordas mudam entre sistemas. O projeto inteiro não muda de máquina: o app atual tem testes que só rodam no Mac.
