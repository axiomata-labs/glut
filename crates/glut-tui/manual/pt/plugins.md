Os teus plugins: os seus direitos, as autorizações dadas nos seus cartões, a atualização automática, um passo atrás, a página de cada plugin.

/plugins — o separador Plugins (⌃X P): cada plugin instalado, ativado ou não, com uma atualização à espera
/plugins add <owner/repo> — busca um plugin e mostra o que ele pede antes do seu sim

Um plugin aberto (⏎) mostra quem o publica e o que faz, e depois linhas que o cursor percorre:
- cada direito que pede — ⏎ concede-o ou retira-o
- a atualização automática — ⏎ alterna-a (nunca para um plugin de uma pasta)
- um passo atrás — ⏎ volta à versão anterior, quando dizes y
- cada autorização duradoura — ⏎ retira-a: o seu próximo comando volta a ser perguntado
- a página do plugin: ⏎ alterna um interruptor, carrega num botão, percorre uma escolha ou escreve num campo (⏎ guarda, ⎋ descarta)

o ativa ou desativa o plugin, u procura a sua atualização (uma que pede mais mostra porquê e espera y), d remove-o com tudo o que guardou quando dizes y. Um «sempre» no cartão de um plugin diz «este plugin, a partir de agora»: vale só para esse plugin, em cada sessão em que estás (não em glut run nem num plano), até o retirares aqui ou o código do plugin mudar — nunca para os comandos do modelo, nunca mais largo que um subcomando, nunca para um comando pesado. O que o separador instala, as sessões já abertas veem a partir do próximo início. Na shell é glut plugin add <owner/repo>.

Um primeiro: glut plugin add axiomata-labs/glut-test-summary corre os testes do projeto através do Glut e dá ao modelo só o que falhou, cada falha com o seu ficheiro e a sua linha. Para escrever o teu, parte do modelo axiomata-labs/axiomata-plugin-template (a sua pasta glut/); glut plugin wit <folder> escreve a interface que este Glut fala.
