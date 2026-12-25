# Conferência do app novo como dono, no Mac (MOE-1107, ADR 0177)

O que os testes automáticos não veem: bandeja, notificações, Dock, janela e reinício de verdade. Rode do checkout onde fica o `dist/Moe.app`
em uso. Nada disto foi feito no Mac ainda, nem a montagem do pacote.

## 1. Guardar (antes de tudo)

1. Feche o Moe pelo ícone da barra: "Fechar só o app (os agentes continuam)".
2. Confira que nenhum Moe ficou aberto. O comando não pode mostrar nada:

   ```sh
   lsof "$HOME/Library/Application Support/Moe/moe.owner"
   ```

3. Copie o banco (o `-wal` e o `-shm` podem não existir) e o app:

   ```sh
   D="$HOME/Library/Application Support/Moe"
   B="$HOME/moe-antes-do-rune"
   mkdir "$B" && cp -p "$D"/moe.db* "$B"/ && cp -Rp dist/Moe.app "$B"/Moe.app && ls -la "$B"
   ```

   Se a pasta já existir, o comando para: use outro nome, não escreva por cima.

## 2. Montar

Por um agente: a tarefa `bundle` com `args: rune`. À mão, com o Moe fechado:

```sh
./bundle.sh rune
```

O `dist/Moe.app` passa a ser o app novo, com o atual ao lado, em `Contents/MacOS/Moe-classic`. Sem `rune`, sai o app atual, como sempre.

## 3. Abrir e olhar

```sh
open dist/Moe.app
```

- [ ] A janela abre com as conversas e na última que estava aberta.
- [ ] Um agente que já rodava segue: a próxima mensagem chega a ele, sem começar de novo.
- [ ] O ícone da barra mostra a contagem, e o menu abre uma sessão e um card.
- [ ] Um turno que termina com a janela atrás de outra dá notificação com som, e o clique leva à conversa. O número aparece no Dock.
- [ ] Fechar a janela não encerra o Moe; o ícone da barra e o Dock a trazem de volta, e há sempre uma só.
- [ ] Abrir o Moe de novo (`open -n dist/Moe.app`) traz o primeiro para a frente e não abre outro.
- [ ] Um agente pede `restart_app` com texto não enviado na caixa: nada reinicia, e ele responde que está esperando. Texto apagado e dois
      minutos sem digitar: reinicia, volta à conversa e o agente continua.
- [ ] As permissões do macOS e as senhas guardadas não são pedidas de novo.
- [ ] "Sair do Moe e de todos os agentes" pergunta antes. Deixe para o fim: ele encerra os agentes.

## 4. Voltar ao app atual

O caminho curto, com o mesmo banco. Feche o Moe pela barra e abra o que está ao lado:

```sh
open -n dist/Moe.app --args --classic
```

Para deixar o app atual como padrão de novo, feche o Moe e monte sem `rune`, ou ponha a cópia no lugar:

```sh
mv dist/Moe.app dist/Moe-rune.app && cp -Rp "$HOME/moe-antes-do-rune/Moe.app" dist/Moe.app && open dist/Moe.app
```

Só se o banco tiver problema, com o Moe fechado (confira com o `lsof` acima). Perde-se o que foi feito depois da cópia, por isso o banco de agora
é guardado, não apagado:

```sh
D="$HOME/Library/Application Support/Moe"
mkdir "$D/banco-do-rune" && mv "$D"/moe.db* "$D/banco-do-rune"/ && cp -p "$HOME/moe-antes-do-rune"/moe.db* "$D"/
```

## O que o app novo grava no banco

- Esta mudança não cria tabela nem migração. Os dois apps usam o mesmo código de banco e de configurações.
- A única configuração escrita pela janela nova é `last_view` (a última tela), no formato que o app atual lê. A posição da rolagem não vai junto.
- O `Moe-classic` do pacote é da mesma versão do app novo e lê tudo. A cópia do passo 1 é mais antiga: se uma versão no meio tiver mudado o banco,
  use-a com a cópia do banco, não com o banco novo.
