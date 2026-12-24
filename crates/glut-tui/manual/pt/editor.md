Escolhe o editor em que o Glut abre arquivos e a entrada.

/editor — os editores encontrados no seu sistema
/editor <command> — o seu próprio comando, com `{file}` e `{line}` onde eles entram

Sem `{file}`, o arquivo é acrescentado ao fim. Um editor com janela própria precisa esperar até o arquivo ser fechado (`code --wait`). /todo open e /memory open também o usam. Guardado em `~/.glut/prefs.json`.

Sua mensagem no editor: ⌃X E no terminal, ⇧⌘E na janela do Glut (Alt+E no Linux). Lá, um editor sem janela abre em um dos seus terminais, escolhido em Configurações → Escrita. O que você salva vale, termine o editor como terminar. Se o Glut terminar antes, a mensagem fica uma semana em `~/.glut/tmp`.

/editor nvim +{line} {file}
