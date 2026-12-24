Scegli l’editor in cui Glut apre i file e l’inserimento.

/editor — gli editor trovati sul tuo sistema
/editor <command> — un tuo comando, con `{file}` e `{line}` dove vanno

Senza `{file}` il file viene aggiunto in fondo. Un editor con una finestra propria deve aspettare finché il file è chiuso (`code --wait`). Anche /todo open e /memory open lo usano. Conservato in `~/.glut/prefs.json`.

Il tuo messaggio nell’editor: ⌃X E nel terminale, ⇧⌘E nella finestra di Glut (Alt+E su Linux). Lì un editor senza finestra si apre in uno dei tuoi terminali, da scegliere in Impostazioni → Scrittura. Ciò che salvi conta, comunque finisca l’editor. Se Glut finisce prima, il messaggio resta una settimana in `~/.glut/tmp`.

/editor nvim +{line} {file}
