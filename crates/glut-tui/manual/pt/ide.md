O teu editor ao lado do Glut: Neovim com o plugin glut.nvim, VS Code (e Cursor, Windsurf) ou um IDE JetBrains com o plugin próprio do Glut.

Onde os obter: no VS Code e nas suas variantes, a extensão «Glut» da Axiomata Labs (Visual Studio Marketplace ou Open VSX: axiomata-labs.glut); num IDE JetBrains, Settings ▸ Plugins ▸ Marketplace, «Glut»; para o Neovim, github.com/axiomata-labs/glut.nvim.

/ide — a que editor o Glut está ligado, e quais servem
/ide on — ligar (pergunta quando servem vários)
/ide off — desligar nesta sessão

Ligado, cada mensagem tua leva o ficheiro ativo e a seleção (⧉ por baixo), enquanto nenhuma regra de leitura retiver o ficheiro; o modelo pode perguntar que ficheiros estão abertos e o que dizem os servidores de linguagem; o Glut lê um buffer como o editor o tem, também o não guardado, e uma pergunta do gate sobre uma alteração aparece também como diff no editor — conta a primeira resposta. O Glut liga-se sozinho onde serve um editor, ao arrancar e de novo quando voltas ao terminal dele: o que arrancou o Glut, senão aquele cuja pasta contém a do Glut. "⧉" no rodapé diz que está ligado.
