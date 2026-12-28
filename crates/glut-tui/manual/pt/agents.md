Mostra os subagentes que o Glut iniciou nesta sessão.

/agents — a lista de subagentes, cada um sob o que o iniciou; ⏎ abre o fluxo próprio de um
/agents stop — para todos os subagentes que estão trabalhando

Um clique no cartão de um subagente também o abre. ⌃X A abre a aba Agentes: cada agente desta janela com seus subagentes abaixo, ao vivo — ⏎ abre um, x para um subagente desta sessão.

O Glut dá a tarefa a um subagente e continua com você. O que ele encontra volta sozinho: para a resposta em andamento, ou o Glut segue com isso assim que não houver mais nada pendente. Enquanto um trabalha, uma linha discreta abaixo da entrada avisa. ⎋ para só a resposta; X na aba para todos eles.

Um subagente assim lê, pesquisa e executa testes, mas não altera nenhum arquivo seu. Um que precise alterar arquivos trabalha numa cópia própria do repositório, e a linha avisa. Depois o Glut traz as alterações para a sua pasta: o seu modo e as suas regras julgam cada arquivo, como se o Glut o alterasse ali, e, se as duas coisas não combinam, nada é trazido. Até lá, a linha e a aba dizem quantos arquivos ainda não foram trazidos.

Sem um repositório git ou sem sandbox, um que precise alterar arquivos trabalha enquanto você espera, assim como todos os que usam um modelo na sua própria máquina. Enquanto um subagente espera sua resposta, o tempo dele não corre. Antes que /clear, outra sessão ou uma volta no tempo encerre um, ou leve junto o que ainda não está na sua pasta, o Glut diz qual é e pergunta.
