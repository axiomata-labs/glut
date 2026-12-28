Um limite para o que esta sessão pode custar.

/budget — o limite atual e o que dele foi gasto
/budget <usd> — um limite em dinheiro, como 2, $2, 2.50 ou 2,50
/budget <tokens> — um limite em tokens, como 500k ou 5M, para um plano ou um modelo sem preço
/budget off — sem limite

O orçamento conta o que a sessão custou desde o início — o número no rodapé — e o rodapé mostra-o ao lado do custo (`US$ 0,84 / US$ 2`). Alcançado, o Glut para antes da próxima chamada do modelo: a última chamada pode ultrapassar um pouco o limite. Diz que o orçamento acabou, quanto era, e que `/budget <mais>` e depois ⏎ continua. Sem um limite maior, a mensagem seguinte também não sai: fica na entrada.

Vale sempre o menor limite: o da sessão, o de um ciclo e o das tuas definições. Subagentes, `/compact` e `/btw` contam na medida em que estão no custo da sessão. Num plano ou num modelo sem preços conhecidos, o dinheiro não é contado: `/budget 2` diz isso e como indicar tokens.

O limite pertence à sessão: é guardado com ela e vale depois de `/resume`; `/clear` começa sem limite. Um limite definido enquanto um turno corre vale a partir da próxima mensagem. Uma ramificação da sessão (de `/rewind`) também começa sem limite. Um ciclo, um ajudante ou um agente em segundo plano que a sessão inicia tem um custo próprio: cada um recebe como limite próprio o que nesse momento resta do limite da sessão.

Uma equipe (/team) tem um só limite para todos, em qualquer das suas sessões que o defina: aos 80 % o líder avisa, e no limite todos param depois do seu passo.
