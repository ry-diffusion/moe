# Moe — Português (Brasil)

composer-placeholder = Descreva uma tarefa ou faça uma pergunta
composer-placeholder-short = Mensagem para o agente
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
queue-starting = Esperando para iniciar o agente
queue-joining = Entra depois deste passo
queue-asleep = Vai às { $at }, quando o limite voltar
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
this-mac = Este Mac
machine-where = Onde roda
machine-both = { $owner } · tarefas em { $tasks }
session-owner = Dona da sessão
session-here = { $agent } roda aqui
tasks-place = Tarefas e compilação
tasks-here = Build e testes do projeto todo
tasks-far = Só dá para trocar no próprio computador
tasks-gone = Não está mais na lista
machine-connecting = Conectando…
machine-disconnected = Sem ligação agora
machine-list-failed = A lista não veio
set-of-which = Configurações de
computer-away = Sem ligação com { $name }. Nele, veja se o Moe está aberto e se a rede privada (como o Tailscale) está ligada.
upload-progress = { $sent } de { $total } · parte { $part } de { $parts }
upload-sent = { $size } · enviado
upload-cap = até { $size } por arquivo
web-scope-control = Controle
web-scope-read = Leitura
web-host-up = conectado a { $host }
web-host-down = sem conexão com { $host }
review = Revisão
subagents = Mates · { $n }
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
set-title = Configurações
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
set-grp-flow = Issues e piloto automático
set-general = Geral
set-about = Sobre
set-appearance = Aparência
set-appearance-system = Sistema
set-appearance-light = Claro
set-appearance-dark = Escuro
set-chat-style = Estilo
set-chat-style-hint = Como o chat de uma sessão é desenhado. O Antigravity é mais arredondado e espaçoso. O Moe mostra cada passo no seu quadro, com o código e a saída à vista.
set-chat-style-claude = Claude
set-chat-style-antigravity = Antigravity
set-chat-style-moe = Moe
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
set-push-hint = Desligado enquanto vazio. Envia só "MOE-7 título curto — precisa de você" (o código da issue, com as letras do projeto, e o título, cortados em 60 caracteres) quando uma issue precisa de você, e uma linha por dia com quantos foram entregues; nunca spec, código ou notas.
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
lane-older = { $n } issues mais antigas não aparecem aqui
archived-n = Arquivadas · { $n }
bar-name = Conversa aberta
bar-notices = Avisos do Moe
bar-tools = Ferramentas desta página
bar-plugins = Plugins
changed-n = { $n ->
    [one] 1 arquivo mudou
   *[other] { $n } arquivos mudaram
}
changed-review = Revisar
art-note = Comente esta entrega
art-note-send = Enviar o comentário ao agente
art-note-said = Sobre "{ $title }": { $note }
art-go = Pode seguir
art-go-help = Diz ao agente que esta entrega está aprovada. O que estiver escrito vai junto.
art-go-said = Aprovei "{ $title }". Pode seguir.
art-go-with = Aprovei "{ $title }". Pode seguir, com isto: { $note }
# Um plano: nada dele começa antes da resposta da pessoa.
art-plan = Plano
art-plan-waits = Espera por você
art-plan-approved = Aprovado
art-plan-later = Ficou para depois
art-plan-replaced = Mudou
art-plan-change = Mudar algo ou perguntar
art-plan-issue = Issue { $code }
art-plan-issue-open = Abrir a issue
card-parts = Partes
art-plan-recommended = Recomendado
art-plan-picked = O que eu escolhi:
art-plan-unpicked = (não escolhi)
art-plan-nothing-yet = Nada começa antes do seu sim.
art-plan-start = Pode começar
art-plan-start-issue = Pode começar { $code }
art-plan-start-help = O trabalho começa, e o que o plano diz em Impacto fica aceito por você. O que estiver escrito vai junto.
art-plan-start-said = Pode começar{ $what }.
art-plan-start-with = Pode começar{ $what }. Com isto: { $note }
art-plan-no = Agora não
art-plan-no-help = Nada deste plano começa. Dá para aprovar depois.
art-plan-no-said = Agora não{ $what }. Não comece nada deste plano.
art-plan-no-with = Agora não{ $what }. Não comece nada deste plano. { $note }
art-plan-newer = Este plano mudou depois desta versão.
art-plan-newer-open = Ver a versão nova
art-plan-was-approved = Você aprovou às { $time }.
art-plan-was-approved-said = Você aprovou às { $time }, com estas palavras: "{ $said }"
art-plan-was-later = Você deixou para depois às { $time }. Nada dele começou.
art-plan-was-later-said = Você deixou para depois às { $time }, com estas palavras: "{ $said }". Nada dele começou.
# O que fica na issue quando a pessoa aceita as consequências.
card-accepted = Você aceitou as consequências.
draft-parts-done = Todas as partes terminaram.
plan-accepted = Você aprovou o plano "{ $title }".
plan-accepted-said = Você aprovou o plano "{ $title }" com estas palavras: "{ $said }"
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
    [one] chamou { $n } Mate
   *[other] chamou { $n } Mates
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
sum-interrupted = { $n ->
    [one] 1 interrompido
   *[other] { $n } interrompidos
}
sum-unanswered = { $n } sem resposta
perm-default = Manual
perm-acceptEdits = Aceitar edições
perm-plan = Planejamento
perm-auto = Automático
perm-bypassPermissions = Ignorar permissões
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
verb-wrote = Escreveu
verb-wrote-live = Escrevendo
verb-wrote-failed = Falha ao escrever
# What came of a step, at the end of its line (style Moe).
step-lines = { $n ->
    [one] 1 linha
   *[other] { $n } linhas
}
step-files = { $n ->
    [0] Nada encontrado
    [one] 1 arquivo
   *[other] { $n } arquivos
}
step-found = { $files ->
    [0] Nada encontrado
    [one] { $n } em 1 arquivo
   *[other] { $n } em { $files } arquivos
}
step-more-lines = { $n ->
    [one] Mostrar mais 1 linha
   *[other] Mostrar mais { $n } linhas
}
step-began = Começou
step-lost = Sem resposta
step-lost-hint = Parou de responder antes de terminar. Não se sabe como acabou.
step-interrupted = Interrompido
step-waits = Espera você
step-turn = trabalhando há { $time }
verb-ran = Executou
verb-typed = No terminal
term-open-tab = Abrir esta aba no Terminal
verb-ran-live = Executando
verb-ran-failed = Falha ao executar
verb-agent = Mate terminou
verb-agent-live = Mate trabalhando em
verb-agent-failed = Mate falhou em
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
compacting-leaving = Guardando tudo o que importa para o { $to } continuar…
compacted-leaving = Contexto inteiro guardado para o { $to }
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
board-machine-workers = { $machine } { $n }/{ $max } agentes{ $waiting ->
        [0] {""}
       *[other] {" · "}{ $waiting } esperando vaga
    }
card-heavy-place = máquina { $n }
card-holds-slot = Prende uma vaga
orch-start = Ligar orquestrador
orch-open = Abrir orquestrador
orch-session = Orquestrador · { $name }
lane-draft = Rascunho
card-part-of = Parte de { $of }
lane-inbox = Entrada
lane-building = Fazendo
lane-validating = Verificando
lane-needs_you = Precisa de você
lane-paused = Pausado
lane-ready = Pronta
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
consequences-gate-tip = Uma issue cujas consequências pontuam 4 ou 5 em algum eixo, ou que não dá para desfazer, espera em Precisa de você antes de um agente começar.
card-move = Mover para
card-click-open = Clique para abrir
m-board = Quadro do Projeto
m-restart = Reiniciar o Moe
sys-orchestrator = Instruções do orquestrador
sys-worker = Briefing da issue
board-empty = Nenhuma issue ainda
board-empty-hint = Peça do seu jeito, na barra desta página. O orquestrador transforma o pedido em issues, põe agentes para trabalhar e chama você só quando precisar.
orch-off = Orquestrador desligado
orch-off-hint = liga sozinho quando você pedir algo
orch-starting = Ligando o orquestrador…
orch-working = Orquestrador trabalhando
orch-idle = Orquestrador esperando
orch-error = Erro no orquestrador
lane-empty-inbox = O orquestrador põe aqui o que decidir fazer.
lane-empty-building = Agentes trabalhando aparecem aqui.
lane-empty-validating = O Moe roda os testes do projeto aqui.
lane-empty-needs_you = Nada esperando por você.
lane-empty-paused = Ponha aqui o que fica pra depois. Nada volta a andar sozinho.
lane-empty-done = Integrados e verificados.
worker-starting = iniciando
worker-working = trabalhando
worker-working-for = trabalhando há { $m } min
worker-idle = parado
worker-minutes = { $m } min
worker-hours = { $h } h
worker-days = { $d } d
proj-branch = Trocar de branch
proj-remove = Remover da lista
branch-switched = Agora em { $branch }
orchestrator = Orquestrador
orch-wip = Agentes ao mesmo tempo
orch-queue = Fila de início (ordem das issues no inbox)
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
orch-empty-sub = Diga o que você quer neste projeto. Ele planeja o trabalho, divide em issues e põe agentes nelas.
orch-sug-state = Me mostra o estado do projeto
orch-sug-fix = Tem algo quebrado? Verifica e conserta
orch-sug-plan = Vamos planejar a próxima feature
orch-sug-review = Revise o que está pendente nas issues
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
orch-agent-next = Vale na próxima vez que o orquestrador ligar
orch-restart = Reiniciar orquestrador agora
orch-workers = Executores
orch-lean = Agentes enxutos (só os MCPs do Moe)
orch-reviewers = Revisores
role-worker = Executor
role-reviewer = Revisor
review-adversary = Adversário
review-not-kept = A rodada da revisão não pôde ser guardada, e ninguém foi chamado. Mova a issue de novo para conferência.
review-nobody = Ninguém conseguiu revisar a mudança: dois revisores terminaram sem veredito. Mova a issue para conferência para tentar de novo, ou leia você.
review-round-ended = A rodada { $n } da revisão terminou: { $how }
review-end-approved = aprovada
review-end-changes = pediram mudança
review-end-refused = o caminho foi recusado, e a issue voltou a rascunho
review-end-person = sem acordo, agora a decisão é sua
review-end-failed = ninguém conseguiu revisar
review-two-sides = { $n } rodadas de revisão terminaram sem acordo, e a decisão é sua.
    A revisão diz: { $review }
    Quem fez diz: { $made }
review-said-nothing = nada foi dito
review-adversary-asked = A próxima rodada também tem um adversário, pedido por um agente
review-ask-member = Quero { $member } na revisão desta issue: { $why } Marque na issue se você concorda. Sem resposta, a revisão comum segue.
set-default-engine = Agente das novas conversas
set-default-engine-hint = O agente com que uma conversa nova começa.
set-grades = O que cada perfil quer dizer
set-grades-hint = Troque um modelo aqui, e todo lugar que usa o perfil muda junto.
set-grades-same = No { $engine } os quatro perfis usam o mesmo modelo.
grade-spare = reserva
grade-spare-none = nenhuma
grade-lite = Leve
grade-lite-hint = Busca e lê.
grade-normal = Normal
grade-normal-hint = Faz o que já está bem explicado.
grade-hard = Forte
grade-hard-hint = Trabalho delicado e desenho.
grade-extreme = Extremo
grade-extreme-hint = O que o Forte não resolveu.
set-cli-status = Agentes instalados (CLI)
set-cli-found = Instalado
set-cli-missing = Não encontrado
set-account-none = Não conectado
set-account-add = Adicionar conta
set-account-signin = Entrar
set-account-remove = Remover
set-account-default = Padrão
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
err-agent-exited = O agente fechou antes de terminar.
err-limit-back = Volta às { $at }.
sel-count = { $n ->
    [one] 1 selecionado
   *[other] { $n } selecionados
    }
sel-clear = Limpar seleção
set-copy-cmd = Copiar comando
set-perm-ui = UI
set-perm-board = Issues
set-perm-copy = Área de transferência
set-perm-read = Leitura
set-perm-mcp = MCP
set-perm-open = Abrir
set-perm-exec = Executa programas como você (acesso total)

owner-scm = Repositório
toast-more = +{ $n } mais
# Moe's own tools as cards in the conversation
mc-board_add = Issue {$n} criada
mc-board_add-live = Criando issue…
mc-board_move = {$n} movido
mc-board_move-live = Movendo {$n}…
mc-board_comment = Comentário em {$n}
mc-board_comment-live = Comentando em {$n}…
mc-board_decide = Decisão em {$n}
mc-board_decide-live = Registrando decisão em {$n}…
mc-board_list = Board lido
mc-board_list-live = Lendo o board…
mc-board_list-card = Issue {$n} lida
mc-board_list-card-live = Lendo a issue {$n}…
mc-board_list-all = Board inteiro lido
mc-board_list-all-live = Lendo o board inteiro…
mc-spawn_worker = Executor iniciado em {$what}
mc-spawn_worker-live = Iniciando Executor em {$what}…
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
mc-name-board_add = criar issue
mc-name-board_move = mover issue
mc-name-board_comment = comentar
mc-name-board_decide = registrar decisão
mc-name-board_list = ler board
mc-name-spawn_worker = iniciar Executor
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
    [one] 1 turno ou agente em andamento será interrompido.
   *[other] { $n } turnos ou agentes em andamento serão interrompidos.
} As issues ficam onde estão; os leases vão expirar.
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
perm-never = Nunca permitir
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
m-migrate-workers = Executores ativos
m-migrate-preset-claude = Tudo para Claude: Opus no orquestrador, Sonnet nos agentes
m-migrate-preset-codex = Tudo para Codex
m-migrate-all = Todas as sessões do projeto
migrated-divider = Passou de { $from } para { $to }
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
br-btn = Impacto
br-title = Impacto
br-risk-low = Risco baixo
br-risk-med = Risco médio
br-risk-high = Risco alto
br-callers = { $n ->
    [one] 1 arquivo tem as mesmas palavras do que mudou
   *[other] { $n } arquivos têm as mesmas palavras do que mudou
    }
br-no-callers = Nenhum outro arquivo tem as mesmas palavras do que mudou.
br-users = { $n ->
    [one] 1 outro arquivo usa o que mudou, sem contar os testes
   *[other] { $n } outros arquivos usam o que mudou, sem contar os testes
    }
br-no-users = Fora os testes, nenhum outro arquivo usa o que mudou, até onde o mapa vê.
br-words = Isto compara palavras e pode apontar arquivos que não têm a ver. O mapa de símbolos mostra quem usa mesmo.
br-map = Abrir o mapa de símbolos
br-used = { $name } é usado por
br-rest = E mais { $n } (testes: { $tests }, talvez: { $maybe })
br-free = Ninguém mais usa: { $names }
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
design-refresh = Atualizar
design-preview = Pré-visualizar protótipo
design-send = Enviar ao agente
design-comments = Comentários
design-loading = Carregando…
design-files = Arquivos de design
design-no-files = Este projeto não tem arquivo .figcraft.
design-file-open = Abrir
design-save = Salvar no projeto
design-save-copy = Salvar uma cópia
design-drawn-by = { $who } desenha · { $file }
design-whole = Abrir em Views, na tela inteira
design-download = Baixar o editor ({ $mb } MB)
design-no-server = O FigCraft não tem servidor para Mac com Intel nem para este sistema.
design-no-door = Ligue o acesso remoto neste computador, ou abra o Moe no navegador.
write-design-install-done = Editor baixado
write-design-install-failed = O editor não foi baixado
write-design-install-doing = Baixar o editor.
write-design-open-done = Design aberto
write-design-open-failed = O design não abriu
write-design-open-doing = Abrir o design.
write-design-save-done = Salvo no projeto
write-design-save-failed = Não foi salvo
write-design-save-doing = Salvar o design.
why-design-changed = O arquivo mudou no disco depois que o editor abriu. Nada foi gravado.
why-design-app-newer = O FigCraft instalado aqui é mais novo que o editor. Salve uma cópia.
why-design-editor = O editor de design não está completo neste computador.
why-design-through = Design ainda não abre por outro computador.
design-empty-page = Esta página não tem camadas no topo.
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
autopilot-tip = Autopilot: o Moe integra issues prontas, com a fila ligada, inicia a próxima issue quando um agente fica livre e, no projeto do próprio Moe, recompila e reinicia o app num momento calmo. Só chama você quando algo precisa de você. Issues com muito atrito ou impacto irreversível esperam por você antes de um agente começar.
autopilot-disk-low = Autopilot pausado: pouco disco
autopilot-disk-low-body = Só { $gb } GB livres; nenhum agente começa e nada integra até haver { $need } GB.
autopilot-disk-low-body-freed = Só { $gb } GB livres ({ $freed } GB de builds antigos acabaram de ser limpos); nenhum agente começa e nada integra até haver { $need } GB.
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
integrate-landed = Issue { $n } integrada
integrate-failed = Issue { $n } não foi integrada

council-form-decided = Decidido pelo conselho: { $choice } (placar { $score })
council-form-overrule = Responder diferente
council-allowed = O conselho permitiu desta vez: { $choice }
council-rejected = O conselho recusou: { $choice }
fsd-on = Conselho de agentes
fsd-off = Conselho desligado
fsd-tip = Conselho de agentes: três agentes (produto, engenharia, risco) responde às perguntas que esperariam por você. O limite é o do seu plano. Ações irreversíveis ou que atingem o mundo externo ficam sempre com você. Precisa do Autopilot.
fsd-toast-on = Conselho de agentes ligado
fsd-toast-on-body = A partir de agora o conselho responde às perguntas e pedidos de permissão dos agentes, inclusive os que já estão rodando. O limite é o do uso do seu plano. Shell, rede, MCP e ações irreversíveis continuam com você.
fsd-toast-off = Conselho de agentes desligado
fsd-toast-off-body = As perguntas e pedidos de permissão dos agentes voltam a chegar para você.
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
set-remote = Acesso remoto
set-remote-page = Acesso remoto
set-remote-hint = Deixa aparelhos pareados chegarem a este Moe por uma porta só desta máquina (127.0.0.1): use túnel SSH ou Tailscale. Fica desligado toda vez que o Moe abre e só liga depois do Touch ID ou da sua senha.
set-remote-warning = Um aparelho com escopo Controle pode executar comandos nesta máquina. Pareie só aparelhos em que você confia.
set-remote-pair = Parear aparelho…
set-remote-conn = Conexões
set-remote-accept = Aceitar conexões
set-remote-state-on = Aberto em { $addr }, só com um aparelho já pareado
set-remote-state-off = Só neste computador (127.0.0.1) e só com um aparelho já pareado
set-remote-asking = Aguardando o Touch ID ou a sua senha…
set-through-trying = Ligando…
set-through-problem = Este computador não chega em { $machine }. Veja se { $machine } está ligada e se a rede privada daqui (Tailscale, por exemplo) está ativa. O Moe tenta de novo sozinho. Detalhe: { $why }.
set-through-stopped = Parado: { $why }. Desligue e ligue para parear de novo.
set-remote-was-on = Estava ligado antes do último reinício. Continua desligado até você ligar de novo.
set-remote-no-device = Nenhum aparelho pareado. Pareie um aparelho primeiro e ligue de novo.
set-remote-cancelled = A autenticação foi cancelada. Nada foi ligado.
set-remote-auth-failed = A autenticação falhou ({ $why }). Nada foi ligado.
set-remote-bind-failed = Não foi possível abrir a porta ({ $why }). Nada foi ligado.
set-remote-unavailable = Ainda não disponível neste build: espera o token no Keychain e as checagens do navegador.
set-remote-already-on = Já está ligado.
set-remote-devices = Aparelhos pareados
set-remote-scope-control = Controle
set-remote-scope-read = Leitura
set-remote-badge-control = Controle
set-remote-badge-read = Leitura
set-remote-make-read = Mudar para Leitura: só acompanha as sessões e as issues
set-remote-make-control = Mudar para Controle: conversa, envia arquivos e executa comandos
set-remote-seen-never = nunca conectou
set-remote-seen = último acesso: { $when }
set-remote-ago-now = agora
set-remote-ago-min = há { $n } min
set-remote-ago-h = há { $n } h
set-remote-ago-yesterday = ontem
set-remote-ago-days = há { $n } dias
set-remote-revoke = Remover
set-remote-revoked = { $name } removido. A conexão foi fechada.
set-remote-revoked-last = { $name } removido. Era o último aparelho, então as conexões foram desligadas.
set-remote-revoke-failed = Não foi possível remover { $name }.
set-remote-granted = { $name } agora tem o escopo { $scope }.
set-remote-grant-failed = Não foi possível mudar o escopo de { $name }.
set-remote-pair-failed = Não foi possível abrir o pareamento ({ $why }).
set-remote-origins = Origens permitidas no navegador
set-remote-origins-d = fechado por padrão: sem origem na lista, o navegador não entra
set-remote-origins-none = Nenhuma origem: o navegador não entra.
set-remote-origins-edit = Só leitura aqui: a lista vem do web.conf na pasta de dados do Moe e de MOE_WEB_ORIGINS.
set-pair-what = O que o aparelho pode fazer
set-pair-open = Aponte a câmera do celular, ou abra o endereço, e digite o código
set-phone-title = No celular
set-phone-hint = Precisa do Tailscale, com a mesma conta, neste computador e no celular. Ninguém de fora da sua rede chega aqui, e o Tailscale cifra o caminho.
set-phone-1 = 1. No Terminal deste computador, uma vez só:
set-phone-2 = 2. Cole o endereço que ele mostrou:
set-phone-3 = 3. Pareie um aparelho, aqui em cima, e ligue "Aceitar conexões". Na página do celular, "Adicionar à tela de início" deixa o Moe como um aplicativo.
set-phone-at = Endereço deste Moe no celular
set-phone-use = Usar este endereço
set-pair-point = No aparelho, aponte a câmera ou digite o código
set-pair-copy = Copiar o código
set-pair-expires = expira em { $left }
set-pair-name = Nome do aparelho
set-pair-name-d = o aparelho informa o próprio nome ao entrar
set-pair-none-yet = Nenhum aparelho entrou ainda
set-pair-waiting = aguardando o código
set-pair-done = { $name } entrou com o escopo { $scope }.
set-pair-expired = O código expirou e nada foi pareado. Gere outro código.
set-pair-later = Para tirar o acesso depois: Configurações › Aparelhos › Remover.
set-pair-cancel = Cancelar
set-pair-again = Gerar outro código

# Bots (card #616, ADR 0083)
bot-badge = Bot
agent-badge = Agente
bot-moe-about = Código e orquestrador: passa o "implementa isso" ao orquestrador do projeto, que cria a issue
bot-fujoshi-about = Só conversa, sem as ferramentas do orquestrador
set-bots-title = Bots
set-bots-hint = Escreva @ e o nome de um bot no começo de uma mensagem em qualquer conversa e ele responde ali mesmo, com o que foi dito até agora. O Moe é o padrão.
set-bot-builtin = Embutido
set-bot-name = Nome
set-bot-name-hint = O que você digita depois do @, sem espaços
set-bot-avatar = Avatar
set-bot-avatar-hint = Uma letra ou um emoji
set-bot-engine = Agente
set-bot-engine-own = A da própria conversa
set-bot-account = Conta
set-bot-account-default = Conta padrão
set-bot-instructions = Instruções
set-bot-board = Acesso ao orquestrador
set-bot-board-hint = Deixa o bot mandar pedidos ao orquestrador do projeto, que decide as issues. Desligado: ele só conversa.
set-bot-cost = Cada resposta usa { $engine }, { $account }: conta no plano dessa conta.
set-bot-cost-own = Cada resposta usa o agente e a conta da conversa em que o bot é chamado: conta no plano dessa conta.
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
plan-cards = Abrir as primeiras tarefas em Issues e começar pela primeira.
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

    O Moe já criou o projeto em { $folder }: um projeto Rojo para o Roblox Studio, com código Luau em src/ e um README que explica como abrir. É um repositório git na main com um commit, e estas primeiras issues já estão abertas em Issues:

    { $cards }

    Continue daqui: comece pela primeira issue. O usuário não sabe programar, então fale em palavras simples e, quando algo depender dele fora do Moe (instalar o Roblox Studio, ligar o plugin do Rojo, testar no jogo), diga exatamente onde clicar.
brief-generic = Quero criar isto: { $idea }

    O Moe já criou o projeto em { $folder } como repositório git na main, e estas primeiras issues já estão abertas em Issues:

    { $cards }

    Continue daqui: comece pela primeira issue. O usuário não sabe programar, então fale em palavras simples.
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
plain-done = { $n ->
    [one] { $n } pronto
   *[other] { $n } prontos
}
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
set-connect-hint = Mostra as sessões e as issues de um Moe que roda em outra máquina. Use o endereço de um túnel SSH ou de uma porta do Tailscale. Para rodar compilações e testes em outra máquina, adicione-a acima.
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
set-connect-notfound = Essa sessão ou issue não está no host.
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
ui-reply-drop = Cancelar a resposta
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
turn-cut = O agente parou no meio desta resposta: o Moe ou o computador fechou de repente. Mande outra mensagem, e ele continua daqui.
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
bundle-join-n = Juntar { $n } issues num pacote
bundle-join-max = Juntar num pacote (no máximo { $max } issues)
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
bundle-select-tip = Ctrl/⌘ + clique seleciona issues para juntar
# Arquivos que o agente apresenta no chat (card #699)
present-open = Abrir
present-download = Baixar
present-download-all = Baixar tudo
view-steps = { $n ->
    [one] { $n } passo
   *[other] { $n } passos
}
view-passed = { $n ->
    [one] { $n } passou
   *[other] { $n } passaram
}
view-failed = { $n ->
    [one] { $n } falhou
   *[other] { $n } falharam
}
view-reported = Relato do { $who }; o Moe não executou
view-step-passed = Passou
view-step-failed = Falhou
present-missing = Arquivo não encontrado
present-remote = Abrir e baixar precisam que este computador tenha o arquivo; conecte-se ao host que o guarda para usar aqui.
present-remote-short = Indisponível em uma conexão remota
present-saved = Salvo em { $where }
present-save-failed = Não foi possível salvar { $name }: { $why }
present-open-failed = Não foi possível abrir { $name }: { $why }
present-loading = Carregando…
bundle-refused = Não foi possível mudar o pacote
bundle-refused-other-bundle = A issue { $id } já está no pacote { $other }; tire-a desse antes.
bundle-refused-other-project = A issue { $id } não pode entrar no pacote { $pack }: está em outro projeto.
bundle-refused-is-bundle = A issue { $id } não pode entrar no pacote { $pack }: ela mesma é um pacote.
bundle-refused-member = A issue { $id } já é membro do pacote { $pack }.
bundle-refused-not-free = A issue { $id } não pode entrar no pacote { $pack }: só entram issues da caixa de entrada sem agente.
bundle-refused-parked = A issue { $id } não pode entrar no pacote { $pack }: ela espera em needs_you por algo além do portão de consequências; responda ou mova para a caixa de entrada antes.
web-read-only = Este dispositivo só pode olhar. Peça o escopo de controle no host para enviar, anexar ou mover issues.
web-too-many = Uma mensagem leva no máximo 8 imagens.
web-bad-picture = Só dá para anexar imagens PNG, JPEG, GIF e WebP de até 8 MB.
web-bad-file = Dá para anexar arquivos de até 8 MB cada e 16 MB no total; arquivos vazios não.
web-uploading = Uma imagem ainda está subindo; tente de novo em instantes.
web-close-screen = Voltar para a conversa
months-short = jan fev mar abr mai jun jul ago set out nov dez
weekdays = segunda terça quarta quinta sexta sábado domingo
day-today = Hoje
day-yesterday = Ontem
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
set-grp-talks = Conversas
set-move-conversations = Mover conversas para outro computador
set-move-conversations-hint = Uma conversa vai inteira, ou com um resumo, para outro computador da sua conta que tem o mesmo projeto, e continua lá. Desligado, nenhuma sai daqui nem chega; o que já mudou continua onde está.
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
tasks-why-cpu = Esperando o processador desocupar… carga { $load }
tasks-why-ram = Esperando memória… { $free } de { $min } GB livres
tasks-why-disk = Esperando espaço no disco… { $free } de { $need } GB livres
tasks-why-same-card = Esperando outra tarefa desta issue
tasks-why-gate-slot = Esperando vaga para a verificação…
tasks-why-disk-serial = Esperando outra verificação (disco)…
tasks-why-jobserver = Esperando vaga para compilar…
tasks-why-approval = Esperando a sua aprovação…
task-card-more = e mais { $n }
task-note-started = { $name } começou
task-note-done = { $name } terminou em { $time }
task-note-failed = { $name } falhou em { $time }
task-note-cancelled = { $name } cancelada após { $time }
set-run-task = Tarefas pelo run_task
set-run-task-hint = Comandos pesados ou com efeito (lint, build, test, typecheck, bundle, migrações, deploy) rodam nas filas do Moe pelo run_task; rodar um deles direto no shell de um agente é recusado. Desligado: a ferramenta some, nada é recusado, as tarefas na fila são canceladas e os logs apagados. Um projeto pode sair com enforce = false no .moe/tasks.toml.
set-script-only = Claude e Codex só com o script
set-script-only-hint = O agente trabalha com uma ferramenta só, o script, e cada arquivo lido, edição e comando aparece como uma etapa. O shell e as edições dele somem. No Claude, os conectores da internet e da conta claude.ai não funcionam. No Codex, sai a sandbox dele: quem pede licença é o Moe, pelo modo da conversa. Uma conversa que já existe passa para o script na próxima mensagem, e o menu dela (⋯) muda só aquela.

# Ajustes → Máquinas (card #917): os computadores que rodam tasks por SSH
set-machines-page = Máquinas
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
set-machines-workers = Executores ao mesmo tempo · { $n } rodando agora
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

# A interface nova (crates/moe-ui, ADR 0135)
ui-sessions = Sessões
ui-pick = Escolha uma sessão para abrir a conversa.
ui-empty = Esta conversa ainda está vazia.
ui-filter-none = Nenhuma sessão com este filtro.
ui-wait-sessions = Ainda esperando a lista de sessões.
ui-wait-conversation = Ainda esperando esta conversa.
ui-failed-sessions = As sessões não carregaram.
ui-failed-conversation = A conversa não carregou.
ui-older = Carregando mensagens mais antigas…
ui-older-failed = As mensagens mais antigas não carregaram
ui-picture = Imagem { $n }
ui-unreadable = A resposta veio num formato que esta versão não lê: { $why }
ui-this-computer = Este computador
ui-absent = O Moe não está aberto neste computador. Esta janela conecta sozinha quando ele abrir.
ui-opening-moe = Abrindo o Moe…
act-more = Mais ações
act-cancel = Cancelar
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
act-conversation-latest = Ir para o fim
act-conversation-latest-help = Desce até a mensagem mais recente.
act-conversation-reload = Recarregar a conversa
act-conversation-reload-help = Pede as mensagens da conversa aberta outra vez.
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
act-not-refused = A conexão não foi recusada.
act-not-closed = O Moe já está aberto, ou fica em outro computador.
ui-projects = Projetos
ui-actions = Ações
ui-in-talks = Nas conversas
ui-pinned = Fixados
ui-ungrouped = Sem grupo
ui-elsewhere = Outras pastas
ui-group-empty = Nenhum projeto neste grupo.
ui-archived = arquivada
ui-failed-mark = falhou
ui-saving = salvando
ui-mark-waiting = precisa de você
ui-mark-working = trabalhando
ui-mark-finished = terminou
ui-mark-quiet = parada
ui-tab-waiting = { $name } ({ $n })
ui-filter = Escolher o que a lista mostra
ui-only-waiting = Esperando
ui-only-running = Rodando
ui-only-idle = Paradas
ui-only-archived = Arquivadas
ui-chats-none = Nenhuma conversa fora dos projetos.
ui-waiting-none = Nada esperando por você.
ui-wait-projects = Ainda esperando a lista de projetos.
ui-failed-projects = Os projetos não carregaram. As sessões estão por pasta.
ui-offline = Sem conexão com o Moe. Reconectando…
ui-search-busy = Buscando nas conversas…
ui-search-slow = A busca nas conversas está demorando.
ui-search-failed = A busca nas conversas falhou. Tentar de novo
ui-search-offline = Sem conexão: a busca nas conversas continua quando ela voltar.
ui-peek-step = Agora: { $step }
ui-peek-files = { $n ->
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
act-session-orchestrator-help = Passa a cuidar das issues do projeto e dos agentes dele.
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
act-only-claude = Só uma conversa com o Claude ou o Codex tem o script.
act-only-one =Só dá para fazer com uma sessão de cada vez.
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
ask-stops = Parar o que está em segundo plano?
ask-stops-lost = O agente deixou isto rodando, e para junto com a troca de ferramentas:
ask-stops-yes = Parar e trocar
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
ui-more-actions = Mais ações
ui-icon-hint = O ícone aparece no app atual. Aqui o projeto ainda mostra a inicial.
proj-code = Código das issues
proj-code-hint = De 2 a 5 letras, como EXA em EXA-12. As issues guardam o número.
ui-branches-wait = Lendo os branches da pasta.
ui-branches-failed = Os branches não foram lidos
ui-branches-none = Essa pasta não tem branches.
ui-notices-wait = Lendo os avisos.
ui-notices-failed = Os avisos não foram lidos
ui-notices-none = Nenhum aviso ainda.
ui-notice-close = Dispensar o aviso
act-group-project = Projetos e grupos
act-project-new = Novo projeto (abrir uma pasta)
act-project-new-help = Escolhe uma pasta, põe na lista e abre o orquestrador dela.
act-project-add = Adicionar pasta existente
act-project-add-help = Põe uma pasta na lista, sem começar nada nela.
act-project-move = Mover para grupo…
act-project-move-help = Escolhe em que parte da lista o projeto fica, como ao arrastar.
act-project-edit = Editar projeto…
act-project-edit-help = Muda o nome, o ícone e o código das issues.
act-project-branch = Trocar de branch…
act-project-branch-help = Escolhe outro branch da pasta do projeto.
act-project-orchestrator = Abrir orquestrador
act-project-orchestrator-help = Mostra o orquestrador do projeto, e liga se estiver desligado.
act-project-stop = Desligar orquestrador
act-project-stop-help = Para o orquestrador e guarda a conversa dele nas arquivadas.
act-project-remove = Remover da lista
act-project-remove-help = Tira o projeto da lista. A pasta e as sessões ficam.
act-group-new = Novo grupo…
act-group-new-help = Cria um grupo para juntar projetos na lista.
act-group-rename = Renomear grupo
act-group-rename-help = Muda o nome do grupo escolhido na lista.
act-group-up = Mover grupo para cima
act-group-up-help = Troca de lugar com o grupo de cima.
act-group-down = Mover grupo para baixo
act-group-down-help = Troca de lugar com o grupo de baixo.
act-group-delete = Apagar grupo
act-group-delete-help = Os projetos dele ficam na lista, sem grupo.
act-notices = Avisos
act-notices-help = Mostra os últimos avisos, também os que já saíram da tela.
act-no-listed = Escolha na lista um projeto primeiro.
act-no-group = Escolha na lista um grupo primeiro.
act-first-group = Esse grupo já é o primeiro.
act-last-group = Esse grupo já é o último.
act-no-orchestrator = O orquestrador desse projeto está desligado.
ask-remove-project = Remover “{ $name }” da lista?
ask-remove-project-lost = A pasta e as sessões continuam no computador. Para ter o projeto de volta, adicione a pasta de novo.
write-add-project-done = Projeto na lista
write-add-project-failed = A pasta não entrou na lista
write-add-project-doing = Pôr a pasta na lista.
write-new-project-done = Projeto aberto
write-new-project-failed = O projeto novo não foi aberto
write-new-project-doing = Abrir o projeto novo.
write-orchestrator-done = Orquestrador aberto
write-orchestrator-failed = O orquestrador não ligou
write-orchestrator-doing = Ligar o orquestrador.
write-orchestrator-off-done = Orquestrador desligado
write-orchestrator-off-failed = O orquestrador não foi desligado
write-orchestrator-off-doing = Desligar o orquestrador.
write-edit-project-done = Projeto salvo
write-edit-project-failed = O projeto não foi salvo
write-edit-project-doing = Salvar o projeto.
write-remove-project-done = Projeto fora da lista
write-remove-project-failed = O projeto não saiu da lista
write-remove-project-doing = Remover o projeto da lista.
write-branch-done = Branch trocado
write-branch-failed = O branch não foi trocado
write-branch-doing = Trocar de branch.
write-notice-done = Aviso respondido
write-notice-failed = O aviso não foi respondido
write-notice-doing = Responder ao aviso.
write-group-new-done = Grupo criado
write-group-new-failed = O grupo não foi criado
write-group-new-doing = Criar o grupo.
write-group-rename-done = Grupo renomeado
write-group-rename-failed = O grupo não foi renomeado
write-group-rename-doing = Renomear o grupo.
write-group-delete-done = Grupo apagado
write-group-delete-failed = O grupo não foi apagado
write-group-delete-doing = Apagar o grupo.
write-group-move-done = Grupo movido
write-group-move-failed = O grupo não foi movido
write-group-move-doing = Mover o grupo.
why-branch-gone = Esse branch não existe mais.
why-notice-gone = Esse aviso já saiu.
why-name-taken = Já existe um grupo com esse nome.
why-code-invalid = O código tem de 2 a 5 letras, de A a Z.
why-code-taken = Outro projeto já usa esse código.
why-code-taken-by = { $code } já é o código de { $project }.
why-icon-gone = O arquivo do ícone não existe mais.
why-needs-window = Isso só funciona na janela do app atual.
write-suggestion-done = Sugestão enviada
write-suggestion-failed = A sugestão não foi enviada
write-suggestion-doing = Enviar a sugestão.
write-plan-done = Resposta enviada
write-plan-failed = A sua resposta ao plano não foi enviada
write-plan-doing = Responder ao plano.
composer-label = Mensagem
queue-leaving = Enviando
write-answer-done = Resposta enviada
write-answer-failed = A resposta não foi enviada
write-answer-doing = Responder ao agente.
write-model-done = Modelo trocado
write-model-failed = O modelo não foi trocado
write-model-doing = Trocar o modelo.
write-mode-done = Modo trocado
write-mode-failed = O modo não foi trocado
write-mode-doing = Trocar o modo de permissões.
write-migrate-done = Migrando a conversa
write-migrate-failed = A conversa não foi migrada
write-migrate-doing = Migrar a conversa para outro agente.
# Onde rodam as conversas novas de um projeto que está em mais de uma máquina, e o que espera a que está desligada.
act-project-runs-on = Onde roda…
act-project-runs-on-help = Escolhe em que máquina começam as conversas novas do projeto.
act-one-machine = O projeto está em uma máquina só
runs-on = Conversas novas rodam em
runs-on-hint = As conversas que já existem ficam onde estão.
write-run-here-done = As conversas novas do projeto mudaram de máquina
write-run-here-failed = A máquina do projeto não foi trocada
write-run-here-doing = Trocar a máquina do projeto.
waits-title = Esperando a máquina
waits-for = Espera { $name }
waits-failed-short = Não começou
waits-going = Começando
waits-off = { $name } está sem ligação
waits-off-about = As conversas novas de { $project } rodam em { $name }. Escreva o que quer pedir: a conversa começa sozinha quando a ligação voltar.
waits-failed = A conversa não começou em { $name }
waits-failed-about = O que você escreveu para { $project } continua aqui. Tente de novo em { $name } ou rode em outra máquina.
waits-words = O que você quer pedir?
waits-wait = Esperar
waits-again = Tentar de novo
waits-here = Rodar aqui
waits-on = Rodar em { $name }
waits-forget = Descartar
write-waited-done = A máquina voltou, e a conversa que esperava começou
write-places-done = Lugar das tarefas trocado
write-places-failed = O lugar das tarefas não foi trocado
write-places-doing = Trocar onde as tarefas rodam.
write-wake-done = Agente acordado
write-wake-failed = O agente não foi acordado
write-wake-doing = Acordar o agente.
write-send-done = Mensagem enviada
write-send-failed = A mensagem não foi enviada
write-send-doing = Enviar a mensagem.
write-start-chat-done = Conversa iniciada
write-start-chat-failed = A conversa não foi iniciada
write-start-chat-doing = Começar a conversa.
write-create-project-done = Projeto criado
write-create-project-failed = O projeto não foi criado
write-create-project-doing = Criar o projeto.
write-cancel-done = Turno interrompido
write-cancel-failed = O turno não foi interrompido
write-cancel-doing = Interromper o turno.
write-clear-done = Conversa limpa
write-clear-failed = A conversa não foi limpa
write-clear-doing = Limpar a conversa.
write-remember-done = Salvo em .moe/memory.md
write-remember-failed = A regra não foi salva
write-remember-doing = Salvar a regra na memória do projeto.
ui-offers-commands = Comandos
ui-offers-names = Quem ou o que citar
ui-names-wait = Procurando…
ui-names-failed = A busca falhou: { $why }
ui-map-wait = Lendo os símbolos da pasta…
ui-map-failed = O mapa de símbolos não veio
attach-remove = Tirar { $name }
attach-reading = Lendo…
write-attach-done = Anexado
write-attach-failed = O anexo não entrou
write-attach-doing = Anexar à mensagem.
why-attach-unreadable = este computador não conseguiu ler.
why-attach-empty = o arquivo está vazio.
why-attach-large = tem mais de 8 MB, o máximo que vai para outro computador.
why-attach-folder = uma pasta não vai para outro computador. Anexe os arquivos dela.
why-attach-full = a mensagem já leva tudo o que pode: 8 arquivos e 16 MB no total, ou 32 imagens.
act-attach = Anexar arquivos
act-attach-help = Põe arquivos, pastas ou imagens na mensagem. Arrastar ou colar faz o mesmo.
write-queue-edit-done = Mensagem de volta no campo
write-queue-edit-failed = A mensagem continua na fila
write-queue-edit-doing = Trazer a mensagem de volta para o campo.
write-queue-remove-done = Mensagem apagada
write-queue-remove-failed = A mensagem não foi apagada
write-queue-remove-doing = Apagar a mensagem da fila.
write-queue-now-done = Mensagem enviada
write-queue-now-failed = A mensagem não foi enviada agora
write-queue-now-doing = Enviar a mensagem para o turno atual.
why-queued-gone = Ela já saiu da fila.
why-agent-refused = O agente já está com ela.
why-suggestion-gone = Essa sugestão já foi enviada ou não existe mais.
why-plan-gone = Este plano já foi respondido ou mudou. Veja a versão nova.
queue-files = { $n ->
    [one] [Arquivo]
   *[other] [{ $n } arquivos]
    }

# The board on GitHub (MOE-1160)
gh-changed = do GitHub, @{ $who }: { $what }
gh-comment = do GitHub, @{ $who } comentou: { $what }
gh-comment-ignored = do GitHub: @{ $who } comentou, mas não está na lista de quem pode mexer nestas issues
gh-stranger-issue = { $what }: @{ $who } não está na lista de quem pode mexer nestas issues, então não vira issue
gh-not-listed = do GitHub: ignorado, @{ $who } não está na lista de quem pode mexer nestas issues: { $what }
gh-held = do GitHub: @{ $who } pediu { $what }, mas alguém está trabalhando nesta issue no Moe; nada mudou
gh-waits = do GitHub, @{ $who }: { $what }. Alguém está trabalhando nesta issue no Moe; vale quando a issue ficar livre
gh-both-moe = mudou dos dois lados: a do Moe é mais recente e fica; no GitHub, @{ $who } tinha posto { $what }
gh-both-github = mudou dos dois lados: a do GitHub, de @{ $who }, é mais recente e fica; no Moe era { $what }
gh-private-text = do GitHub: @{ $who } mudou o texto de lá; o spec desta issue é privado e não mudou: { $what }
gh-private-title = nada foi para o GitHub: o título tem { $x }
gh-private-spec = o spec não foi para o GitHub: ele tem { $x }
gh-assign-ignored = do GitHub: a issue foi atribuída a @{ $who }, mas por ou para alguém que não pode mexer nestas issues; ignorado
gh-person = com @{ $who }, que pegou a issue no GitHub
gh-person-gone = devolvido: a issue não está mais com @{ $who }
gh-person-waits = do GitHub: @{ $who } quer esta issue, mas alguém está trabalhando nela no Moe; vai para essa pessoa quando ficar livre
gh-not-planned = não planejada
gh-pull = o pull request { $n } entrou
gh-failed = não foi para o GitHub: { $error } (nova tentativa em { $wait } s)
gh-title = título “{ $x }”
gh-text = texto “{ $x }”
gh-lane = coluna { $x }
gh-urgent = urgente
gh-not-urgent = não urgente
gh-out-count = { $n } issues vão para o GitHub
gh-out-project = criar o GitHub Project com as colunas do Moe
gh-out-create = criar a issue { $title } ({ $what })
gh-out-change = { $title }: { $what }
gh-out-spec = spec público
gh-out-block = o bloco do Moe no texto
gh-out-text = acertar o texto da issue
gh-back-new = a issue { $n } do GitHub vem para cá: { $title }
private-address = um endereço de rede privada
private-machine = o nome de uma máquina privada
private-email = um e-mail
private-home = a pasta pessoal de alguém
private-word = uma palavra da sua lista privada
card-person = com { $who }
card-person-tip = Essa pessoa pegou a issue no GitHub. Nenhum agente começa nela.
card-public-spec = Spec público (vai para a issue)
gh-set-title = Issues no GitHub
gh-set-hint = As issues daqui viram issues do GitHub e um GitHub Project mostra todas elas, nos dois sentidos. Vem desligado. Specs e notas ficam aqui, a não ser que você marque o spec de uma issue como público.
gh-set-setup = Configurar
gh-set-repo = Repositório (dono/repo)
gh-set-number = Número do GitHub Project (vazio: o Moe cria um)
gh-set-number-bad = O número do GitHub Project só tem dígitos.
gh-set-people = Quem pode mexer nas issues pelo GitHub, além do dono do repositório
gh-set-preview = Ver o que iria
gh-set-turn-on = Ligar
gh-set-turn-off = Desligar
gh-set-out = Do Moe para o GitHub
gh-set-back = Do GitHub para o Moe
gh-set-held = Fica onde está
gh-set-nothing = Nada
gh-set-wait = Perguntando ao GitHub…
gh-set-off = Desligado. O Moe não envia nada destas issues.
gh-set-first = Ligado. A primeira rodada está a caminho.
gh-set-synced = Ligado e em dia.
gh-set-problem = Ligado, mas a última rodada falhou: { $error }
why-repository = Escreva o repositório como dono/repo.
why-person = Uma das pessoas não é um usuário do GitHub.
why-private-list = Falta a lista de palavras privadas. Crie o arquivo private-words.txt na pasta de dados do Moe, uma palavra por linha, para nada privado sair.
why-card-with-person = Alguém pegou esta issue no GitHub. Ela volta quando a do GitHub não estiver mais com essa pessoa.
why-card-draft = Esta issue é um rascunho. Ela começa quando você aprovar.
why-card-has-parts = Esta issue é feita de partes, e cada parte começa por si.
gh-set-elsewhere = { $repo } é público e não é o repositório desta pasta. As issues deste projeto ficariam à vista de todos, então nada foi enviado. Use o repositório do projeto ou um privado.
gh-set-reading = Lendo como estas issues vão para o GitHub…
gh-set-failed = O GitHub ou o Moe não respondeu.
act-no-project = Abra uma conversa de um projeto primeiro.
act-github-not-here = Isso só muda no computador onde o Moe roda.
act-conversation-github = Issues no GitHub
act-conversation-github-help = Leva as issues deste projeto para um repositório do GitHub, e mostra antes o que iria.
act-conversation-renew = Atualizar o agente
act-conversation-renew-help = O agente desta conversa começou numa versão anterior do Moe e não tem o que mudou depois. Ele religa sem perder o histórico; a próxima mensagem relê a conversa inteira uma vez.
act-agent-is-new = O agente desta conversa já está na versão atual.
agent-renewed = Daqui em diante, o agente usa o Moe { $to }
act-conversation-script = Usar só o script
act-conversation-script-help = O agente troca as ferramentas dele pelo script, ou volta a elas, sem perder o histórico. A próxima mensagem relê a conversa inteira uma vez.
script-from-here = Daqui em diante, o agente usa só o script
script-until-here = Daqui em diante, o agente usa as ferramentas dele
script-stopped = { $said }. Parou: { $what }
write-script-done = Ferramentas do agente trocadas
write-script-failed = As ferramentas do agente não foram trocadas
write-script-doing = Trocar as ferramentas do agente.
write-github-done = Issues no GitHub: salvo
write-github-failed = As issues no GitHub não foram salvas
write-github-doing = As escolhas do GitHub foram enviadas.
detail-menu = Detalhe
act-no-message = Esta conversa não tem mensagem sua para isso.
act-no-live-run = Nenhuma tarefa desta conversa está rodando.
act-no-run = Nenhuma tarefa desta conversa tem log para ler.
act-no-plan = Esta conversa ainda não tem plano nem capítulos.
act-no-artifact = Não há artefato nas mensagens carregadas.
act-no-picture = Não há imagem nas mensagens carregadas.
act-picture-waits = A imagem ainda não chegou.
act-no-file = Não há arquivo entregue nas mensagens carregadas.
act-no-watch = Esta sessão não espera nenhum pull request.
act-conversation-find = Buscar na conversa ou no arquivo
act-conversation-find-help = Procura as palavras no que está na tela, a conversa ou um arquivo do código, e vai de uma à outra: Enter avança, Shift+Enter volta.
act-conversation-plan = Plano e capítulos
act-conversation-plan-help = Mostra os passos do agente e leva a cada capítulo.
act-detail-normal = Detalhe normal
act-detail-normal-help = Pensamentos e passos ficam fechados até você abrir.
act-detail-thinking = Mostrar pensamentos
act-detail-thinking-help = Os pensamentos ficam abertos; os passos, fechados.
act-detail-verbose = Mostrar tudo
act-detail-verbose-help = Pensamentos e grupos de passos ficam abertos.
act-detail-scripts = Mostrar scripts
act-detail-scripts-help = O código de cada script e a resposta dele, no lugar dos passos.
act-message-fork = Bifurcar a partir daqui
act-message-fork-help = Abre uma cópia da conversa até esta mensagem, sem mexer na original.
act-message-rewind = Voltar até aqui
act-message-rewind-help = Tira da conversa esta mensagem e as seguintes; pergunta antes, e pode voltar também os arquivos.
act-message-retry = Tentar de novo
act-message-retry-help = Manda a mesma mensagem ao agente outra vez.
act-message-edit = Editar mensagem
act-message-edit-help = Copia a mensagem para a caixa de texto, para você mudar e enviar.
act-run-output = Ver o fim do log
act-run-output-help = Mostra as últimas linhas da tarefa, atualizadas enquanto ela roda.
act-run-cancel = Cancelar tarefa
act-run-cancel-help = Para a tarefa, ou a tira da fila.
act-watch-cancel = Parar de esperar o PR
act-watch-cancel-help = A sessão deixa de ser avisada quando o pull request mudar.
act-artifact-open = Abrir artefato
act-artifact-open-help = Abre a página ou o desenho no navegador.
act-file-open = Abrir arquivo
act-file-open-help = Abre no programa do sistema o arquivo que o agente entregou.
act-file-save = Baixar arquivo
act-file-save-help = Pergunta onde salvar o arquivo que o agente entregou.
act-files-save = Baixar tudo
act-files-save-help = Salva na pasta Downloads tudo o que o agente entregou junto.
act-picture-open = Ver imagem grande
act-picture-open-help = Mostra a imagem na janela toda; as setas passam para as outras.
act-picture-copy = Copiar imagem
act-picture-copy-help = Põe a imagem na área de transferência.
act-picture-save = Baixar imagem
act-picture-save-help = Pergunta onde salvar a imagem.
act-picture-app = Abrir imagem em outro programa
act-picture-app-help = Abre a imagem no programa do sistema.
write-rewind-done = A conversa voltou
write-rewind-failed = A conversa não voltou
write-rewind-doing = Voltar a conversa.
write-retry-done = Mensagem enviada de novo
write-retry-failed = A mensagem não foi enviada de novo
write-retry-doing = Enviar a mensagem de novo.
write-edit-done = Mensagem na caixa de texto
write-edit-failed = A mensagem não veio para a caixa de texto
write-edit-doing = Trazer a mensagem para a caixa de texto.
write-artifact-done = Artefato aberto
write-artifact-failed = O artefato não foi aberto
write-artifact-doing = Abrir o artefato.
write-task-cancel-done = Tarefa cancelada
write-task-cancel-failed = A tarefa não foi cancelada
write-task-cancel-doing = Cancelar a tarefa.
write-watch-cancel-done = A sessão não espera mais o PR
write-watch-cancel-failed = A sessão ainda espera o PR
write-watch-cancel-doing = Parar de esperar o PR.
write-file-open-done = Arquivo aberto
write-file-open-failed = O arquivo não foi aberto
write-file-open-doing = Abrir o arquivo.
write-file-save-done = Arquivo salvo
write-file-save-failed = O arquivo não foi salvo
write-file-save-doing = Salvar o arquivo.
write-picture-copy-done = Imagem copiada
write-picture-copy-failed = A imagem não foi copiada
write-picture-copy-doing = Copiar a imagem.
why-message-gone = Essa mensagem não está mais na conversa.
why-turn-running = O agente está trabalhando. Espere ele terminar ou pare o turno.
why-in-background = O agente deixou algo rodando em segundo plano, que pararia com a troca. Tente de novo pelo menu da conversa.
why-no-checkpoint = Não há cópia dos arquivos desta mensagem. Nada mudou; dá para voltar só a conversa.
why-artifact-gone = Esse artefato não existe mais.
why-artifact-kind = Só páginas HTML e desenhos SVG abrem no navegador.
why-task-gone = Essa tarefa não está mais na lista.
why-task-over = Essa tarefa já terminou, ou é uma checagem do próprio Moe.
why-watch-gone = A sessão já não esperava esse PR.
ask-rewind-lost = Esta mensagem e as que vieram depois saem da conversa. O texto dela volta para a caixa de texto.
ask-rewind-files = “Voltar conversa e arquivos” também põe a pasta como estava antes da mensagem. O Moe guarda antes uma cópia do estado de agora, e não mexe em arquivos ignorados nem no histórico do branch.
watch-waiting = Esperando { $what }
find-before = Anterior
find-next = Próximo
find-failed = A busca falhou
output-failed = O log não veio
output-cut = O log é mais longo: aqui está só o fim.
plan-chapters = Capítulos
plan-chapters-older = Os capítulos das mensagens mais antigas aparecem quando elas são carregadas.
zoom-out = Diminuir
zoom-in = Aumentar
zoom-fit = Ajustar à janela
act-group-board = Issues
act-no-board = Abra as issues de um projeto primeiro.
act-no-card = Escolha uma issue primeiro.
act-card-no-session = Nenhuma sessão trabalha nesta issue.
act-board-open = Abrir as issues
act-board-open-help = Mostra as colunas e as issues deste projeto.
act-board-details = Detalhes
act-board-details-help = Mostra ou esconde quantos agentes trabalham, esperam e verificam.
act-board-paused = Abrir ou dobrar o que está pausado
act-board-paused-help = A coluna das issues guardadas para depois ocupa pouco espaço enquanto está dobrada.
act-card-open = Abrir a issue
act-card-open-help = Mostra o pedido, as notas, as decisões, as consequências e a verificação.
act-card-session = Abrir a sessão
act-card-session-help = Vai para a conversa de quem trabalha nesta issue.
board-title = Issues
board-full = { $n ->
    [one] A única vaga está em uso
   *[other] As { $n } vagas estão em uso
} { $you ->
    [0] {""}
    [one] · 1 espera você
   *[other] · { $you } esperam você
}
board-stopped = { $n ->
    [one] Fila parada: a única vaga está com uma issue que espera você
   *[other] Fila parada: as { $n } vagas estão com issues que esperam você
}
board-limits = { $n }/{ $max } trabalhando · { $waiting } na fila · { $gates } verificando
ui-wait-cards = Ainda esperando as issues.
ui-failed-cards = As issues não carregaram.
ui-wait-card = Ainda esperando o resto desta issue.
ui-failed-card = O resto desta issue não carregou.
ui-wait-card-log = Ainda esperando o que aconteceu com esta issue.
ui-failed-card-log = O que aconteceu com esta issue não carregou.
card-spec = Pedido
card-no-spec = Sem descrição.
card-note = Nota
card-checks = Verificação
card-no-checks = Nenhuma verificação ainda.
card-decisions = Decisões
card-no-decisions = Nenhuma decisão ainda.
card-history = Histórico
card-no-history = Nada aconteceu ainda.
card-log-gate = Verificação
card-log-pass = Verificação
card-log-error = Falha
card-log-decision = Comentário
card-log-council = Conselho
card-log-ack = Consequências aceitas
card-log-move = Mudou de estado
card-log-note = Nota
card-log-wait = Espera
card-log-draft = Rascunho
card-log-created = Criada em { $lane }
card-log-edited = Você editou a issue.
card-draft-waits = Espera o seu sim.
card-draft-approved = Você aprovou.
card-draft-later = Você deixou para depois.
write-card-move-done = Issue movida
write-card-move-failed = A issue não foi movida
write-card-move-doing = Mover a issue.
write-card-start-done = Agente começando
write-card-start-failed = A issue não começou
write-card-start-doing = Começar a issue.
write-card-held-done = A issue espera você aceitar as consequências
write-card-held-failed = A issue não começou
write-card-held-doing = Começar a issue.
write-card-queued-done = Issue na fila: começa quando houver vaga
write-card-queued-failed = A issue não entrou na fila
write-card-queued-doing = Pôr a issue na fila.
write-card-queue-done = Lugar na fila trocado
write-card-queue-failed = A issue ficou no mesmo lugar da fila
write-card-queue-doing = Mudar o lugar da issue na fila.
write-card-stop-done = Agente parado, issue de volta na Entrada
write-card-stop-failed = O agente não foi parado
write-card-stop-doing = Parar o agente e devolver a issue.
write-card-edit-done = Issue salva
write-card-edit-failed = A issue não foi salva
write-card-edit-doing = Salvar a issue.
write-card-decide-done = Decisão registrada
write-card-decide-failed = A decisão não foi registrada
write-card-decide-doing = Registrar a decisão.
write-card-comment-done = Comentário publicado
write-card-comment-failed = O comentário não foi publicado
write-card-comment-doing = Publicar o comentário.
write-card-talk-retry-done = Pedido de novo
write-card-talk-retry-failed = Não deu para tentar de novo
write-card-talk-retry-doing = Tentar de novo.
write-card-mark-done = Marca do conselho mudada
write-card-mark-failed = A marca do conselho não mudou
write-card-mark-doing = Mudar a marca do conselho.
write-card-accept-done = Consequências aceitas
write-card-accept-failed = As consequências não foram aceitas
write-card-accept-doing = Aceitar as consequências.
write-card-integrate-done = Integração começou
write-card-integrate-failed = A issue não foi integrada
write-card-integrate-doing = Integrar a issue.
write-card-refuse-done = Issue recusada
write-card-refuse-failed = A issue não foi recusada
write-card-refuse-doing = Recusar a issue.
write-card-public-done = Issue salva
write-card-public-failed = A issue não foi salva
write-card-public-doing = Mudar se o pedido aparece no GitHub.
write-card-design-done = Design ligado à issue
write-card-design-failed = O design não foi ligado à issue
write-card-design-doing = Ligar o design à issue.
write-card-design-seen-done = Mudança do design tratada
write-card-design-seen-failed = A mudança do design continua em aberto
write-card-design-seen-doing = Marcar a mudança do design como tratada.
write-bundle-new-done = Pacote criado
write-bundle-new-failed = O pacote não foi criado
write-bundle-new-doing = Juntar as issues num pacote.
write-bundle-edit-done = Pacote mudado
write-bundle-edit-failed = O pacote não mudou
write-bundle-edit-doing = Mudar as issues do pacote.
why-card-gone = Essa issue não existe mais.
why-card-lane = A coluna em que a issue está não permite isso.
why-card-bundled = Esta issue está num pacote. Quem anda é o pacote.
why-card-deps = Uma das dependências não existe, é a própria issue ou forma um círculo.
why-report-pending = O Moe ainda calcula as consequências desta issue. Tente de novo em instantes.
why-orchestrator-only = Só o orquestrador pode registrar isso.
why-engine-unknown = Esse agente não existe neste Moe.
why-nothing-changed = Nada mudou.
why-no-design = A issue não tem design ligado.
why-design-closed = O Moe só mostra o design aqui. Para editar ou comentar, abra o arquivo em Views.
why-card-blocked = Outra issue precisa terminar antes.
why-card-has-worker = A issue já tem um Executor.
why-card-no-worker = A issue não tem Executor.
why-no-room = Todas as vagas de agente estão ocupadas.
why-disk-low = O disco está quase cheio. Libere espaço e tente de novo.
why-no-base = O projeto ainda não tem um branch de base. Fale com o orquestrador.
why-queue-off = A fila deste projeto está desligada.
why-model-engine = Escolha também o agente desse modelo.
why-integrating = Outra issue está sendo integrada. É uma de cada vez.
why-no-branch = A issue não tem um branch para integrar.
why-needs-read = Esta issue é sensível: o orquestrador precisa ler as mudanças antes.
why-review-missing = A última revisão não aprovou esta issue: falta outra rodada, ou você aceitar como está.
why-comments-open = Um comentário da revisão ainda está aberto.
why-tests-missing = Os testes desta issue ainda não passaram.
why-merge-conflict = As mudanças desta issue entram em conflito com o que já está lá.
why-checkout = A pasta do projeto está em outro branch ou tem mudanças sem commit.
act-board-orchestrator = Abrir orquestrador
act-board-orchestrator-help = Mostra a conversa de quem cuida destas issues, e liga se estiver parada.
act-board-ask = Pedir trabalho
act-board-ask-help = Manda o que você escreveu para o orquestrador, que cria as issues.
board-ask-hint = Peça do seu jeito: "deixa lindo", "o login está lento"…
board-ask-hint-short = O que precisa ser feito?
act-card-start = Começar
act-card-start-help = Põe um agente nesta issue agora, ou na fila se não houver vaga.
act-card-integrate = Integrar
act-card-integrate-help = Junta o trabalho desta issue ao branch de base, depois das verificações.
act-card-next = Próximo da fila
act-card-next-help = Esta issue é a primeira a começar quando houver vaga.
act-card-last = Fim da fila
act-card-last-help = Põe esta issue na fila, depois das outras.
act-card-urgent = Urgente
act-card-urgent-help = Uma issue urgente fica no alto da coluna.
act-card-edit = Editar…
act-card-edit-help = Muda o título, o pedido, as dependências e o modelo.
act-card-decide = Comentar
act-card-decide-help = Publica um comentário nesta issue. Quem trabalha nela lê, e @Conselho chama o conselho.
act-card-move = Mover para…
act-card-move-help = Abre a issue com um botão para cada coluna.
act-card-public = Pedido público no GitHub
act-card-public-help = O pedido desta issue vai para a do GitHub.
act-card-accept = Aceitar as consequências
act-card-accept-help = A issue deixa de esperar por você e pode começar.
act-card-retry = Rodar as verificações de novo
act-card-retry-help = A última não passou. Roda todas outra vez sobre o mesmo trabalho.
act-card-stop = Parar e devolver
act-card-stop-help = Para o Executor e devolve a issue para a Entrada.
act-card-no-start = Só começa uma issue na Entrada, Fazendo ou Precisa de você, sem agente e fora de um pacote.
act-card-not-ready = A issue não está pronta para integrar.
act-card-no-retry = Não há trabalho desta issue para verificar agora.
act-card-accepted = Esta issue não espera por isso.
act-card-done = A issue já está feita.
act-card-not-in-line = A issue não está na fila, ou já é a primeira.
act-card-not-inbox = Só uma issue da Entrada entra na fila.
act-card-no-issue = Esta issue não tem uma no GitHub.
ask-card-accept = Aceitar as consequências do { $code }?
ask-card-accept-lost = A issue deixa de esperar por você e pode começar. A sua aceitação fica registrada nela.
ask-card-stop = Parar o agente do { $code }?
ask-card-stop-lost = O que ele está fazendo para agora, e a issue vai para { $lane }.
ask-card-integrate = Integrar o { $code }?
ask-card-integrate-lost = O trabalho entra no branch de base depois das verificações. A coluna da issue diz como terminou.
card-title = Título
card-depends = Espera por
card-agent = Agente
card-default = O do projeto
card-edit-fixed = O título e o pedido não mudam agora: um agente já os leu, ou a issue já saiu da espera.
card-decide-hint = Comente. @ chama o conselho
act-card-design = Ligar design…
act-card-design-help = Escolhe um frame do design aberto para esta issue.
act-card-design-seen = Mudança de design tratada
act-card-design-seen-help = Marca que a issue já segue o design como ele está agora.
act-card-pick = Selecionar
act-card-pick-help = Escolhe esta issue para juntar com outras num pacote. ⌘⇧ (ou Ctrl+Shift) e um clique fazem o mesmo.
act-card-bundle = Juntar num pacote
act-card-bundle-help = Junta esta issue e as selecionadas: um agente só faz todas.
act-card-join = Juntar os selecionados
act-card-join-help = Põe neste pacote as issues selecionadas.
act-card-take-out = Tirar do pacote
act-card-take-out-help = A issue volta a andar sozinha, na Entrada.
act-card-no-join = Só entra num pacote uma issue da Entrada, sem agente e fora de outro pacote.
act-card-no-bundle = Só um pacote na Entrada recebe issues.
act-card-no-member = A issue não está num pacote.
act-card-none-picked = Selecione antes as issues que entram.
act-card-bundle-full = Um pacote tem no máximo 6 issues.
why-bundle = Só entra num pacote da Entrada uma issue da Entrada, sem agente e fora de outro pacote. Um pacote tem no máximo 6 issues.
ui-frames-wait = Lendo os frames do programa de design.
ui-frames-failed = O programa de design não está aberto ou não respondeu

# Panels beside the conversation in the new app (MOE-1221)
write-process-end-done = Processo encerrado
write-process-end-failed = O processo não foi encerrado
write-process-end-doing = Encerrar o processo.
write-worktree-done = Worktree apagado
write-worktree-failed = O worktree não foi apagado
write-worktree-doing = Apagar o worktree.
write-view-done = Resultado apagado
write-view-failed = O resultado não foi apagado
write-view-doing = Apagar o resultado.
write-side-done = Mensagem enviada ao lado
write-side-failed = A mensagem ao lado não foi enviada
write-side-doing = Enviar a mensagem ao lado.
write-comment-done = Comentário adicionado
write-comment-failed = O comentário não foi adicionado
write-comment-doing = Adicionar o comentário.
write-comment-reply-done = Resposta enviada
write-comment-reply-failed = A resposta não foi enviada
write-comment-reply-doing = Enviar a resposta.
write-comment-resolve-done = Comentário alterado
write-comment-resolve-failed = O comentário não foi alterado
write-comment-resolve-doing = Mudar se o comentário está resolvido.
write-prototype-done = Protótipo aberto
write-prototype-failed = O protótipo não abriu
write-prototype-doing = Abrir o protótipo.
write-plugin-act-done = O plugin concluiu a ação
write-plugin-act-failed = O plugin não concluiu a ação
write-plugin-act-doing = Apertar o botão do plugin.
write-port-done = Porta aberta neste computador
write-port-failed = A porta não abriu
write-port-doing = Abrir a porta neste computador.
write-port-close-done = Porta fechada
write-port-close-failed = A porta não fechou
write-port-close-doing = Fechar a porta.
write-process-count = { $done } de { $of } encerrados
why-process-gone = O processo já terminou.
why-process-not-ours = Esse processo não é do Moe, ou termina de outro jeito: pare a sessão ou feche a aba dele.
why-worktree-gone = A issue não tem mais worktree neste computador.
why-card-not-done = Só dá para apagar o worktree de uma issue concluída.
why-worktree-dirty = O worktree tem mudanças sem commit.
why-document-gone = Esse documento não está mais aberto no programa de design.
why-plugin-stopped = O plugin está desligado ou parou depois de um erro.
why-plugin-action-gone = Esse botão não está mais na tela do plugin.
why-view-gone = O plugin não mostra mais essa tela.
why-agent-stopped = O agente desta conversa não está rodando.
why-side-busy = A conversa ao lado ainda está respondendo.
why-empty-message = Escreva algo primeiro.
# MOE-1220: os painéis ao lado da conversa.
act-group-panel = Painéis
panels-open = Painéis
panels-resize = Mudar o tamanho dos painéis
act-no-panel = Nenhum painel aberto.
act-one-panel = Abra mais um painel primeiro.
act-panel-terminal = Terminal
act-panel-terminal-help = Abre ou fecha os terminais desta conversa.
act-panel-changes = Alterações
act-panel-changes-help = Mostra os arquivos mudados e o que mudou em cada um.
act-panel-tasks = Tarefas
act-panel-tasks-help = Mostra as tarefas desta conversa e as do projeto.
act-panel-activity = Atividade
act-panel-activity-help = Mostra o que o agente fez e usou nesta conversa.
act-panel-hide = Ocultar painéis
act-panel-hide-help = Tira os painéis da frente sem fechar nenhum. De novo, eles voltam.
act-panel-dock = Junto dos outros
act-panel-dock-help = Põe o painel nas abas ao lado da conversa.
act-panel-tile = Em coluna própria
act-panel-tile-help = Põe o painel em uma coluna só dele.
act-panel-popup = Flutuando
act-panel-popup-help = Solta o painel sobre a conversa, para mover e mudar de tamanho.
act-panel-split = Ver todos ao mesmo tempo
act-panel-split-help = Troca as abas por um painel embaixo do outro. De novo, as abas voltam.
act-panel-close = Fechar painel
act-panel-close-help = Fecha o painel usado por último.
term-tabs = Abas do terminal
term-screen = Terminal
term-none = Nenhum terminal aberto nesta conversa.
term-failed = O terminal não veio
term-wait = O terminal está demorando.
changes-failed = As alterações não vieram
changes-wait = O git está demorando para dizer o que mudou.
changes-diff-failed = As linhas não vieram
changes-diff-wait = As linhas estão demorando.
changes-diff-cut = Este diff é mais longo: aqui está só o começo.
changes-cut = Há mais arquivos do que estes.
changes-message = Mensagem do commit
changes-many = { $n ->
    [one] { $n } arquivo
   *[other] { $n } arquivos
}
changes-line = Linha { $n }
changes-pick = Escolha um arquivo para ver o que mudou nele.
changes-stage = Pôr { $path } no próximo commit
changes-untracked = Arquivo novo, que o git ainda não segue
ask-commit-base = Fazer o commit em { $branch }?
ask-commit-base-lost = Esta é a branch base: o commit vai direto para ela, sem passar por revisão.
br-off = A análise de impacto está desligada. Ligada, ela procura quem usa o que mudou.
br-failed = O impacto não veio
br-wait = Procurando quem usa o que mudou.
ask-close-tab = Fechar { $name }?
ask-close-tab-lost = O que estiver rodando neste terminal é encerrado, e não dá para desfazer.
ask-close-tab-task = Este terminal acompanha uma tarefa. A tarefa continua, mas o que mais estiver rodando nele é encerrado.
ask-run-task = Rodar { $name }?
ask-run-task-lost = O projeto pede um sim antes desta tarefa, porque o que ela faz pode não ter volta.
task-run = Rodar
task-args = Argumentos, se precisar
task-on = Roda em { $machine }
tasks-failed-read = As tarefas não vieram
tasks-wait = As tarefas estão demorando.
tasks-log = Mostrar o fim do log
tasks-project = Tarefas do projeto
tasks-project-failed = As tarefas do projeto não vieram
tasks-project-none = Este projeto não tem tarefas.
tasks-file-wrong = O arquivo de tarefas tem um erro e só as tarefas padrão aparecem: { $why }
tasks-file-hint = É o arquivo .moe/tasks.toml do projeto.
tasks-file-differ = O arquivo de tarefas mudou enquanto você escrevia. Salvar troca o novo pelo que está aqui.
tasks-file-theirs = Usar o do projeto
activity-failed = O resumo da conversa não veio
activity-wait = O resumo da conversa está demorando.
connectors-none = Os conectores aparecem quando o agente começa a trabalhar.
files-more = Mais { $n } arquivos
act-no-terminal = Nenhum terminal à vista.
act-no-term-words = O terminal não tem texto.
act-no-changes-pane = Abra as alterações primeiro.
act-changes-busy = O git ainda está fazendo o que você pediu.
act-no-git-branch = Esta pasta não está em uma branch.
act-no-git-site = Só um repositório do GitHub ou do GitLab tem essa página.
act-no-diff = Abra um arquivo mudado primeiro.
act-no-blast = Abra a análise de impacto primeiro.
act-no-project-tasks = Abra as tarefas de um projeto primeiro.
act-term-new = Nova aba do terminal
act-term-new-help = Abre mais um terminal na pasta desta conversa.
act-term-close = Fechar aba do terminal
act-term-close-help = Encerra o terminal que está à vista.
act-term-copy = Copiar do terminal
act-term-copy-help = Copia o que está selecionado, ou tudo o que está à vista no terminal.
act-changes-commit = Commitar
act-changes-commit-help = Faz o commit dos arquivos marcados, com a mensagem escrita.
act-changes-suggest = Sugerir mensagem
act-changes-suggest-help = Pede ao agente uma mensagem para o commit.
act-changes-stage-all = Marcar todos
act-changes-stage-all-help = Põe todos os arquivos no próximo commit. De novo, tira todos.
act-changes-push = Push
act-changes-push-help = Envia os commits desta branch para o repositório remoto.
act-changes-pr = Abrir PR
act-changes-pr-help = Abre no navegador a página do pull request (GitHub) ou do merge request (GitLab) desta branch.
act-changes-select = Selecionar texto
act-changes-select-help = Deixa as linhas só para ler e selecionar. De novo, elas voltam a aceitar comentários.
act-changes-copy = Copiar diff
act-changes-copy-help = Copia as mudanças do arquivo aberto, como o git escreve.
act-changes-blast = Impacto
act-changes-blast-help = Mostra o que mais as alterações podem afetar.
act-changes-blast-on = Ligar a análise de impacto
act-changes-blast-on-help = Liga a varredura que procura quem usa o que mudou.
act-changes-audit = Pedir revisão ao agente
act-changes-audit-help = Põe na caixa de mensagem um pedido para o agente conferir o que pode ser afetado.
act-tasks-edit = Editar tarefas
act-tasks-edit-help = Abre o arquivo com as tarefas do projeto.
write-term-open-done = Terminal aberto
write-term-open-failed = O terminal não abriu
write-term-open-doing = Abrir um terminal.
write-term-task-done = Tarefa aberta no terminal
write-term-task-failed = A tarefa não abriu no terminal
write-term-task-doing = Abrir a tarefa no terminal.
write-term-input-done = Texto enviado ao terminal
write-term-input-failed = O terminal não recebeu o que foi digitado
write-term-input-doing = Enviar o que foi digitado.
write-term-size-done = Terminal ajustado
write-term-size-failed = O terminal não mudou de tamanho
write-term-size-doing = Ajustar o terminal.
write-term-close-done = Terminal fechado
write-term-close-failed = O terminal não fechou
write-term-close-doing = Fechar o terminal.
write-task-run-done = Tarefa iniciada
write-task-run-failed = A tarefa não começou
write-task-run-doing = Rodar a tarefa.
write-tasks-file-done = Tarefas salvas
write-tasks-file-failed = As tarefas não foram salvas
write-tasks-file-doing = Salvar as tarefas.
write-stage-done = Arquivos marcados
write-stage-failed = O git não marcou os arquivos
write-stage-doing = Marcar os arquivos.
write-commit-done = Commit feito
write-commit-failed = O commit não foi feito
write-commit-doing = Fazer o commit.
write-git-push-done = Push enviado
write-git-push-failed = O push não foi feito
write-git-push-doing = Enviar o push.
write-review-done = Comentários enviados ao agente
write-review-failed = Os comentários não foram enviados
write-review-doing = Enviar os comentários.
write-pr-done = Página do PR aberta
write-pr-failed = A página do PR não abriu
write-pr-doing = Abrir a página do PR.
write-blast-done = Análise de impacto ligada
write-blast-failed = O impacto não mudou
write-blast-doing = Ligar a análise de impacto.
write-code-map-done = Mapa de símbolos mudado
write-code-map-failed = O mapa de símbolos não mudou
write-code-map-doing = Mudar o mapa de símbolos.
why-tab-gone = Este terminal não existe mais.
why-tab-ended = Este terminal já terminou.
why-task-unknown = O projeto não tem mais essa tarefa.
why-task-approval = Esta tarefa precisa de um sim antes.
why-tasks-off = As tarefas estão desligadas nas configurações.
why-no-repository = Esta pasta não é um repositório git.
why-confirm-base = A branch mudou: confirme de novo antes do commit.
why-file-unchanged = Este arquivo não tem mais mudanças.
why-not-pushed = Faça o push da branch primeiro.
why-site-unknown = O repositório não é do GitHub nem do GitLab.
why-git = O git recusou
why-tasks-file = O arquivo não é válido
act-panel-design = Design
act-panel-design-help = Mostrar as telas do design do projeto
act-card-compare = Comparar com o design
act-card-compare-help = Abrir grande a tela ligada, para comparar com o que foi feito
design-failed = Não deu para ler o design.
design-slow = O design está demorando para chegar.
design-frame-gone = Esta tela não está mais no design.
design-left = Mais { $n } nesta página. Abra o design para ver todas.
design-pin = Comentário { $n }: { $said }
act-panel-plugin = Plugins
act-panel-plugin-help = Mostrar as telas dos plugins
plugin-failed = O plugin não respondeu.
plugin-slow = O plugin está demorando para responder.
plugin-cut = O plugin tem mais do que aparece aqui.
web-give = Devolver
web-close-page = Fechar a página do agente
web-taken = Você está usando esta página, então o agente não mexe nela até você devolver. Ele ainda consegue ler o que está aqui, e se você entrar numa conta, ele continua dentro dela.
web-did-open = O agente abriu { $what }
web-did-read = O agente leu a página
web-did-console = O agente leu os avisos da página
web-did-click = O agente clicou em { $what }
web-did-type = O agente escreveu em { $what }
web-did-press = O agente apertou a tecla { $what }
web-did-select = O agente escolheu uma opção em { $what }
web-did-wait = O agente esperou a página
web-address = Busque ou digite um endereço
web-back = Voltar
web-forward = Avançar
web-reload = Recarregar
web-outside = Abrir no navegador do sistema
web-failed = A página não abriu: { $why }
web-silent = { $at } não respondeu. Confira o endereço e se o servidor está ligado.
web-again = Tentar de novo
web-opening = Abrindo a página
port-open = Abrir
web-ports = Servidores locais
act-panel-artifact = Artefato
act-panel-artifact-help = Mostrar ao lado da conversa o que o agente fez
art-none = Ainda não há artefato nesta conversa.
art-others = Outros
act-panel-manager = Gerenciador
act-panel-manager-help = Mostra o que o Moe, os agentes e os terminais usam neste computador e as pastas que deixam no disco.
use-failed = Não deu para ver o que está rodando
use-slow = Ver o que está rodando está demorando.
use-disk-failed = Não deu para medir as pastas
act-panel-side = Conversa ao lado
act-panel-side-help = Abre uma segunda conversa que conhece esta e não a interrompe.
side-failed = A conversa ao lado não veio
side-slow = A conversa ao lado está demorando para vir.
# Os ajustes da interface nova (MOE-1106).
act-settings = Configurações
act-settings-help = Abre os ajustes deste Moe.
act-devices = Dispositivos
act-devices-help = Mostra os aparelhos que chegam a este Moe e pareia um novo.
set-back = Voltar
set-search-none = Nenhum ajuste tem essas palavras.
set-read-failed = Os ajustes não carregaram.
set-read-slow = Ainda esperando os ajustes.
set-number-bad = Use um número inteiro de { $min } a { $max }.
set-notice-minutes = Minutos entre um lote de avisos e outro
set-notice-minutes-hint = Quanto tempo os avisos de rotina de um orquestrador esperam antes de chegar juntos.
set-cli-install = Instale pelo terminal deste computador e abra esta página de novo.
set-rules-none = Não há arquivo de regras para mostrar.
set-rules-text = Texto do arquivo
set-rules-changed = Mudado aqui e ainda não salvo.
set-permissions-tool = Ferramenta
set-permissions-pattern = Padrão (vazio: a ferramenta toda)
set-permissions-answer = Resposta
set-permissions-scope = Onde vale
set-plugins-none = Nenhum plugin ainda.
set-plugins-folder = Pasta dos seus plugins
set-plugin-approves = Ligar permite tudo o que está listado aqui.
set-plugin-new = Novo plugin
set-plugin-new-hint = O Moe escreve o código inicial na pasta de plugins. O plugin aparece aqui depois que você compilar.
set-plugin-name = Nome do novo plugin
set-plugin-name-bad = Use só letras minúsculas, números e traços, até 64.
set-plugin-create = Criar
set-push-address = Endereço do tópico
set-push-on = Ligado. O endereço está guardado e não é mostrado de novo.
set-push-off = Desligado. Nenhum endereço foi salvo.
set-connect-kept = O token está guardado neste computador.
set-connect-no-token = Não há token para ele. Pareie de novo.
set-connect-none = Nenhum outro Moe ainda.
set-scope-control = Permitir controle
set-scope-read = Só leitura
set-pair-qr = Código QR para parear um aparelho
set-revoke-all = Remover todos
set-web = Cliente no navegador
set-web-title = Acesso pelo navegador
set-web-hosts = Nomes de servidor permitidos
set-web-fixed = Sempre permitidos pela configuração deste computador: { $all }
set-history = Histórico
set-history-hint = O que os aparelhos fizeram aqui, do mais novo ao mais antigo.
set-history-none = Nenhum aparelho fez nada ainda.
set-workers-hint = Cada Executor cuida de uma issue nesta máquina. 0 é sem limite.
set-workers = Executores trabalhando ao mesmo tempo
set-cores = { $n } núcleos
set-heavy-slots = Compilações e testes ao mesmo tempo
set-heavy-slots-hint = O que os agentes mandam compilar e testar. É outra fila: esperar nela não impede um agente de começar.
set-gate-slots = Checagens ao mesmo tempo
set-gate-slots-hint = As checagens por que uma issue passa antes de ficar pronta.
set-build-cores = Núcleos para builds
set-build-cores-hint = Quantos núcleos os builds dividem. 0 deixa o Moe escolher.
set-setup = Preparar
set-setup-hint = Rode estes comandos naquela máquina para ter o Moe nela. O Moe não roda nenhum deles.
set-setup-install = Instalar o Moe
set-setup-service = Iniciar como serviço
set-setup-linger = Manter rodando depois que você sair
set-setup-done = Já feito
set-ask-remote-off = Desligar o acesso remoto?
set-ask-remote-off-lost = Todo aparelho conectado agora é desligado. Os aparelhos pareados continuam pareados.
set-ask-revoke = Remover { $name }?
set-ask-revoke-lost = A conexão dele fecha, e ele precisa ser pareado de novo para voltar.
set-ask-revoke-all = Remover todos os aparelhos?
set-ask-revoke-all-lost = Todas as conexões fecham, e cada aparelho precisa ser pareado de novo.
set-ask-account = Remover a conta { $name }?
set-ask-account-lost = O Moe deixa de usá-la aqui. Para ter de volta, entre de novo.
set-ask-machine = Remover { $name } da lista?
set-ask-machine-lost = Nada é apagado naquela máquina.
set-ask-connection = Esquecer { $name }?
set-ask-connection-lost = O token dele é apagado deste computador. Para conectar de novo, pareie de novo.
set-ask-bot = Apagar o bot { $name }?
set-ask-bot-lost = As instruções dele são apagadas junto.
why-file-changed = O arquivo mudou desde que você o abriu.
why-file-large = O arquivo é grande demais para editar aqui.
why-file-gone = Este arquivo não está mais na lista.
why-symbol-gone = Este símbolo não está mais no mapa. Pode ter mudado de nome ou de arquivo.
why-file-unreadable = O Moe não consegue ler o arquivo, então ele ficou como está.
why-permission-gone = Esta regra mudou ou já foi removida.
why-value = Esta versão do Moe não aceita este valor.
why-number = O número está fora do permitido.
why-one-account = Este agente só tem uma conta.
why-account-gone = Esta conta não está mais aqui.
why-bot-gone = Este bot não está mais aqui.
why-name = Este nome tem algo que não é permitido.
why-too-many = Não cabe mais um.
why-plugin-gone = Este plugin não está mais aqui.
why-remote = Este Moe não consegue ligar o acesso remoto: ele não tem janela para confirmar.
why-address = Este endereço não serve. Confira como ele foi escrito; http só vale dentro da sua rede.
why-connection-gone = Esta conexão não está mais aqui.
why-unreachable = Ninguém respondeu nesse endereço. Veja se a máquina está ligada.
write-push-off-done = Avisos no celular desligados
write-push-off-failed = Os avisos no celular não foram desligados
write-push-off-doing = Desligar os avisos no celular.
write-push-done = Endereço salvo
write-push-failed = O endereço não foi salvo
write-push-doing = Salvar o endereço dos avisos no celular.
write-setting-done = Ajuste mudado
write-setting-failed = O ajuste não foi mudado
write-setting-doing = Mudar um ajuste.
write-account-remove-done = Conta removida
write-account-remove-failed = A conta não foi removida
write-account-remove-doing = Remover uma conta.
write-account-done = Termine de entrar na tela do computador onde o Moe roda
write-account-failed = A entrada na conta não abriu
write-account-doing = Abrir a entrada de uma conta.
write-bot-delete-done = Bot apagado
write-bot-delete-failed = O bot não foi apagado
write-bot-delete-doing = Apagar um bot.
write-bot-done = Bot salvo
write-bot-failed = O bot não foi salvo
write-bot-doing = Salvar um bot.
write-permission-done = Regra de permissão mudada
write-permission-failed = A regra de permissão não foi mudada
write-permission-doing = Mudar uma regra de permissão.
write-rule-file-done = Arquivo salvo
write-rule-file-failed = O arquivo não foi salvo
write-rule-file-doing = Salvar um arquivo de regras.
write-remote-on-done = Acesso remoto ligado
write-remote-on-failed = O acesso remoto não foi ligado
write-remote-on-doing = Ligar o acesso remoto.
write-remote-off-done = Acesso remoto desligado
write-remote-off-failed = O acesso remoto não foi desligado
write-remote-off-doing = Desligar o acesso remoto.
write-through-on-done = Este computador abre pela outra máquina
write-through-on-failed = Este computador não abriu pela outra máquina
write-through-on-doing = Abrir este computador pela outra máquina.
write-through-off-done = Este computador não abre mais pela outra máquina
write-through-off-failed = O acesso pela outra máquina não foi desligado
write-through-off-doing = Desligar o acesso pela outra máquina.
write-pair-done = Código gerado
write-pair-failed = O pareamento não abriu
write-pair-doing = Gerar um código de pareamento.
write-pair-stop-done = Pareamento fechado
write-pair-stop-failed = O pareamento não foi fechado
write-pair-stop-doing = Fechar o pareamento.
write-revoke-done = Aparelho removido
write-revoke-failed = O aparelho não foi removido
write-revoke-doing = Remover um aparelho.
write-revoke-all-done = Todos os aparelhos foram removidos
write-revoke-all-failed = Os aparelhos não foram removidos
write-revoke-all-doing = Remover todos os aparelhos.
write-scope-done = Acesso do aparelho mudado
write-scope-failed = O acesso do aparelho não foi mudado
write-scope-doing = Mudar o que um aparelho pode fazer.
write-web-done = Acesso pelo navegador mudado
write-web-failed = O acesso pelo navegador não foi mudado
write-web-doing = Mudar o acesso pelo navegador.
write-connection-remove-done = Conexão esquecida
write-connection-remove-failed = A conexão não foi esquecida
write-connection-remove-doing = Esquecer uma conexão.
write-connection-done = Conexão salva
write-connection-failed = A conexão não foi salva
write-connection-doing = Salvar uma conexão.
write-connection-test-done = Funciona: o outro Moe respondeu
write-connection-test-failed = O outro Moe não aceitou a conexão
write-connection-test-doing = Testar uma conexão.
write-machine-remove-done = Máquina removida da lista
write-machine-remove-failed = A máquina não foi removida
write-machine-remove-doing = Remover uma máquina.
write-machine-done = Máquina salva
write-machine-failed = A máquina não foi salva
write-machine-doing = Salvar uma máquina.
write-machine-limit-done = Limite mudado
write-machine-limit-failed = O limite não foi mudado
write-machine-limit-doing = Mudar um limite de uma máquina.
write-machine-test-done = A máquina respondeu
write-machine-test-failed = A máquina não passou no teste
write-machine-test-doing = Testar uma máquina.
write-machine-setup-done = Comandos prontos
write-machine-setup-failed = Os comandos não vieram
write-machine-setup-doing = Ver o que falta em uma máquina.
write-plugin-done = Plugin mudado
write-plugin-failed = O plugin não foi mudado
write-plugin-doing = Ligar ou desligar um plugin.
write-plugins-folder-done = Pasta aberta
write-plugins-folder-failed = A pasta não abriu
write-plugins-folder-doing = Abrir a pasta de plugins.
write-plugin-new-done = Plugin criado. Compile na pasta de plugins
write-plugin-new-failed = O plugin não foi criado
write-plugin-new-doing = Criar um plugin.
# The group chat and a new app, in the Rune app (MOE-1225).
why-folder-exists = Já existe uma pasta com esse nome nesse lugar. Escolha outro lugar ou mude a ideia.
why-no-bot = Nenhum bot foi chamado: comece com @, o nome dele e o que fazer.
act-no-group-chat = Só existe num chat em grupo.
act-chat-bot = Falar com um bot…
act-chat-bot-help = Começa uma conversa chamando um bot; na lista de conversas, num chat em grupo.
act-group-members = Membros
act-group-members-help = Mostra ou esconde quem está no chat em grupo.
act-create-app = Começar de uma ideia
act-create-app-help = Cria um projeto novo a partir do que você quer fazer.
bot-title = Falar com um bot
bot-message = Mensagem
bot-place-group = Vai para uma conversa em grupo nova.
bot-place-project = Vai para uma conversa nova em { $project }.
bot-send = Enviar
bot-none = Nenhum bot.
bots-failed = Os bots não vieram
group-members-failed = Os membros não vieram
group-members-alone = Chame um projeto com @ para ele entrar.
create-planning = Montando o plano…
create-plan-failed = O plano não veio
setup-failed = Os passos não vieram
create-made = { $name } foi criado
create-offline = Sem conexão: o Moe continua quando ela voltar.
# As folhas do quadro no app novo (MOE-1219)
act-board-decisions = Conselho
act-board-decisions-help = Tudo o que o conselho e o projeto decidiram. As de cada issue também estão nela.
act-board-queue = Configurações
act-board-queue-help = O que é deste projeto: começar sozinho, a máquina, os limites, a equipe e as regras.
act-board-queue-toggle = Começar issues sozinho
act-board-queue-toggle-help = Quando um agente fica livre, ele pega a primeira issue da fila. Desligado, só começa quando você ou o orquestrador manda.
act-board-team = Equipe
act-board-team-help = Escolhe o motor e o perfil do orquestrador, dos executores, dos revisores e do conselho.
act-board-autopilot = Autopilot
act-board-autopilot-help = O que o Moe faz sozinho neste projeto e o que espera por você.
act-board-autopilot-toggle = Autopilot
act-board-autopilot-toggle-help = Integra o que fica pronto e só chama você quando precisa. O que tem impacto alto ou não dá para desfazer espera a sua resposta.
act-board-gate = Trava de consequências
act-board-gate-help = Uma issue de impacto alto, ou que não dá para desfazer, espera você antes de começar. Vale para todos os projetos.
act-board-council = O conselho decide
act-board-council-help = Três agentes (produto, engenharia e risco) respondem às perguntas que esperariam por você. O que não dá para desfazer continua com você.
act-board-rules = Regras
act-board-rules-help = As verificações e os passos de integração do projeto.
act-board-base = Branch base
act-board-base-help = Escolhe de onde o trabalho parte e para onde ele volta.
act-board-watch = Vigiar PR
act-board-watch-help = Avisa o orquestrador quando algo acontece num pull request.
act-project-migrate = Migrar…
act-project-migrate-help = Leva o trabalho do projeto para outro agente e outro modelo.
act-no-settings = As configurações do projeto ainda não foram lidas.
page-close = Voltar para a conversa
project-place = Onde roda
set-project-open = Configurar
team-queued = { $n } na fila
team-agents = { $limit ->
    [0] { $n ->
        [one] { $n } agente
       *[other] { $n } agentes
    }
    [1] { $n } de 1 agente
   *[other] { $n } de { $limit } agentes
}
team-more = Mais { $n }
card-activity = Comentários e atividade
comment-by-you = Você
comment-by-agent = Um agente
comment-by-unknown = Autor não guardado
comment-by-council = Conselho de { $role }
comment-thinking = Pensando…
comment-failed = Não conseguiu responder.
comment-retry = Tentar de novo
comment-lacks = Respondeu sem a skill { $skill }, que não está neste computador.
comment-none = Nenhum comentário ainda. Escreva @Conselho/UX para chamar o conselho.
comment-offline = Sem conexão: os comentários novos chegam quando ela voltar.
comment-older = { $n ->
    [one] Ver 1 conversa anterior
   *[other] Ver { $n } conversas anteriores
}
comment-marks-about = Quem estiver marcado comenta no rascunho e na verificação.
comment-mark-help = Com { $role } marcado, comenta quando a issue vira rascunho e quando vai para verificação.
impact-thinking = Pensando no impacto
impact-failed = Não deu para pensar no impacto desta issue.
council-role-ux = UX
team-about-ux = Olha como é usar.
team-skill = Skill sempre carregada: { $skill }
team-skill-none = Sem skill
team-skill-of = Skill de { $role }
team-skill-ph = Nome de outra skill
team-skill-back = Voltar à skill de partida
team-asks = Agentes podem perguntar ao conselho
team-asks-help = Desligado, só você chama o conselho nos comentários.
ui-failed-card-talk = Não foi possível ler os comentários
ui-wait-card-talk = Os comentários estão demorando
project-work = Trabalho
project-about = Projeto
card-props = Propriedades
card-state = Estado
card-who = Quem faz
card-now = Agora
card-who-none = Ninguém ainda
card-who-all = Ver tudo que é de { $name }
project-machine = Máquina
issues-all = Todas
issues-active = Em andamento
issues-waiting = Esperando você
issues-urgent = Urgentes
issues-none = Nenhuma issue com esse filtro ou essa busca.
issues-clear = Mostrar todas
issues-keys = J e K andam · Enter abre · S muda o estado · U marca urgente · X seleciona · C pede algo novo
card-before = Issue anterior (K)
card-after = Próxima issue (J)
card-new = Nova
board-splitting = O orquestrador está dividindo o seu pedido em issues…
inbox = Caixa de entrada
inbox-asks = Agentes esperando você
inbox-cards = Issues que precisam de você
inbox-failed = Deu errado
inbox-ended = Terminou e você ainda não leu
inbox-answer = Responder
inbox-read = Ler
inbox-none = Nada espera por você
inbox-none-hint = Perguntas dos agentes, issues paradas e erros deste projeto aparecem aqui.
side-docs = Docs
shelf-decisions = Definições (ADR)
shelf-logbook = Diário
shelf-state-machines = Diagramas
shelf-source = Código-fonte
shelf-skills = Skills
shelf-decisions-about = O que vale para o projeto inteiro, em docs/adr. A mais nova vem primeiro.
shelf-logbook-about = O que aconteceu, dia a dia, em docs/logbook.
diary-search = Buscar no diário
diary-kinds = O que aconteceu
diary-people = Quem fez
diary-done = Entregue
diary-started = Começou
diary-waits = Espera você
diary-paused = Pausado
diary-decision = Decisão
diary-record = Registro
diary-n = { $n ->
    [one] { $n } acontecimento
   *[other] { $n } acontecimentos
    }
diary-none = Nada no diário com isso.
diary-empty = Nada aconteceu ainda. O que os cards passam, as decisões e os textos de docs/logbook aparecem aqui sozinhos.
diary-more = Mostrar mais
diary-old = O que é mais antigo está nos cards e nos arquivos.
diary-failed = O diário não veio
diary-wait = Lendo o diário
shelf-state-machines-about = Os estados de cada parte do projeto, desenhados a partir de docs/state-machines.
shelf-source-about = Os arquivos que o git conhece. O que ele ignora não aparece.
shelf-skills-about = O que os agentes sabem fazer neste projeto, em .moe/skills.
files-nothing = Nada aqui ainda
files-pick = Escolha um arquivo
files-search = Buscar arquivo
files-none = Nenhum arquivo com essas palavras.
files-empty = Ainda não há nada em { $folder }. O primeiro documento cria a pasta.
files-failed = Os arquivos não vieram
files-wait = Lendo os arquivos do projeto
file-failed = O arquivo não abriu
file-wait = Abrindo o arquivo
file-cut = Só as primeiras { $n } linhas aparecem aqui.
issues-list = Ver em lista
issues-columns = Ver em colunas
issues-search = Buscar issues
ui-settings-wait = Lendo as configurações do projeto.
ui-settings-failed = As configurações do projeto não foram lidas
ui-machines = Agentes em cada máquina
ui-machines-later = Soma todos os projetos que rodam na máquina.
ui-machines-wait = Lendo os limites das máquinas.
ui-machines-failed = Os limites das máquinas não foram lidos
ui-machine-less = Um agente a menos em { $machine }
ui-machine-more = Um agente a mais em { $machine }
ui-team-roles = Quem trabalha
ui-engines-wait = Lendo os modelos de cada agente.
ui-engines-failed = Os modelos não foram lidos
ui-rules-hint = Salvar grava o arquivo e faz um commit no branch base.
ui-rules-empty = Este projeto ainda não tem regras.
ui-rules-wait = Lendo as regras do projeto.
ui-rules-failed = As regras não foram lidas
ui-rules-differ = As regras do projeto mudaram enquanto você escrevia. Salvar troca as novas pelo que está aqui.
ui-rules-theirs = Usar as do projeto
ui-base-hint = O trabalho das issues parte deste branch e volta para ele.
ui-base-none = Ninguém escolheu o branch base ainda.
ui-watch-url = Pull request
ui-watchers = PRs vigiados
ui-watchers-none = Nenhum PR vigiado neste projeto.
ui-watchers-wait = Lendo os PRs vigiados.
ui-watchers-failed = Os PRs vigiados não foram lidos
ui-watch-remove = Parar de vigiar
ui-watch-session = Quem espera é uma sessão, não o projeto.
ui-migrate-who = Quem muda
ui-migrate-to = Para onde
ui-migrate-all = Todos
ui-migrate-follow = Cada sessão continua onde está, com o novo agente. Os próximos agentes seguem a mesma escolha.
ui-migrate-one = Só o orquestrador muda. Os próximos agentes continuam como estão.
ui-migrate-yes = Migrar
ui-council-wait = Lendo as decisões do conselho.
ui-council-failed = As decisões do conselho não foram lidas
ui-council-overturned = Revertida
ui-council-overturn-help = A pergunta volta para você e o agente espera.
why-watch-empty = Cole antes o endereço do PR.
why-watch-trigger = Escolha pelo menos um motivo para avisar.
why-watch-sending = O PR anterior ainda está sendo enviado.
why-watch-many = Já há PRs vigiados demais. Pare de vigiar um deles antes.
why-pull-request = Isso não é um PR do GitHub. Use o endereço dele ou dono/repositório#número.
why-role = Este Moe não conhece esse papel.
why-decision-gone = Essa decisão não existe mais.
why-decision-overturned = Essa decisão já foi revertida.
why-adr-gone = O projeto não tem mais essa decisão.
why-machine-gone = Essa máquina saiu da lista.
why-rules = As regras têm um erro:
write-start-queue-done = Início pela fila alterado
write-start-queue-failed = O início pela fila não mudou
write-start-queue-doing = Mudar o início pela fila.
write-limit-done = Limite de agentes alterado
write-limit-failed = O limite de agentes não mudou
write-limit-doing = Mudar o limite de agentes.
write-team-done = Equipe alterada
write-team-failed = A equipe não mudou
write-team-doing = Mudar a equipe.
write-autopilot-done = Autopilot alterado
write-autopilot-failed = O Autopilot não mudou
write-autopilot-doing = Mudar o Autopilot.
write-gate-done = Trava de consequências alterada
write-gate-failed = A trava de consequências não mudou
write-gate-doing = Mudar a trava de consequências.
write-council-done = Conselho alterado
write-council-failed = O conselho não mudou
write-council-doing = Mudar o conselho.
write-base-done = Branch base alterado
write-base-failed = O branch base não mudou
write-base-doing = Mudar o branch base.
write-rules-done = Regras salvas
write-rules-failed = As regras não foram salvas
write-rules-doing = Salvar as regras.
write-watch-done = PR vigiado
write-watch-failed = O PR não está sendo vigiado
write-watch-doing = Vigiar o PR.
write-watch-pause-done = Vigia do PR alterada
write-watch-pause-failed = A vigia do PR não mudou
write-watch-pause-doing = Pausar ou retomar a vigia do PR.
write-watch-remove-done = PR fora da vigia
write-watch-remove-failed = O PR continua vigiado
write-watch-remove-doing = Parar de vigiar o PR.
write-overturn-done = Decisão revertida
write-overturn-failed = A decisão não foi revertida
write-overturn-doing = Reverter a decisão.
write-migrate-all-done = Migração começou
write-migrate-all-failed = As sessões não migraram
write-migrate-all-doing = Migrar as sessões.

# What holds a worker back, said by moe-core (card MOE-1233)
machine-state-unused = Livre: nenhum projeto usa { $machine }.
machine-state-idle = { $limit ->
    [0] Livre: nenhum agente agora, sem limite.
   *[other] Livre: nenhum agente agora, o limite é { $limit }.
}
machine-state-full = { $n ->
    [one] Cheia: { $n } agente, o limite é { $limit }. Nenhum novo começa.
   *[other] Cheia: { $n } agentes, o limite é { $limit }. Nenhum novo começa.
}
machine-state-cpu = Processador no máximo: mais agentes só aumentam a fila.
machine-state-project = Tem vaga, mas { $why }.
machine-state-room = { $n ->
    [one] Com vaga: { $n } agente, { $limit ->
        [0] sem limite.
       *[other] o limite é { $limit }.
    }
   *[other] Com vaga: { $n } agentes, { $limit ->
        [0] sem limite.
       *[other] o limite é { $limit }.
    }
}
machine-hold-project = o { $project } está no limite dele, { $n } de { $limit }
machine-hold-machine = { $machine } está no limite, { $n } de { $limit }
machine-effect-starts = { $n ->
    [one] Começa mais { $n } agente.
   *[other] Começam mais { $n } agentes.
}
machine-effect-over = { $n ->
    [one] Nenhum novo começa: já é { $n } agente, e o limite fica em { $limit }. O que roda continua.
   *[other] Nenhum novo começa: já são { $n } agentes, e o limite fica em { $limit }. Os que rodam continuam.
}
machine-effect-none = Não muda nada agora: { $why }.
machine-effect-unused = nenhum projeto usa { $machine }
machine-effect-nobody = nenhuma issue espera vaga
machine-tasks-line = { $n ->
    [0] { $waiting ->
        [0] Nada rodando
       *[other] Nada rodando, { $waiting } na fila
    }
   *[other] { $waiting ->
        [0] { $n } rodando
       *[other] { $n } rodando, { $waiting } na fila
    }
}
machine-wait-tasks = Esperam o limite de compilações e testes.
machine-wait-checks = Esperam o limite de checagens das issues.
machine-wait-processor = Esperam o processador baixar.
machine-wait-memory = Esperam sobrar memória.
machine-wait-disk = Esperam sobrar espaço no disco.
machine-wait-card = Esperam outra tarefa da mesma issue.
machine-wait-approval = Esperam você aprovar.
machine-this-mac = este Mac
machine-this-computer = este computador
machine-waits = Espera vaga: { $why }
set-machines-others = Outros projetos ({ $n })
set-machines-elsewhere = Projetos em outra máquina ({ $n })
set-machines-tasks = Compilações e testes: { $line }
set-machines-usage = Processador { $cpu }% · { $free } de { $total } GB de memória livres
set-machines-usage-disk = { $gb } GB livres no disco
set-project-workers = { $n } de { $limit } agentes{ $waiting ->
    [0] {""}
    [one] , { $waiting } issue espera
   *[other] , { $waiting } issues esperam
}
set-project-limit-hint = Quantos agentes trabalham neste projeto ao mesmo tempo.
set-ask-place = Mudar onde o { $name } roda?
set-ask-place-lost = { $n ->
    [one] { $n } agente está trabalhando. Ele não para, mas passa a contar no novo lugar: { $machine }. As próximas compilações e testes dele rodam lá.
   *[other] { $n } agentes estão trabalhando. Eles não param, mas passam a contar no novo lugar: { $machine }. As próximas compilações e testes deles rodam lá.
}
set-ask-place-yes = Mudar
act-card-limit = Ver o limite
act-card-limit-help = Abre os Ajustes no limite que segura esta issue.
act-card-not-held = Nenhum limite segura esta issue.
machine-tasks-starts = { $n ->
    [one] Começa mais { $n } agora.
   *[other] Começam mais { $n } agora.
}
machine-tasks-fewer = O que roda continua; o limite vale para as próximas.
machine-tasks-nobody = nada espera por este limite
side-talks = Trabalhadores
side-code = Código
side-tools = Projeto
project-set-up = Configurações do projeto
team-none = Ninguém trabalhando agora
team-free = Livre
team-tasks = { $n ->
    [one] { $n } tarefa rodando
   *[other] { $n } tarefas rodando
}

# The start of the app (MOE-1273).
home-hello = Início
home-morning = Bom dia, { $name }
home-afternoon = Boa tarde, { $name }
home-evening = Boa noite, { $name }
home-looking = Vendo o que espera você…
home-unknown = Não deu para ver o que espera você
home-now = { $waits ->
    [0] Nada espera você
    [one] 1 coisa espera você
   *[other] { $waits } coisas esperam você
} · { $works ->
    [0] ninguém trabalhando agora
    [one] 1 agente trabalhando
   *[other] { $works } agentes trabalhando
}
home-waits = Esperando você
home-works = Trabalhando agora
home-ended = Terminou
home-chats = Conversas recentes
home-projects = Projetos
home-first = Comece pelo primeiro projeto
welcome-title = Boas-vindas ao Moe
welcome-about = O Moe põe agentes para trabalhar nos seus projetos, no seu computador, com a conta que você já tem. Falta pouco para começar.
welcome-engine = Escolha o motor
welcome-engine-why = É quem pensa e escreve o código. Dá para trocar depois, até de uma conversa para outra.
welcome-ready = Pronto
welcome-no-account = Falta entrar
welcome-missing = Não instalado
welcome-install = Para instalar o { $name }, rode no terminal do computador onde o Moe está:
welcome-sign-in = O { $name } está instalado e falta entrar na sua conta. Rode no terminal do computador onde o Moe está:
welcome-watching = Pode deixar aberto: esta página percebe quando terminar.
welcome-copy = Copiar
welcome-copied = Copiado
welcome-engines-failed = Não deu para ver o que está instalado
welcome-project = Abra um projeto
welcome-project-far = Abra o Moe no computador para adicionar a pasta.
welcome-phone = Use também no celular
welcome-phone-why = Com uma conta do Moe, o celular acompanha e responde aos agentes deste computador. É opcional.
welcome-start = Começar
welcome-later = Fazer isso depois
act-welcome = Boas-vindas
act-welcome-help = Mostra de novo como começar: o motor dos agentes, o primeiro projeto e o celular.
home-first-why = Um projeto é uma pasta do seu computador. Os agentes trabalham dentro dela, e as issues dela ficam juntas aqui.
home-open-unknown = as issues ainda não vieram
home-open = { $n ->
    [0] nenhuma issue aberta
    [one] 1 issue aberta
   *[other] { $n } issues abertas
}
home-calls = { $n ->
    [one] 1 espera você
   *[other] { $n } esperam você
}

# The places at the foot of a phone (MOE-1278).
nav-list = Conversas
projects-now = { $n ->
    [0] Nenhum agente trabalhando agora.
    [one] 1 projeto com agentes trabalhando.
   *[other] { $n } projetos com agentes trabalhando.
}
computers-set = Configurar computadores
projects-new = Nova conversa
projects-boss = Orquestrador
projects-boss-none = Toque para ligar e conversar
projects-issues-calls = { $n ->
    [one] 1 aberta
   *[other] { $n } abertas
} · { $calls ->
    [one] 1 espera você
   *[other] { $calls } esperam você
}
projects-docs = Documentos
projects-docs-about = Decisões, diário e diagramas
projects-views-about = O que está aberto agora, ao vivo
projects-settings-about = Agentes, limites, regras e máquina
nav-search = Buscar
nav-up = Voltar

# The code in the search (MOE-1277).
ui-symbols = Código
home-ask = Pedir trabalho

# The copies of a project (MOE-1264).
shelf-symbols = Símbolos
shelf-symbols-about = Funções, tipos e valores do projeto, com quem usa cada um.
map-off = Este projeto ainda não tem mapa de símbolos
map-off-why = O mapa mostra quem usa cada função, tipo e valor. Com ele dá para ver o que uma mudança pode quebrar antes de aceitar.
map-off-cost = Na primeira vez o Moe baixa o Codegraph, um programa de código aberto: 60 MB, que viram uns 300 MB no disco. O mapa fica na pasta do projeto, fora do git, e pode passar de 100 MB. Seu código não sai do computador do Moe.
map-make = Criar o mapa
map-again = Tentar de novo
map-making = Criando o mapa
map-getting = Baixando o Codegraph: { $done } de { $total } MB
map-getting-about = Só na primeira vez. Depois ele lê o projeto. Pode sair desta página: continua sozinho.
map-reading = Lendo o projeto
map-reading-about = Leva segundos, ou minutos num projeto muito grande. Pode sair desta página: continua sozinho.
map-not-made = O mapa não foi criado
map-why-download = O download não terminou. Veja a internet do computador onde o Moe roda.
map-why-changed = O arquivo que chegou não é o esperado. O Moe o jogou fora e não instalou nada.
map-why-disk = Não deu para gravar no computador onde o Moe roda. Veja se há espaço livre.
map-why-reading = O Codegraph parou antes de ler o projeto todo. Nada ficou na pasta.
map-none = O mapa não funciona neste computador
map-none-about = O Codegraph não tem versão testada para o sistema onde o Moe roda.
map-old = As últimas mudanças não foram lidas: o mapa pode estar atrasado.
map-remove = Apagar o mapa
map-failed = O mapa não veio
map-wait = Lendo o que mudou no projeto desde a última vez.
map-limits = O mapa lê o código sem rodar. Usos dentro de macros, ou montados na hora, podem faltar.
symbols-search = Buscar nome ou arquivo
symbols-pick = Escolha um símbolo
symbols-n = { $n }
symbols-none = Nenhum símbolo com essas palavras.
symbols-empty = O Codegraph não achou símbolos aqui. Talvez ele não conheça a linguagem deste projeto.
symbols-cut = Estes são os { $n } primeiros. Escreva para achar os outros.
symbols-of-all = Todos
symbols-of-function = Funções
symbols-of-method = Métodos
symbols-of-struct = Structs
symbols-of-class = Classes
symbols-of-enum = Enums
symbols-of-trait = Traits
symbols-of-interface = Interfaces
symbols-of-type = Tipos
symbols-of-value = Valores
symbol-function = Função
symbol-method = Método
symbol-struct = Struct
symbol-class = Classe
symbol-enum = Enum
symbol-trait = Trait
symbol-interface = Interface
symbol-type = Tipo
symbol-value = Valor
symbol-users = { $n ->
    [0] sem uso
    [one] 1 usa
   *[other] { $n } usam
    }
symbol-source = Abrir o código
symbol-line = Abrir { $at }
symbol-used = Quem usa · { $n }
symbol-maybe = Talvez usem · { $n }
symbol-maybe-why = Só o nome é igual: pode ser de outra coisa.
symbol-tests = Nos testes · { $n }
symbol-uses = O que ele usa · { $n }
symbol-nobody = Ninguém usa, até onde o mapa vê.
symbol-only-tests = Fora dos testes, ninguém usa com certeza.
symbol-only-maybe = Ninguém usa com certeza.
symbol-rest = Mostrar mais { $n }
symbol-cut = Há mais do que cabe aqui: estes são os 2000 primeiros de cada lado.
symbol-reach-head = Se isto mudar
symbol-reach = { $n ->
    [one] 1 uso pode quebrar
   *[other] { $n } usos podem quebrar
    }, em { $files ->
    [one] 1 arquivo
   *[other] { $files } arquivos
    }
symbol-reach-tests = { $n } { $n ->
    [one] é teste
   *[other] são testes
    }
symbol-reach-maybe = mais { $n } só com o nome igual
symbol-part-root = Raiz
symbols-order-used = Os mais usados primeiro.
symbols-order-words = Os que mais combinam primeiro.
symbol-of-file = Fora de função
symbol-failed = O símbolo não abriu
symbol-wait = Procurando quem usa.
code-copy-own = Os arquivos do projeto
code-copy-pick = Escolher de quem é a cópia que aparece aqui
code-talk = Mostrar a conversa ao lado
code-talk-close = Esconder a conversa
code-talk-none = Este projeto ainda não tem conversa.
code-tabs = Arquivos abertos
code-tab-close = Fechar { $name }
code-new = novo
code-changed = mudou
code-gone = apagado
code-foot = Situação do código
code-files = { $n ->
    [one] 1 arquivo mudou
   *[other] { $n } arquivos mudaram
}
code-works = { $n ->
    [0] Ninguém trabalhando
    [one] 1 trabalhando
   *[other] { $n } trabalhando
}
code-people = Quem está no código
code-follow = Ir até { $name } e seguir
code-follow-stop = Parar de seguir { $name }
code-ask = { $n ->
    [one] Perguntar sobre a linha { $from }
   *[other] Perguntar sobre as linhas { $from } a { $to }
    }
code-compare = Ver o que mudou
code-diff-added = linha { $n } nova: { $text }
code-diff-gone = linha { $n } que saiu: { $text }
code-diff-same = linha { $n } igual: { $text }
code-diff-no-end = Sem quebra de linha no fim
code-diff-equal = { $n ->
    [one] { $n } linha igual
   *[other] { $n } linhas iguais
    }
code-diff-show = { $n ->
    [one] Mostrar { $n } linha
   *[other] Mostrar { $n } linhas
    }
code-away = em outra cópia
code-find = Buscar neste arquivo
# The number of the line comes after these two.
code-fold-open = Abrir o bloco da linha
code-fold-shut = Recolher o bloco da linha
code-follow-any = Seguir
code-follow-everyone = Seguir todos
code-follow-all = Seguir o trabalho dos agentes
code-following-all = Seguindo todos os agentes
code-following-waits = A próxima edição de qualquer um deles aparece aqui.
code-following = Seguindo { $name }
contract-line = { $kind } · pode mudar { $files }
contract-name = { $kind } · contrato
contract-files = Pode mudar: { $files }
contract-no-file = nenhum arquivo
contract-every-file = tudo na cópia dele
contract-held = Garantido: o Moe recusa editar ou escrever fora disso, em qualquer modo de permissão.
contract-told = O sistema prende os comandos do shell aos mesmos arquivos, ou o Moe os recusa. Só avisado: o que uma tarefa do projeto muda.
contract-told-all = Só avisado: este agente usa as ferramentas dele, e o Moe não segura o que ele faz.
contract-never = Nunca: { $rule }
contract-asks = Para mudar algo, você ou quem o criou diz quais arquivos.
kind-mate = Mate
kind-executor = Executor
contract-change = Mudar o contrato
contract-title = O que { $name } pode mudar
contract-field = Arquivos e pastas
contract-hint = Separe por vírgula, a partir da pasta do projeto. Um ponto (.) libera tudo. Vazio, não muda nenhum arquivo. Vale do próximo passo em diante.
contract-not-a-file = Um deles não é um arquivo ou pasta do projeto.
act-conversation-contract = Mudar o contrato…
act-conversation-contract-help = Diz quais arquivos e pastas este agente pode mudar. Vale mais que o que disse quem o criou.
act-no-contract = Este agente não tem contrato.
act-code-save = Salvar
act-code-save-help = Grava no disco o que você escreveu no arquivo aberto do Código-fonte.
act-no-unsaved = O arquivo aberto não tem nada para salvar.
code-unsaved = não salvo
code-raw = Editar o texto
code-clash = Este arquivo mudou enquanto você escrevia
code-clash-why = Um agente, ou outra pessoa, mudou as mesmas linhas que você. Em vermelho está o que você escreveu e, em verde, o que está no arquivo. Escolha o que fica nessas linhas; as outras mudanças são juntadas sozinhas. Nada é gravado até você salvar.
code-keep-mine = Ficar com as minhas
code-keep-theirs = Ficar com as do arquivo
code-keep-both = Ficar com as duas
ask-code-shut = Fechar “{ $name }” sem salvar?
ask-code-shut-lost = O que você escreveu neste arquivo se perde. O arquivo no disco fica como está.
ask-code-shut-yes = Fechar sem salvar
write-source-done = Arquivo salvo
write-source-failed = O arquivo não foi salvo
write-source-doing = Salvar o arquivo.
write-contract-done = Contrato mudado
write-contract-failed = O contrato não foi mudado
write-contract-doing = Mudar o contrato.
why-files-taken = Outro agente está trabalhando e pode mudar isso:
helper-waits = espera você
helper-done = terminou
code-caret = Linha { $line }, coluna { $letter }
trees-failed = As cópias do projeto não foram lidas
tree-main = projeto
tree-loose = sem issue
why-picker = O macOS não abriu a janela de escolher arquivos. Arraste o arquivo para cá, ou tente de novo daqui a pouco.
app-fell = O Moe fechou sozinho às { $at }
app-fell-kept = O que aconteceu foi guardado na pasta de registros. Os agentes continuam de onde estavam.
shelf-mcp = Servidores MCP
shelf-mcp-about = As ferramentas de fora que os agentes usam aqui. Aparecem depois que um agente começa a trabalhar.
servers-none = Nenhum servidor MCP por aqui
servers-failed = O estado dos servidores não foi lido
servers-from = Como estavam em "{ $title }", a última conversa que os usou.
mcp-connected = conectado

# The settings in one look (MOE-1290)
set-general-about = Como o Moe aparece e o que ele faz no computador.
set-work-about = O que aparece nas conversas e quanto o Moe anda sozinho.
set-engines-about = Quem trabalha para você e com quais contas.
set-bots-page-about = Ajudantes que você chama pelo nome numa conversa.
set-rules-about = O que os agentes leem antes de trabalhar.
set-plugins-about = Extras que aumentam o que o Moe faz.
set-connections-about = Para onde vão os avisos e as issues.
set-devices-page = Aparelhos
set-devices-page-about = Seus computadores e celulares, e quem abre quem.
account-title = Conta
account-about = Com a conta, este computador abre em qualquer aparelho seu, sem código e sem rede privada. Quem controla a conta controla este computador também.
account-join = Entrar na conta
account-confirm = Confirme no navegador. Se ele não abriu, use o botão.
account-open = Abrir o navegador
account-on = Este computador abre em qualquer aparelho da sua conta.
account-stopped = A conta tirou este computador. Saia e entre de novo.
account-problem = Sem ligação com a conta. O Moe tenta de novo sozinho. Detalhe: { $why }.
account-leave = Sair da conta
share-view = Compartilhar
share-on = { $n ->
    [0] Compartilhada
    [one] Compartilhada · 1 pessoa
   *[other] Compartilhada · { $n } pessoas
    }
share-on-short = { $n ->
    [0] Compartilhada
   *[other] { $n } vendo
    }
share-title = Compartilhar esta View
share-why = Quem tiver o link vê esta View ao vivo e pode tocar e digitar nela, sem precisar de conta. Não vê mais nada do seu computador. O link vale por 24 horas.
share-yes = Criar link
share-until = Quem tem o link vê e mexe nesta View. Vale até as { $at }.
share-nobody = Ninguém entrou ainda.
share-copy = Copiar link
share-end = Parar de compartilhar
share-no-account = Para compartilhar, este computador precisa estar na sua conta: é por ela que o link chega até aqui.
account-guest = Convidado
account-guest-far = Este computador não está em nenhuma conta. Para pôr na sua, abra o Moe nele e toque aqui.
account-mine = Sua conta
account-guest-why = Entre na conta para abrir este computador em qualquer aparelho seu.
account-hello = Olá, { $name }!
account-leave-title = Sair da conta neste computador?
account-leave-body = Seus outros aparelhos deixam de abrir este computador até você entrar de novo. Nada é apagado.
act-account-page = Gerenciar conta
act-account-page-help = Abrir a página da conta: nome, foto, aparelhos e computadores
act-account-join = Entrar na conta
act-account-join-help = Pôr este computador na sua conta
act-account-leave = Sair da conta
act-account-leave-help = Tirar este computador da conta
act-no-account = Este computador não está em nenhuma conta
act-has-account = Este computador já está em uma conta
act-account-not-here = Só dá para mudar isso no próprio computador
mesh-account = Abre em qualquer aparelho da sua conta.
mesh-title = Seus aparelhos
mesh-switch = Este computador na malha
mesh-on = Na malha: abre em qualquer aparelho que entra em { $machine }.
mesh-off = Fora da malha. Ligue para abrir este computador nos aparelhos que entram em { $machine }. Quem controla { $machine } passa a controlar este computador também.
mesh-alone = Só abre aqui. Adicione um servidor para abrir este computador no celular.
mesh-far = Você está vendo este computador de outro aparelho.
mesh-by = Entra por
mesh-hub = Centro da malha, e roda compilações e testes. { $address }
mesh-runs = Roda compilações e testes. { $address }
mesh-both = Abre aqui, e roda compilações e testes. { $address }
mesh-peer = Na malha agora
mesh-peer-away = Desconectado. Nele, veja se o Moe está aberto e se a rede privada (como o Tailscale) está ligada.
mesh-limits = Limites e projetos
mesh-add = Adicionar aparelho
mesh-add-phone = Celular ou tablet
mesh-pair-by = Entra por { $machine }, e de lá abre este computador também.
mesh-pair-open = No aparelho, abra o Moe de { $machine } e digite este código:
mesh-pair-done = { $name } pareado. Ele aparece na lista de { $machine }.
mesh-add-computer = Computador ou servidor
mesh-add-computer-about = Com um nome e o endereço SSH. Só você muda esta lista; os agentes não.
mesh-pair-here = Parear direto com este computador
mesh-add-do = Adicionar
mesh-pair = Parear
mesh-pair-as = O que o aparelho pode fazer
mesh-pair-control = Controla
mesh-pair-read = Só acompanha
mesh-pair-control-about = Conversa, envia arquivos e executa comandos neste computador. O código vale 2 minutos.
mesh-pair-read-about = Só vê as conversas e as issues. O código vale 2 minutos.
mesh-open = Abrir
mesh-open-about = Mostra os celulares que entram por aqui, para ver ou remover.
mesh-ways = Outros jeitos de conectar
mesh-ways-open = Este computador está aceitando conexões diretas. Abra a lista acima para desligar.
set-permissions-page-about = O que os agentes podem fazer sem perguntar.
set-advanced-about = Ferramentas, segurança contra tropeços e avisos.
project-work-about = Quanto o Moe faz sozinho e onde.
project-about-about = Mudar, levar para outro agente ou tirar da lista.
project-grp-how = Como trabalha
project-grp-code = Código
project-grp-this = Este projeto
project-grp-start = Sozinho
team-about-orchestrator = Recebe seus pedidos e divide o trabalho.
team-about-worker = Fazem cada issue.
team-about-reviewer = Conferem o que foi feito antes de entrar.
team-about-product = Olha se é útil para quem usa.
team-about-engineering = Olha se está bem feito.
team-about-risk = Olha o que pode dar errado.
set-less = Diminuir: { $name }
set-more = Aumentar: { $name }
gh-set-what = As issues daqui e as do GitHub andam juntas, nos dois sentidos.
gh-set-private = Specs e notas ficam aqui, a não ser que você marque o spec de uma issue como público.
set-grp-browser = Views
set-browser-engine = Motor Chromium para as Views
set-browser-engine-hint = As páginas que você e os agentes abrem em Views rodam no Chromium, num programa à parte. Desligado, ou sem o motor baixado, as Views não abrem e os agentes usam o navegador do sistema.
set-browser-engine-files = Motor Chromium
set-browser-engine-absent = Baixa { $download } MB e ocupa cerca de { $disk } MB no disco.
set-browser-engine-download = Baixar
set-browser-engine-getting = Baixando: { $done } de { $total } MB. Depois vem a extração.
set-browser-engine-there = Instalado, CEF { $version }.
set-browser-engine-remove = Remover
set-browser-engine-failed = Não foi instalado: { $why }.
set-browser-engine-again = Tentar de novo
set-browser-engine-none = Ainda não há motor para este sistema.
set-browser-engine-bare = Esta cópia do Moe foi feita sem os programas do motor.
web-gone = O motor de navegação parou. A página se perdeu.
web-restart = Iniciar de novo
web-refused = Aqui o Moe abre só endereços da internet (http e https).
web-denied = A página pediu câmera, microfone, localização ou notificações. O Moe ainda não libera.
web-page = Página da internet
web-files = Escolha o arquivo para a página
web-files-failed = O arquivo não foi escolhido
web-download-done = Salvo em Downloads
web-download-failed = O download não terminou

# The Hub (ADR 0198)
hub-name = Hub
hub-old-chats = Conversas antigas
hub-old-none = Não há conversas antigas.
hub-new = Novas
hub-waits = Esperando você
hub-answered = Respondido: { $answer }
hub-settled = Resolvido
hub-open-talk = Abrir conversa
hub-accept = Li as consequências, pode seguir
hub-empty = Os recados dos seus projetos chegam aqui. Chame um com @ para pedir algo.
act-hub-open = Abrir o Hub
act-hub-open-help = A conversa geral com todos os projetos.
act-hub-old-chats = Conversas antigas
act-hub-old-chats-help = As conversas soltas de antes do Hub.
hub-more = { $n ->
    [one] mais 1 mensagem
   *[other] mais { $n } mensagens
}
hub-placeholder = Conversar no Hub
hub-many-wait = { $rest ->
    [0] { $n } issues esperam você: { $codes }.
   *[other] { $n } issues esperam você: { $codes } e mais { $rest }. Todas estão no Início.
}
act-views = Views
act-views-help = Mostra as páginas que o Moe tem abertas, para ver e tocar.
view-computer = Computador
view-phone = Celular
view-size = Tamanho da tela
view-ratio = Proporção
view-resolution = Resolução
view-size-free = Livre
view-size-free-about = Acompanha a janela
view-design = Design
view-of-kind = { $name } ({ $kind })
view-served = { $name } abriu uma página
view-served-needs = Para ver aqui, o Moe precisa baixar o navegador.
view-needs = Esta página abre no navegador do Moe, que ainda não está neste computador.
view-engine-off = O navegador do Moe está desligado neste computador.
view-engine-on = Ligar
view-new = Nova aba
view-new-hint = Digite o endereço de um site que roda no computador do Moe, como localhost:3000.
view-new-any = Digite um endereço ou uma busca. Sites da internet abrem com os seus logins e ficam só neste computador.
view-no-engine = Não abriu: o computador onde o Moe roda não tem o navegador. Baixe nele, em Configurações, Geral.
results-title = Resultados
results-all = Todos os resultados
results-about = O que os testes e os agentes guardaram
view-title = Views
view-none = Nenhuma aba aberta. Abra uma no +, ou espere: quando um agente abrir uma página, ela aparece aqui ao vivo.
view-waiting = Esperando a imagem da página…
view-trouble = Não abriu: { $why }
view-refused = Uma View só abre endereços do computador onde o Moe roda, como localhost:3000.
view-untitled = Sem título
view-agent = o agente está usando
view-person = você está usando
view-all = Todas as abas
view-ran = O Moe rodou este teste
view-all-of = Todos os resultados ({ $n })
view-reading = Buscando os passos…
view-lost = Esta View não está mais guardada.
view-part-none = Nenhuma aba aberta
view-open-talk = Abrir a conversa
view-remove = Apagar
view-remove-title = Apagar este resultado?
view-remove-body = “{ $title }” sai da lista, com as fotos dele. Não dá para desfazer.
view-type = Digite na página
view-erase = Apagar

# A conta da pessoa, dentro do app (MOE-1387).
set-own = Conta
set-own-about = Seu nome, como você entra e onde a sua conta está aberta.
own-again = Tentar de novo
own-who = Perfil
own-name = Seu nome
own-photo = Trocar a foto
own-photo-none = Tirar a foto
own-ways = Como você entra
own-ways-about = Qualquer um destes abre a sua conta.
own-ways-one = Este é o único jeito de entrar. Adicione outro para não ficar de fora se perder este.
own-ways-none = Você entrou com um código. Adicione um jeito de entrar para voltar sem ele.
own-finger = Face ID ou Touch ID
own-add = Adicionar { $what }
own-made = adicionado { $when }
own-remove = Tirar
own-computers = Computadores
own-computers-about = Todos os seus aparelhos abrem os computadores que estão ligados.
own-computers-none = Nenhum ainda. No Moe do computador, abra o menu do seu nome e toque em Entrar na conta.
own-on = Ligado
own-off = Desligado. Visto { $when }.
own-devices = Aparelhos
own-devices-about = Onde a sua conta está aberta. Tire o que você não usa mais.
own-here = Este aparelho
own-used = Usado { $when }
own-out = Sair
own-people = Contas deste servidor
own-people-about = Um usuário criado aqui fica pronto: quem digitar o código entra nele.
own-person-name = Nome do novo usuário
own-person-new = Criar usuário
own-person-owner = Dono
own-person-never = Nunca entrou
own-person-erase = Apagar conta
own-person-title = Apagar esta conta?
own-person-lost = { $name } perde a conta, os computadores dela e os códigos. Não dá para desfazer.
own-invites = Convites
own-invites-about = Um convite vale para uma conta nova.
own-invite-new = Criar convite
own-invite-waits = Convite não usado
own-code-new = Gerar código
own-code-end = Cancelar código
own-code-link = Copiar link
own-code-days = Código vale por mais { $n } dias
own-code-hours = Código vale por mais { $n } h
own-code-person = Guarde agora: ele não aparece de novo. Pode ser usado mais de uma vez em 7 dias.
own-code-invite = Guarde agora: ele não aparece de novo. Vale uma vez, por 7 dias.
own-computer-title = Tirar este computador da conta?
own-computer-lost = { $name } some dos seus aparelhos e a ligação com ele cai na hora. Para voltar, alguém precisa entrar na conta no próprio computador.
own-no-refused = A confirmação foi cancelada.
own-no-taken = Isso já entra em outra conta do Moe.
own-no-passkey = Não deu para confirmar. Tente de novo ou adicione outro jeito.
own-no-last = É o único jeito de entrar. Adicione outro antes de tirar este.
own-no-big = A foto é grande demais.
own-no-photo = Esse arquivo não é uma foto JPEG, PNG ou WebP.
own-no-name = Digite um nome.
own-no-gone = Isso não existe mais.
own-no-net = Sem conexão com o servidor da conta. Confira a internet e tente de novo.
own-no-broken = O servidor da conta falhou. Tente de novo.
write-own-done = Conta alterada
write-own-failed = A conta não mudou
write-own-doing = Mudar a sua conta.

# O menu do texto escolhido e dos campos (MOE-1389).
edit-cut = Recortar
edit-paste = Colar
edit-select-all = Selecionar tudo
edit-undo = Desfazer
edit-redo = Refazer
edit-open-link = Abrir link
edit-copy-link = Copiar link

# The menu bar of the Mac (MOE-1562). The name of the app comes after about, hide and quit.
bar-file = Arquivo
bar-edit = Editar
bar-view = Visualizar
bar-project = Projeto
bar-window = Janela
bar-help = Ajuda
bar-filter = Mostrar na lista
bar-detail = Detalhe da conversa
bar-folder = Abrir a pasta em
bar-about = Sobre o
bar-hide = Ocultar o
bar-quit = Encerrar o
bar-services = Serviços
bar-hide-others = Ocultar outros
bar-show-all = Mostrar tudo
bar-minimize = Minimizar
bar-zoom = Ampliar
bar-close = Fechar
bar-to-front = Trazer tudo para a frente
bar-dictation = Iniciar ditado…
bar-emoji = Emojis e símbolos

# Como os outros ficam numa View compartilhada (MOE-1390).
share-mode = Como eles ficam nela
share-together = Juntos
share-together-about = Todos veem a mesma tela e todos mexem.
share-turns = Apresentação
share-turns-about = Todos veem a mesma tela, e só quem está com a vez mexe. Os outros pedem a vez e entram na fila.
share-each = Cada um
share-each-about = O app abre no navegador de cada pessoa, com a navegação e o login dela. Quem tem o link alcança tudo desse servidor de desenvolvimento.
share-more = Mais opções
share-direct = Conexão direta
share-direct-about = Mais rápida: quem entra se liga direto a este computador, sem passar pelo servidor. Quem tem o link pode ver o IP deste computador.
share-you = você
share-turn = Com a vez: { $name }.
share-line = Na fila: { $names }.
share-next = Passar para { $name }
share-back = Pegar a vez

# A página de um resultado (MOE-1402).
result-steps = Passos
result-step = Passo { $n } de { $all }
result-before = Passo anterior
result-after = Próximo passo
result-failed-at = Falhou no passo { $n } de { $all }
result-failed-more = { $more ->
    [one] Falhou no passo { $n } e em mais 1
   *[other] Falhou no passo { $n } e em mais { $more }
}
result-no-checks = Nada foi conferido
result-checks = { $n ->
    [one] 1 conferência
   *[other] { $n } conferências
}
result-no-picture = Sem imagem deste passo
result-why = Por que falhou
result-why-old = O motivo não foi guardado neste resultado. Os próximos testes já guardam.
result-why-none = Quem salvou não disse o motivo.
result-copy = Copiar o motivo

# A tab holds a conversation or any other place of a project (ADR 0234).
bar-columns = Abas
column-placeholder = Mensagem para { $name }
column-close = Fechar esta aba
view-rests = Ao vivo só na aba em que você está. Selecione esta para ver aqui
columns-resize = Mudar a largura das abas
columns-hidden = { $n ->
    [one] 1 aba espera uma janela mais larga
   *[other] { $n } abas esperam uma janela mais larga
}
write-column-failed = A aba não foi aberta
act-columns-phone = Não há abas em uma janela tão estreita.
act-columns-this = É a conversa em que você está.
act-columns-full = O máximo são oito abas. Feche uma antes.
act-columns-none = Só há esta aba.
act-columns-left = Não há aba à esquerda.
act-columns-right = Não há aba à direita.
act-columns-shown = Todas as abas estão à vista.
act-session-beside = Abrir em uma nova aba
act-session-beside-help = Abre a conversa em uma aba só dela, e mantém a que você está.
act-project-beside = Abrir em uma nova aba
act-project-beside-help = Abre o orquestrador do projeto em uma aba só dele, e mantém a que você está.
act-card-beside = Abrir a conversa em uma nova aba
act-card-beside-help = Abre a conversa de quem trabalha nesta issue em uma aba só dela.
act-panel-terminal-beside = Terminal em nova aba
act-panel-terminal-beside-help = Abre o terminal desta conversa em uma aba só dele.
act-panel-changes-beside = Alterações em nova aba
act-panel-changes-beside-help = Abre as alterações desta conversa em uma aba só delas.
act-panel-tasks-beside = Tarefas em nova aba
act-panel-tasks-beside-help = Abre as tarefas desta conversa em uma aba só delas.
act-column-left = Ir para a aba da esquerda
act-column-left-help = A aba da esquerda passa a ser a ativa, com o teclado.
act-column-right = Ir para a aba da direita
act-column-right-help = A aba da direita passa a ser a ativa, com o teclado.
act-column-move-left = Mover a aba para a esquerda
act-column-move-left-help = Troca de lugar com a aba da esquerda.
act-column-move-right = Mover a aba para a direita
act-column-move-right-help = Troca de lugar com a aba da direita.
act-column-even = Abas iguais
act-column-even-help = Dá a mesma largura a todas as abas.
act-column-hidden = Mostrar uma aba que espera
act-column-hidden-help = Vai para uma aba que não coube nesta janela.
act-column-only = Só esta aba
act-column-only-help = Fecha as outras abas. As conversas delas continuam.
act-column-close = Fechar a aba
act-column-close-help = Fecha esta aba. Nada do que há nela termina, e está na lista.

## Quem faz o trabalho (MOE-1587)

pick-engine = Motor
pick-profile = Perfil
pick-auto = Automático
pick-own = padrão
pick-by-effort = Pelo esforço de cada issue
pick-effort-who = O Orquestrador escolhe, e você pode trocar na issue.
pick-today = Hoje: { $what }
pick-reserve = com o { $engine } de reserva
pick-spent = porque o { $engine } está em { $n }% do plano
pick-missing = O { $engine } não está instalado neste computador.
pick-dropped = Antes os Executores usavam { $model }. Agora o perfil vem do esforço de cada issue.
pick-dropped-ok = Entendi
ui-team-hint = Escolha o motor e o perfil. O modelo de cada perfil é escolhido uma vez só, em Configurações, e vale em todo lugar.
set-auto = Quando o motor é Automático
set-auto-hint = Quem faz primeiro, e quem assume quando o plano do primeiro está acabando. Sem escolha, o primeiro é o motor de quem pede.
grade-spare-between = e, acima de { $n }% do plano,
card-effort = Esforço
impact-breaking = Pode quebrar algo que funciona
impact-ux = Muda o que você usa
impact-coordination = Cruza com outra tarefa
impact-review = Difícil de conferir
impact-rollback = Difícil de desfazer
impact-back-no = Não dá para desfazer
impact-none = Não deve atrapalhar nada.
impact-can-go-back = Dá para voltar atrás.
impact-hard-to-go-back = Voltar atrás dá trabalho.
impact-cannot-go-back = Não dá para voltar atrás.
impact-report-show = Ver o relatório
impact-report-hide = Esconder o relatório
art-plan-steps = Os passos, nesta ordem: { $steps }. O que não está aqui eu tirei do plano.
act-card-step-up = Subir no plano
act-card-step-up-help = Este passo vem antes do que está em cima dele.
act-card-step-down = Descer no plano
act-card-step-down-help = Este passo vem depois do que está embaixo dele.
act-card-step-out = Tirar do plano
act-card-step-out-help = O passo sai do plano e fica num rascunho só dele, para depois.
act-card-no-step = A issue não é um passo de um plano que espera por você.
act-card-step-first = Já é o primeiro passo.
act-card-step-last = Já é o último passo.
write-card-steps-done = Passos do plano mudados
write-card-steps-failed = Os passos do plano não mudaram
write-card-steps-doing = Mudar os passos do plano.
card-steps-ordered = Você pôs os passos nesta ordem: { $steps }
card-step-taken = Você tirou de { $of }, para depois.
place-tab = Abrir em uma nova aba
place-here = Abrir aqui
act-card-tab = Abrir em uma nova aba
act-card-tab-help = A página da issue fica em uma aba só dela, e a que você está continua.
tab-new = Nova aba
tab-new-ask = Conversa, página, arquivo ou projeto
tab-pages = Em { $name }
tab-recent = Abertas há pouco
act-tab-new = Nova aba
act-tab-new-help = Abre uma aba que pergunta o quê: uma página do projeto, uma conversa ou outro projeto.
act-tab-back = Reabrir a aba fechada
act-tab-back-help = Traz de volta a última aba que você fechou, no lugar dela.
act-tab-none-closed = Nenhuma aba foi fechada desde que o Moe abriu.
tab-many = { $n } abas abertas
ask-tabs-full = Fechar "{ $name }" para abrir esta?
ask-tabs-full-lost = Já há oito abas, o máximo. Essa é a mais antiga em que ninguém espera por você. O que está nela continua, e ⌘⇧T traz de volta.
ask-tabs-full-yes = Fechar e abrir

# What goes on in a project: the line that is always in sight, and its page (MOE-1584).
shelf-overview = Visão geral
shelf-overview-about = O que acontece no projeto agora.
overview-waits = { $n ->
    [one] 1 espera por você
   *[other] { $n } esperam por você
}
# The same in the bar of a conversation with less room.
overview-waits-short = { $n ->
    [one] 1 espera
   *[other] { $n } esperam
}
overview-sleep = { $n ->
    [one] 1 espera o limite do plano
   *[other] { $n } esperam o limite do plano
}
overview-quiet = Ninguém trabalhando
overview-as-of = como estava { $ago }
# The same where there is less room.
overview-seen = visto { $ago }
overview-lt-min = há menos de 1 min
overview-open = { $what }. Abrir a Visão geral
overview-needs = Precisa de você
overview-agents = Agora
overview-agents-was = Quem trabalhava
overview-plans = Plano em andamento
overview-today = Entregue hoje
overview-last = Última entrega
overview-plan-name = Plano: { $title }
overview-steps = { $n ->
    [one] 1 passo
   *[other] { $n } passos
}
overview-review = Revisar
overview-later = Agora não
overview-silent = sem novidade { $ago }
overview-asleep = Espera o limite do plano. Volta às { $hour }.
overview-of = { $done } de { $of }
overview-left = Falta: { $what }
overview-more = Mostrar mais { $n }
act-overview = Visão geral
act-overview-help = Mostra quem trabalha neste projeto, o que espera por você e o que foi entregue hoje.
act-no-overview = Abra uma conversa de um projeto, ou ligue a Visão geral nos ajustes.
set-overview = Visão geral do projeto
set-overview-hint = A linha que diz quem trabalha e o que espera por você, e a página que ela abre.

## The page of an issue in parts (MOE-1592)

act-card-approve = Aprovar como está
act-card-approve-help = Aceita como está, passando por cima do revisor.
act-card-ask-change = Pedir mudança
act-card-ask-change-help = Devolve para quem fez, com o que você escrever e os comentários nas linhas.
act-card-refuse = Recusar
act-card-refuse-help = O caminho está errado: a issue volta para rascunho.
act-card-no-review = Não há revisão desta issue para responder agora.
act-card-no-approve = A revisão desta issue não falta.
act-issue-parts = Issue em abas: conversa, código e revisão
act-issue-parts-help = Mostra a issue com revisão como um pull request.
ask-card-approve = Aprovar a { $code } como está?
ask-card-approve-lost = Você passa por cima do revisor: os comentários abertos se fecham.
ask-card-refuse = Recusar a { $code }?
ask-card-refuse-why = Por que este caminho está errado?
ask-card-refuse-lost = A issue volta para rascunho e quem fez para.
issue-part-talk = Conversa
issue-part-code = Código
issue-part-review = Revisão
issue-turn-you = Sua vez
issue-turn-of = Vez de { $who }
issue-turn-nobody = Ninguém precisa agir
issue-turn-moe = Vez do Moe
issue-turn-reviewers = Vez de quem revisa
issue-head-done = Feita. Não falta nada.
issue-head-landed = Entrou em { $base }. Não falta nada.
issue-head-merging = Juntando e testando.
issue-head-refused = Recusada. Voltou para rascunho.
issue-head-draft = É um rascunho e espera o seu sim.
issue-head-no-agreement = Não houve acordo. Você decide.
issue-head-needs-you = Esperando você.
issue-head-ready = Tudo certo. Só falta você integrar.
issue-head-ready-lacks = Pronta, mas faltam coisas para integrar: { $n }.
issue-head-merge-failed = A integração falhou.
issue-head-building = { $who } está fazendo.
issue-head-fixing = { $who } está arrumando { $open } de { $all } comentários.
issue-head-checking = Verificando.
issue-head-tests = Rodando os testes.
issue-and = { $a } e { $b }
issue-said-approved = { $n ->
    [one] { $who } aprovou
   *[other] { $who } aprovaram
}
issue-said-changes = { $n ->
    [one] { $who } pediu mudança
   *[other] { $who } pediram mudança
}
issue-said-refused = { $n ->
    [one] { $who } recusou
   *[other] { $who } recusaram
}
issue-said-failed = { $n ->
    [one] { $who } não conseguiu revisar
   *[other] { $who } não conseguiram revisar
}
issue-said-reading = { $n ->
    [one] { $who } ainda revisa
   *[other] { $who } ainda revisam
}
issue-open-talk = Abrir a conversa de { $who } ao lado
issue-reviewer = Revisor
issue-adversary = Adversário
issue-verdict-approved = Aprovou
issue-verdict-changes = Pediu mudança
issue-verdict-refused = Recusou
issue-verdict-failed = Falhou
issue-verdict-reading = Revisando
issue-verdict-silent = Não respondeu
issue-test-passed = Passou
issue-test-failed = Falhou
issue-test-running = Rodando
issue-test-queued = Na fila
issue-test-cancelled = Cancelado
issue-test-old = Antigo
issue-secs = { $n } s
issue-minutes = { $m } min { $s } s
issue-log-show = Ver o registro
issue-log-hide = Fechar o registro
issue-log-waiting = Lendo o registro…
issue-log-gone = O registro deste teste não está mais aqui.
issue-log-cut = Só o fim do registro.
issue-retry = Rodar de novo
issue-no-tests = Este projeto não tem testes.
issue-round-approved = Aprovada
issue-round-changes = { $who } pediu mudança
issue-round-refused = { $who } recusou
issue-round-tests = Um teste falhou
issue-round-person = Sem acordo: você decide
issue-round-failed = A revisão falhou
issue-round-moved = O trabalho mudou
issue-round-skipped = Sem revisão
issue-round-stopped = Parada
issue-round-open = Em andamento
issue-round = Rodada { $n }
issue-round-now = Rodada { $n }, a de agora
issue-commit = commit { $c }
issue-tests-passed = Testes que passaram: { $n }
issue-tests-failed = Testes que falharam: { $n }
issue-check-ready = Pronto
issue-check-missing = Falta
issue-check-tests = Testes
issue-check-review = Revisões
issue-check-comments = Comentários
issue-check-conflict-name = Conflito com a base
issue-check-read = Leitura do orquestrador
issue-check-impact = Impacto
issue-check-bundle = Pacote
issue-check-lane = Fim da verificação
issue-check-blocked = Bloqueio
issue-check-busy = Integração em curso
issue-check-branch = Branch
issue-check-tests-wait = Ainda não passaram.
issue-check-tests-later = A integração roda os testes.
issue-check-review-no = Não aprovou: { $who }.
issue-check-review-wait = Falta responder: { $who }.
issue-check-review-none = Ninguém aprovou este commit.
issue-check-review-yes = Aprovou: { $who }.
issue-check-review-ok = Nada falta.
issue-check-comments-open = Abertos: { $n }.
issue-check-comments-closed = Fechados: { $n }.
issue-check-comments-none = Nenhum.
issue-check-conflicts = Há conflito com { $base }.
issue-check-no-conflict = Não há.
issue-check-read-wait = Falta o orquestrador ler a mudança.
issue-check-read-ok = Nada falta.
issue-check-impact-wait = O relatório deste commit está sendo feito.
issue-check-impact-ok = Relatório deste commit feito.
issue-check-bundle-no = Faz parte de um pacote: integre o pacote.
issue-check-lane-no = A issue ainda não está pronta.
issue-check-blocked-no = Espera outra issue.
issue-check-busy-no = Outra integração está rodando.
issue-check-branch-no = Não há branch para juntar.
issue-lacks = Para integrar, falta: { $what }.
issue-lacks-title = { $n ->
    [one] Para integrar falta { $n } coisa
   *[other] Para integrar faltam { $n } coisas
}
issue-ready-title = Pronta para integrar
issue-merge-failed = A integração falhou: { $why }
issue-integrate-does = Junta a mudança na base e roda os testes nela.
issue-merging = Integrando
issue-offline = Sem conexão.
issue-opinion = Sua opinião
issue-opinion-over = Aprovar aceita como está e fecha os comentários. Recusar devolve para rascunho.
issue-change-label = O que mudar
issue-change-hint = Escreva o que mudar. Os comentários nas linhas vão junto.
issue-change-send = Enviar
issue-version = Versão
issue-commit-name = Commit
issue-landed-at = Integrada { $when }
issue-undo = Desfazer
issue-undo-hint = Escreve o pedido para o orquestrador, e você manda.
issue-undo-ask = Desfaça a { $code }, que entrou no commit { $commit }.
issue-how = Como chegou aqui
issue-code-waiting = Lendo o código…
issue-code-none = Esta issue ainda não tem código.
issue-comment-line = Comentar na linha { $n }
issue-comment-hint = O que há nesta linha?
issue-comment-send = Comentar
issue-commented-line = { $who } comentou na linha { $n }
issue-line-moved = Esta linha mudou
issue-mark-open = Aberto
issue-mark-fixed = Arrumado
issue-mark-disagreed = Discordo
issue-mark-closed = Fechado

## Uma conversa que muda de computador (MOE-1610)
act-session-move-to = Mover para…
act-session-move-to-help = A conversa continua em outro computador que tem o mesmo projeto.
act-move-off = O outro computador com este projeto está desligado. Ligue-o e abra o Moe nele.
act-move-barred = No outro computador, ligue “Mover conversas” nas configurações avançadas. Se ele não tem janela, rode nele: moe-daemon moves on
move-elsewhere = outro computador
move-mark-goes = mudando
move-mark-stuck = parada
move-mark-came = chegou
move-mark-went = continua em { $name }
inbox-move = Terminar a mudança

move-to-title = Mover conversa para…
move-to-off-there = Mover conversas está desligado nele
move-to-looks = Vendo o que vai junto…
move-to-goes = Vai junto
move-to-goes-said = O que foi dito
move-to-goes-code = O código como está agora
move-to-goes-code-about = Até o que ainda não foi guardado.
move-to-goes-memory = A memória do agente
move-to-goes-memory-about = Com as instruções que ele recebeu.
move-to-goes-memory-asks = A conta de lá pode ser outra: você escolhe a seguir.
move-to-goes-words = Só um resumo para o agente
move-to-goes-words-about = A memória dele não passa. Você vê o motivo a seguir.
move-to-stays = { $n ->
    [one] 1 item fica aqui
   *[other] { $n } itens ficam aqui
}
move-to-stays-about = Eles não fazem parte do código guardado, ou são grandes demais. Copie por sua conta o que precisar lá.
move-to-size = Cerca de { $size }
move-to-go = Mover
move-to-begins = Começando…
move-to-next = Continuar
move-to-no-project = Em { $name } não há um projeto com este código. Abra o projeto nele e tente de novo.
move-lost-line = A ligação com um dos computadores caiu. Nada mudou. Tente de novo.

move-waits = Ainda não dá para mover
move-waits-about = Termine o que está em andamento. Esta tela atualiza sozinha.
move-waits-left = { $n ->
    [one] Falta 1 coisa para liberar.
   *[other] Faltam { $n } coisas para liberar.
}
move-waits-turn = O agente está respondendo
move-waits-turn-about = Espere a resposta terminar, ou pare o agente.
move-waits-message = Uma mensagem está na fila
move-waits-message-about = Espere ela sair, ou tire-a da fila.
move-waits-question = Uma pergunta sem resposta
move-waits-question-about = Responda o agente na conversa.
move-waits-task = Uma tarefa está rodando
move-waits-task-about = Espere ou pare a tarefa.
move-waits-terminal = Um terminal está aberto
move-waits-terminal-about = Feche o terminal desta conversa.
move-waits-watch = O agente está vigiando alguma coisa
move-waits-watch-about = Espere acabar, ou cancele em Atividade.
move-waits-helper = Um ajudante está trabalhando
move-waits-helper-about = Espere ele terminar, ou pare o ajudante.
move-waits-loading = A conversa está abrindo
move-waits-loading-about = Leva só um instante.
move-waits-unknown = Algo da conversa está em andamento
move-waits-unknown-about = Espere terminar. Se demorar, atualize o Moe neste computador.

move-account = Em { $name } a conta é outra
move-account-about = Quem administra a conta de lá poderá ler o que for levado.
move-account-unsure = Em { $name } a conta pode ser outra
move-account-unsure-about = Não deu para comparar as duas contas. Se for outra, quem a administra poderá ler o que for levado.
move-account-here = a conta que você usa agora
move-account-other = outra conta
move-account-unknown = não deu para saber
move-account-at-here = Aqui: { $who }
move-account-at = Em { $name }: { $who }
move-to-words = Levar só um resumo
move-to-words-about = O agente de lá recebe um resumo. O que foi dito continua legível no Moe de { $name }.
move-to-whole = Levar a conversa inteira
move-to-whole-about = A conta de lá recebe tudo o que foi dito e as instruções que o agente recebeu.
move-to-not = Não mover

move-no-engine = { $name } não tem o { $agent }
move-no-engine-about = Vai um resumo. Em { $name }, você escolhe qual agente continua.
move-no-file = Não achei a memória do { $agent }
move-no-file-about = Em { $name }, o { $agent } recomeça a partir de um resumo.
move-lost = O que se perde
move-lost-details = Os detalhes da conversa
move-lost-details-about = O agente de lá sabe só o que o resumo disser.
move-lost-memory = A memória do { $agent }
move-lost-memory-about = O que ele leu e aprendeu não passa.
move-lost-note = O que foi dito continua na tela. O código vai como está agora.
move-to-with-words = Mover com resumo

move-goes = Mudando para { $name }
move-goes-other = Outra janela do Moe está levando a conversa.
move-goes-about = A conversa está saindo deste computador.
move-packing = Preparando a conversa
move-carrying = Levando para { $name }
move-arriving = Chegando em { $name }
move-ending-about = Este computador já entregou a conversa.
move-giving-up = Trazendo de volta
move-giving-up-about = A conversa fica neste computador.
move-step-pack = Preparando
move-step-carry = Levando
move-step-arrive = Chegando
move-stop = Desistir
move-locked = Não dá para escrever enquanto a conversa muda de computador.
move-locked-short = Travada enquanto a conversa muda.
move-locked-came = Você escreve aqui quando o outro liberar.
move-locked-stuck = Não dá para escrever até a mudança terminar.
move-locked-went = Não dá para escrever aqui: a conversa continua em outro computador.
move-came = A conversa chegou
move-came-about = Esperando o outro computador liberar. Não precisa fazer nada: ela abre sozinha.
move-went = Continua em { $name }
move-went-about = Aqui fica só para ler.
move-went-off = Aqui fica só para ler. Para abrir, ligue { $name } e o Moe nele.
move-open = Abrir em { $name }
move-stuck = A mudança parou no meio
move-stuck-left = Ninguém está levando a conversa agora. Nada se perdeu.
move-stuck-alone = O outro computador não está aqui. Abra o Moe nele para terminar. Nada se perdeu.
move-stuck-away = A ligação com { $name } caiu. Nada se perdeu. Quando ela voltar, a mudança segue sozinha.
move-stuck-lost = Os dois computadores não dizem a mesma coisa sobre a mudança. Nada se perdeu. Tente terminar de novo.
move-stuck-nobody = Até terminar, ninguém responde nesta conversa, nem aqui nem lá.
move-stuck-closed = Não dá mais para trazer de volta: este computador já entregou a conversa. Falta { $name } abrir.
move-stuck-closed-here = Não dá mais para voltar: { $name } já entregou a conversa. Falta este computador abrir.
move-finish = Terminar a mudança
move-finish-words = Terminar só com um resumo
move-back = Trazer de volta
move-back-there = Deixar onde estava
move-needs-both = Precisa da ligação com { $name }.
write-move-to-done = A conversa mudou de computador
write-move-to-failed = A conversa não mudou de computador
write-move-back-done = A conversa voltou. Uma pasta mudada ficou no outro computador

why-move-off = Mover conversas está desligado em um dos computadores. Ligue nas configurações avançadas dele. Se ele não tem janela, rode nele: moe-daemon moves on
why-move-busy = Essa mudança ainda está em andamento. Espere um pouco e tente de novo.
why-move-led = Outra janela do Moe está levando essa conversa. Termine por ela, ou feche-a e tente de novo.
why-move-already = Essa conversa já está mudando, ou já mudou de computador. Continue nela onde ela está.
why-move-stays = Essa conversa não muda de computador. Só as conversas suas mudam, e não as de uma issue, de um grupo ou de um orquestrador.
why-move-waits = Algo dessa conversa começou agora. Espere terminar e tente de novo.
why-move-other-account = Lá o agente usa outra conta. Escolha se vai a conversa inteira ou só um resumo.
why-move-unknown-account = Não deu para saber se a conta de lá é a mesma. Escolha se vai a conversa inteira ou só um resumo.
why-move-folder = O código desta conversa não está pronto para ir. Termine a junção que ficou no meio, ou guarde o que mudou, e tente de novo.
why-move-other-project = O projeto de lá não tem o mesmo código. Abra nele o mesmo projeto e tente de novo.
why-move-not-for-here = A conversa foi preparada para outro computador. Traga-a de volta e mova de novo.
why-move-damaged = O que chegou lá veio com defeito. Tente terminar: ele é levado de novo.
why-move-no-room = Falta espaço no disco do outro computador. Libere espaço nele e tente de novo.
why-move-engine-file = O agente de lá já tem uma conversa com o mesmo nome. Termine só com um resumo, ou traga de volta.
why-move-proof = Os dois computadores não concordam sobre essa mudança. Tente terminar de novo.
why-move-step = Essa mudança já passou dessa etapa. Espere a tela atualizar e tente de novo.
composer-lacks = Este computador não tem o { $agent }. Escolha quem continua a conversa.
composer-lacks-choose = Escolher
move-to-gone = { $name } está sem ligação agora. Quando a ligação voltar, a pergunta é feita de novo.
