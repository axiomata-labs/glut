Como são contidos os comandos que o Glut executa, e se podem escrever nas pastas git.

/sandbox — a sandbox aqui (macOS: Seatbelt; Linux: bubblewrap e seccomp) e o interruptor do git
/sandbox git read-only — nenhum comando escreve numa pasta git: nenhum faz commit a partir da sandbox
/sandbox git writable — os comandos podem voltar a escrever nas pastas git, também fazer commit
/sandbox required on — nenhum comando corre onde não há sandbox (falta o bubblewrap, um contentor sem o direito); off deixa-os correr, contidos só pelas regras
/sandbox windows on — os comandos podem abrir janelas no macOS (um programa com janela, Electron); podem então também mover o teu rato e desenhar sobre outras janelas, também sobre as perguntas do Glut. off termina isso
/sandbox service allow <name> — os comandos chegam a mais um serviço do macOS; /sandbox service remove <name> fecha-o de novo

A sandbox deixa um comando escrever só nas tuas pastas, ler tudo menos os teus segredos e os ficheiros .env, e chegar à rede só pelo proxy do Glut. Em Linux não consegue recusar um nome que ainda não existe: o que um comando cria e o macOS recusa — um .envrc novo, um .git, um .git/commondir — vai para ~/.glut/quarantine assim que aparece, e mais uma vez depois do comando. Uma ferramenta tua que corra precisamente nesse momento ainda o poderia encontrar; com as pastas git só de leitura, não se cria nenhum nelas.

macOS: um programa pode pedir aos serviços do sistema que façam algo por ele, e isso acontece fora da sandbox. Os comandos chegam a uma lista curta que o Glut verificou, o resto está fechado. Se um comando falha e lhe foi negado um serviço, o Glut nomeia-o depois da saída; não tem de ser a causa. Abres um pelo nome, para cada sessão e projeto. Ficam fechados aqueles por onde um comando saiu da sandbox ou poderia observar-te.

O interruptor vale em cada sessão e janela a partir do próximo comando, e fica em ~/.glut/sandbox.json — nunca escrito por um comando. glut sandbox show e glut sandbox git read-only|writable fazem o mesmo fora do Glut.
