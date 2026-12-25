# Mapa das ações do Moe

Data: 2026-12-23. Card #1122. Serve ao app novo em Rune ([plano](rune-migration-plan.md), [ADR 0135](../adr/0135-moe-s-interface-is-rewritten-in-rune-as-a-new-app-beside-the.md)).

O plano diz **como** e **em que ordem** o app novo é feito. Este mapa diz **o que** precisa caber nele: cada operação, onde está hoje, o que falta,
o lugar novo a no máximo dois cliques e a etapa que entrega. Tudo aqui saiu da leitura do código; nada foi executado nem medido.

## Resumo

- O Moe tem **184 comandos** no protocolo, **32 ferramentas** para agentes e **190 ações** que a interface pode disparar. Os anexos A, B e C ligam cada
  um a uma linha do mapa.
- **O maior buraco é o protocolo.** O app novo só pode falar `moe-proto`, e a maior parte das ações de hoje não tem comando: o app atual chama o
  Host direto. Os das etapas 2 a 7 (sessões, projetos, avisos, conversa, compositor, quadro, fila, integração, painéis, Ajustes,
  conexões, grupo e app novo) já existem; os da etapa 8 entram com ela.
- **Coisas importantes só um agente faz na interface de hoje:** ler um card inteiro, marcar urgente, registrar decisão, aceitar consequências, integrar agora, rodar
  uma tarefa do projeto, abrir outra aba de terminal.
- **Nem todo comando novo é para todos.** Gravar ajustes, integrar, reiniciar, cuidar de plugins e usar pasta fora dos projetos só valem no próprio
  computador, por regra já aceita (seção 2.2). Num aparelho ou no web, o controle aparece desligado, com o motivo.
- **O cliente web mostra botões que não fazem nada.** Ele lê, conversa, envia anexos e move cards. O resto está desenhado, mas mudo.
- **Muita recusa só vai para o log:** card que volta de coluna, "Iniciar agora" recusado, sessão que não virou orquestradora, reinício que falhou.
- **Apagar sessão e tirar projeto da lista não pedem confirmação.** Apagar sessão leva a conversa e os anexos.

## Como ler

- **Cliques**: contados a partir da tela em que a pessoa usa a ação. Clique direito, abrir menu e abrir submenu contam 1 cada. Digitar, arrastar e
  confirmar não contam. Nos Ajustes, conta-se com os Ajustes já abertos; vindo de outra tela, some 1.
- **Web**: *sim*; *mudo* (o botão aparece e não faz nada); *não* (não há botão ou tela).
- **Protocolo / agente**: o comando de `moe-proto` (`assim`) e a ferramenta de agente (`mcp:assim`). *falta* = precisa de comando novo.
  **só neste computador** = nunca vem de outro aparelho nem do web, com nenhuma permissão (regra na seção 2.2).
- **App novo**: o lugar proposto e os cliques. Atalho e busca de comandos valem para todas as linhas e não são contados.
- **Etapa**: a do plano.
- **Código**: `ui/` = `crates/moe-ui/src/`, `app/` = `crates/moe/src/`, `host/` = `crates/moe-host/src/`, `web/` = `crates/moe-web-app/src/`,
  `daemon/` = `crates/moe-daemon/src/`.

## 1. O mapa

### Sessões (S)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| S1 | Ver projetos e sessões | 0, barra lateral | sim | `list_projects`, `list_sessions`, `mcp:list_sessions` | `ui/sidebar.rs` | barra lateral, 0 | 2 |
| S2 | Abrir uma sessão | 1 | sim | `get_session`, `mcp:get_session` | `ui/sidebar.rs` | 1 | 2 |
| S3 | Ver o resumo de uma sessão ao passar o mouse | 0 | não | `get_session_digest` | `ui/sidebar.rs` | 0 pelo mouse; menu da conversa ▸ "Resumo", 2 | 2 |
| S4 | Nova conversa | 2, "+" e item (ou ⌘N) | mudo | `new_session`, `mcp:start_session` | `app/app/queue.rs` | botão "Nova conversa", 1 | 2 |
| S5 | Nova sessão num projeto ou branch | 1, "+" da linha | mudo | `new_session` | `ui/sidebar.rs` | "+" da linha, 1 | 2 |
| S6 | Criar sessão filha com pedido pronto | só agente | não | `mcp:start_session` | `host/mcp.rs` | menu da mensagem ▸ "Pedir em outra sessão", 2 | 3 |
| S7 | Renomear | 2, ou dois cliques no título | mudo | `rename_session` | `ui/chrome.rs` | menu ⋯, 2 | 2 |
| S8 | Bifurcar (cópia para outro caminho) | 2 | mudo | `fork_session` | `app/view/sidebar_menus.rs` | menu ⋯, 2 | 2 |
| S9 | Copiar a conversa em Markdown | 2, sem aviso de que copiou | mudo | `export_session` | `app/app/sessions.rs` (`share`) | menu ⋯, 2, com aviso | 2 |
| S10 | Arquivar | 2 | mudo | `archive` | `app/app/write.rs` | botão na linha, 1, com "Desfazer" | 2 |
| S11 | Apagar | 2, **sem confirmação** | mudo | `delete_sessions`; **só neste computador** | `app/app/sessions.rs` (`delete_sessions`), `host/sessions.rs` | menu ⋯, 2, com confirmação | 2 |
| S12 | Selecionar várias, arquivar ou apagar juntas | ⌘/⇧ clique e 1 | mudo | `archive`, `delete_sessions`; apagar: **só neste computador** | `ui/sidebar.rs` | caixa de seleção na linha e barra, 2 | 2 |
| S13 | Buscar em todas as conversas | 1 e digitar | mudo | `search_sessions` | `ui/sidebar_top.rs`, `host/search.rs` | busca, 1 | 2 |
| S14 | Ver e abrir arquivadas | 3, conta ▸ Arquivadas ▸ sessão | mudo | `list_sessions`, `search_sessions` | `ui/sidebar_footer.rs` | filtro "Arquivadas" no topo da lista, 2 | 2 |
| S15 | Migrar para outro agente, conta ou modelo | 3 | mudo | `migrate_session` | `app/app/migrate.rs` | seletor de modelo ▸ destino, 2 | 4 |
| S16 | Tornar a conversa orquestradora | 2; a recusa só vai ao log | mudo | `promote_orchestrator` | `host/orchestra/coordinator.rs` | menu ⋯, 2; confirma se já existe outra | 2 |
| S17 | Parar o agente da sessão | 2, no gerenciador de tarefas | mudo | `stop`, `mcp:stop_session` | `app/app/sessions.rs` (`stop_session_agent`) | menu ⋯, 2 | 2 |
| S18 | Abrir a pasta no Finder, terminal ou editor | 3 | não | `open_folder`; **só neste computador** | `ui/chrome.rs` | botão dividido no cabeçalho (repete o último), 1 ou 2 | 2 |
| S19 | Adicionar pasta existente | 2 | mudo | `add_project`; **só neste computador** | `ui/sidebar_top.rs`, `app/app/projects.rs` | "+" ▸ pasta, 2 | 2 |
| S20 | Novo projeto (pasta com orquestrador) | 2; pasta recusada não avisa | mudo | `new_project`; **só neste computador** | `app/app/projects.rs` | "+" ▸ projeto, 2, com o motivo da recusa | 2 |
| S21 | Abrir o orquestrador do projeto | 1 | mudo | `start_orchestrator` | `ui/sidebar.rs` | linha do projeto, 1 | 2 |
| S22 | Parar o orquestrador | 2 | mudo | `stop`, `mcp:stop_session` | `app/view/sidebar_menus.rs` | menu do projeto, 2 | 2 |
| S23 | Editar nome e ícone do projeto | 2, só clique direito | mudo | `edit_project`; **só neste computador** | `app/view/sidebar_menus.rs` | menu do projeto, 2 | 2 |
| S24 | Tirar projeto da lista | 2, **sem confirmação** | mudo | `remove_project`; **só neste computador** | `app/app/projects.rs` (`remove_project`) | menu do projeto, 2, com confirmação | 2 |
| S25 | Trocar a branch da pasta | 3 | mudo | `list_branches`, `switch_branch` | `app/view/sidebar_menus.rs` | nome da branch na linha ▸ branch, 2 | 2 |
| S26 | Escolher a branch base | 3 | mudo | `set_base_branch`; `mcp:set_base_branch`; **só neste computador** | `app/view/sidebar_menus.rs` | cabeçalho do quadro ▸ base, 2 | 5 |
| S27 | Migrar todas as sessões de um projeto | 4 | mudo | `migrate_sessions`; **só neste computador** | `app/view/sidebar_menus.rs` (`orch_menu`) | menu do projeto ▸ "Migrar…" abre uma folha com tudo, 2 | 5 |
| S28 | Criar grupo de projetos | 2, só clique direito no título | mudo | `edit_sidebar`; **só neste computador** | `ui/group_column.rs` | "+" ▸ grupo, 2 | 2 |
| S29 | Renomear, mover ou apagar grupo; pôr projeto num grupo | 2; pôr no grupo 3, ou arrastar | mudo | `edit_sidebar`; **só neste computador** | `ui/group_column.rs` | menu do grupo, 2; arrastar, ou menu do projeto ▸ folha "Mover", 2 | 2 |
| S30 | Reordenar e recolher a barra lateral, mostrar mais agentes | 1 ou arrastar | mudo | `edit_sidebar`, `move_session`; guardar a ordem: **só neste computador** | `ui/sidebar.rs` | igual, 1 | 2 |
| S31 | Voltar, avançar, esconder a barra | 1 | mudo | não precisa (só tela) | `ui/chrome.rs` | igual, 1 | 2 |
| S32 | Trocar entre as abas de conversa e de código | 1 | mudo | não precisa | `ui/sidebar_tabs.rs` | igual, 1 | 2 |

### Conversa (C)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| C1 | Ler a conversa e carregar o começo | 0 | sim | `get_transcript_page` | `ui/chat.rs` | 0 | 3 |
| C2 | Abrir o detalhe de uma ferramenta, copiar | 1 a 2 | sim (abrir) | vem na conversa | `ui/tools.rs` | igual, 1 a 2 | 3 |
| C3 | Copiar mensagem ou a última resposta | 1 (só ao passar o mouse) | sim (mensagem) | não precisa | `ui/items.rs` | botão sempre visível na última; 1 | 3 |
| C4 | Bifurcar daqui | 1 | mudo | `fork_session_at` | `ui/items.rs` | 1 | 3 |
| C5 | Voltar a conversa e os arquivos até aqui | 1 e diálogo; se os arquivos falham, avisa e a conversa fica | mudo | `rewind_session` | `app/app/sessions.rs`, `host/checkpoint.rs` | 1 e diálogo; não mexe na conversa se os arquivos falharem | 3 |
| C6 | Tentar de novo | 1 | mudo | `retry_message` | `ui/items.rs` | 1 | 3 |
| C7 | Editar mensagem enviada | 1 | mudo | `edit_message` | `ui/items.rs` | 1 | 3 |
| C8 | Procurar na conversa | só atalho; **sem botão** e sem atalho no Linux e Windows | não | `find_in_session` | `ui/frame.rs`, `app/main.rs` | lupa no cabeçalho, 1 | 3 |
| C9 | Ir para o fim | 1 | mudo | não precisa | `ui/chat.rs` | 1 | 3 |
| C10 | Ver o plano e os capítulos | 0 a 1 | sim | `mcp:update_plan`, `mcp:mark_chapter` | `ui/inspector.rs` | 1 | 3 |
| C11 | Ver artefato, trocar versão, abrir no navegador, copiar | 1 a 2 | mudo | `open_artifact` (abrir fora; **só neste computador**); `mcp:artifact` | `ui/artifacts.rs` | igual, 2 | 3 |
| C12 | Ver imagem grande, copiar, baixar | 1 a 2 | sim (ver) | `get_blob`, `mcp:snapshot_ui` | `ui/lightbox.rs` | igual, 2 | 3 |
| C13 | Abrir ou baixar arquivo entregue | 1 | sim | `get_blob`, `mcp:present_files` | `ui/present.rs` | 1 | 3 |
| C14 | Clicar na referência de um card | 1; abre a sessão do worker ou o quadro, nunca o card | mudo | `get_card` | `ui/link_chip.rs`, `ui/items.rs` | abre o card (código `MOE-123`), 1 | 3 |
| C15 | Acompanhar ou cancelar uma tarefa rodando | 1 | mudo | `cancel_task`, `read_task_output`; `mcp:run_task` | `ui/task_card.rs` | cartão da tarefa, 1 | 3 |
| C16 | Ver sugestão de trabalho e o resumo final do turno | 0 | sim | `mcp:wrap_up`, `mcp:dismiss_task` | `ui/items.rs` | igual, 0; dispensar, 1 | 3 |
| C17 | Mudar o nível de detalhe | 3 | mudo | não precisa | `ui/chrome.rs` | botão "Detalhe" no cabeçalho, 2 | 3 |
| C18 | Ver subagentes | 1 | sim | vem na conversa | `ui/items.rs` | 1 | 3 |
| C19 | Aviso de espera por um PR | 0 | sim | `get_composer` (ver), `cancel_watch`; `mcp:watch_pr` | `host/check_watches.rs` | etiqueta "esperando PR" com cancelar, 2 | 3 |

### Compositor (P)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| P1 | Enviar | 1 | sim | `send`, `mcp:send_message` | `ui/composer.rs` | 1 | 4 |
| P2 | Mandar no meio do turno | 1 | sim | `steer` | `app/app/send.rs` | botão dividido "agora / depois", 1 a 2 | 4 |
| P3 | Parar o turno | 1 | mudo | `cancel` | `ui/composer.rs` | enviar vira parar, 1 | 4 |
| P4 | Anexar imagem ou arquivo | 1; colar; arrastar | sim (sem arrastar) | `upload_blob`, `upload_file`, `upload_chunk`, `upload_finish` | `ui/composer.rs`, `web/compose.rs` | 1 | 4 |
| P5 | Fila: mandar já, editar, tirar | 1 | mudo | `get_composer` (ver), `act_on_queued` | `app/app/queue.rs` | 1 | 4 |
| P6 | Trocar agente, modelo e esforço | 2 a 3 | mudo | `get_composer` (ver), `set_session_model` | `app/view/composer.rs` | uma folha com os três, 2 | 4 |
| P7 | Trocar o modo de permissão | 2 | mudo | `set_perm_mode` | `app/view/composer.rs` | 2 | 4 |
| P8 | Responder permissão, "sempre neste projeto", "nunca" | 1 | mudo | `answer_permission` | `ui/ask.rs` | 1 | 4 |
| P9 | Responder perguntas | 1 por resposta | mudo | `answer_permission` | `ui/ask.rs` | 1 por resposta | 4 |
| P10 | Responder diferente do conselho, na conversa | 1 | mudo | `council_overturn`, `answer_permission` | `ui/ask.rs` | 1 | 4 |
| P11 | Comandos `/clear`, `/remember`, `/map` e os do agente | só digitando "/" | mudo | `get_composer` (lista), `clear_session`, `symbol_map`, `remember_rule` (**só neste computador**) | `ui/slash.rs`, `app/app/send.rs` | botão "/" lista tudo com descrição, 2 | 4 |
| P12 | Mencionar arquivo ou bot | digitando "@" | mudo | `list_dir`; `mcp:chat_reply` | `ui/slash.rs`, `host/bot_reply.rs` | botão "@" abre a lista, 2 | 4 |
| P13 | Escolher a pasta da conversa nova | 1 e diálogo | mudo | `new_session`; fora dos projetos: **só neste computador** | `app/view/composer.rs` | 1 | 4 |
| P14 | Escolher onde a sessão roda | 2, só em versão de desenvolvimento | não | `list_places` | `app/view/composer.rs` | 2 | 4 |
| P15 | Escolher onde as tarefas do projeto rodam | 2 | não | `set_task_place`; **só neste computador** | `app/view/composer.rs` | 2 | 4 |
| P16 | Ver o uso do contexto | 1 | mudo | vem em `get_session` | `ui/composer.rs` | 1, com "Compactar" e "Limpar", 2 | 4 |
| P17 | Aceitar a sugestão, acordar agente dormindo | 1 | mudo | `send_suggestion`, `wake_session` | `app/view/composer.rs` | 1 | 4 |
| P18 | Ver as tarefas na fila, cancelar, abrir no terminal | 2 | mudo | `list_tasks`, `cancel_task`, `open_task_terminal` | `ui/tasks_chip.rs` | 2 | 4 |

### Quadro (Q)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| Q1 | Abrir o quadro | 1 | sim | `board_snapshot`, `mcp:board_list` | `ui/board_view.rs` | 1 | 5 |
| Q2 | Ler um card inteiro (pedido, notas, decisões) | **não há**; o clique abre a sessão do worker, e sem worker não faz nada | não | `get_card`, `get_card_log`, `mcp:board_list` | `ui/board_view.rs` | clique abre o card, 1; "Abrir sessão" dentro, 2 | 5 |
| Q3 | Pedir um card | escrevendo ao orquestrador | sim (mensagem) | `send`; `mcp:board_add` | `host/mcp_board.rs` | "Pedir trabalho" no quadro escreve ao orquestrador, 1 | 5 |
| Q4 | Mover de coluna | 3 (menu ▸ Mover para), ou arrastar; a recusa só vai ao log | sim | `move_card`, `mcp:board_move` | `app/app/board_write.rs`, `app/orchestra/cards.rs` | arrastar, ou botão da coluna no card, 2; a recusa diz o motivo | 5 |
| Q5 | Marcar urgente | só agente, ao criar | não | `edit_card`; `mcp:board_add` | `host/mcp_board.rs` | etiqueta no card aberto, 2 | 5 |
| Q6 | Mudar o pedido, as dependências ou o modelo de um card | só agente | não | `edit_card`; `mcp:board_move` | `host/mcp_board.rs` | card aberto ▸ campo, 2 | 5 |
| Q7 | Registrar uma decisão no card | só agente | não | `decide_card`, `mcp:board_decide` | `app/app/board_write.rs` | card aberto ▸ "Decidir", 2 | 5 |
| Q8 | Ler as consequências | 1 | mudo | vem em `get_card` | `ui/board_view.rs` | 1 | 5 |
| Q9 | Aceitar as consequências | **sem botão** | não | `acknowledge_consequences` | `app/app/board_write.rs` | botão no relatório, 2, com confirmação | 5 |
| Q10 | Juntar cards num pacote, tirar, ver o pacote | 2 a 3, ou arrastar | mudo | `create_bundle`, `edit_bundle`; `mcp:board_bundle` | `ui/board_view.rs`, `host/orchestra/bundle.rs` | selecionar e "Juntar", 2 | 5 |
| Q11 | Ligar um design ao card, marcar como tratado | 2 e diálogo | mudo | `list_design_frames`, `link_design`, `mark_design_seen`; `mcp:board_link_design` | `host/design_link.rs` | card aberto ▸ "Design", 2 | 5 |
| Q12 | Responder um comentário de design | só agente | não | `reply_design_comment`; `mcp:board_design_reply` | `host/mcp_board.rs` | comentário ▸ responder, 2 | 6 |
| Q13 | Vigiar um PR, pausar, tirar | 2 a 3, só no inbox do quadro | mudo | `list_watchers`, `watch_pr`, `pause_watcher`, `remove_watcher`; `mcp:watch_pr` | `ui/board_view.rs`, `host/watchers.rs` | "Vigiar PR" no quadro, 2 | 5 |
| Q14 | Mostrar detalhes, dobrar coluna pausada | 1 | mudo | não precisa | `ui/board_view.rs` | igual, 1; os controles importantes não ficam atrás de "detalhes" | 5 |
| Q15 | Falar com o orquestrador a partir do quadro | 1 | mudo | `send` | `ui/chrome.rs` | 1 | 5 |

### Fila e máquinas (F)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| F1 | Começar um card já | 2, só com a fila ligada; a recusa fica no registro do card, que não se lê | mudo | `start_card`; `mcp:spawn_worker` | `host/orchestra/queue.rs` (`queue_start`), `app/board_shell.rs` | botão "Começar" no card, 1; com a fila ligada ou não | 5 |
| F2 | Pôr em próximo ou no fim da fila | 2, ou arrastar | mudo | `queue_card`; `mcp:board_move` | `app/board_shell.rs` | menu do card, 2 | 5 |
| F3 | Parar o worker e devolver o card | 3, em dois lugares | não | `stop_card`, `stop`, `mcp:stop_session` | `host/mcp_serve.rs` | card ▸ "Parar e devolver", 2 | 5 |
| F4 | Ligar a fila de início | 2 a 3, só com "detalhes" aberto | mudo | `set_start_queue`; ler: `get_board_settings`; **só neste computador** | `ui/board_view.rs` | cabeçalho ▸ "Fila", 2 | 5 |
| F5 | Limite de workers do projeto | 3 | mudo | `set_worker_limit`; ler: `get_board_settings`; **só neste computador** | `app/view/sidebar_menus.rs` | cabeçalho ▸ "Fila", 2 | 5 |
| F6 | Limite de workers de cada máquina (MOE-1175; antes, um só no computador todo) | 2, em Ajustes ▸ Máquinas | não | `set_machine_worker_limit`; ler: `list_machine_workers`; **só neste computador** | `host/orchestra/machine_wip.rs`, `app/settings_machines.rs` | Ajustes ▸ Máquinas, 2 | 5 |
| F7 | Quantas tarefas pesadas, verificações e núcleos ao mesmo tempo | **sem tela** (`heavy_slots`, `gate_slots`, `jobserver_tokens`) | não | `set_preference`; ler: `list_machines`; **só neste computador** | `host/orchestra/heavy.rs`, `host/orchestra/gates.rs`, `host/jobserver.rs` | Ajustes ▸ Máquinas ▸ controle, 2 | 7 |
| F8 | Rodar uma tarefa do projeto | só agente | não | `list_project_tasks`, `run_task`; `mcp:run_task` | `host/run_task/` | painel Tarefas ▸ tarefa, 2 | 6 |
| F9 | Ver e mudar as tarefas do projeto | editando `.moe/tasks.toml` | não | `list_project_tasks`; mudar: `set_project_tasks`, **só neste computador** | `host/run_task/` | painel Tarefas ▸ "Editar", 2 | 6 |
| F10 | Agente e modelo do orquestrador, dos workers e dos revisores | 2 a 3 | mudo | `set_team_pick`; ler: `get_board_settings`; **só neste computador** | `ui/board_view.rs`, `app/view/sidebar_menus.rs` | cabeçalho ▸ "Equipe", 2 | 5 |
| F11 | Adicionar, editar, testar e tirar máquina | 2 | não | `edit_machines`, `test_machine`, `set_machine_slots`; ler: `list_machines`; **só neste computador** | `app/settings_machines.rs` | Ajustes ▸ Máquinas, 2 | 7 |

### Integração (I)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| I1 | Integrar um card pronto | só Autopilot ou agente | não | `integrate_card`; `mcp:integrate`; **só neste computador** | `host/orchestra/integrate.rs` | botão "Integrar" no card pronto, 1, com confirmação; respeita as mesmas travas | 5 |
| I2 | Ligar o Autopilot | 2 | mudo | `set_autopilot`; **só neste computador** | `ui/autopilot_dialog.rs` | cabeçalho, 2 | 5 |
| I3 | Ligar a trava de consequências | 2 | mudo | `set_gate`; **só neste computador** | `ui/autopilot_dialog.rs` | 2 | 5 |
| I4 | Deixar o conselho decidir | 2 | mudo | `set_fsd`; **só neste computador** | `ui/autopilot_dialog.rs` | 2 | 5 |
| I5 | Escolher o agente de cada membro do conselho | 3 ou mais | mudo | `set_council_pick`; **só neste computador** | `app/board_shell.rs` | folha "Equipe", junto de F10, 2 | 5 |
| I6 | Ver e reverter decisões do conselho | 2, só as 8 últimas | mudo | `list_council_decisions`, `council_overturn` | `ui/autopilot_dialog.rs` | aba "Decisões" do quadro com a lista inteira, 2 | 5 |
| I7 | Ver por que a verificação falhou | aviso e registro; sem tela própria | não | `get_card`, `get_card_log`; tentar de novo: `move_card` | `host/orchestra/gates.rs` | card aberto ▸ "Verificação", 2, com "Tentar de novo" | 5 |
| I8 | Mudar as verificações e regras de integração | editando `.moe/worktree.toml` | não | `get_project_rules`, `set_project_rules`; **só neste computador** (ler pode) | `host/orchestra/gate_plan.rs`, `host/orchestra/batch.rs`, `host/orchestra/worktree.rs` | cabeçalho do quadro ▸ "Regras", 2 | 5 |
| I9 | Ler e registrar decisões de arquitetura (ADRs) | só agente ou arquivo | não | `list_adrs`, `get_adr`; `mcp:adr` | `host/orchestra/adr.rs` | aba "Decisões" do quadro, 2; registrar passa pelo orquestrador | 5 |

### Painéis (N)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| N1 | Abrir, mover e fechar painel | 2 | mudo (menos recursos) | não precisa | `core/tiles.rs`, `ui/dock.rs` | botões no cabeçalho, 1 a 2 | 6 |
| N2 | Terminal: usar e copiar | 2 | mudo | `read_term`, `term_input`, `term_resize`; no app atual, de longe: `open_stream`, `close_stream`, `stream_credit`; `mcp:run_in_terminal`, `mcp:read_terminal` | `app/panels/terminal.rs`, `daemon/net.rs` | 1 | 6 |
| N3 | Terminal: abrir, fechar e trocar de aba | só trocar; **abrir e fechar só agente** | não | `term_open`, `list_term_tabs`, `term_close`, `open_task_terminal`; `mcp:open_terminal_tab`, `mcp:list_terminal_tabs`, `mcp:stop_terminal_tab` | `app/panels/terminal.rs` | "+" e "x" nas abas, 1 | 6 |
| N4 | Mudanças: ver, preparar, commit, enviar, abrir PR | 1 a 2 | mudo | `get_changes`, `get_file_diff`, `stage_changes`, `commit_changes`, `push_changes`, `get_pull_request_page` | `ui/changes.rs` | 1 a 2 | 6 |
| N5 | Comentar linhas e mandar a revisão | 2 | mudo | `review_changes` | `ui/changes.rs` | 2 | 6 |
| N6 | Ver o alcance da mudança (Blast Radius) | 1, e só se ligado nos Ajustes | mudo | `get_blast_radius`; ligar: `set_blast_radius`, **só neste computador** | `ui/changes.rs` | 1; desligado, o botão oferece ligar | 6 |
| N7 | Painel de atividade | 1 | mudo | vem em `get_session` | `ui/inspector.rs` | 1 | 6 |
| N8 | Conversa ao lado | 2 | mudo | `get_side_chat`, `send_side_chat`; ler e parar como outra sessão | `ui/side.rs` | 1 | 6 |
| N9 | Navegador: abrir, navegar, escolher elemento | 2 | mudo | não precisa: a página fica no aparelho (ADR [0166](../adr/0166-stage-6-commands-of-the-rune-app-the-side-panels-run-on-the-.md)); de longe, a porta vem por `forward_port` | `ui/browser.rs` | 1 a 2 | 6 |
| N10 | Tarefas da sessão | 2; não está no menu Exibir | mudo | `list_tasks`, `cancel_task`, `read_task_output`, `open_task_terminal` | `ui/tasks.rs` | 1 | 6 |
| N11 | Gerenciador: medir, encerrar processo, parar sessão, apagar worktree | 1 a 2; o resultado de encerrar só vai ao log | tela sim, ações mudas | `get_machine_use`, `measure_disk`, `end_process`, `remove_worktree`; parar: `stop` | `ui/taskmgr.rs` | 1 a 2, com resultado | 6 |
| N12 | Design: ver, comentar, comparar, levar ao compositor | 2 | mudo | `get_design`, `render_design`, `get_design_layers`, `pick_design_layer`, `add_design_comment`, `reply_design_comment`, `resolve_design_comment`; protótipo: `preview_design`, **só neste computador** | `ui/design.rs` | 2 | 6 |
| N13 | Abrir a porta de um servidor local no navegador de outro aparelho | **sem tela** | não | `forward_port`, `unforward_port`, `open_stream` | `daemon/net.rs` | aviso "porta aberta" ▸ "Abrir", 1; lista no painel Navegador, 2 | 6 |

### Plugins (G)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| G1 | Usar os botões, ações e telas de um plugin | 1 a 2; se falha, nada aparece | mudo | `get_plugin_ui`, `get_plugin_view`, `run_plugin_action`, `press_agent_band`; **só neste computador** na primeira fase | `ui/plugin.rs`, `host/plugin_glue.rs` | igual, 1 a 2, com resultado | 6 |
| G2 | Ligar ou desligar um plugin | 2 | mudo | `set_plugin_enabled`; ler: `list_plugins`; **só neste computador** | `ui/settings/plugins.rs` | 2 | 7 |
| G3 | Abrir a pasta, criar um plugin | 2; criar só copia um comando | mudo | `open_plugins_folder`, `create_plugin`; **só neste computador** | `ui/settings/plugins.rs` | 2, criando direto | 7 |

### Ajustes (J)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| J1 | Abrir os Ajustes | 1 a 2 | sim | `get_preferences`, `set_preference`; gravar: **só neste computador** | `ui/settings/view.rs` | 1 | 7 |
| J2 | Tema, estilo do chat, idioma, coluna de grupos | 1 a 2 | mudo | `set_preference`; ler: `get_preferences`; **só neste computador** | `ui/settings/general.rs` | 2 | 7 |
| J3 | Manter o computador acordado | 1 a 2; pela sessão, 3 | mudo | `set_preference`; ler: `get_preferences`; **só neste computador** | `host/keep_awake.rs` | 2 | 7 |
| J4 | Trabalho: raciocínio, linha de tarefas, orquestrador, arquivar sozinho | 2 | mudo | `set_preference`; ler: `get_preferences`; **só neste computador** | `ui/settings/general.rs` | 2 | 7 |
| J5 | Agentes padrão, assinatura, contas, limites | 2 a 3 | mudo | `set_preference`, `edit_accounts`; ler: `get_preferences`, `list_accounts`; **só neste computador** | `ui/settings/engines.rs`, `host/accounts.rs` | 2 | 7 |
| J6 | Criar, editar e apagar bots | 2 | mudo | `edit_bots`; ler: `get_preferences`; **só neste computador** | `ui/settings/bots.rs` | 2 | 7 |
| J7 | Editar as regras e a memória do projeto | 2 | mudo | `set_rule_file`; ler: `list_rule_files`, `get_rule_file`; **só neste computador** | `ui/settings/rules.rs`, `app/settings_rules.rs` | 2 | 7 |
| J8 | Permitir ou negar ferramentas | 2 | mudo | `edit_permissions`; ler: `get_preferences`; **só neste computador** | `ui/settings/permissions.rs` | 2 | 7 |
| J9 | Avançado: `run_task`, continuar sozinho, avisos, Blast Radius | 2 | mudo | `set_preference`, `set_blast_radius`; ler: `get_preferences`; **só neste computador** | `ui/settings/advanced.rs` | 2 | 7 |
| J10 | De quanto em quanto tempo o orquestrador recebe avisos | juntar avisos tem chave; o **intervalo não tem tela** (`role:notice_minutes`) | não | `set_preference`; ler: `get_preferences`; **só neste computador** | `host/orchestra/notices.rs` | Ajustes ▸ Trabalho, 2 | 7 |

### Grupo e app novo (R)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| R1 | Conversar em grupo, chamar projeto ou bot | 1 e digitar | sim (enviar) | `send`, `start_chat`, `mcp:chat_reply` | `ui/group_chat.rs` | 1 | 7 |
| R2 | Responder a uma mensagem do grupo, copiar | 1 | mudo | `reply_in_group`; copiar é da tela | `ui/group_view.rs` | 1 | 7 |
| R3 | Ver os membros, abrir a sessão de um | 1 | mudo | `get_group`, `get_session` | `ui/group_view.rs` | 1 a 2 | 7 |
| R4 | Falar com um bot em conversa nova | 2 | mudo | `start_chat` | `ui/sidebar_top.rs` | 2 | 7 |
| R5 | Criar um app a partir de uma ideia | 2 e as etapas do plano | mudo | `plan_project`, `create_project`, `get_project_setup`; **só neste computador** | `ui/create.rs`, `host/starter.rs` | "+" ▸ ideia, 2 | 7 |

### Conexões (X)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| X1 | Ligar o acesso remoto e parear um aparelho | 2 (página e botão); o ícone de aparelhos só abre os Ajustes | não | `set_remote_access`, `pair_device`, `stop_pairing`; ler: `get_remote_access`; **só neste computador** | `app/settings_remote.rs`, `daemon/main.rs` | ícone de aparelhos abre a página ▸ "Parear", 2 | 7 |
| X2 | Ver aparelhos, tirar, mudar para só leitura | 2 | não | `list_devices`, `revoke_device`, `grant_scope` | `app/settings_remote.rs`, `daemon/net.rs` | 2 | 7 |
| X3 | Tirar todos os aparelhos | só terminal | não | `revoke_all_devices`; **só neste computador** | `daemon/main.rs` | mesma página, 2, com confirmação | 7 |
| X4 | Ver o que os aparelhos fizeram | só terminal (`audit`) | não | `list_device_history` | `daemon/main.rs` | mesma página ▸ "Histórico", 2 | 7 |
| X5 | Escolher os endereços que podem abrir o cliente web | variável de ambiente; a página só mostra | não | `set_web_access`; ler: `get_remote_access`; **só neste computador** | `app/settings_remote.rs` | mesma página, 2 | 7 |
| X6 | Avisos no celular | 2 | não | `set_preference`; ler: `get_preferences` (só diz se está ligado); **só neste computador** | `app/settings_push.rs` | 2 | 7 |
| X7 | Conectar a outro Moe | 2, só em versão de desenvolvimento | não | `edit_connections`, `test_connection`; ler: `list_connections`; **só neste computador**; só em versão de desenvolvimento, até a revisão de segurança | `app/settings_connect.rs` | Ajustes ▸ Conexões, 2 | 7 |
| X8 | Instalar o serviço do Moe numa máquina sem tela; preparar máquina de tarefas | só terminal | não | `get_machine_setup` (mostra o comando e o estado, não instala); **só neste computador** | `daemon/main.rs` | Ajustes ▸ Máquinas ▸ "Preparar", 2 | 7 |

### Sistema (M)

| Id | Operação | App hoje | Web | Protocolo / agente | Código | App novo | Etapa |
|---|---|---|---|---|---|---|---|
| M1 | Bandeja: sessões, cards esperando, abrir, sair | 1 a 2; não há no Linux | não | leitura já existe | `app/tray.rs` | 2 | 8 |
| M2 | Notificações do sistema | 0; não há no Linux | não | eventos já existem | `app/notify.rs` | 0; clicar abre o lugar certo, 1 | 8 |
| M3 | Avisos dentro do app: dispensar, agir, adiar o Autopilot | 1 | mudo | `list_notices`, `dismiss_notice`, `act_notice` | `app/toast.rs`, `app/app/migrate.rs` | 1, e uma lista do que passou, 2 | 2 |
| M4 | Reiniciar o app | 2; se falha, só o log diz | não | falta; `mcp:restart_app`; **só neste computador** | `app/main.rs`, `app/app/mcp.rs` | menu, 2, com o motivo da falha | 8 |
| M5 | Abrir logs e pasta de plugins | 2; erro ignorado | não | falta | `app/main.rs` | menu Ajuda, 2, com erro | 8 |
| M6 | Ver ajuda e lista de atalhos | **não há** | não | não precisa | `app/main.rs` (`menus`) | "?" no rodapé, 1 | 2 |
| M7 | Buscar um comando pelo nome | **não há** | não | não precisa | `ui/actions.rs` | "Comandos" no topo da barra lateral, 1 | 2 |
| M8 | Aviso de disco lento e progresso | 1 | mudo | falta | `ui/chrome.rs`, `host/iostats.rs` | 1 | 8 |
| M9 | Esconder, minimizar, ampliar, sair | 1 a 2 | não | não precisa | `app/main.rs` | igual | 8 |

## 2. As lacunas

A etapa entre parênteses é a que resolve. As da etapa 5 já têm comando ([ADR 0144](../adr/0144-stage-5-commands-of-the-rune-app-the-board-the-queue-and-int.md)); falta a tela.

### 2.1 Só por agente, arquivo ou terminal

| Lacuna | Linha | Etapa |
|---|---|---|
| Ler o card inteiro com um clique | Q2 | 5 |
| Marcar urgente; mudar pedido, dependências e modelo | Q5, Q6 | 5 |
| Registrar decisão; aceitar consequências | Q7, Q9 | 5 |
| Começar um card com a fila desligada | F1 | 5 |
| Parar o worker e devolver o card num gesto só | F3 | 5 |
| Integrar agora | I1 | 5 |
| Mudar as verificações do projeto; ler e registrar ADRs | I8, I9 | 5 |
| Limite de workers de cada máquina | F6 | 5 |
| Rodar, ver e mudar as tarefas do projeto | F8, F9 | 6 |
| Abrir e fechar abas do terminal | N3 | 6 |
| Responder comentário de design | Q12 | 6 |
| Abrir a porta de um servidor local | N13 | 6 |
| Pedir trabalho em outra sessão a partir desta | S6 | 3 |
| Esperar um PR a partir da conversa, e cancelar | C19 | 3 |
| Vagas de tarefas pesadas, verificações e núcleos | F7 | 7 |
| Intervalo dos avisos do orquestrador | J10 | 7 |
| Tirar todos os aparelhos; histórico; endereços do cliente web | X3, X4, X5 | 7 |
| Preparar uma máquina sem tela | X8 | 7 |
| Conectar a outro Moe na versão normal, e escolher onde a sessão roda | X7, P14 | 7 e 4 |
| Ajuda, lista de atalhos e busca de comandos | M6, M7 | 2 |
| Pedir um card a partir do quadro | Q3 | 5 |
| Comandos internos do programa (`--version`, `bench`, `hold`, `proto dump`) e variáveis de log | nenhuma | nenhuma: ficam no terminal |

As duas últimas linhas já foram decididas pelo orquestrador no card #1122. Q3 é o botão "Pedir trabalho", que escreve ao orquestrador: só ele cria
cards, como manda o [ADR 0007](../adr/0007-only-the-orchestrator-creates-cards.md). Os comandos internos são de quem desenvolve o Moe e não ganham
tela. Nenhuma lacuna ficou sem destino.

### 2.2 O protocolo não alcança

O app novo não pode chamar o Host direto, então cada *falta* das tabelas é trabalho da etapa daquela linha. Além disso:

| Lacuna | Etapa |
|---|---|
| `new_session` só funciona com o app aberto; numa máquina sem tela responde "não disponível" | 4 |
| `forward_port` só funciona se o serviço foi iniciado com essa opção | 6 |

#### O que só vale neste computador

O [ADR 0049](../adr/0049-remote-first-moe-a-daemon-core-one-gpui-client-native-and-wasm-and-a-versioned-protocol.md) (seção 7, item 12), mantido pelo
[ADR 0064](../adr/0064-a-paired-device-has-control-by-default-and-pairing-and-the-l.md) (item 2), proíbe cinco coisas (e o ADR 0141, mais uma) a qualquer aparelho pareado e ao
web, **mesmo com permissão de controle**, que é a padrão ao parear:

| Proibido de longe | Linhas |
|---|---|
| Gravar ajustes, inclusive os do projeto, das máquinas e das regras | S23, S24, S26 a S30, P11 (`/remember`), P15, F4 a F7, F9 a F11, I2 a I5, I8, J1 a J10, N6 (ligar), X1, X3, X5 a X8 |
| Integrar | I1 |
| Reiniciar o app | M4 |
| Cuidar de plugins (ligar, abrir a pasta, criar) | G2, G3 |
| Apagar sessão para sempre ([ADR 0141](../adr/0141-stage-2-commands-of-the-rune-app-one-host-path-a-reason-on-e.md)) | S11, S12 |
| Usar pasta fora dos projetos | S19, S20, R5, P13 (de longe, só pastas dentro de um projeto) |

Como cada etapa cumpre:

1. O comando novo dessas linhas entra em `need()` (`daemon/policy.rs`) como `LocalOnly`. O `match` não tem caso genérico, então o comando não compila
   sem essa escolha. O app novo local usa; o serviço recusa todo o resto.
2. A tela num aparelho ou no web mostra o controle **desligado, com o motivo**: "Só no computador onde o Moe roda". Ler o valor continua permitido.
3. Um teste por comando confere a recusa com as duas permissões, como já existe para `set_gate`.
4. S30: recolher e mostrar mais valem em qualquer lugar, só naquela tela; guardar a ordem, não.
5. **Mudar esta regra, mesmo para uma linha só, exige ADR novo.** Nenhuma etapa pode abrir exceção por conta própria.

O ADR 0064 também registra que `integrate`, `restart_app` e plugins nem existem no protocolo. Integrar entrou como `integrate_card`, `LocalOnly`: a
proibição continua igual, e o ADR 0144 registra que essa frase mudou. Os plugins entraram com o MOE-1105 (as telas) e o MOE-1224 (ligar,
abrir a pasta e criar), todos `LocalOnly`; ler a lista pede controle. `restart_app` ainda não entrou; a etapa que o criar deve fazer o mesmo. S27 também é só deste computador, porque troca o agente dos próximos workers, que é um ajuste.

Outros limites do ADR 0049 (seção 2): abrir no editor ou no Finder (S18, M5) e abrir artefato no navegador (C11) são só locais, e de longe oferece "copiar caminho"; o navegador (N9) não existe
no web, onde a porta abre numa aba; o Design (N12) fica desligado de longe, salvo se o FigCraft estiver na mesma máquina do Moe; telas de plugin (G1)
não aparecem de longe na primeira fase.

Um ponto para a etapa resolver com ADR, porque hoje a regra e o código não se encaixam bem: "sempre neste projeto" e "nunca" (P8) gravam uma regra de
permissão, e `answer_permission` é aceito de longe. Até lá, de longe, só responder desta vez. O `/remember` (P11) já nasceu só deste computador
([ADR 0143](../adr/0143-conversation-and-composer-commands-control-for-reads-too-fil.md)), e os comandos das etapas 3 e 4, leituras inclusive, pedem a permissão de controle.

### 2.3 Existe no app e não no web

O web faz de verdade: abrir sessão, ler, abrir ferramentas, enviar, mandar no meio do turno, anexar, abrir e baixar arquivos entregues, abrir o quadro e
mover card. Tudo marcado *mudo* aparece e não faz nada, sem explicar (`web/actions.rs`, funções vazias). O plano troca o web pelo mesmo código do
app novo na etapa 9, mas a causa se resolve antes: o comando entra no protocolo na etapa da tela.

**Ter comando não quer dizer valer no web.** As linhas da última coluna são só deste computador (seção 2.2): o comando nasce `LocalOnly`, e no web e em
outro aparelho o botão fica desligado, com o motivo. As demais passam a funcionar também de longe, conforme a permissão do aparelho.

| Grupo | Linhas | Etapa que cria o comando | Só neste computador |
|---|---|---|---|
| Criar, renomear, apagar, buscar, menus de sessão e projeto | S3 a S32 | 2 (S15: 4; S26 e S27: 5; S6: 3) | S18, S19, S20, S23, S24, S26, S27, S28, S29, S30 (guardar a ordem) |
| Voltar, editar, tentar de novo, procurar, artefatos, tarefas | C4 a C9, C11, C14, C15, C17 | 3 | C11 (abrir no navegador) |
| Parar, fila, modelo, modo, permissões, perguntas, `/` e `@` | P3, P5 a P18 | 4 | P13 (fora dos projetos), P15; P8 e P11 em parte |
| Quadro além de mover, Autopilot, conselho | Q2, Q5 a Q15, F1 a F6, F10, I1 a I9 | 5 (Q12: 6) | F4, F5, F6, F10, I1 a I5, I8 |
| Painéis e plugins | F8, F9, N1 a N13, G1 | 6 | F9, N6 (ligar); N9, N12 e G1 com os limites da seção 2.2 |
| Ajustes, grupo, conexões | F7, F11, G2, G3, J1 a J10, R2 a R5, X1 a X8 | 7 | F7, F11, G2, G3, J1 a J10 (ler pode), R5, X1, X3, X5 a X8 |
| Avisos e sistema | M3, M6, M7 | 2 | nenhuma |
| Bandeja, notificações, reinício e sistema | M1, M2, M4, M5, M8, M9 | 8 | M4, M5; bandeja e janela são de cada computador |

O mais grave no web de hoje é P8 e P9: a pessoa vê o agente esperando uma permissão e não consegue responder, embora `answer_permission` exista e o Host
já o atenda sem janela.

### 2.4 Mais de dois cliques hoje

| Operação | Linha | Hoje | Etapa |
|---|---|---|---|
| Migrar as sessões do projeto | S27 | 4 | 5 |
| Trocar branch | S25 | 3 | 2 |
| Branch base; limite de workers; agente de cada papel | S26, F5, F10 | 3 | 5 |
| Migrar uma sessão; trocar agente, modelo e esforço | S15, P6 | 3 | 4 |
| Abrir no editor; arquivadas; pôr projeto num grupo | S18, S14, S29 | 3 | 2 |
| Nível de detalhe | C17 | 3 | 3 |
| Mover card pelo menu; ligar a fila; parar e devolver; pacote; vigiar PR | Q4, F4, F3, Q10, Q13 | 3 | 5 |
| Agente de cada membro do conselho | I5 | 3 ou mais | 5 |
| Manter acordado, pela sessão | J3 | 3 | 7 |
| Contas dos agentes | J5 | 3 | 7 |

Também contam como escondidas, mesmo com dois cliques: o que só existe no clique direito (S23, S28), só ao passar o mouse (C3 a C7), só digitando
"/" ou "@" (P11, P12), só por atalho (C8) ou só com "detalhes" aberto (F4, F10).

### 2.5 Falha sem explicar

| O que acontece | Linha | Código | Etapa |
|---|---|---|---|
| Card recusado volta para a coluna antiga sem dizer por quê | Q4 | `app/orchestra/cards.rs` (`move_card_async`); o comando já responde o motivo | 5 |
| "Iniciar agora" recusado só fica no registro do card | F1 | `host/orchestra/queue.rs` (`queue_start`); `start_card` responde o motivo | 5 |
| Card de pacote solto na coluna errada não reage | Q10 | `ui/board_view.rs` | 5 |
| Clique em card sem worker não faz nada | Q2 | `ui/board_view.rs` | 5 |
| Sessão que não pode virar orquestradora não avisa; a que existia para sem perguntar | S16 | `host/orchestra/coordinator.rs` | 2 |
| Edição de sessão recusada volta atrás sem dizer | S7, S10, S11 | `app/app/optimistic.rs` | 2 |
| Pasta recusada ao criar projeto | S20 | `app/app/projects.rs` | 2 |
| Apagar sessão e tirar projeto sem confirmação | S11, S24 | `app/app/sessions.rs`, `app/app/projects.rs` | 2 |
| Copiar conversa não confirma | S9 | `app/app/sessions.rs` | 2 |
| Encerrar processo não mostra o resultado | N11 | `ui/taskmgr.rs` | 6 |
| Ação de plugin não devolve resposta | G1 | `ui/plugin.rs` | 6 |
| Reinício que falhou; pasta que não abriu | M4, M5 | `app/main.rs` | 8 |

Regra para o app novo: toda ação termina em **feito**, **recusado com motivo** ou **sem conexão**, no lugar onde a pessoa clicou. O `Load<T>` do plano já
cobre a leitura; falta o mesmo cuidado para a escrita, e ele entra na etapa 2, com a primeira ação.

## 3. Onde cada coisa mora no app novo

O lugar e a etapa de cada operação estão nas duas últimas colunas do mapa. Os padrões que mantêm tudo a dois cliques:

1. **Folha no lugar de submenu.** Um botão abre uma folha com todos os controles daquele assunto: "Equipe", "Fila", "Regras", "Modelo". Nunca submenu.
2. **O card abre.** Clicar num card sempre mostra o card. As ações dele ficam ali: Começar, Integrar, Decidir, Aceitar, Parar e devolver.
3. **Todo clique direito tem um botão ⋯ visível** com os mesmos itens.
4. **Todo ajuste aparece também onde ele age.** Um link leva direto à linha certa dos Ajustes.
5. **Controle indisponível fica visível, desligado e com o motivo** ("Este aparelho só pode ler", "Só no computador onde o Moe roda").
6. **Perigo pede confirmação, e o reversível oferece "Desfazer".** Confirmam: S11, S24, C5, Q9, I1, N11 (apagar worktree, encerrar), X3 e S16 quando
   já existe outro orquestrador.

| Etapa | O que ela entrega deste mapa |
|---|---|
| 2 | S1 a S5, S7 a S14, S16 a S25, S28 a S32, M3, M6, M7, o registro de ações (seção 5) |
| 3 | C1 a C19, S6 |
| 4 | P1 a P18, S15 |
| 5 | Q1 a Q11, Q13 a Q15, F1 a F6, F10, I1 a I9, S26, S27 |
| 6 | N1 a N13, G1, F8, F9, Q12 |
| 7 | J1 a J10, R1 a R5, X1 a X8, F7, F11, G2, G3 |
| 8 | M1, M2, M4, M5, M8, M9 |

## 4. Os fluxos do dia a dia

| Fluxo | Hoje, e onde a pessoa se perde | No app novo |
|---|---|---|
| **Abrir projeto** | "+" tem cinco itens parecidos (conversa, projeto, ideia, pasta, bot). Pasta recusada não diz nada. Remover e editar só no clique direito | "+" com três perguntas claras: conversar, abrir pasta, criar algo novo. Abriu, o orquestrador já espera o pedido. De longe, só os projetos que já estão na lista |
| **Pedir trabalho** | No quadro não há como pedir; é preciso saber que se fala com o orquestrador, em outra tela | "Pedir trabalho" no quadro abre o texto ali mesmo e manda ao orquestrador. O card nasce à vista |
| **Acompanhar** | Clicar no card abre a conversa do worker, ou nada. Para saber o porquê, é preciso ler a conversa toda | O card abre com pedido, último passo, tarefa rodando e registro. A sessão fica a mais um clique |
| **Responder** | A pergunta mora na conversa do worker; quem está no quadro vê "precisa de você" sem a pergunta. No web não dá para responder | A pergunta aparece no card e na conversa, com os mesmos botões, em qualquer aparelho com permissão |
| **Revisar** | Mudanças, consequências e design ficam em três lugares. Aceitar as consequências não tem botão | O card pronto mostra os três juntos, com "Aceitar" e "Pedir ajuste" |
| **Integrar** | Só ligando o Autopilot ou pedindo a um agente | "Integrar" no card pronto, no computador onde o Moe roda. Se há trava, o botão diz qual é; de longe, ele fica desligado e diz por quê |
| **Resolver falha** | O card volta para "em andamento" e o motivo está no registro, que não se lê. Várias recusas só vão ao log | O card mostra a verificação que falhou, o trecho que importa, "Tentar de novo" e "Mandar ao agente" |
| **Trocar de máquina** | Três ideias parecidas: onde a sessão roda, onde as tarefas rodam e outro Moe; uma parte só existe em versão de desenvolvimento | Uma folha "Onde roda" com duas linhas, sessão e tarefas, cada máquina com o estado, e "Adicionar máquina". De longe, só leitura para as tarefas e as máquinas |

## 5. Registro único de ações

Uma lista só, em `moe-rune`, da qual saem menus, busca de comandos, atalhos e ajuda. Nenhuma tela escreve rótulo, atalho ou ajuda por conta própria.

```rust
pub struct Acao {
    pub id: &'static str,             // "card.integrar": estável, é também a chave do texto e da ajuda
    pub area: Area,                   // Sessoes, Conversa, Compositor, Quadro, ...
    pub lugares: &'static [Lugar],    // onde aparece, com os cliques: Lugar::Card { cliques: 1 }
    pub atalho: Atalhos,              // mac e outros; pode ser vazio
    pub risco: Risco,                 // Nenhum, Desfaz, Confirma
    pub comando: Option<&'static str>, // tipo do moe-proto; None = só mexe na tela
    pub alcance: Alcance,             // QualquerAparelho ou SoNesteComputador (seção 2.2)
    pub disponivel: fn(&Contexto) -> Result<(), Motivo>, // desligado sempre tem motivo
    pub executar: fn(&Contexto) -> Efeito,
}
```

- Os textos ficam no Fluent, pela `id`: `acao-card-integrar` (nome) e `acao-card-integrar-ajuda` (uma frase).
- Quem desenha pede "as ações deste lugar neste contexto". O mesmo item serve ao botão, ao ⋯ e ao clique direito.
- Entra na **etapa 2**, com as ações daquela etapa. As seguintes só acrescentam linhas.

O teste falha quando:

1. uma ação não tem lugar na tela, ou o menor caminho passa de 2 cliques;
2. falta nome ou ajuda em algum idioma;
3. dois atalhos iguais valem no mesmo lugar, ou um atalho existe num sistema e falta no outro sem justificativa;
4. um item de `Command::KINDS` não é usado por nenhuma ação nem está numa lista curta de exceções com motivo (`ping`, leitura, pedaços de envio);
5. uma ação que apaga tem risco `Nenhum`;
6. o `alcance` não bate com `need()` do serviço: `LocalOnly` lá é `SoNesteComputador` aqui, e vice-versa.

O número de cliques é declarado, então o teste sozinho acreditaria em quem declarou. A prova é a tela headless do plano: para cada lugar, ela segue o
caminho e confere que o item existe na árvore de elementos.

## Como a contagem foi conferida

As listas saem do código, não da memória. Na raiz do repositório:

```sh
python3 - <<'PY'
import re
ler = lambda p: open(p, encoding="utf-8").read()
doc = ler("docs/research/moe-actions-map.md")
cmd = ler("crates/moe-proto/src/command.rs")
kinds = set(re.findall(r'Command::\w+(?:\s*\{[^}]*\})?\s*=>\s*"(\w+)"', cmd))
mcp = ler("crates/moe-mcp/src/lib.rs")
tools = set(re.findall(r'^\s*\{?\s*"name": "(\w+)"', mcp[mcp.index("pub fn tools"):], re.M))
shell = ler("crates/moe-ui/src/shell.rs")
acts = re.findall(r"^    fn (\w+)", shell[shell.index("pub trait ShellActions"):shell.index("pub trait ShellReads")], re.M)
mapa, anexos = doc.split("\n## Anexo A: ", 1)
a, resto = anexos.split("\n## Anexo B: ", 1)
b, c = resto.split("\n## Anexo C: ", 1)
linhas = set(re.findall(r"^\| ([A-Z]\d+) \|", mapa, re.M))
lista = set(re.findall(r'"(\w+)"', cmd[cmd.index("const KINDS"):].split("];", 1)[0]))
print("KINDS igual a kind():", lista == kinds)
print(len(kinds), "comandos; faltam:", sorted(k for k in kinds if f"`{k}`" not in mapa or f"`{k}`" not in a))
print(len(tools), "ferramentas; faltam:", sorted(t for t in tools if f"`mcp:{t}`" not in mapa or f"`{t}`" not in b))
print(len(acts), "ações; faltam:", sorted(x for x in acts if f"`{x}`" not in c))
print(len(linhas), "linhas; anexos citam linha que não existe:", sorted(set(re.findall(r"\b([SCPQFINGJRXM]\d+)\b", anexos)) - linhas))
PY
```

Resultado em 2026-12-25: `Command::KINDS` igual aos nomes de `kind()`; **149** comandos, **32** ferramentas, **191** ações e **152** linhas no mapa.
Dos comandos, faltam só os que outros cards criaram depois da etapa 5: `find_mentions`, `get_github_board`, `set_github_board`, `preview_github_board`, `set_card_public`; das ações, `host_request`. A lista de ferramentas é a de `tools()`; o Host ainda aceita `spawn_task`, um nome antigo de `start_session` que não aparece nela.

Limites: a contagem de cliques e o que é *mudo* no web vêm da leitura das telas e das funções vazias de `web/actions.rs`, sem abrir o app. Os
19 tipos de evento do protocolo não estão no mapa, porque avisam e não são ações. As 141 leituras de `ShellReads` também não.

## Anexo A: comandos do protocolo

| Comando | Linha |
|---|---|
| `list_projects` | S1 |
| `list_sessions` | S1, S14 |
| `get_session` | S2, P16, N7, R3 |
| `get_transcript_page` | C1 |
| `get_session_digest` | S3 |
| `search_sessions` | S13, S14 |
| `board_snapshot` | Q1 |
| `get_card` | C14, Q2, Q8, I7 |
| `get_blob` | C12, C13 |
| `list_dir` | P12 |
| `export_session` | S9 |
| `list_branches` | S25 |
| `list_notices` | M3 |
| `new_session` | S4, S5, P13 |
| `send` | P1, Q3, Q15, N5, R1 |
| `steer` | P2 |
| `cancel` | P3 |
| `answer_permission` | P8, P9, P10 |
| `stop` | S17, S22, F3, N11 |
| `archive` | S10, S12 |
| `rename_session` | S7 |
| `fork_session` | S8 |
| `delete_sessions` | S11, S12 |
| `move_session` | S30 |
| `promote_orchestrator` | S16 |
| `open_folder` | S18 |
| `add_project` | S19 |
| `new_project` | S20 |
| `start_orchestrator` | S21 |
| `edit_project` | S23 |
| `remove_project` | S24 |
| `switch_branch` | S25 |
| `edit_sidebar` | S28, S29, S30 |
| `dismiss_notice` | M3 |
| `act_notice` | M3 |
| `upload_blob` | P4 |
| `upload_file` | P4 |
| `upload_chunk` | P4 |
| `upload_finish` | P4 |
| `move_card` | Q4, I7 |
| `decide_card` | Q7 |
| `acknowledge_consequences` | Q9 |
| `set_autopilot` | I2 |
| `set_gate` | I3 |
| `set_fsd` | I4 |
| `set_council_pick` | I5 |
| `council_overturn` | P10, I6 |
| `term_open` | N3 |
| `term_input` | N2 |
| `term_resize` | N2 |
| `term_close` | N3 |
| `open_stream` | N2, N13 |
| `close_stream` | N2 |
| `stream_credit` | N2 |
| `forward_port` | N9, N13 |
| `unforward_port` | N13 |
| `list_devices` | X2 |
| `revoke_device` | X2 |
| `grant_scope` | X2 |
| `ping` | X7 |
| `get_card_log` | Q2, I7 |
| `edit_card` | Q5, Q6 |
| `create_bundle` | Q10 |
| `edit_bundle` | Q10 |
| `list_design_frames` | Q11 |
| `link_design` | Q11 |
| `mark_design_seen` | Q11 |
| `list_watchers` | Q13 |
| `watch_pr` | Q13 |
| `pause_watcher` | Q13 |
| `remove_watcher` | Q13 |
| `get_board_settings` | F4, F5, F6, F10, I2 a I5 |
| `start_card` | F1 |
| `queue_card` | F2 |
| `stop_card` | F3 |
| `set_start_queue` | F4 |
| `set_worker_limit` | F5 |
| `set_global_worker_limit` | F6 |
| `set_team_pick` | F10 |
| `integrate_card` | I1 |
| `list_council_decisions` | I6 |
| `get_project_rules` | I8 |
| `set_project_rules` | I8 |
| `list_adrs` | I9 |
| `get_adr` | I9 |
| `set_base_branch` | S26 |
| `migrate_sessions` | S27 |
| `get_composer` | C19, P5, P6, P7, P11, P17 |
| `find_in_session` | C8 |
| `list_tasks` | C15, P18, N10 |
| `read_task_output` | C15, N10 |
| `list_places` | P14, P15 |
| `symbol_map` | P11 |
| `fork_session_at` | C4 |
| `rewind_session` | C5 |
| `retry_message` | C6 |
| `edit_message` | C7 |
| `open_artifact` | C11 |
| `cancel_task` | C15, P18, N10 |
| `cancel_watch` | C19 |
| `act_on_queued` | P5 |
| `set_session_model` | P6 |
| `set_perm_mode` | P7 |
| `clear_session` | P11 |
| `remember_rule` | P11 |
| `set_task_place` | P15 |
| `send_suggestion` | P17 |
| `wake_session` | P17 |
| `migrate_session` | S15 |
| `list_machine_workers` | F6 |
| `list_engines` | F10, I5, S27 |
| `set_machine_worker_limit` | F6 |
| `list_term_tabs` | N3 |
| `read_term` | N2 |
| `open_task_terminal` | P18, N3, N10 |
| `list_project_tasks` | F8, F9 |
| `run_task` | F8 |
| `set_project_tasks` | F9 |
| `get_changes` | N4 |
| `get_file_diff` | N4 |
| `stage_changes` | N4 |
| `commit_changes` | N4 |
| `push_changes` | N4 |
| `get_pull_request_page` | N4 |
| `review_changes` | N5 |
| `get_blast_radius` | N6 |
| `set_blast_radius` | N6 |
| `get_machine_use` | N11 |
| `measure_disk` | N11 |
| `end_process` | N11 |
| `remove_worktree` | N11 |
| `get_design` | N12 |
| `render_design` | N12 |
| `get_design_layers` | N12 |
| `pick_design_layer` | N12 |
| `add_design_comment` | N12 |
| `reply_design_comment` | Q12, N12 |
| `resolve_design_comment` | N12 |
| `preview_design` | N12 |
| `get_plugin_ui` | G1 |
| `get_plugin_view` | G1 |
| `run_plugin_action` | G1 |
| `press_agent_band` | G1 |
| `get_side_chat` | N8 |
| `send_side_chat` | N8 |
| `get_preferences` | J1 a J6, J8 a J10, X6 |
| `set_preference` | F7, J1 a J5, J9, J10, X6 |
| `list_accounts` | J5 |
| `edit_accounts` | J5 |
| `edit_bots` | J6 |
| `edit_permissions` | J8 |
| `list_rule_files` | J7 |
| `get_rule_file` | J7 |
| `set_rule_file` | J7 |
| `get_remote_access` | X1, X5 |
| `set_remote_access` | X1 |
| `pair_device` | X1 |
| `stop_pairing` | X1 |
| `revoke_all_devices` | X3 |
| `list_device_history` | X4 |
| `set_web_access` | X5 |
| `list_connections` | X7 |
| `edit_connections` | X7 |
| `test_connection` | X7 |
| `list_machines` | F7, F11 |
| `edit_machines` | F11 |
| `set_machine_slots` | F11 |
| `test_machine` | F11 |
| `get_machine_setup` | X8 |
| `list_plugins` | G2 |
| `set_plugin_enabled` | G2 |
| `open_plugins_folder` | G3 |
| `create_plugin` | G3 |
| `get_group` | R3 |
| `reply_in_group` | R2 |
| `start_chat` | R1, R4 |
| `plan_project` | R5 |
| `create_project` | R5 |
| `get_project_setup` | R5 |

## Anexo B: ferramentas do Host para agentes

| Ferramenta | Linha |
|---|---|
| `list_sessions` | S1 |
| `get_session` | S2 |
| `start_session` | S4, S6 |
| `send_message` | P1 |
| `chat_reply` | P12, R1 |
| `stop_session` | S17, S22, F3 |
| `dismiss_task` | C16 |
| `run_task` | C15, F8 |
| `watch_pr` | C19, Q13 |
| `update_plan` | C10 |
| `mark_chapter` | C10 |
| `artifact` | C11 |
| `present_files` | C13 |
| `snapshot_ui` | C12 |
| `board_list` | Q1, Q2 |
| `board_add` | Q3, Q5 |
| `board_bundle` | Q10 |
| `board_link_design` | Q11 |
| `board_design_reply` | Q12 |
| `board_move` | Q4, Q6, F2 |
| `board_decide` | Q7 |
| `spawn_worker` | F1 |
| `adr` | I9 |
| `set_base_branch` | S26 |
| `integrate` | I1 |
| `run_in_terminal` | N2 |
| `read_terminal` | N2 |
| `open_terminal_tab` | N3 |
| `list_terminal_tabs` | N3 |
| `stop_terminal_tab` | N3 |
| `restart_app` | M4 |
| `wrap_up` | C16 |

## Anexo C: ações da interface de hoje (`ShellActions`)

Cada uma aparece na linha principal; ajustes genéricos (`set_setting…`) servem a várias.

| Linha | Ações |
|---|---|
| S1 | `sync_open_session_mirror`, `archived_load_more` |
| S2 | `select_session`, `click_session` |
| S4 | `new_session`, `new_chat_with_bot` |
| S5 | `new_in` |
| S7 | `start_rename` |
| S8 | `fork` |
| S9 | `share` |
| S10 | `archive_via_client`, `archive` |
| S11 | `delete_sessions`, `delete_current` |
| S12 | `clear_session_selection`, `session_menu` |
| S13 | `open_search_hit` |
| S14 | `toggle_archived` |
| S15 | `composer_migrate` |
| S18 | `open_in` |
| S19 | `pick_folder` |
| S20 | `new_project` |
| S21 | `select_project`, `start_orchestrator` |
| S23 | `rename_project`, `pick_project_icon`, `set_project_icon`, `project_menu` |
| S29 | `edit_layout` |
| S30 | `move_session`, `toggle_project`, `toggle_agents_open`, `toggle_worktrees_shown` |
| S31 | `toggle_sidebar`, `go` |
| S32 | `set_tab` |
| C1 | `ask_older`, `apply_restore_scroll`, `note_scroll` |
| C2 | `toggle_open` |
| C3 | `copy_last` |
| C4 | `fork_at` |
| C5 | `perform_rewind` |
| C6 | `retry` |
| C7 | `edit_message` |
| C8 | `recompute_chat_find`, `step_chat_find`, `close_chat_find`, `open_chat_find` |
| C9 | `jump_to_latest` |
| C11 | `show_artifact` |
| C13 | `present_probe`, `present_open`, `present_download` |
| C14 | `open_card_ref` |
| C15 | `task_cancel`, `task_open_terminal` |
| C17 | `set_view_mode` |
| P1 | `fill_composer`, `composer_submit`, `composer_key`, `composer_props`, `focus_composer` |
| P3 | `composer_stop`, `stop` |
| P4 | `composer_pick_images`, `composer_attach_paths`, `composer_paste`, `composer_remove_image`, `composer_remove_file` |
| P5 | `queue_action` |
| P6 | `composer_set_agent`, `composer_set_choice` |
| P7 | `composer_set_mode` |
| P8 | `ask_answer_rule` |
| P9 | `ask_answer`, `ask_pick`, `ask_step` |
| P10 | `ask_overrule` |
| P11 | `composer_slash_pick`, `composer_slash_close` |
| P13 | `composer_pick_folder` |
| P14 | `composer_pick_machine`, `composer_add_machine` |
| P15 | `composer_pick_task_machine` |
| P16 | `composer_ring_open` |
| P17 | `send_suggestion`, `composer_wake` |
| Q1 | `open_board`, `board_cards`, `open_current_board` |
| Q2 | `card_tooltip`, `board_act` |
| Q4 | `board_move_card` |
| Q11 | `design_pick_open`, `design_link`, `design_seen`, `add_design_ref` |
| Q13 | `watcher_toggle_panel`, `watcher_pause`, `watcher_remove`, `watcher_add` |
| Q14 | `toggle_board_details`, `toggle_paused_lane` |
| Q15 | `board_open_orchestrator` |
| I2 | `open_autopilot_dialog` |
| I6 | `council_overturn_decision` |
| N1 | `layout_mut`, `save_layout`, `toggle_pane`, `place_pane`, `toggle_side_area` |
| N2 | `term_prepare`, `term_key` |
| N3 | `term_select` |
| N4 | `changes_scope`, `changes_refresh`, `run_git_action`, `commit_changes` |
| N5 | `send_review` |
| N6 | `open_blast_radius` |
| N7 | `toggle_inspector` |
| N9 | `browser_prepare`, `browser_nav`, `browser_pick`, `browser_place`, `hide_browser` |
| N11 | `res_start`, `res_measure`, `res_measure_builds`, `res_kill`, `res_stop_session`, `res_remove_worktree`, `reveal_item` |
| N12 | `design_open_ref`, `design_compare`, `design_refresh`, `design_drop_source`, `design_render`, `design_layers`, `design_pick`, `design_comment`, `design_preview`, `design_set_thumb_h`, `design_to_composer` |
| G1 | `show_plugin_view`, `toggle_plugin_view`, `plugin_action`, `agent_ui_press` |
| G2 | `settings_plugin_enabled` |
| G3 | `settings_open_plugins_dir` |
| J1 | `open_settings`, `settings_probe`, `settings_seen`, `settings_native_item` |
| J2 | `toggle_lang` |
| J3 | `set_keep_awake_mode` |
| J4 | `set_setting`, `set_setting_flag`, `set_setting_text`, `set_setting_text_in` |
| J5 | `settings_add_profile`, `settings_sign_in`, `settings_remove_profile` |
| J6 | `settings_bot_add`, `settings_bot_delete` |
| J7 | `settings_rule_save` |
| J8 | `settings_set_perm_rules` |
| R1 | `group_row` |
| R2 | `start_reply`, `cancel_reply` |
| R3 | `open_participant_session` |
| R5 | `open_create`, `create_example`, `create_see_plan`, `create_edit_idea`, `create_change_parent`, `create_confirm`, `setup_act`, `setup_stop`, `setup_copy`, `setup_confirm`, `create_open_board` |
| M3 | `dismiss_toast`, `app_toast_action` |
| M8 | `dismiss_progress`, `progress_pop_set`, `slow_io_pop_set` |
| nenhuma: uso interno do desenho | `ui_mut`, `begin_frame` |
