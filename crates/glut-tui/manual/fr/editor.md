Choisir l’éditeur dans lequel Glut ouvre les fichiers et la saisie.

/editor — les éditeurs trouvés sur ton système
/editor <command> — ta propre commande, avec `{file}` et `{line}` là où ils vont

Sans `{file}`, le fichier est ajouté à la fin. Un éditeur qui a sa propre fenêtre doit attendre que le fichier soit fermé (`code --wait`). /todo open et /memory open s’en servent aussi. Gardé dans `~/.glut/prefs.json`.

Ton message dans l’éditeur : ⌃X E. Ce que tu enregistres compte, quelle que soit la fin de l’éditeur. Si Glut se termine avant, le message reste une semaine dans `~/.glut/tmp`.

/editor nvim +{line} {file}
