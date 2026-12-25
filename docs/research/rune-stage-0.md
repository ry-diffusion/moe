# Rune, etapa 0: a prova curta

Card #1099, ADR 0135. Rune no commit `7d60e8884d949d1505c244747f0b298602a3991d`.

**Resultado:** o caminho se sustenta em tudo o que dá para testar sem janela, em Linux. O que depende de olho, de placa de vídeo ou de um Mac
**não foi conferido** e fica para o fim da reescrita (lista no fim).

## O que foi feito

- `crates/moe-rune`: a interface, como biblioteca, e o programa `moe-rune-fixture`, só com dados inventados.
- `crates/moe-rune-app`: o programa `moe-rune`, que liga a interface a um Moe de verdade. É o único lugar que vê `moe-host`; são dois crates
  porque num pacote só o Cargo não impediria a biblioteca de usar o Host.
- A janela aparece com a estrutura e o esqueleto da lista. Um clique abre a conversa, já no fim. Só saem dois comandos: `ListSessions` e
  `GetTranscriptPage`.
- `Load<T>` com `Attempt`, e uma máquina de estados só (`model.rs`). A resposta atrasada de uma tentativa velha é descartada.
- Um botão e um menu com as molas do plano, um filtro e uma superfície flutuante ("Ir para o fim da conversa").
- A superfície flutuante era **sólida** nesta etapa; desde a ADR 0176 ela desfoca o que passa por baixo. `MOE_RUNE_GLASS=solid` ou `lens` troca a
  superfície no programa de dados inventados, para medir.
- `tests/boundary.rs` recusa `moe-host`, `moe-db`, `std::fs`, `std::process` e `block_on` na interface, e o Rune fora do commit fixado.

O app atual não mudou de código. Ele ganha os textos `rune-*`, que não usa, e `cargo tree -p moe` não mostra Rune. O `Cargo.lock` só ganhou
pacotes; nenhuma versão existente mudou.

## O que foi conferido, no Linux de build (6 núcleos, sem placa de vídeo)

- Os testes dos dois crates passam. Eles cobrem a lista, a conversa, cada estado de espera e de falha, o filtro, as molas e a janela parada, que
  não pede quadro nem deixa despertador.
- O botão e o menu passam do ponto e voltam, medidos quadro a quadro. Com Reduzir Movimento, o menu só esmaece, o botão não muda de tamanho e o
  canto troca de uma vez.
- **Conversa de um Host de verdade:** um teste sobe um Host em memória, com pasta pessoal descartável, abre o listener real, pareia um aparelho de
  leitura e lê a sessão e a conversa pela rede local. É o caminho verificado. O listener aberto pelo app da mesa não foi.
- Cada estado é desenhado sem janela, pelo pintor de CPU. O teste confere a árvore e que a imagem não é vazia. **Ninguém olhou as imagens.**

## Medidas (não são números de Mac)

| O quê | Valor | Como |
|---|---|---|
| CPU por quadro, rolando 5.000 itens | p50 0,5 ms, p95 1,5 ms, p99 1,7 ms | release, 120 qps, 900 quadros, 3 rodadas quase iguais |
| Primeiro quadro dessa rodada | 24 a 26 ms | idem; é o único acima de 8,3 ms |
| Pico de memória | 92 MB | release, uma imagem da conversa, sem placa de vídeo |
| Tamanho do programa | 68,8 MB | release, sem `strip`, só o de dados inventados |
| Compilar do zero, debug | 4 min 10 s | `-p moe-rune`, pasta vazia: 126 crates, 58 deles do Rune |
| Compilar em release | 9 min 30 s | os mesmos 126 crates e os testes |

A CPU por quadro é a que o Rune informa sem janela. **Não inclui pintar cada quadro**: assim, ele só pinta os que grava em arquivo.

O gate do card e o CI usam `--workspace`, então passam a compilar o Rune, também no Mac. Os
4 min 10 s são o teto do que isso soma a uma compilação do zero nesse Linux: parte dos 126 crates o Moe já compila hoje. Com a pasta quente, os
testes dos dois crates levam menos de 30 s. Os gates não foram mudados.

## O que foi difícil no Rune

- **O menu do `rune-kit` abre sem animação**, de propósito. Trocamos a transição da superfície depois de pronta, contando que ela é o último item
  da camada. Uma troca de versão do Rune pode quebrar isso; o teste do menu avisa.
- **A mola de `token_motion` não vale para entrada e saída**, que usam a mola da própria transição. É fácil errar: compila e anima, mas sem o
  balanço.
- **O botão do `rune-kit` ignora a mola de pressionar do kit** e usa a do próprio Rune. Passamos a nossa em cada botão. A cor de pressionado segue a
  mesma curva, então pode passar um pouco do valor; o plano pede que cor nunca balance, e o Rune não separa as duas.
- **Instalar o desenhista da lente exige placa de vídeo** até para gerar uma imagem sem janela. Por isso ele só entra quando a lente é pedida.
- **`wake_at` não se cancela.** Uma espera que terminava deixava um despertador de até 10 s. `wake_at_key` resolve.
- O canto do botão não tem animação de pressionar pronta; fazemos com `on_pressing_change`, um redesenho em cada ponta.
- O `rune-kit` esconde o menu atrás da feature `menu`.

## O que o plano errou ou deixou de fora

- **O véu de 0,35 não garante leitura.** Pela conta, texto branco sobre um trecho branco com véu escuro precisa de cerca de 0,85 para chegar a
  4,5:1. Fica para a decisão do vidro.
- `Attempt` e o apoio a máquinas de estado já existem em `rune::machine`; não precisamos escrever.
- O Host devolve no máximo 200 itens por página. A prova mostra os 200 mais novos e avisa quantos faltam; não busca os antigos ao subir.
- As cores são as neutras do `rune-kit`, não as do Moe, e a onda do clique não entrou. Os dois são da etapa 1.
- Ferramentas, planos, imagens e formulários aparecem em uma linha ou não aparecem.

## NÃO conferido

- fluidez e tempo de quadro numa janela de verdade;
- a lente e o fosco: aparência, legibilidade e custo;
- a aparência dos acentos na tela, e acentos pelo teclado (não há campo de texto nesta prova);
- app assinado e empacotado;
- tempo até a janela aparecer, memória e tamanho no Mac;
- o listener aberto pelo app da mesa;
- leitor de tela, Windows e navegador.

## Comandos para o Mac, no fim da reescrita

Nenhum foi rodado num Mac. O que passa pelas filas do Moe está como `run_task`.

Compilar: `run_task {name: "build", args: "--release -p moe-rune -p moe-rune-app", on: "local"}`

Dados inventados (`--scene` só existe em debug ou com `--features rune/tooling`):

```sh
target/release/moe-rune-fixture
# estados: ready, conversation, no-answer, failed, conversation-no-answer, conversation-failed, reduced
target/debug/moe-rune-fixture --scene conversation
MOE_RUNE_GLASS=lens target/release/moe-rune-fixture
```

Tempo de quadro na janela: compile com
`run_task {name: "build", args: "--release -p moe-rune --features rune/frame-profile", on: "local"}`, rode o comando abaixo, abra uma conversa,
role por uns 10 s e feche. Cada linha do arquivo é um quadro, em nanossegundos por etapa.

```sh
RUNE_FRAME_LOG=target/quadros.jsonl target/release/moe-rune-fixture
```

As medidas da tabela, com `on: "local"`:

- tamanho: `run_task {name: "nextest", args: "--release -p moe-rune --run-ignored only -E 'test(measure_the_size)' --no-capture"}`
- rolagem: `run_task {name: "nextest", args: "--release -p moe-rune --features rune/tooling --run-ignored only -E 'test(measure_the_scroll)' --no-capture"}`
- compilar do zero: `run_task {name: "build", args: "-p moe-rune --target-dir target/frio --config 'build.build-dir=\"target/frio\"'"}`

Memória, com a janela aberta, e tempo de abertura:

```sh
footprint moe-rune-fixture
xcrun xctrace record --template 'App Launch' --output target/abertura.trace --launch -- target/release/moe-rune-fixture
```

Assinado, sem empacotar (o empacotamento da interface nova ainda não existe):

```sh
codesign --force --sign - --timestamp=none target/release/moe-rune-fixture
codesign --verify --strict target/release/moe-rune-fixture && target/release/moe-rune-fixture
```

Conversa real, pelo listener do próprio app. **Nunca suba um segundo `moe-daemon` sobre os mesmos dados** (ADR 0062).

1. No Moe: Ajustes, Remote, "Parear aparelho…", **Leitura**. Copie o código; ele vale 2 minutos.
2. O painel não mostra a porta do pareamento em texto. Ela aparece com `lsof -nP -a -c moe -iTCP -sTCP:LISTEN`.
3. `target/release/moe-rune 127.0.0.1:47421 127.0.0.1:<porta do pareamento> <código>`
4. No Moe, ligue "Aceitar conexões". O programa tenta de novo sozinho até conectar.
5. No fim, desligue e revogue "moe-rune (stage 0)".

O token fica só na memória do programa: não vai para disco, tela ou registro. Um código de Controle é recusado.

## Depois da etapa 0

Card #1121 (etapa 1b, ADR 0138). O que mudou no que está escrito acima:

- O programa `moe-rune` aceita mais de um Moe: repita os três valores (listener, pareamento, código) para cada um. A lista aparece na barra lateral.
- Uma conexão que cai mantém o que já estava na tela, avisa e volta sozinha; o que falhou por falta de conexão é pedido de novo. Um aparelho
  recusado só tenta de novo quando a pessoa pede.
- O Host de teste (`fixture::TestHost`) responde, falha, segura a resposta e perde a conexão. `moe-rune-app/tests/slow_server.rs` faz o mesmo por um
  socket de verdade e mede que nenhum quadro, clique ou fechamento da janela espera por ele.
- Continua valendo que nada foi conferido num Mac nem numa janela de verdade.
