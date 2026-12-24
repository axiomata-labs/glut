Tes plugins : leurs droits, les autorisations données sur leurs cartes, la mise à jour automatique, un pas en arrière, la page de chaque plugin.

/plugins — l'onglet Plugins (⌃X P) : chaque plugin installé, activé ou non, avec une mise à jour en attente
/plugins add <owner/repo> — récupère un plugin et montre ce qu'il demande avant ton oui

Un plugin ouvert (⏎) montre qui le publie et ce qu'il fait, puis des lignes que le curseur parcourt :
- chaque droit qu'il demande — ⏎ l'accorde ou le retire
- la mise à jour automatique — ⏎ la bascule (jamais pour un plugin venant d'un dossier)
- un pas en arrière — ⏎ revient à la version précédente, une fois que tu dis y
- chaque autorisation durable — ⏎ la retire : sa prochaine commande est de nouveau demandée
- la page du plugin : ⏎ bascule un interrupteur, appuie sur un bouton, fait défiler un choix ou saisit dans un champ (⏎ garde, ⎋ abandonne)

o active ou désactive le plugin, u cherche sa mise à jour (celle qui demande plus montre pourquoi et attend y), d le supprime avec tout ce qu'il a stocké une fois que tu dis y. Un « toujours » sur la carte d'un plugin dit « ce plugin, désormais » : il vaut pour ce plugin seul, dans chaque session où tu es là (pas dans glut run ni un plan), jusqu'à ce que tu le retires ici ou que le code du plugin change — jamais pour les commandes du modèle, jamais plus large qu'une sous-commande, jamais pour une commande lourde. Ce que l'onglet installe, les sessions déjà ouvertes le voient dès leur prochain démarrage. Depuis le shell, c'est glut plugin add <owner/repo>.

Un premier : glut plugin add axiomata-labs/glut-test-summary lance les tests du projet à travers Glut et ne donne au modèle que ce qui a échoué, chaque échec avec son fichier et sa ligne. Pour écrire le tien, pars du modèle axiomata-labs/axiomata-plugin-template (son dossier glut/) ; glut plugin wit <folder> écrit l'interface que parle ce Glut.
