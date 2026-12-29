Coloque uma equipe nas suas tarefas: esta sessão lidera, outros desenvolvem, revisam e duvidam.

/team — a escolha: guiada ou livre, de um a três desenvolvedores, quando o crítico olha e o modelo de cada um; fica guardada
/team <task> — a mesma escolha, e a equipe começa com esta tarefa; se ela já está aí, começa logo
/team again — a equipe espera a sua palavra e tenta mais uma vez
/team take — traz o trabalho como está, assim que algo estiver construído
/team drop — deixa de lado: nada chega à sua pasta
/team stop — encerrar a equipe (pergunta antes, se algo se perderia)

Guiada, é o próprio Glut que leva cada tarefa pelas estações. A sessão planeja, com uma lista em palavras simples de como se vê que está pronto, e você aprova o plano ou o devolve. Numa tarefa grande o crítico diz antes o que está errado no plano, e o revisor escreve os testes antes do desenvolvimento; depois nenhum desenvolvedor pode mudá-los. Então se desenvolve, o Glut roda ele mesmo as verificações do plano, e o revisor lê o trabalho. No máximo duas rodadas o corrigem, depois você decide. Só no fim tudo chega à sua pasta, sem commit; até lá fica em cópias do seu repositório.

Livre, a equipe tem os mesmos agentes prontos, mas o Glut não guia: a sessão distribui o trabalho, e você escreve a cada um diretamente.

Acima da entrada ficam as estações e cada membro com o seu modelo, o que faz e quanto custou; um clique o abre. Quem espera não gasta tokens. /budget vale para todos juntos. A sandbox e as permissões valem como em qualquer sessão, e nenhum membro pode mais do que o seu líder.

Uma equipe guiada precisa de um repositório Git com um commit e da sandbox; se faltar um deles, inicie-a livre. Cada tarefa nova começa em cópias novas. As verificações do plano também rodam em uma cópia nova, sem nada do que o Git ignora: o que elas precisam, como pacotes instalados, uma verificação busca antes (npm ci).

/team os uploads devem continuar depois de uma conexão perdida
