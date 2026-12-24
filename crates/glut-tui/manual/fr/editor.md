Choisir l’éditeur dans lequel Glut ouvre les fichiers et la saisie.

/editor — les éditeurs trouvés sur ton système
/editor <command> — ta propre commande, avec `{file}` et `{line}` là où ils vont

Sans `{file}`, le fichier est ajouté à la fin. Un éditeur qui a sa propre fenêtre doit attendre que le fichier soit fermé (`code --wait`). /todo open et /memory open s’en servent aussi. Gardé dans `~/.glut/prefs.json`.

Ton message dans l’éditeur : ⌃X E dans le terminal, ⇧⌘E dans la fenêtre de Glut (Alt+E sous Linux). Un éditeur sans fenêtre s’y ouvre dans un de tes terminaux, à choisir dans Réglages → Écriture. Ce que tu enregistres compte, quelle que soit la fin de l’éditeur. Si Glut se termine avant, le message reste une semaine dans `~/.glut/tmp`.

/editor nvim +{line} {file}
