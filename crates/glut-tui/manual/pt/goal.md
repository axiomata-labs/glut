Definir um objetivo e deixar o modelo trabalhar até alcançá-lo, rodada após rodada.

/goal <goal> — define um objetivo com as suas palavras; um cartão pergunta como medi-lo antes de começar qualquer coisa
/goal — como está
/goal pause — pausa: a rodada em andamento ainda vai até o fim; Esc a interrompe também
/goal resume — continua, primeiro olhando como as coisas estão
/goal stop — encerra; o que foi construído fica

O cartão indica um comando que mostra o objetivo, proposto pelo modelo: mude-o ou deixe o campo vazio. O próprio Glut o executa antes da primeira rodada e depois de cada uma, e o objetivo é alcançado assim que ele termina sem erro. Sem comando, o crítico lê o trabalho depois de cada rodada e decide. Com os dois, ele lê assim que o comando passa. O modelo que construiu nunca decide. Se o comando passa antes de algo ser construído, se os testes dele foram alterados no caminho ou se o Glut não consegue ver isso, o crítico sempre lê também. Se o comando não puder rodar aqui de jeito nenhum, o Glut pede outro.

O seu sim ao cartão deixa este único comando rodar sem perguntar. Para um comando que o Glut não consegue ler (loops, subshells) ou um pesado, ele pergunta toda vez: coloque-o em um script, ou use o Auto. Todo o resto é perguntado, recusado e mantido na sandbox como em qualquer sessão.

Você pode escrever nesse meio-tempo: a sua mensagem vai primeiro, e depois o Glut olha o trabalho. Se o modelo precisar perguntar algo, o objetivo espera a sua resposta.

O objetivo para sozinho depois das suas rodadas (20 se você não disser outra coisa), depois de três rodadas seguidas sem nada novo, no limite do cartão ou do /budget, quando o comando não pode ser executado ou um turno falha. Aí você decide. Um Glut novo o abre pausado.

O crítico roda no modelo escolhido para o crítico do seu /team, senão no desta sessão. Não há objetivo no modo de plano, em uma equipe guiada, em um loop ou em uma arena.

/goal cargo test passa e nenhum teste está ignorado
/goal o README explica cada opção do programa
