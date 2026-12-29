Fixer un objectif et laisser le modèle travailler jusqu’à ce qu’il soit atteint, tour après tour.

/goal <goal> — fixe un objectif avec tes propres mots ; une carte demande à quoi le mesurer avant que rien ne commence
/goal — où il en est
/goal pause — le met en pause : le tour en cours va encore à son terme ; Échap l’arrête aussi
/goal resume — reprend, d’abord en regardant où en sont les choses
/goal stop — y met fin ; ce qui est construit reste

La carte nomme une commande qui montre l’objectif, proposée par le modèle : change-la ou laisse le champ vide. Glut l’exécute lui-même avant le premier tour et après chacun, et l’objectif est atteint dès qu’elle se termine sans erreur. Sans commande, le critique lit le travail après chaque tour et décide. Avec les deux, il lit dès que la commande passe. Le modèle qui a construit ne décide jamais. Si la commande passe avant que quoi que ce soit soit construit, si ses tests ont été modifiés en route ou si Glut ne peut pas le voir, le critique lit toujours aussi. Si la commande ne peut pas du tout s’exécuter ici, Glut en demande une autre.

Ton oui à la carte laisse cette seule commande s’exécuter sans demander. Pour une commande que Glut ne sait pas lire (boucles, sous-shells) ou une commande lourde, il demande à chaque fois : mets-la dans un script, ou prends Auto. Tout le reste est demandé, refusé et gardé dans la sandbox comme dans toute session.

Tu peux écrire entre-temps : ton message passe d’abord, puis Glut regarde le travail. Si le modèle doit te demander quelque chose, l’objectif attend ta réponse.

L’objectif s’arrête de lui-même après ses tours (20 sauf avis contraire), après trois tours de suite qui n’ont rien apporté, à la limite de la carte ou de /budget, quand la commande ne peut pas s’exécuter ou qu’un tour échoue. C’est alors à toi de décider. Un nouveau Glut le rouvre en pause.

Le critique tourne sur le modèle choisi pour le critique de ton /team, sinon sur celui de cette session. Pas d’objectif en mode plan, dans une équipe guidée, une boucle ou une arène.

/goal cargo test passe et aucun test n’est ignoré
/goal le README explique chaque option du programme
