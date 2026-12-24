# Rune, etapa 1: a base

Cards #1120 (valores, molas e peças), #1121 (dados, conexões e Host de teste) e #1100 (fechamento). ADR 0135 e 0138.

**Resultado:** a galeria mostra as peças em todos os estados, claro e escuro, e a janela parada não pede quadro. Tudo foi conferido sem janela, em
Linux. O que depende de um Mac está na lista do fim e fica para antes de publicar.

## O que entrou

- `crates/moe-kit`: cores, medidas, letras e molas; botão, chave, abas, campo, menu, dica, diálogo, aviso, etiqueta, esqueleto, progresso,
  carregador, superfície flutuante, linha de lista, card, cabeçalho, estado vazio e estado de erro. A galeria é `moe-kit-gallery`.
- `crates/moe-rune`: lista de sessões e conversa sobre `Load<T>`, várias conexões com nome, e um Host de teste que responde, atrasa, falha, segura a
  resposta e perde a conexão.
- Regras com teste: a interface não alcança o Host, o disco, um processo nem uma espera; cor, medida e tempo só em `moe-kit`; Rune num commit fixo.
- Os dois crates estão fora do build padrão (`default-members` é só o app atual).

## O que o fechamento corrigiu

- Galeria: o que abre um menu, dica, diálogo ou aviso foi para o topo, e aparece na imagem da cena. Um teste recusa duas cenas iguais.
- A onda do progresso é recortada pelos cantos da trilha.
- O X do diálogo termina onde termina o botão do rodapé, na altura do título.
- O diálogo só esmaecia ao fechar. Agora volta encolhendo para o ponto de onde saiu; o Rune só anima a saída do elemento que deixa a árvore.
- O esqueleto sumia na barra lateral clara: tinha quase a cor dela. Agora é translúcido e se destaca nos dois fundos.
- Conversa vazia e nenhuma conversa aberta: o aviso fica no meio da área, não num canto. Espera e falha ficam na coluna do texto.
- O aviso de conexão perdida não encosta mais na lista, e os títulos da barra e da conversa ficam na mesma linha.

## Como se confere

`run_task {name: "nextest", args: "-p moe-kit -p moe-rune", on: "devbox"}`

- **Janela parada:** os testes contam os quadros pedidos durante 10 s na galeria, com e sem algo aberto, e 11 s em seis estados do `moe-rune`: zero.
  O esqueleto só pede quadros enquanto existe e, com Reduzir Movimento, nenhum.
- **Diálogo:** quadro a quadro, ele sai para o ponto de onde veio, mesmo que o último clique tenha sido em outro lugar.
- **Imagens:** os testes geram uma por cena da galeria e uma por estado do `moe-rune` em cada tema (`kit-*.png` e `<estado>-<segundos>-<tema>.png`,
  na pasta `tmp` do build). `kit-parts-whole.png` é a página de peças inteira, com os dois temas lado a lado, em 1600x3200. Elas não vão para
  o repositório: letras e bordas mudam entre sistemas. Os testes conferem que têm o conteúdo esperado e que diferem entre si; a aparência foi olhada por uma pessoa ou agente, não comparada ponto a ponto.

## Limites conhecidos

- Bloco de código próprio, diff e a peça única que desenha `Load<T>` não foram feitos: a etapa 3 é a primeira a precisar deles.
- Sem nenhuma conexão desde o início, a barra lateral diz isso duas vezes (o aviso e a falha da lista). Fica para a etapa 2, que refaz a barra.
- O CI de Linux do GitHub não roda os dois crates. Entram quando o card #1011 deixar o CI verde. No Mac e no Windows, `--workspace` já os inclui.

## Só dá para conferir num Mac

Soma a lista da etapa 0 (`rune-stage-0.md`, que tem os comandos) com a desta etapa. Ninguém precisa rodar nada agora.

- quadros por segundo e fluidez numa janela de verdade, com as molas, a onda do clique, o esqueleto e o progresso em onda;
- gasto de CPU com o esqueleto, o carregador e o progresso na tela, e com a janela parada;
- a lente e o fosco: aparência, legibilidade e custo (desligados até o usuário decidir);
- acentos na tela e pelo teclado pt-BR, agora também no campo de texto da galeria;
- app assinado e empacotado;
- tempo até a janela aparecer, memória e tamanho do programa;
- Reduzir Movimento e Reduzir Transparência vindos do sistema, e a troca de tema com a janela aberta;
- o listener aberto pelo app da mesa, com o `moe-rune` ligado nele;
- leitor de tela.

Fora do Mac, também sem conferir: Windows e navegador.
