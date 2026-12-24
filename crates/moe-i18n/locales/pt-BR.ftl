# Moe — Português (Brasil)

composer-placeholder = Descreva uma tarefa ou faça uma pergunta
pick-folder = Escolha a pasta do projeto
attach = Anexar arquivos ou imagens (⇧⌘A)
loading-conversation = Carregando a conversa…
chat-older = Carregando mensagens anteriores…
connect-hint = Se o agente pedir login, rode ele uma vez no terminal (claude, codex ou agy) e tente de novo.
untitled = Nova sessão
new-session = Nova sessão
new-project = Novo projeto
m-new-project = Novo Projeto
sessions = Sessões
hero-title = O que vamos produzir hoje?
sug-build = Arrumar o build e mostrar passando
sug-review = Revisar minhas mudanças não commitadas
sug-audit = Auditar o repo atrás de bugs e código morto
sug-feature = Planejar e construir a próxima feature
connecting = Iniciando { $name }…
working = Trabalhando… { $secs }
worked-for = Trabalhou por { $secs }
steps = { $done }/{ $total } etapas
tool-failed = Falhou
tool-input = Entrada
tool-expand = Ampliar
tool-output = Saída
tool-no-output = Sem saída
tool-waiting = Aguardando o resultado
# An MCP tool row, as Claude says it; label is "server: tool".
mcp-used = Usou { $label }
mcp-using = Usando { $label }
mcp-use-failed = Falha ao usar { $label }
plan = Plano
ask-next = Próximo
ask-submit = Enviar
ask-skip = Pular
ask-other = Outro
ask-other-placeholder = Digite sua própria resposta aqui
ask-of = { $position } de { $count }
ask-prev-q = Mostrar pergunta anterior
ask-next-q = Mostrar próxima pergunta
ask-skipped = Ignorado
ask-dismiss = Dispensar pergunta
band-more = Mais opções
u-send = Enviar
queue-send = Enviar ao turno atual · ⌘↵ para enfileirar
queue-images = { $n ->
    [one] [Imagem]
   *[other] [{ $n } imagens]
    }
image-loading = Carregando imagem…
image-failed = Imagem indisponível
queue-label = Na fila
queue-joining = Entrando no turno
queue-edit = Editar
queue-edit-tip = Voltar para o campo de mensagem
queue-now = Enviar agora
queue-now-tip = Enviar para o turno atual
queue-remove = Apagar
queue-remove-tip = Apagar esta mensagem da fila
queue-change-failed = Não foi possível alterar a mensagem. Ela pode já estar a caminho.
queue-take-back-failed = Não foi possível retirar a mensagem. Pressione Parar ou Esc novamente para interromper o turno.
chat-latest = Ir para o fim da conversa
ask-unanswered = A pergunta { $n } não foi respondida
ask-choose = Escolha uma opção ou pule esta pergunta
permission = Permissão
orch-send = Enviar
orch-done = Orquestrador: verificado, pronto.
orch-fix = Orquestrador: corrigir agora — { $what }
orch-verify = Orquestrador: arquivos mudaram sem checagem — verificando antes de dar por pronto.
orch-next = Orquestrador: próxima etapa ({ $done }/{ $total }) — { $step }
orch-resume = Orquestrador: cortado no meio — retomando.
orch-loop = Orquestrador: parou — "{ $what }" falhou { $n } vezes. Precisa de você.
orch-limit = Orquestrador: limite de rodadas. Envie a sugestão pra continuar.
orch-cancelled = Orquestrador: você parou este turno.
orch-refused = Orquestrador: o agente recusou. Reformule ou troque de agente.
lvl-off = Sem orquestrador
lvl-lite = Sugere o próximo passo; você envia
lvl-full = Envia os próximos passos sozinho (até 6 rodadas)
lvl-ultra = Até 20 rodadas e aprova pedidos "permitir uma vez"
st-tokens = tokens
st-turns = { $n ->
    [one] 1 turno
   *[other] { $n } turnos
    }
m-new = Nova Sessão
m-open-folder = Abrir Pasta…
m-attach = Anexar Imagens…
m-stop = Parar
m-copy-last = Copiar Última Resposta
m-quit = Sair do Moe
m-hide = Ocultar Moe
m-hide-others = Ocultar Outros
m-show-all = Mostrar Tudo
m-file = Arquivo
m-edit = Editar
m-view = Visualizar
m-undo = Desfazer
m-redo = Refazer
m-cut = Recortar
m-copy = Copiar
m-paste = Colar
m-select-all = Selecionar Tudo
m-lang = Trocar Idioma
m-focus = Focar no Campo
projects = Projetos
add-project = Adicionar pasta de projeto
lvl-name-off = Orquestrador off
lvl-name-lite = Sugere
lvl-name-full = Auto
lvl-name-ultra = Ultra
settings = Configurações
overview = Visão geral
env = Ambiente
this-computer = Este computador
machine-where = Onde a sessão roda
machine-tasks-where = Onde as tarefas e os testes deste projeto rodam
machine-tasks-on = Tarefas em { $machine }
machine-add = Adicionar máquina…
machine-connected = conectado
machine-connecting = conectando
machine-disconnected = desconectado
upload-progress = { $sent } de { $total } · parte { $part } de { $parts }
upload-sent = { $size } · enviado
upload-cap = até { $size } por arquivo
web-scope-control = Controle
web-scope-read = Leitura
web-host-up = conectado a { $host }
web-host-down = sem conexão com { $host }
review = Revisão
subagents = Subagentes · { $n }
subagents-more = Mais · { $n }
subagents-less = Menos
subagent-steps = Passos · { $n }
agents-more = Mais · { $n } { $n ->
    [one] agente
   *[other] agentes
    }
agents-less = Menos agentes
thinking = Pensando…
hero-sub-in = Em { $name }. Descreva abaixo o resultado que você quer.
wt-hidden = Ocultando { $n } worktrees descobertas
wt-showing = { $n } worktrees descobertas
pick-agent = Agente
pick-model = Modelo
pick-effort = Esforço
boot = Iniciando…
boot-plugin = Carregando o plugin { $name }…
plugins-loading = Carregando plugins…
set-title = Ajustes
set-sec-app = Moe
set-sec-agents = Agentes e extensões
set-sec-access = Acesso e segurança
set-work = Trabalho
set-engines = Agentes
set-search = Buscar…
set-bots-page = Bots
set-connections = Conexões
set-grp-look = Aparência e idioma
set-grp-system = Sistema
set-grp-chat = Conversa
set-grp-flow = Cards e piloto automático
set-general = Geral
set-about = Sobre
set-appearance = Aparência
set-appearance-system = Sistema
set-appearance-light = Claro
set-appearance-dark = Escuro
set-chat-style = Estilo
set-chat-style-hint = Como o chat de uma sessão é desenhado. O Antigravity é mais arredondado e espaçoso; o comportamento é o mesmo.
set-chat-style-claude = Claude
set-chat-style-antigravity = Antigravity
set-tasks-full = Linha de tarefas completa
set-tasks-full-hint = Embaixo da caixa de mensagem, o item de tarefas escreve todas as filas numa linha, que pode ser cortada. Desligado, ele é curto: a tarefa principal e os quadradinhos de vagas.
set-language = Idioma
set-group-column = Coluna de grupos
set-group-column-hint = Mostra um ícone por grupo de projetos à esquerda da barra lateral. Clique num ícone para ver só aquele grupo.
set-orchestrator = Orquestrador
set-thinking = Manter o raciocínio aberto
set-thinking-hint = O raciocínio continua aberto depois que a resposta termina.
set-notifications = Notificações
set-notifications-hint = Uma notificação e um selo no Dock quando algo termina ou precisa de você.
set-push = Push no celular (ntfy)
set-push-hint = Desligado enquanto vazio. Envia só "MOE-7 título curto — precisa de você" (o código do card, com as letras do projeto, e o título, cortados em 60 caracteres) quando um card precisa de você, e uma linha por dia com quantos foram entregues; nunca spec, código ou notas.
set-push-placeholder = https://ntfy.sh/seu-topico-longo-e-aleatorio
set-push-warning = Quem souber o tópico de um ntfy.sh público consegue ler: use um tópico longo e aleatório ou o seu próprio servidor ntfy. Este endereço é guardado como segredo e nunca vai para o log.
set-push-saved = Salvo.
set-push-bad-shape = Use um endereço como https://ntfy.sh/seu-topico.
set-push-bad-http = Use https; http puro só para um servidor na sua rede (localhost, 192.168.x.x, 10.x.x.x, .local).
set-plugins = Plugins
set-plugins-hint = Cada plugin roda isolado e só faz o que as permissões dele deixam.
set-builtin = embutido
set-plugin-error = Falhou ao carregar
set-permissions = permissões:
set-open-plugins = Abrir pasta de plugins
set-new-plugin = Novo plugin: npx moe-plugin new <nome> (plugins/sdk)
set-agents = Agentes
set-agents-hint = Os agentes instalados neste computador e as contas conectadas a eles.
m-settings = Configurações…
thought = Pensou
sidebar = Barra lateral
context-title = Contexto
effort-low = Baixo
effort-medium = Médio
effort-high = Alto
effort-xhigh = Extra alto
effort-max = Máximo
effort-minimal = Mínimo
effort-none = Nenhum
set-thinking-display = Raciocínio do Claude
set-thinking-display-hint = Quanto do raciocínio o Claude mostra. Vale para novas conversas.
thinking-summarized = Resumido
thinking-highlights = Destaques
thinking-omitted = Oculto
m-open-in = Abrir em
m-rename = Mudar o nome
m-fork = Bifurcar
m-share = Copiar como Markdown
m-keep-awake = Manter o Mac acordado
m-keep-awake-hint = Manter o Mac acordado
m-keep-awake-on = { $n ->
    [one] Mantendo o Mac acordado: 1 agente trabalhando
   *[other] Mantendo o Mac acordado: { $n } agentes trabalhando
    }
keep-awake-off = Desligado
keep-awake-while_agents_run = Enquanto agentes rodam
keep-awake-always = Sempre
set-keep-awake = Manter o Mac acordado
set-keep-awake-hint = Mantém o Mac acordado enquanto agentes trabalham e deixa dormir logo depois.
m-archive = Arquivar
m-delete = Apagar
view-normal = Normal
view-thinking = Pensamento
view-verbose = Detalhada
finder = Finder
terminal = Terminal
connectors = Conectores
connectors-n = { $n } servidores
changes = Alterações
files-n = { $n } arquivos
commit-changes = Fazer commit das alterações
archived = Arquivadas
search-archived-ph = Buscar arquivadas…
lane-older = { $n } cards mais antigos não exibidos
archived-n = Arquivadas · { $n }
art-markdown = Documento
art-chart = Gráfico
art-svg = Diagrama
art-diff = Diff
art-code = Código
art-html = HTML
art-mermaid = Mermaid
art-bad-chart = Não deu pra ler o JSON deste gráfico.
art-open-browser = Abrir no navegador
act-copy-content = Copiar
artifacts-n = Artefatos · { $n }
sum-ran = { $n ->
    [one] executou { $n } comando
   *[other] executou { $n } comandos
    }
sum-read = { $n ->
    [one] leu { $n } arquivo
   *[other] leu { $n } arquivos
    }
sum-edited = { $n ->
    [one] editou { $n } arquivo
   *[other] editou { $n } arquivos
    }
sum-created = { $n ->
    [one] criou { $n } arquivo
   *[other] criou { $n } arquivos
    }
sum-searched = pesquisou no código
sum-fetched = { $n ->
    [one] buscou { $n } página
   *[other] buscou { $n } páginas
    }
sum-agents = { $n ->
    [one] executou { $n } subagente
   *[other] executou { $n } subagentes
    }
sum-used = { $n ->
    [one] usou { $name }
   *[other] usou { $name } { $n } vezes
    }
sum-other = { $n ->
    [one] usou { $n } ferramenta
   *[other] usou { $n } ferramentas
    }
sum-more = { $n ->
    [one] e mais { $n } etapa
   *[other] e mais { $n } etapas
    }
sum-failed = { $n } com falha
perm-default = Manual
perm-acceptEdits = Aceitar edições
perm-plan = Planejamento
perm-auto = Automático
perm-bypassPermissions = Ignorar permissões
ago = Há { $t }
u-fork = Bifurcar a partir daqui
u-retry = Tentar de novo
u-edit = Editar
u-copy = Copiar
verb-read = Leu
verb-read-live = Lendo
verb-read-failed = Falha ao ler
verb-edited = Editou
verb-edited-live = Editando
verb-edited-failed = Falha ao editar
verb-ran = Executou
verb-ran-live = Executando
verb-ran-failed = Falha ao executar
verb-agent = Executou subagente
verb-agent-live = Executando subagente
verb-agent-failed = Falha ao executar o subagente
verb-searched = Buscou
verb-searched-live = Buscando
verb-searched-failed = Falha ao buscar
verb-fetched = Abriu a página
verb-fetched-live = Abrindo a página
verb-fetched-failed = Falha ao abrir a página
verb-websearched = Buscou na web
verb-websearched-live = Buscando na web
verb-websearched-failed = Falha ao buscar na web
thought-for = Pensou por { $time }
thought-time-s = { $s }s
thought-time-ms = { $m }min { $s }s
m-go = Ir
m-back = Voltar
m-forward = Avançar
m-window = Janela
m-minimize = Minimizar
m-zoom = Zoom
m-help = Ajuda
m-logs = Abrir Logs
m-plugins-dir = Abrir Pasta de Plugins
compacting = Compactando sessão…
compacting-idle = Compactando sessão ociosa…
compacted = Sessão compactada
compacted-from = Sessão compactada · de { $tokens } tokens
compacted-saved = Sessão compactada · economizou { $tokens } tokens
compacted-idle = Compactada enquanto ociosa
compacted-idle-from = Compactada enquanto ociosa · de { $tokens } tokens
compacted-idle-saved = Compactada enquanto ociosa · economizou { $tokens } tokens
idle-compact-label = Compactação ociosa
idle-compact-in = em { $t }
idle-compact-soon = em instantes
idle-compact-running = compactando…
idle-compact-at = a partir de { $tokens }
idle-compact-near-limit = pausada (limite)
idle-compact-done = concluída
idle-compact-off = desativada
mode = Modo
perm-auto-d = O Claude gerencia decisões de permissão
perm-default-d = Sempre perguntar antes de fazer alterações
perm-acceptEdits-d = Aceitar todas as edições automaticamente
perm-plan-d = Criar um plano antes de fazer alterações
perm-bypassPermissions-d = Aceita todas as permissões
m-unarchive = Desarquivar
board = Quadro
board-wip = { $n }/{ $max } trabalhando{ $waiting ->
        [0] {""}
       *[other] {" · "}{ $waiting } esperando você
    }{ $gates ->
        [0] {""}
       *[other] {" · "}gates { $gates }/{ $gates_max }
    }
board-machine = máquina { $n }/{ $max }{ $waiting ->
        [0] {""}
       *[other] {" · "}{ $waiting } na fila
    }
board-machine-workers = { $machine } { $n }/{ $max } workers{ $waiting ->
        [0] {""}
       *[other] {" · "}{ $waiting } esperando vaga
    }
card-heavy-place = máquina { $n }
card-holds-slot = Prende uma vaga
orch-start = Ligar orquestrador
orch-open = Abrir orquestrador
orch-session = Orquestrador · { $name }
lane-inbox = Entrada
lane-building = Fazendo
lane-validating = Verificando
lane-needs_you = Precisa de você
lane-paused = Pausado
lane-ready = Pronto pra integrar
lane-done = Feito
card-orchestrator = Orquestrador fazendo
badge-review = Revisão
badge-integrating = Integrando
badge-failed = Voltou pra construção
card-urgent = Urgente
card-waits-for = Espera { $deps }
card-attempt = tentativa { $n }
card-queue-place = fila { $n }
card-queue-now = Iniciar agora
card-queue-next = Próximo da fila
card-queue-end = Fim da fila
consequences-low = Baixo
consequences-medium = Médio
consequences-high = Alto
consequences-tip = Consequências: quem é afetado e quanto atrito esta mudança cria. Clique para expandir.
consequences-title = Consequências
consequences-affected = Quem é afetado
consequences-friction = Atrito (0–5)
consequences-mitigations = Mitigações
consequences-irreversible = Irreversível
consequences-axis-breaking = Quebra
consequences-axis-ux = UX
consequences-axis-coordination = Coordenação
consequences-axis-review = Revisão
consequences-axis-rollback = Reversão
consequences-gate-on = Trava de consequências
consequences-gate-off = Trava desligada
consequences-gate-tip = Um card cujas consequências pontuam 4 ou 5 em algum eixo, ou que não dá para desfazer, espera em Precisa de você antes de um worker começar.
card-move = Mover para
card-click-open = Clique para abrir
m-board = Quadro do Projeto
m-restart = Reiniciar o Moe
sys-orchestrator = Instruções do orquestrador
sys-worker = Briefing do card
board-empty = Nada no quadro ainda
board-empty-hint = Converse com o orquestrador (Orquestrador, logo abaixo do projeto). Ele decide os cards, divide o trabalho e põe workers em worktrees próprias; o que precisar de você aparece em "Precisa de você".
orch-off = Orquestrador desligado
orch-off-hint = liga sozinho quando você pedir algo
orch-starting = Ligando o orquestrador…
orch-working = Orquestrador trabalhando
orch-idle = Orquestrador esperando
orch-error = Erro no orquestrador
lane-empty-inbox = O orquestrador põe aqui o que decidir fazer.
lane-empty-building = Workers trabalhando aparecem aqui.
lane-empty-validating = O Moe roda os testes do projeto aqui.
lane-empty-needs_you = Nada esperando por você.
lane-empty-paused = Ponha aqui o que fica pra depois. Nada volta a andar sozinho.
lane-empty-ready = Prontos pra integrar, um de cada vez.
lane-empty-done = Integrados e verificados.
worker-starting = iniciando
worker-working = trabalhando
worker-working-for = trabalhando há { $m } min
worker-idle = parado
proj-branch = Trocar de branch
proj-remove = Remover da lista
branch-switched = Agora em { $branch }
orchestrator = Orquestrador
orch-wip = Workers ao mesmo tempo
orch-queue = Fila de início (ordem dos cards no inbox)
orch-stop = Desligar orquestrador
proj-edit = Editar projeto
proj-edit-menu = Editar projeto…
proj-name = Nome
proj-icon = Ícone
proj-icon-pick = Escolher ícone…
proj-icon-auto = Usar o detectado
proj-save = Salvar
proj-cancel = Cancelar
cmd-clear = Começar de novo: limpa a conversa e encerra o agente
orch-empty-sub = Diga o que você quer neste projeto. Ele planeja o trabalho, divide em cards e põe agentes neles.
orch-sug-state = Me mostra o estado do projeto
orch-sug-fix = Tem algo quebrado? Verifica e conserta
orch-sug-plan = Vamos planejar a próxima feature
orch-sug-review = Revise o que está pendente no quadro
orch-base = Branch base
tip-detail = Visualização detalhada (mostra todas as etapas)
connectors-attention = { $n } para reconectar
mcp-needs-auth = precisa login
mcp-failed = falhou
mcp-disabled = desligado
mcp-pending = iniciando
show-more = Mostrar mais
show-less = Mostrar menos
ctx-used = { $pct }% usado
ctx-after-turn = O detalhamento aparece depois do primeiro turno.
ctx-messages = Mensagens
ctx-mcp-tools = Ferramentas MCP
ctx-system-tools = Ferramentas do sistema
ctx-skills = Skills
ctx-system-prompt = Instruções do sistema
ctx-mcp-server-instructions = Instruções dos servidores MCP
ctx-memory-files = Arquivos de memória
ctx-custom-agents = Agentes personalizados
ctx-autocompact-buffer = Buffer de compactação automática
ctx-free-space = Espaço livre
ctx-mcp-tools--deferred = Ferramentas MCP (carregamento adiado)
ctx-system-tools--deferred = Ferramentas do sistema (carregamento adiado)
panel-terminal = Terminal
panel-browser = Navegador
panel-side = Conversa paralela
side-empty = Uma conversa ao lado da principal: pergunte sobre ela, explore, sem mexer no que a principal está fazendo.
side-placeholder = Pergunte algo sem interromper a conversa principal
panel-tasks = Tarefas em segundo plano
panel-pick = Painéis
session-menu = Opções da sessão
panel-artifact = Artefatos
panel-plugin = Plugin
panel-plugins-section = Plugins
panel-plugin-empty = Nenhuma visualização de plugin disponível.
panel-plugin-loading = Carregando plugin…
panel-plugin-updating = Atualizando…
panel-dock-split = Dividir lado a lado
panel-dock-tabs = Abas
search-sidebar-ph = Buscar conversas…
search-chat-ph = Buscar na conversa…
search-no-results = Nenhuma conversa encontrada
u-rewind = Voltar até aqui
rewind-title = Voltar até esta mensagem
rewind-body-files = Restaurar arquivos cria antes um backup de segurança (refs/moe/checkpoints/) e nunca apaga arquivos ignorados ou altera o histórico do branch.
rewind-body-chat = Não há checkpoint de arquivos para esta mensagem. Você ainda pode voltar só a conversa até este ponto.
rewind-both = Voltar conversa e arquivos
rewind-chat-only = Só conversa
rewind-cancel = Cancelar
rewind-files-failed = Os arquivos não voltaram todos, então a conversa não foi mexida
panel-add = Adicionar painel
panel-close = Fechar painel
tb-status-actions = Ações dos plugins
panel-show = Mostrar painéis
panel-hide = Ocultar painéis
art-switch = Trocar artefato
art-versions = Versões do artefato
activity-panel = Painel de atividades
changes-none = Nenhuma alteração em relação ao último commit.
changes-comment = Comentar esta linha
changes-comment-placeholder = Comentário para o agente
changes-comment-save = Salvar
changes-comment-cancel = Cancelar
changes-comment-remove = Remover
changes-send-review = Enviar revisão ({ $n })
tasks-none = Nenhuma tarefa em segundo plano
tasks-running = Em execução
tasks-finished = Concluído
tasks-failed = Falhou
tasks-stopped = Parado
tasks-no-output-yet = Sem saída ainda
tasks-no-output = Nenhuma saída capturada.
term-exited = [o shell terminou: tecle algo para abrir outro]
orch-agent = Agente principal
orch-agent-next = Vale na próxima vez que o orquestrador ligar
orch-restart = Reiniciar orquestrador agora
orch-workers = Workers
orch-workers-auto = Igual ao orquestrador
orch-lean = Agentes enxutos (só os MCPs do Moe)
orch-reviewers = Revisores
orch-reviewers-auto = Mesmo engine, Sonnet no Claude
role-worker = Worker
role-reviewer = Revisor
set-default-engine = Agente das novas conversas
set-default-engine-hint = O agente com que uma conversa nova começa.
set-role-engines = Agentes e modelos
set-role-engines-hint = O que cada papel usa. Um projeto pode mudar isso no board dele.
set-cli-status = Agentes instalados (CLI)
set-cli-found = Instalado
set-cli-missing = Não encontrado
set-account-none = Não conectado
set-account-add = Adicionar conta
set-account-signin = Entrar
set-account-remove = Remover
set-account-default = Padrão
model-default = Escolha do orquestrador
ctx-window = Janela de contexto
ctx-send-hint = Envie uma mensagem para ver o uso de contexto.
limits-title = Limites de uso
limits-5h = Sessão (5h)
limits-7d = Semanal (7d)
limits-7d-opus = Semanal · Opus
limits-7d-sonnet = Semanal · Sonnet
limits-resets-in = renova em { $t }
err-rate-limit = Limite de uso atingido
err-connection = Erro de conexão
err-context = Conversa longa demais para o modelo: rode /compact ou volte mais atrás no rewind
err-generic = Algo deu errado
sel-count = { $n ->
    [one] 1 selecionado
   *[other] { $n } selecionados
    }
sel-clear = Limpar seleção
set-copy-cmd = Copiar comando
set-perm-ui = UI
set-perm-board = Quadro
set-perm-copy = Área de transferência
set-perm-read = Leitura
set-perm-mcp = MCP
set-perm-open = Abrir
set-perm-exec = Executa programas como você (acesso total)

owner-scm = Repositório
toast-more = +{ $n } mais
# Moe's own tools as cards in the conversation
mc-board_add = Card {$n} criado
mc-board_add-live = Criando card…
mc-board_move = {$n} movido
mc-board_move-live = Movendo {$n}…
mc-board_decide = Decisão em {$n}
mc-board_decide-live = Registrando decisão em {$n}…
mc-board_list = Board lido
mc-board_list-live = Lendo o board…
mc-board_list-card = Card {$n} lido
mc-board_list-card-live = Lendo o card {$n}…
mc-board_list-all = Board inteiro lido
mc-board_list-all-live = Lendo o board inteiro…
mc-spawn_worker = Worker iniciado em {$what}
mc-spawn_worker-live = Iniciando worker em {$what}…
mc-integrate = Integrado {$n}
mc-integrate-live = Integrando {$n}…
mc-send_message = Mensagem enviada para {$n} {$what}
mc-send_message-live = Enviando mensagem para {$n}…
mc-adr = ADR escrito
mc-adr-live = Escrevendo ADR…
mc-adr-n = ADR {$n} escrito
mc-set_base_branch = Branch base definida: {$what}
mc-set_base_branch-live = Definindo branch base…
mc-start_session = Sessão iniciada
mc-start_session-live = Iniciando sessão…
mc-stop_session = Sessão {$n} parada
mc-stop_session-live = Parando sessão {$n}…
mc-get_session = Sessão {$n} consultada
mc-get_session-live = Consultando sessão {$n}…
mc-wrap_up = Turno encerrado
mc-wrap_up-live = Encerrando turno…
mc-update_plan = Plano atualizado · {$done}/{$total}
mc-update_plan-live = Atualizando plano…
mc-name-board_add = criar card
mc-name-board_move = mover card
mc-name-board_decide = registrar decisão
mc-name-board_list = ler board
mc-name-spawn_worker = iniciar worker
mc-name-integrate = integrar
mc-name-send_message = enviar mensagem
mc-name-adr = escrever ADR
mc-name-set_base_branch = definir branch base
mc-name-start_session = iniciar sessão
mc-name-stop_session = parar sessão
mc-name-get_session = consultar sessão
mc-name-wrap_up = encerrar turno
mc-name-update_plan = atualizar plano
mc-failed = Não deu pra {$what}
mc-moved = {$n} movido
mc-how-sent = {""}
mc-how-steered = (direcionando)
mc-how-queued = (na fila)
mc-how-interrupted = (interrompendo)


tray-header = { $n ->
    [one] 1 sessão rodando
   *[other] { $n } sessões rodando
} · { $w }/{ $l } workers{ $g ->
    [0] {""}
   *[other] {" · "}gates { $g }/{ $gl }
    }
tray-idle = Nenhuma sessão rodando
tray-needs = Precisa de você: { $id } { $title }
tray-session-needs = Esperando você: { $title }
tray-open = Abrir o Moe
tray-quit-all = Sair do Moe e de todos os agentes…
tray-confirm-title = Sair do Moe e parar todos os agentes?
tray-confirm-body = { $n ->
    [one] 1 turno ou worker em andamento será interrompido.
   *[other] { $n } turnos ou workers em andamento serão interrompidos.
} Os cards ficam onde estão; os leases vão expirar.
tray-confirm-quit = Sair e parar os agentes
tray-confirm-cancel = Cancelar

tray-detached = { $n ->
    [one] 1 agente rodando em segundo plano
   *[other] { $n } agentes rodando em segundo plano
    }
tray-quit-app = Fechar só o app (os agentes continuam)

suggest-example = Explique a arquitetura deste projeto

set-rules = Regras
set-rules-file = Arquivo
set-rules-hint = CLAUDE.md e AGENTS.md em texto puro: globais (~/.claude, ~/.codex) e por projeto.
set-rules-global = Global
set-rules-exists = · existe
set-rules-new = · ainda não existe (criado ao salvar)
set-rules-save = Salvar
set-rules-discard = Descartar
set-rules-reload = Recarregar
set-rules-overwrite = Sobrescrever
set-rules-conflict = Este arquivo mudou no disco desde que você o abriu.

perm-by-rule-allow = Permitido pela regra { $rule }
perm-by-rule-deny = Negado pela regra { $rule }
perm-run = Executar este comando?
perm-edit = Editar este arquivo?
perm-mcp = Usar uma ferramenta conectada?
perm-always-project = Sempre neste projeto
perm-never = Nunca
set-permissions-page = Permissões
set-permissions-hint = Responda o pedido de permissão de um agente sem perguntar. Regra do projeto vence a global, e negar vence permitir.
set-permissions-global = Global
set-permissions-empty = Nenhuma regra ainda. Use "Sempre neste projeto" ou "Nunca" num pedido de permissão.
set-permissions-allow = Permitir
set-permissions-deny = Negar
set-permissions-save = Salvar
set-permissions-cancel = Cancelar
set-permissions-edit = Editar
set-permissions-remove = Remover
perm-session-always = Permitido nesta sessão

m-migrate = Migrar para…
m-make-orch = Tornar orquestrador
m-migrate-orch = Só o orquestrador
m-migrate-workers = Workers ativos
m-migrate-preset-claude = Tudo para Claude: Opus no orquestrador, Sonnet nos workers
m-migrate-preset-codex = Tudo para Codex
m-migrate-all = Todas as sessões do projeto
migrated-divider = Migrado de { $from } pra { $to }
migrate-permission-expired = Expirada na migração
migrate-quota-title = Cota do { $agent } acabou
migrate-quota-body = Migrar { $n ->
    [one] 1 sessão
   *[other] { $n } sessões
} pra { $to } sem perder o contexto?
migrate-quota-btn = Migrar pra { $to }

img-dialog-title = Imagem
img-open = Abrir
img-download = Baixar
lightbox-of = de
lightbox-close = Fechar (Esc)
lightbox-prev = Anterior (←)
lightbox-next = Próxima (→)
lightbox-copy = Copiar imagem

changes-commit = Commitar
changes-commit-suggest = Sugerir
changes-push = Push
changes-open-pr = Abrir PR
changes-open-mr = Abrir MR
changes-stage-all = Marcar todos
changes-unstage-all = Desmarcar todos
changes-stage-needed = Marque pelo menos um arquivo primeiro.
changes-msg-needed = Digite uma mensagem de commit primeiro.
changes-base-warn = Você está na branch base { $branch }. Clique em Commitar de novo pra confirmar.
changes-copy-diff = Copiar
changes-select-text = Selecionar texto
changes-comment-mode = Modo comentário
changes-committed = Commit feito.
changes-pushed = Push enviado.
changes-pr-opened = PR/MR aberto no navegador.

set-blast-radius = Checagem de impacto em Alterações
set-blast-radius-hint = Adiciona um botão que lista os arquivos que suas mudanças provavelmente afetam.
set-notices = Juntar os avisos de rotina do orquestrador
set-notices-hint = Atualizações de rotina esperam e chegam juntas, e o orquestrador é acordado menos vezes.
set-auto-archive = Arrumar agentes que terminaram
set-auto-archive-hint = Agentes com o trabalho feito saem da lista e voltam quando precisar.
br-btn = Blast Radius
br-title = Blast Radius (varredura heurística)
br-risk-low = Risco baixo
br-risk-med = Risco médio
br-risk-high = Risco alto
br-callers = { $n } arquivos que podem referenciar as mudanças
br-no-callers = Nenhuma referência externa encontrada
br-audit = Executar varredura heurística
br-flag-dep = Dependências
br-flag-schema = Schema / migration
br-flag-auth = Auth / segurança
br-flag-env = Env / config
br-flag-tests = Testes enfraquecidos
web-pick = Selecionar elemento para o composer
web-pick-stop = Cancelar seletor de elemento
web-picked = Elemento adicionado ao composer
cmd-remember = Salvar regra permanente do projeto em .moe/memory.md
cmd-map = Mostrar o mapa de símbolos do projeto
mem-usage = Uso: /remember <regra>
mem-saved = Salvo em .moe/memory.md
mem-exists = Essa regra já existe em .moe/memory.md
map-title = Mapa de símbolos do projeto
map-insert = Inserir no composer
map-empty = Nenhum símbolo encontrado nesta pasta
panel-design = Design
set-figcraft = Abrir o FigCraft com o Moe
set-figcraft-hint = Mantém a aba Design ao vivo. Não faz nada se o FigCraft não estiver instalado.
design-refresh = Atualizar
design-open = Abrir no FigCraft
design-preview = Pré-visualizar protótipo
design-send = Enviar ao agente
design-comments = Comentários
design-loading = Carregando…
design-empty-page = Esta página não tem camadas no topo.
design-no-figcraft = O FigCraft não está aberto e este projeto não tem arquivo .figcraft. Instale o FigCraft (github.com/storytold/figcraft) e ative "Iniciar o FigCraft com o Moe" nos Ajustes.
design-no-cli = O FigCraft não está aberto e o figcraft-cli não foi encontrado no PATH nem em ~/.local/bin.
design-error = Não foi possível ler o design: { $error }
design-ref = Referência de design: { $doc }, frame "{ $frame }" (nó { $id })

panel-resources = Gerenciador de tarefas
res-name = Nome
res-cpu = CPU
res-ram = RAM
res-disk = Disco
res-total = Total
res-moe = App do Moe
res-jobs = Tarefas em segundo plano
res-terminals = Terminais
res-figcraft = FigCraft
res-strays = Agentes que ficaram rodando
res-agent = Agente
res-worktrees = Worktrees
res-apparent = Tamanho aparente: clones APFS compartilham blocos, então o disco ocupa menos que isso.
res-measure = Medir tamanhos
res-measuring = Medindo…
res-builds = Pastas de compilação
res-builds-hint = Ocupa: os blocos que a pasta usa, contando os compartilhados com clones. Libera: o que só ela usa e volta ao disco se for apagada.
res-builds-none = Nenhuma pasta de compilação
res-builds-total = Todas juntas, sem contar duas vezes
res-occupied = Ocupa
res-freed = Libera
res-build-project = pasta do projeto
res-build-integrate = integração
res-build-shared = Pasta compartilhada do cargo
res-reveal = Mostrar na pasta
res-cancel = Cancelar
res-stop = Parar sessão
res-stop-title = Parar esta sessão?
res-stop-body = O agente de "{ $title }" e tudo o que ele iniciou são parados. A próxima mensagem retoma a sessão.
res-kill = Encerrar árvore de processos
res-kill-title = Encerrar este processo?
res-kill-body = { $name } (pid { $pid }) e { $count } processo(s) no total serão encerrados. Trabalho não salvo neles se perde.
res-remove = Remover worktree
res-remove-open = O cartão ainda não está concluído
res-remove-title = Remover esta worktree?
res-remove-body = O checkout do cartão { $card } é apagado, incluindo a pasta de build. Recusado se houver alterações não commitadas.
res-removed = Worktree removida
res-remove-failed = Não foi possível remover a worktree: { $error }
design-ref-layer = Referência de design: { $doc }, frame "{ $frame }" (nó { $fid }), camada "{ $layer }" (nó { $id }){ $facts }
design-comment-mode = Comentar
design-comment-ph = Comente no ponto marcado…
design-comment-add = Adicionar comentário
design-comment-hint = Clique na tela para fixar um comentário
card-design-checked = Conferido com o design
card-link-design = Ligar design…
card-design-changed = Design mudou
card-design-compare = Comparar
card-design-seen = Mudança de design tratada
card-link-design-loading = Carregando frames…
card-link-design-title = Ligar um frame ao { $id }
panel-place = Mover painel
panel-open-popup = Abrir como popup
panel-open-tile = Abrir como bloco
panel-to-dock = Mover para o dock
panel-dock-back = Devolver ao dock
file-folder = Pasta
file-reveal = Mostrar na pasta
file-unreachable = O Moe não consegue abrir este caminho, então o agente talvez também não alcance.
design-chip-loading = Carregando o design…
design-chip-unavailable = Detalhes indisponíveis, só a prévia
design-thumb-smaller = Miniaturas menores
design-thumb-bigger = Miniaturas maiores
design-zoom-in = Aumentar zoom
design-zoom-out = Diminuir zoom
design-zoom-fit = Ajustar à janela (clique para zerar)
design-zoom-100 = Tamanho real (100%)
design-comment-reply = Responder
design-comment-reply-ph = Responder…
design-comment-resolve = Resolver
design-comment-reopen = Reabrir
design-comment-show-resolved = Resolvidos
design-zoom-fit-label = Ajustar

# Autopilot (card #149)
autopilot-settings-title = Configurações do Autopilot
autopilot-section-autopilot = Autopilot
autopilot-section-gate = Trava de consequências
autopilot-section-council = Conselho de agentes
autopilot-extras = Conselho de agentes ou portão de consequências ligado
autopilot-on = Autopilot
autopilot-off = Autopilot desligado
autopilot-tip = Autopilot: o Moe integra cards prontos, inicia o próximo card da caixa de entrada quando um worker fica livre e, no projeto do próprio Moe, recompila e reinicia o app num momento calmo. Só chama você quando algo precisa de você. Cards com muito atrito ou impacto irreversível esperam por você antes de um worker começar.
autopilot-disk-low = Autopilot pausado: pouco disco
autopilot-disk-low-body = Só { $gb } GB livres; nenhum worker começa e nada integra até haver { $need } GB.
autopilot-disk-low-body-freed = Só { $gb } GB livres ({ $freed } GB de builds antigos acabaram de ser limpos); nenhum worker começa e nada integra até haver { $need } GB.
autopilot-landed = { $n ->
    [one] 1 mudança entrou
   *[other] { $n } mudanças entraram
    }
autopilot-restart-toast = Reiniciando para aplicar { $n } mudanças
autopilot-postpone = Adiar 15 min
autopilot-build-failed = Autopilot: o build falhou, o Moe não foi reiniciado
sleep-badge = Dormindo até { $at }
sleep-composer = Dormindo até { $at }. A mensagem será enviada às { $at }.
sleep-wake-now = Acordar agora
set-limit-title = Quando o limite do plano é atingido
set-limit-mode = Ao atingir o limite de uso
set-limit-sleep = Dormir e retomar
set-limit-migrate = Oferecer migração
set-limit-hint = Pausar e retomar quando a cota reiniciar, ou oferecer mover o trabalho para outra conta.
loop-blocked = [moe] Você enviou a mesma mensagem para { $to } 3 vezes e ela não foi entregue; a última resposta dele foi: { $reply } Mude de abordagem ou pergunte ao usuário.
loop-needs-you = { $from } continua enviando a mesma mensagem para { $to }. Enviado: { $sent } Resposta: { $reply }
limit-asks = { $title } parou no limite de rodadas e pergunta: { $question }
needs-you-toast = Precisa de você
integrate-landed = Card { $n } integrado
integrate-failed = Card { $n } não foi integrado

council-form-decided = Decidido pelo conselho: { $choice } (placar { $score })
council-form-overrule = Responder diferente
council-allowed = O conselho permitiu desta vez: { $choice }
council-rejected = O conselho recusou: { $choice }
fsd-on = Conselho de agentes
fsd-off = Conselho desligado
fsd-tip = Conselho de agentes: três agentes (produto, engenharia, risco) responde às perguntas que esperariam por você. O limite é o do seu plano. Ações irreversíveis ou que atingem o mundo externo ficam sempre com você. Precisa do Autopilot.
fsd-toast-on = Conselho de agentes ligado
fsd-toast-on-body = A partir de agora o conselho responde às perguntas e pedidos de permissão dos workers, inclusive os que já estão rodando. O limite é o do uso do seu plano. Shell, rede, MCP e ações irreversíveis continuam com você.
fsd-toast-off = Conselho de agentes desligado
fsd-toast-off-body = As perguntas e pedidos de permissão dos workers voltam a chegar para você.
fsd-toast-needs-autopilot = Ligue o Autopilot também: o conselho de agentes só funciona com ele.
council-decisions = Decisões do conselho
council-overturn = Reverter
council-empty = Nenhuma decisão ainda
council-members = Membros do conselho
council-role-product = Produto
council-role-engineering = Engenharia
council-role-risk = Risco
proj-collapse = Recolher
proj-expand = Expandir
view-orch = Orquestrador
view-board = Board
slow-io = E/S lenta
slow-io-body = O Moe pode não funcionar corretamente.
slow-io-slowest = Operações mais lentas
slow-io-row = { $ms } ms · { $n ->
    [one] 1 vez
   *[other] { $n } vezes
    }
set-io-warning = Avisar quando o Moe ficar lento
set-io-warning-hint = Um sinal pequeno na barra de título enquanto o armazenamento do Moe está lento.

write-failed = Uma alteração não foi salva
write-failed-body = { $what } não chegou ao banco ({ $error }). A tela mostra o valor novo, mas ele se perde ao reiniciar.
# Worker personas (card #293)
persona-tip = { $name }: { $character } Lições aprendidas: { $n }.
# Continuar sozinho depois de uma falha passageira (card #458)
retry-reason-slept = o computador dormiu no meio da resposta
retry-reason-network = um erro de rede ou de conexão
retry-reason-overloaded = a API estava sobrecarregada
retry-reason-server = um erro de servidor da API
retry-reason-cut = a resposta foi cortada no meio
retry-continue = Seu último turno foi cortado por { $reason }; continue de onde parou.
retry-notice-exhausted = "{ $title }" foi cortada por { $reason } e não voltou depois de 3 tentativas automáticas na última hora. Está esperando você.
retry-notice-chat = "{ $title }" foi cortada por { $reason }. Continue quando puder.
set-auto-continue = Retomar depois de um tropeço
set-auto-continue-hint = Continua um turno cortado por o computador dormir ou um erro de rede, no máximo 3 vezes por hora.
lid-warning-title = Moe
lid-warning-body = Agentes trabalhando: com a tampa fechada na bateria o Mac dorme. Ligue na tomada com monitor externo ou deixe a tampa aberta.
set-sign-title = Assinatura em commits e PRs
set-sign-hint = Vale para todo agente que o Moe inicia. Nenhuma deixa commits e pull requests sem assinatura.
set-sign-mode = Assinatura
set-sign-none = Nenhuma
set-sign-agent = Padrão do agente
set-sign-custom = Texto próprio
set-sign-commit = Trailer do commit
set-sign-commit-hint = Vai no fim de cada mensagem de commit. Só vale com Texto próprio.
set-sign-pr = Rodapé do PR
set-sign-pr-hint = Vai no fim do corpo de cada pull request. Só vale com Texto próprio.
set-sign-limit = Só o Claude Code obedece a este ajuste. O Codex coloca o trailer dele por uma política do workspace na sua conta do ChatGPT, que o Moe não consegue mudar, e o Antigravity não tem ajuste para isso.
set-sign-project = Assinatura em { $project }
set-sign-follow = Seguir o ajuste global

# Sidebar top row: the "+" menu (card #492)
new-menu = Novo…
new-menu-chat = Nova conversa
new-menu-project = Novo projeto (abrir uma pasta)
new-menu-folder = Adicionar pasta existente

progress-one = { $title }: em andamento
progress-many = { $n } em andamento
progress-close = Dispensar
set-progress-in-header = Progresso na barra de título
set-progress-in-header-hint = Mostra tarefas em andamento como um item pequeno no topo, em vez de um aviso.
watcher-button = Watcher
watcher-command = Vigiar Pull Request
watcher-paste-ph = Cole a URL do PR ou repo#123
watcher-triggers = Avisar o orquestrador quando
watcher-trigger-checks_finished = Os checks terminarem
watcher-trigger-checks_failed = Um check falhar
watcher-trigger-review = Chegar review ou comentário
watcher-trigger-closed = O PR for mergeado ou fechado
watcher-add = Vigiar
watcher-pause = Pausar
watcher-resume = Retomar
watcher-state-watching = vigiando
watcher-state-fired = disparou
watcher-state-paused = pausado
watcher-state-ended = encerrado

# Ajustes → Acesso remoto (card #546, ADR 0064)
set-remote = Remote
set-remote-page = Remote
set-remote-hint = Deixa aparelhos pareados chegarem a este Moe por uma porta só desta máquina (127.0.0.1): use túnel SSH ou Tailscale. Fica desligado toda vez que o Moe abre e só liga depois do Touch ID ou da sua senha.
set-remote-warning = Um aparelho com escopo Controle pode executar comandos nesta máquina. Pareie só aparelhos em que você confia.
set-remote-pair = Parear aparelho…
set-remote-conn = Conexões
set-remote-accept = Aceitar conexões
set-remote-state-on = Aberto em { $addr }, só com um aparelho já pareado
set-remote-state-off = Só neste computador (127.0.0.1) e só com um aparelho já pareado
set-remote-asking = Aguardando o Touch ID ou a sua senha…
set-remote-was-on = Estava ligado antes do último reinício. Continua desligado até você ligar de novo.
set-remote-no-device = Nenhum aparelho pareado. Pareie um aparelho primeiro e ligue de novo.
set-remote-cancelled = A autenticação foi cancelada. Nada foi ligado.
set-remote-auth-failed = A autenticação falhou ({ $why }). Nada foi ligado.
set-remote-bind-failed = Não foi possível abrir a porta ({ $why }). Nada foi ligado.
set-remote-unavailable = Ainda não disponível neste build: espera o token no Keychain e as checagens do navegador.
set-remote-already-on = Já está ligado.
set-remote-devices = Aparelhos pareados
set-remote-idle = sem uso por { $days } dias, o aparelho é removido
set-remote-devices-none = Nenhum aparelho pareado.
set-remote-scope-control = Controle
set-remote-scope-read = Leitura
set-remote-badge-control = Controle
set-remote-badge-read = Leitura
set-remote-make-read = Mudar para Leitura: só acompanha as sessões e o board
set-remote-make-control = Mudar para Controle: conversa, envia arquivos e executa comandos
set-remote-seen-never = nunca conectou
set-remote-seen = último acesso: { $when }
set-remote-ago-now = agora
set-remote-ago-min = há { $n } min
set-remote-ago-h = há { $n } h
set-remote-ago-yesterday = ontem
set-remote-ago-days = há { $n } dias
set-remote-revoke = Revogar
set-remote-revoked = { $name } revogado. A conexão foi fechada.
set-remote-revoked-last = { $name } revogado. Era o último aparelho, então as conexões foram desligadas.
set-remote-revoke-failed = Não foi possível revogar { $name }.
set-remote-granted = { $name } agora tem o escopo { $scope }.
set-remote-grant-failed = Não foi possível mudar o escopo de { $name }.
set-remote-pair-failed = Não foi possível abrir o pareamento ({ $why }).
set-remote-origins = Origens permitidas no navegador
set-remote-origins-d = fechado por padrão: sem origem na lista, o navegador não entra
set-remote-origins-none = Nenhuma origem: o navegador não entra.
set-remote-origins-edit = Só leitura aqui: a lista vem do web.conf na pasta de dados do Moe e de MOE_WEB_ORIGINS.
set-pair-title = Parear aparelho
set-pair-hint = O código vale por 2 minutos e só pode ser usado uma vez.
set-pair-what = O que o aparelho pode fazer
set-pair-control = Controle
set-pair-control-d = conversa, envia arquivos e executa comandos nesta máquina
set-pair-read = Leitura
set-pair-read-d = só acompanha as sessões e o board
set-pair-point = No aparelho, aponte a câmera ou digite o código
set-pair-copy = Copiar o código
set-pair-expires = expira em { $left }
set-pair-name = Nome do aparelho
set-pair-name-d = o aparelho informa o próprio nome ao entrar
set-pair-none-yet = Nenhum aparelho entrou ainda
set-pair-waiting = aguardando o código
set-pair-done = { $name } entrou com o escopo { $scope }.
set-pair-expired = O código expirou e nada foi pareado. Gere outro código.
set-pair-later = Para tirar o acesso depois: Ajustes › Remote › Revogar.
set-pair-cancel = Cancelar
set-pair-again = Gerar outro código

# Bots (card #616, ADR 0083)
bot-badge = Bot
bot-moe-about = Código e orquestrador: passa o "implementa isso" ao orquestrador do projeto, que cria o card
bot-fujoshi-about = Só conversa, sem as ferramentas do orquestrador
set-bots-title = Bots
set-bots-hint = Escreva @ e o nome de um bot no começo de uma mensagem em qualquer conversa e ele responde ali mesmo, com o que foi dito até agora. O Moe é o padrão.
set-bot-builtin = Embutido
set-bot-name = Nome
set-bot-name-hint = O que você digita depois do @, sem espaços
set-bot-avatar = Avatar
set-bot-avatar-hint = Uma letra ou um emoji
set-bot-engine = Engine
set-bot-engine-own = A da própria conversa
set-bot-account = Conta
set-bot-account-default = Conta padrão
set-bot-instructions = Instruções
set-bot-board = Acesso ao orquestrador
set-bot-board-hint = Deixa o bot mandar pedidos ao orquestrador do projeto, que decide os cards. Desligado: ele só conversa.
set-bot-cost = Cada resposta usa { $engine }, { $account }: conta no plano dessa conta.
set-bot-cost-own = Cada resposta usa a engine e a conta da conversa em que o bot é chamado: conta no plano dessa conta.
set-bot-delete = Apagar bot
set-bot-add = Adicionar um bot
set-bot-cap = { $n } de { $max } bots seus
set-bot-error = Não deu para salvar os bots: { $why }

# Começar de uma ideia (card #624)
create-title = O que você quer criar?
create-sub = Conte a sua ideia do seu jeito. O Moe prepara tudo e já começa a trabalhar; você não precisa saber programar.
create-placeholder = Por exemplo: um jogo no Roblox onde você constrói uma IA
create-examples = Ou comece de um exemplo:
create-example-roblox = um jogo no Roblox sobre
create-example-site = um site para
create-example-app = um app para
create-where = Vai ser guardado em
create-change = Trocar a pasta
create-see-plan = Ver o plano
create-plan-title = Isto é o que o Moe vai fazer
create-plan-sub = Nada é criado até você dizer que sim.
create-go = Está bom, pode começar
create-edit = Mudar a ideia
create-exists = Já existe uma pasta chamada { $name } nesse lugar. O Moe nunca escreve por cima de uma pasta que existe: escolha outro lugar ou mude a ideia.
create-failed = O Moe não conseguiu criar o projeto: { $reason }
create-working = Preparando tudo…
create-advanced = Avançado: usar uma pasta que você já tem
create-menu = Começar de uma ideia
create-hero = Começar de uma ideia
create-needs-idea = Escreva a sua ideia primeiro.
plan-folder = Criar a pasta { $folder } e guardar nela o histórico de cada mudança, para dar para voltar atrás.
plan-roblox-tools = Preparar as ferramentas de um jogo no Roblox: o Rojo, uma ferramenta que leva os arquivos para dentro do Studio.
plan-roblox-code = Escrever os primeiros arquivos do jogo, prontos para abrir no Roblox Studio.
plan-cards = Abrir as primeiras tarefas no quadro e começar pela primeira.
plan-roblox-you = Pedir para você as poucas coisas que só você pode fazer: instalar o Roblox Studio e conectá-lo. O Moe mostra cada passo e confere sozinho quando dá.
plan-generic-tools = Escrever um README curto com a sua ideia, para todo mundo saber o que é isto.
plan-start = Começar a trabalhar na primeira tarefa.
card-roblox-sync-title = Abrir o projeto no Roblox Studio
card-roblox-sync-spec = Garantir que o projeto Rojo desta pasta abre no Roblox Studio e que os scripts de src/ sincronizam (rojo serve, depois Connect no plugin do Rojo). A ideia do jogo: { $idea }. Ainda não mudar o jogo.
card-roblox-play-title = Primeira versão jogável
card-roblox-play-spec = Fazer a menor versão da ideia que um jogador consiga testar no Studio. A ideia: { $idea }. Código do servidor em src/server, do cliente em src/client e o compartilhado em src/shared, tudo em Luau. Dizer em palavras simples como testar.
card-roblox-polish-title = Deixar o jogo divertido
card-roblox-polish-spec = Depois que a primeira versão jogável funcionar, melhorar o que o jogador vê e ouve e consertar o que estiver estranho. A ideia: { $idea }.
card-generic-shape-title = Desenhar a forma da ideia
card-generic-shape-spec = Transformar a ideia numa lista curta do que ela faz, em palavras simples, e perguntar ao usuário o que não ficou claro. A ideia: { $idea }.
card-generic-first-title = Primeira versão
card-generic-first-spec = Fazer a menor primeira versão da ideia e mostrar como testar. A ideia: { $idea }.
readme-roblox = # { $name }

    Um jogo no Roblox. A ideia: { $idea }

    ## Como abrir no Roblox Studio

    1. Instale o Roblox Studio (https://create.roblox.com/docs/studio/setup).
    2. Instale o Rojo (https://rojo.space/docs/v7/getting-started/installation/). Este projeto fixa a versão dele no rokit.toml.
    3. Instale o plugin do Rojo no Studio (https://create.roblox.com/marketplace/asset/13916111004/Rojo).
    4. Nesta pasta, rode: rojo serve
    5. Abra um lugar novo (Baseplate) no Roblox Studio, abra o plugin do Rojo e clique em Connect.

    Os scripts da pasta src passam a aparecer dentro do jogo. Edite aqui e o Studio atualiza sozinho.

    ## O que tem aqui

    - default.project.json: diz ao Rojo onde cada pasta vai dentro do jogo.
    - src/server: código que roda no servidor (um Script).
    - src/client: código que roda no computador de cada jogador (um LocalScript).
    - src/shared: código que os dois lados podem usar (um ModuleScript).

    Para gerar um arquivo de lugar que você abre na mão: rojo build -o { $name }.rbxlx
readme-generic = # { $name }

    A ideia: { $idea }

    Este projeto foi começado com o Moe.
brief-roblox = Quero criar isto: { $idea }

    O Moe já criou o projeto em { $folder }: um projeto Rojo para o Roblox Studio, com código Luau em src/ e um README que explica como abrir. É um repositório git na main com um commit, e estes primeiros cards já estão abertos no quadro:

    { $cards }

    Continue daqui: comece pelo primeiro card. O usuário não sabe programar, então fale em palavras simples e, quando algo depender dele fora do Moe (instalar o Roblox Studio, ligar o plugin do Rojo, testar no jogo), diga exatamente onde clicar.
brief-generic = Quero criar isto: { $idea }

    O Moe já criou o projeto em { $folder } como repositório git na main, e estes primeiros cards já estão abertos no quadro:

    { $cards }

    Continue daqui: comece pelo primeiro card. O usuário não sabe programar, então fale em palavras simples.
setup-studio-title = Instalar o Roblox Studio
setup-studio-body = O Roblox Studio é o programa onde você vê e joga o seu jogo. É grátis.
setup-studio-button = Abrir a página de download
setup-studio-done = O Roblox Studio está instalado
setup-rojo-title = Instalar o Rojo
setup-rojo-body = O Rojo leva este projeto para dentro do Roblox Studio. Siga a página e volte: o Moe confere sozinho.
setup-rojo-button = Abrir a página de instalação
setup-rojo-done = O Rojo está instalado
setup-plugin-title = Ligar o plugin do Rojo no Studio
setup-plugin-body = No Roblox Studio, instale o plugin do Rojo pela página abaixo e aperte Instalar. Quando terminar, avise o Moe.
setup-plugin-button = Abrir a página do plugin
setup-plugin-done = O plugin do Rojo está pronto
setup-serve-title = Ligar a conexão
setup-serve-body = O Moe liga isto para você numa aba de terminal dele, que você pode ver e parar. Ele confere sozinho quando responder.
setup-serve-button = Ligar para mim
setup-serve-done = Pronto: o Studio já pode se conectar
setup-serve-stop = Parar
setup-serve-running = Está rodando numa aba de terminal do chat do orquestrador.
setup-serve-copy = Copiar o comando
setup-serve-no-chat = O Moe ainda não abriu o terminal dele. Espere uns segundos e tente de novo.
setup-connect-title = Conectar no Roblox Studio
setup-connect-body = Abra o Roblox Studio, abra o plugin do Rojo e clique em Connect. O Moe não consegue ver este passo: avise quando terminar.
setup-connect-button = Abrir o guia do Rojo
setup-connect-done = O Studio está conectado
setup-title = O que só você pode fazer
setup-i-did-it = Já fiz
setup-copied = Copiado
setup-waiting = O Moe está conferindo sozinho…
setup-all-done = Tudo pronto: aperte Play no Studio e teste o jogo.
plain-doing = Fazendo ({ $n }): { $what }
plain-ready = Pronto para testar ({ $n }): { $what }
plain-need-you = Preciso de você ({ $n }): { $what }
plain-idle = Nada sendo feito agora.
plain-done = { $n } prontos
plain-details = Detalhes
plain-hide-details = Esconder detalhes
status-running = Rodando
status-ok = Pronto
status-failed = Falhou
status-waiting = Esperando

# Sidebar redesign (card #623)
sb-new = Nova conversa
sb-today = Hoje
sb-yesterday = Ontem
sb-week = Últimos 7 dias
sb-older = Antes
sb-running = { $n ->
    [one] 1 trabalhando
   *[other] { $n } trabalhando
    }
grp-pinned = Fixados
grp-none = Sem grupo
grp-new = Novo grupo…
grp-new-title = Novo grupo
grp-rename = Renomear grupo
grp-rename-title = Renomear grupo
grp-delete = Apagar grupo
grp-up = Mover para cima
grp-down = Mover para baixo
grp-move-to = Mover para grupo
grp-name = Nome
grp-save = Salvar
grp-cancel = Cancelar
grp-fold = Recolher
grp-unfold = Abrir
grp-empty = Solte projetos aqui
gcol-all = Todos
gcol-empty = Nenhum projeto neste grupo
gcol-no-pinned = Nenhum projeto fixado
sb-folders-tip = Outras pastas de trabalho ({ $n })
sb-account-fallback = Você
sb-footer-aria = Menu da conta: { $name }, bot { $bot }
sb-footer-talk = Falar com um bot
sb-footer-archived = Arquivadas ({ $n })
sb-footer-settings = Ajustes
sb-footer-language = Idioma
sb-devices = Dispositivos
sb-card-working = trabalhando

# Ajustes → Conectar a outro Moe (card #604, só em builds de debug)
set-connect = Conectar a outro Moe
set-connect-hint = Mostra as sessões e o quadro de um Moe que roda em outra máquina. Use o endereço de um túnel SSH ou de uma porta do Tailscale. Para rodar tasks em outra máquina, use a página Máquinas.
set-connect-address = Endereço
set-connect-token = Token do dispositivo
set-connect-token-placeholder = Vazio: usa o que está salvo
set-connect-token-hint = Para obter um token, rode moe-daemon pair na outra máquina. Ele fica guardado nas chaves deste computador, então você digita só uma vez.
set-connect-go = Conectar
set-connect-stop = Desconectar
set-connect-state-none = Sem conexão
set-connect-state-connecting = Conectando…
set-connect-state-on = Conectado a { $addr }
set-connect-state-retry = Perdi a conexão, tentando de novo (tentativa { $n })…
set-connect-refused-token = Esse host não aceitou o token. Pareie de novo e digite o novo.
set-connect-refused-protocol = Esse host fala outra versão do protocolo: { $why }
set-connect-refused-other = Não consegui conectar: { $why }
set-connect-sessions = Sessões nesse host
set-connect-sessions-none = Nenhuma sessão.
set-connect-board = Board
set-connect-message = Mensagem
set-connect-send = Enviar
set-connect-steer = Redirecionar
set-connect-sent = Mensagem enviada.
set-connect-steered = Redirecionamento enviado.
set-connect-unavailable = Ainda não dá para fazer isso remotamente.
set-connect-forbidden = Este dispositivo só pode ler.
set-connect-notfound = Essa sessão ou card não está no host.
set-connect-failed = Não deu certo: { $why }
set-connect-forget = Esquecer este dispositivo
set-connect-saved-keychain = Token guardado no chaveiro do sistema.
set-connect-saved-file = Sem chaveiro: token guardado num arquivo privado que só você lê.
set-connect-forgotten = Esquecido. Pareie este dispositivo de novo para reconectar.
set-connect-store-error = Não deu para usar o token guardado: { $why }
set-connect-store-open = o arquivo do token está aberto para outros usuários, então o Moe não vai usá-lo
token-pair-again = O token guardado não foi achado ou foi recusado. Pareie este dispositivo de novo e digite o novo token.

# As abas Chat | Code (card #647)
tab-chat = Chat
tab-code = Code
chats = Chats
chats-empty = Nenhum chat ainda. Escreva abaixo para começar um.
group-badge-project = Projeto
group-badge-fujoshi = Companhia do chat
group-unknown = Não há projeto chamado "{ $name }" aqui.
group-empty-ask = Escreva o que você quer de { $name } depois do nome.
from-chat = do chat { $chat }

# O chat em grupo, como um canal (card #647)
group-placeholder = Conversar em { $name }
group-new-chat = um novo chat
group-copy = Copiar
group-reply = Responder
group-open-code = Abrir no Code
group-replying = Respondendo a
group-tools = { $n ->
    [one] usou 1 ferramenta
   *[other] usou { $n } ferramentas
    }
group-typing-one = { $name } está digitando…
group-typing-two = { $a } e { $b } estão digitando…
group-typing-many = Vários estão digitando…

# O que o chat diz quando um participante não consegue responder (card #647)
bot-still-answering = @{ $name } ainda está respondendo ao último pedido.
bot-failed = @{ $name }: { $why }
bot-no-answer = sem resposta
chat-ask-queue-full = { $name } tem pedidos demais do chat esperando; tente de novo quando ele responder alguns.
chat-ask-no-orchestrator = { $name } não tem orquestrador e não dá para criar um aqui.
chat-ask-held = O mesmo pedido a { $name } foi repetido vezes demais e não foi entregue.
bot-hops-stopped = Pararam depois de { $n } repasses; escreva de novo para continuar.
bot-same-again = @{ $from } pediu a @{ $to } a mesma coisa de novo; parei.
group-members = Membros — { $n }
group-working = Trabalhando
group-free = Livre
term-unavailable = O terminal não está disponível neste dispositivo.

# Settings: a row only the desktop can serve, on a device that cannot (card #698)
set-native-only = Só disponível no app Moe para desktop. Este dispositivo não faz isso.

# Pacotes de cards no board (card #697, ADR 0095)
bundle-label = Pacote
bundle-progress = { $done }/{ $n } feitos
bundle-state-todo = A fazer
bundle-state-done = Feito
bundle-state-back = Voltou ao inbox
bundle-take-out = Tirar do pacote
bundle-join = Juntar num pacote
bundle-join-n = Juntar { $n } cards num pacote
bundle-join-max = Juntar num pacote (no máximo { $max } cards)
bundle-default-title = Pacote: { $first }
bundle-default-more = { $title } +{ $n }
bundle-open = Detalhes
bundle-collapse = Recolher
bundle-expand = Expandir
bundle-detail-title = Pacote { $id }
bundle-detail-spec = Spec
bundle-detail-log = Log
bundle-detail-loading = Carregando…
bundle-detail-empty = Nada registrado ainda.
bundle-select-tip = Ctrl/⌘ + clique seleciona cards para juntar
# Arquivos que o agente apresenta no chat (card #699)
present-open = Abrir
present-download = Baixar
present-download-all = Baixar tudo
present-missing = Arquivo não encontrado
present-remote = Abrir e baixar precisam que este computador tenha o arquivo; conecte-se ao host que o guarda para usar aqui.
present-remote-short = Indisponível em uma conexão remota
present-saved = Salvo em { $where }
present-save-failed = Não foi possível salvar { $name }: { $why }
present-open-failed = Não foi possível abrir { $name }: { $why }
present-loading = Carregando…
bundle-refused = Não foi possível mudar o pacote
bundle-refused-other-bundle = O card { $id } já está no pacote { $other }; tire-o desse antes.
bundle-refused-other-project = O card { $id } não pode entrar no pacote { $pack }: está em outro projeto.
bundle-refused-is-bundle = O card { $id } não pode entrar no pacote { $pack }: ele mesmo é um pacote.
bundle-refused-member = O card { $id } já é membro do pacote { $pack }.
bundle-refused-not-free = O card { $id } não pode entrar no pacote { $pack }: só entram cards da caixa de entrada sem worker.
bundle-refused-parked = O card { $id } não pode entrar no pacote { $pack }: ele espera em needs_you por algo além do portão de consequências; responda ou mova para a caixa de entrada antes.
web-read-only = Este dispositivo só pode olhar. Peça o escopo de controle no host para enviar, anexar ou mover cards.
web-too-many = Uma mensagem leva no máximo 8 imagens.
web-bad-picture = Só dá para anexar imagens PNG, JPEG, GIF e WebP de até 8 MB.
web-bad-file = Dá para anexar arquivos de até 8 MB cada e 16 MB no total; arquivos vazios não.
web-uploading = Uma imagem ainda está subindo; tente de novo em instantes.
web-close-screen = Voltar para a conversa
months-short = jan fev mar abr mai jun jul ago set out nov dez
sum-read-named = leu
sum-edited-named = editou
sum-created-named = criou
ask-waiting = Aguardando a sua resposta
ask-other-row = Outra resposta…
ask-position = Pergunta { $position } de { $count }
ask-hint = ↑↓ para escolher · Enter para enviar
ask-hint-multi = ↑↓ para escolher · Enter para marcar
set-orchestrator-hint = Quanto o orquestrador decide sozinho.
set-sec-advanced = Avançado
set-advanced = Avançado
set-grp-tools = Ferramentas
set-grp-recovery = Confiabilidade
res-empty = Nada rodando agora
res-empty-hint = Agentes, terminais e ajudantes que você iniciar aparecem aqui com o que usam.
welcome-open-board = Abrir o board
welcome-key-board = Board
welcome-key-terminal = Terminal
welcome-key-settings = Ajustes
welcome-key-folder = Abrir pasta

## run_task: o item de tarefas embaixo do composer (card #824)
tasks-title = Tarefas
tasks-cancel = Cancelar
tasks-open-terminal = Abrir no terminal
tasks-run-running = Rodando…
tasks-queued = Na fila…
tasks-cancelled = Cancelada
tasks-machine = máquina
tasks-machine-name = Máquina
tasks-remote = remoto
tasks-running-n = { $n } rodando
tasks-slot = vaga { $n }
tasks-waiting = { $n } na fila
tasks-ago = há { $t }
tasks-legend-mine = esta sessão
tasks-legend-others = outras sessões
tasks-legend-free = livre
tasks-others = { $n } de outras sessões
tasks-kind-build = Build
tasks-kind-test = Test
tasks-kind-lint = Lint
tasks-kind-format = Format
tasks-kind-typecheck = Typecheck
tasks-kind-bench = Bench
tasks-kind-bundle = Bundle
tasks-kind-migrate = Migrações
tasks-kind-deploy = Deploy
tasks-kind-other = Outras
tasks-queue-running = { $kind } { $running }/{ $cap }
tasks-queue-waiting = { $kind } { $n } na fila
tasks-queue-free = { $kind } livre
tasks-ago-s = { $n } s
tasks-ago-min = { $n } min
tasks-ago-h = { $n } h
tasks-why-behind = Na fila de { $queue }: { $place }º
tasks-why-behind-of = Na fila de { $queue }: { $place }º (atrás do { $who })
tasks-why-full = Esperando vaga de { $queue }… { $held }/{ $cap }
tasks-why-cpu = Waiting for CPU… load { $load }
tasks-why-ram = Waiting for RAM… { $free } / { $min } GB
tasks-why-disk = Waiting for disk… { $free } / { $need } GB
tasks-why-same-card = Esperando outra tarefa deste card
tasks-why-gate-slot = Waiting for gate slot…
tasks-why-disk-serial = Esperando outra gate (disco)…
tasks-why-jobserver = Waiting for jobserver…
tasks-why-approval = Esperando a sua aprovação…
task-card-more = e mais { $n }
task-note-started = { $name } começou
task-note-done = { $name } terminou em { $time }
task-note-failed = { $name } falhou em { $time }
task-note-cancelled = { $name } cancelada após { $time }
set-run-task = Tarefas pelo run_task
set-run-task-hint = Comandos pesados ou com efeito (lint, build, test, typecheck, bundle, migrações, deploy) rodam nas filas do Moe pelo run_task; rodar um deles direto no shell de um agente é recusado. Desligado: a ferramenta some, nada é recusado, as tarefas na fila são canceladas e os logs apagados. Um projeto pode sair com enforce = false no .moe/tasks.toml.

# Ajustes → Máquinas (card #917): os computadores que rodam tasks por SSH
set-machines-page = Máquinas
set-machines = Máquinas que rodam tasks
set-machines-hint = Seus outros computadores (devboxes) onde o Moe pode rodar builds e testes por SSH. Eles só rodam tasks: para ver as sessões e o quadro de um Moe em outra máquina, use Conexões. Só você muda esta lista; os agentes não.
set-machines-none = Nenhuma máquina ainda. Tudo roda neste computador.
set-machines-add = Adicionar máquina
set-machines-name = Nome
set-machines-address = Endereço SSH
set-machines-save = Salvar
set-machines-cancel = Cancelar
set-machines-edit = Editar
set-machines-remove = Remover
set-machines-remove-ask = Remover { $name } da lista? Nada é apagado naquela máquina.
set-machines-test = Testar conexão
set-machines-testing = Testando a conexão…
set-machines-running = Rodando agora: { $task }
set-machines-queued = Esperando para rodar: { $task }
set-machines-this-mac = Este Mac
set-machines-workers = Workers ao mesmo tempo · { $n } rodando agora
set-machines-no-limit = sem limite
set-machines-slots = Tarefas ao mesmo tempo: { $project }
set-machines-ok = Funciona: conectou sem senha.
set-machines-tools = git e cargo estão instalados.
set-machines-no-git = Falta o git lá: o Moe precisa dele para enviar o código.
set-machines-no-cargo = Falta o cargo lá: tasks de Rust não vão rodar.
set-machines-free = { $gb } GB livres.
set-machines-fail-login = A máquina recusou o acesso. O Moe conecta sem senha, então configure uma chave SSH para ela.
set-machines-fail-new = Este computador nunca conectou nessa máquina. Conecte uma vez com ssh no terminal e aceite a chave dela.
set-machines-fail-changed = A identidade dessa máquina não é a que este computador conhece. Descubra o motivo antes de usar.
set-machines-fail-address = Nenhuma máquina foi encontrada nesse endereço.
set-machines-fail-unreachable = A máquina não aceitou a conexão. Veja se ela está ligada e com o SSH ativo.
set-machines-fail-timeout = A máquina demorou demais para responder. Veja se ela está ligada e acessível daqui.
set-machines-fail-shell = Conectou, mas a verificação não rodou lá. O Moe precisa do bash nessa máquina.
set-machines-fail-ssh = O Moe não conseguiu abrir o ssh neste computador: { $why }
set-machines-fail-other = Não deu para conectar: { $why }
set-machines-bad-name = Esse nome não serve. Use só letras sem acento, números, - e _; “local” é este computador.
set-machines-bad-address = Esse endereço não serve. Escreva como usuario@example.com, sem espaços nem porta.
set-machines-taken = Já existe uma máquina com esse nome.
set-machines-changed = O arquivo mudou nesse meio-tempo, então nada foi salvo. Confira a lista e tente de novo.
set-machines-broken = O Moe não consegue ler { $path }, então não vai mexer nele. Corrija o arquivo e a lista volta sozinha.
set-machines-io = Não deu para salvar a lista: { $why }

# A interface nova (crates/moe-rune, ADR 0135)
rune-sessions = Sessões
rune-pick = Escolha uma sessão para abrir a conversa.
rune-empty = Esta conversa ainda está vazia.
rune-filter-none = Nenhuma sessão com este filtro.
rune-wait-sessions = Ainda esperando a lista de sessões.
rune-wait-conversation = Ainda esperando esta conversa.
rune-failed-sessions = As sessões não carregaram.
rune-failed-conversation = A conversa não carregou.
rune-older = Carregando mensagens mais antigas…
rune-older-failed = As mensagens mais antigas não carregaram
rune-picture = Imagem { $n }
rune-unreadable = A resposta veio num formato que esta versão não lê: { $why }
rune-this-computer = Este computador
rune-absent = O Moe não está aberto neste computador. Esta janela conecta sozinha quando ele abrir.
rune-opening-moe = Abrindo o Moe…
act-more = Mais ações
act-close = Fechar
act-search-placeholder = Sessão, projeto, palavra ou ação
act-search-none = Nada com essas palavras.
act-group-conversation = Conversa
act-group-connection = Conexão
act-group-window = Janela
act-session-open = Abrir uma sessão
act-session-open-help = Mostra as sessões para escolher uma pelo nome; Enter abre a conversa.
act-sessions-reload = Recarregar as sessões
act-sessions-reload-help = Pede a lista de projetos e de sessões outra vez.
act-filter-all = Todas as sessões
act-filter-all-help = Mostra a lista inteira, sem as arquivadas.
act-filter-running = Sessões em andamento
act-filter-running-help = Mostra só as sessões com um agente trabalhando.
act-filter-idle = Sessões paradas
act-filter-idle-help = Mostra só as sessões sem agente trabalhando e sem nada esperando você.
act-conversation-latest = Ir para o fim da conversa
act-conversation-latest-help = Desce até a mensagem mais recente.
act-conversation-reload = Recarregar a conversa
act-conversation-reload-help = Pede as mensagens da conversa aberta outra vez.
act-connection-pick = Trocar de conexão
act-connection-pick-help = Leva o teclado à lista de computadores; Enter conecta.
act-connection-retry = Conectar de novo
act-connection-retry-help = Tenta outra vez uma conexão que foi recusada.
act-host-open = Abrir o Moe
act-host-open-help = Abre o Moe neste computador quando ele está fechado.
act-search = Busca e comandos
act-search-help = Acha sessões e projetos pelo nome, o texto das conversas e qualquer ação.
act-help = Ajuda e atalhos
act-help-help = Mostra tudo o que dá para fazer aqui e os atalhos.
act-no-session = Não há sessão na lista agora.
act-no-conversation = Abra uma conversa primeiro.
act-at-end = A conversa já está no fim.
act-no-other-connection = Só há uma conexão nesta janela.
act-not-refused = A conexão não foi recusada.
act-not-closed = O Moe já está aberto, ou fica em outro computador.
rune-projects = Projetos
rune-actions = Ações
rune-in-talks = Nas conversas
rune-pinned = Fixados
rune-ungrouped = Sem grupo
rune-elsewhere = Outras pastas
rune-group-empty = Nenhum projeto neste grupo.
rune-archived = arquivada
rune-saving = salvando
rune-mark-waiting = precisa de você
rune-mark-working = trabalhando
rune-mark-finished = terminou
rune-mark-quiet = parada
rune-tab-waiting = { $name } ({ $n })
rune-filter = Escolher o que a lista mostra
rune-only-waiting = Esperando
rune-only-running = Rodando
rune-only-idle = Paradas
rune-only-archived = Arquivadas
rune-chats-none = Nenhuma conversa fora dos projetos.
rune-waiting-none = Nada esperando por você.
rune-wait-projects = Ainda esperando a lista de projetos.
rune-failed-projects = Os projetos não carregaram. As sessões estão por pasta.
rune-offline = Sem conexão com o Moe. Reconectando…
rune-search-busy = Buscando nas conversas…
rune-search-slow = A busca nas conversas está demorando.
rune-search-failed = A busca nas conversas falhou. Tentar de novo
rune-search-offline = Sem conexão: a busca nas conversas continua quando ela voltar.
rune-peek-step = Agora: { $step }
rune-peek-files = { $n ->
    [one] 1 arquivo mudado
   *[other] { $n } arquivos mudados
    }
write-undo = Desfazer
write-slow = O Moe ainda não confirmou
write-not-sent = Sem conexão com o Moe. Nada foi enviado.
write-unknown = A conexão caiu antes da resposta. Confira na lista se mudou: nada é enviado de novo sozinho.
write-move-session-done = Sessão movida
write-move-session-failed = A sessão não foi movida
write-move-session-doing = Mover a sessão.
write-move-project-done = Projeto movido
write-move-project-failed = O projeto não foi movido
write-move-project-doing = Mover o projeto.
write-fold-done = Lista recolhida
write-fold-failed = O que está aberto na lista não foi guardado
write-fold-doing = Guardar o que está aberto na lista.
write-other-done = Feito
write-other-failed = Não foi feito
write-other-doing = Mudança enviada.
why-session-gone = Essa sessão não existe mais.
why-project-gone = Esse projeto saiu da lista.
why-group-gone = Esse grupo não existe mais.
act-filter-waiting = Esperando você
act-filter-waiting-help = Mostra só as sessões que precisam de uma resposta sua.
act-filter-archived = Sessões arquivadas
act-filter-archived-help = Mostra o que foi arquivado; dá para abrir e ler.
act-tabs-switch = Trocar entre Chat e Code
act-tabs-switch-help = Conversas soltas de um lado, projetos com suas sessões do outro.
act-row-fold = Recolher ou abrir a linha
act-row-fold-help = Fecha ou abre o grupo, o projeto ou os agentes da última linha usada. Na lista, também com ← e →.
act-row-up = Mover para cima
act-row-up-help = Sobe o projeto ou a sessão da última linha usada. Também dá para arrastar.
act-row-down = Mover para baixo
act-row-down-help = Desce o projeto ou a sessão da última linha usada. Também dá para arrastar.
act-conversation-summary = Resumo da conversa
act-conversation-summary-help = Mostra o estado, o passo atual e a última mensagem. Na lista, basta parar o mouse na sessão.
act-nav-back = Voltar
act-nav-back-help = Volta à conversa que estava aberta antes.
act-nav-forward = Avançar
act-nav-forward-help = Vai à conversa da qual você voltou.
act-sidebar = Mostrar ou esconder a barra lateral
act-sidebar-help = Dá o espaço todo à conversa; os botões principais ficam na barra de cima.
act-undo = Desfazer a última mudança
act-undo-help = Volta atrás no que o último aviso diz que foi feito, enquanto ele aparece.
act-no-back = Não há conversa anterior.
act-no-forward = Você não voltou de nenhuma conversa.
act-not-here = A ordem só muda no computador onde o Moe roda.
act-no-fold = Escolha na lista uma linha que abre e fecha.
act-no-up = Escolha na lista um projeto ou uma sessão que ainda possa subir.
act-no-down = Escolha na lista um projeto ou uma sessão que ainda possa descer.
act-nothing-done = Não há mudança para desfazer agora.
act-group-session = Esta sessão
act-session-new = Nova conversa
act-session-new-help = Começa uma conversa no projeto da que está aberta; na linha de um projeto, começa nele.
act-selection-clear = Limpar seleção
act-selection-clear-help = Desmarca tudo o que foi selecionado na lista.
act-session-rename = Mudar o nome
act-session-rename-help = Troca o título na barra; Enter guarda e Esc desiste.
act-session-fork = Bifurcar
act-session-fork-help = Abre uma cópia que continua daqui, sem mexer nesta.
act-session-copy = Copiar como Markdown
act-session-copy-help = Põe o texto inteiro na área de transferência.
act-session-orchestrator = Tornar orquestrador
act-session-orchestrator-help = Passa a cuidar do quadro do projeto e dos agentes dele.
act-session-stop = Parar o agente
act-session-stop-help = Interrompe o que o agente está fazendo agora; o que já foi escrito fica.
act-session-select = Selecionar
act-session-select-help = Marca para arquivar ou apagar várias de uma vez; de novo, desmarca.
act-session-archive = Arquivar
act-session-archive-help = Tira da lista e para o agente. Dá para desfazer.
act-session-unarchive = Desarquivar
act-session-unarchive-help = Traz de volta para a lista.
act-session-delete = Apagar
act-session-delete-help = Remove para sempre, com os anexos, depois de perguntar.
act-folder-open = Abrir a pasta
act-folder-open-help = Usa o último programa escolhido nesta janela; o primeiro é o gerenciador de arquivos.
act-folder-files = Gerenciador de arquivos
act-folder-files-help = Mostra a pasta do projeto aberto no Finder ou no programa do sistema.
act-folder-terminal = Terminal
act-folder-terminal-help = Abre a pasta do projeto no terminal.
act-folder-zed = Zed
act-folder-zed-help = Abre a pasta do projeto no Zed.
act-folder-code = Visual Studio Code
act-folder-code-help = Abre a pasta do projeto no Visual Studio Code.
act-folder-cursor = Cursor
act-folder-cursor-help = Abre a pasta do projeto no Cursor.
act-starting = Uma conversa nova já está sendo aberta.
act-only-one = Só dá para fazer com uma sessão de cada vez.
act-not-working = O agente já está parado.
act-archived = Já está arquivada.
act-not-archived = Não está arquivada.
act-no-selection = Nada está selecionado.
act-only-here = Só dá para fazer no computador onde o Moe roda.
ask-cancel = Cancelar
ask-delete = Apagar “{ $title }”?
ask-delete-many = Apagar { $n } sessões?
ask-delete-lost = { $n ->
    [one] A conversa inteira e os anexos dela são apagados para sempre, e o agente para. Não dá para desfazer. Para só tirar da lista, arquive.
   *[other] As conversas inteiras e os anexos delas são apagados para sempre, e os agentes param. Não dá para desfazer. Para só tirar da lista, arquive.
    }
ask-replace = Trocar o orquestrador?
ask-replace-lost = Este projeto já tem um: “{ $old }”. Ele para e vai para as arquivadas, e “{ $new }” fica no lugar.
ask-replace-yes = Trocar
write-new-done = Conversa aberta
write-new-failed = A conversa nova não foi aberta
write-new-doing = Abrir uma conversa nova.
write-fork-done = Sessão bifurcada
write-fork-failed = A sessão não foi bifurcada
write-fork-doing = Bifurcar a sessão.
write-copy-done = Conversa copiada como Markdown
write-copy-failed = A conversa não foi copiada
write-copy-doing = Copiar a conversa.
write-rename-done = Nome mudado
write-rename-failed = O nome não foi mudado
write-rename-doing = Mudar o nome da sessão.
write-archive-done = Arquivada
write-archive-failed = Não foi arquivada
write-archive-doing = Arquivar.
write-unarchive-done = De volta à lista
write-unarchive-failed = Não voltou para a lista
write-unarchive-doing = Desarquivar.
write-delete-done = Apagada
write-delete-failed = Não foi apagada
write-delete-doing = Apagar.
write-promote-done = Agora é o orquestrador do projeto
write-promote-failed = Não virou orquestrador
write-promote-doing = Tornar orquestrador.
write-stop-done = Agente parado
write-stop-failed = O agente não foi parado
write-stop-doing = Parar o agente.
write-open-folder-done = Pasta aberta
write-open-folder-failed = A pasta não foi aberta
write-open-folder-doing = Abrir a pasta.
why-empty-name = O nome não pode ficar vazio.
why-folder-gone = A pasta não existe mais.
why-no-app = Esse programa não está instalado no computador onde o Moe roda.
why-not-a-chat = Só uma conversa comum pode virar orquestrador.
why-orchestrator = O projeto já tem um orquestrador.
why-worktree = Essa é a pasta de trabalho de um agente, não um projeto.

# The board on GitHub (MOE-1160)
gh-changed = do GitHub, @{ $who }: { $what }
gh-comment = do GitHub, @{ $who } comentou: { $what }
gh-comment-ignored = do GitHub: @{ $who } comentou, mas não está na lista de quem pode mexer neste quadro
gh-stranger-issue = { $what }: @{ $who } não está na lista de quem pode mexer neste quadro, então não vira card
gh-not-listed = do GitHub: ignorado, @{ $who } não está na lista de quem pode mexer neste quadro: { $what }
gh-held = do GitHub: @{ $who } pediu { $what }, mas alguém está trabalhando neste card no Moe; nada mudou
gh-waits = do GitHub, @{ $who }: { $what }. Alguém está trabalhando neste card no Moe; vale quando o card ficar livre
gh-both-moe = mudou dos dois lados: a do Moe é mais recente e fica; no GitHub, @{ $who } tinha posto { $what }
gh-both-github = mudou dos dois lados: a do GitHub, de @{ $who }, é mais recente e fica; no Moe era { $what }
gh-private-text = do GitHub: @{ $who } mudou o texto de lá; o spec deste card é privado e não mudou: { $what }
gh-private-title = nada foi para o GitHub: o título tem { $x }
gh-private-spec = o spec não foi para o GitHub: ele tem { $x }
gh-assign-ignored = do GitHub: a issue foi atribuída a @{ $who }, mas por ou para alguém que não pode mexer neste quadro; ignorado
gh-person = com @{ $who }, que pegou o card no GitHub
gh-person-gone = devolvido: a issue não está mais com @{ $who }
gh-person-waits = do GitHub: @{ $who } quer este card, mas alguém está trabalhando nele no Moe; vai para essa pessoa quando ficar livre
gh-not-planned = não planejada
gh-pull = o pull request { $n } entrou
gh-failed = não foi para o GitHub: { $error } (nova tentativa em { $wait } s)
gh-title = título “{ $x }”
gh-text = texto “{ $x }”
gh-lane = coluna { $x }
gh-urgent = urgente
gh-not-urgent = não urgente
gh-out-count = { $n } cards viram issues
gh-out-project = criar o GitHub Project com as colunas do Moe
gh-out-create = criar a issue { $title } ({ $what })
gh-out-change = { $title }: { $what }
gh-out-spec = spec público
gh-out-block = o bloco do Moe no texto
gh-out-text = acertar o texto da issue
gh-back-new = a issue { $n } vira card: { $title }
private-address = um endereço de rede privada
private-machine = o nome de uma máquina privada
private-email = um e-mail
private-home = a pasta pessoal de alguém
private-word = uma palavra da sua lista privada
card-person = com { $who }
card-person-tip = Essa pessoa pegou o card no GitHub. Nenhum worker começa nele.
card-public-spec = Spec público (vai para a issue)
gh-set-title = Quadro no GitHub
gh-set-hint = Os cards viram issues e um GitHub Project mostra o quadro, nos dois sentidos. Vem desligado. Specs e notas ficam aqui, a não ser que você marque o spec de um card como público.
gh-set-setup = Configurar
gh-set-repo = Repositório (dono/repo)
gh-set-number = Número do GitHub Project (vazio: o Moe cria um)
gh-set-number-bad = O número do GitHub Project só tem dígitos.
gh-set-people = Quem pode mexer no quadro pelo GitHub, além do dono do repositório
gh-set-preview = Ver o que iria
gh-set-turn-on = Ligar
gh-set-turn-off = Desligar
gh-set-out = Do Moe para o GitHub
gh-set-back = Do GitHub para o Moe
gh-set-held = Fica onde está
gh-set-nothing = Nada
gh-set-wait = Perguntando ao GitHub…
gh-set-off = Desligado. O Moe não envia nada deste quadro.
gh-set-first = Ligado. A primeira rodada está a caminho.
gh-set-synced = Ligado e em dia.
gh-set-problem = Ligado, mas a última rodada falhou: { $error }
why-repository = Escreva o repositório como dono/repo.
why-person = Uma das pessoas não é um usuário do GitHub.
why-private-list = Falta a lista de palavras privadas. Crie o arquivo private-words.txt na pasta de dados do Moe, uma palavra por linha, para nada privado sair.
why-card-with-person = Alguém pegou este card no GitHub. Ele volta quando a issue não estiver mais com essa pessoa.
gh-set-reading = Lendo como este quadro vai para o GitHub…
gh-set-failed = O GitHub ou o Moe não respondeu.
act-no-project = Abra uma conversa de um projeto primeiro.
act-github-not-here = Isso só muda no computador onde o Moe roda.
act-conversation-github = Quadro no GitHub
act-conversation-github-help = Faz os cards deste projeto virarem issues de um repositório, e mostra antes o que iria.
write-github-done = Quadro no GitHub: salvo
write-github-failed = O quadro no GitHub não foi salvo
write-github-doing = As escolhas do GitHub foram enviadas.
