Mettre une équipe sur tes tâches : cette session dirige, d'autres réalisent, relisent et doutent.

/team — le choix : guidée ou libre, un à trois développeurs, quand le critique regarde et le modèle de chacun ; il est gardé
/team <task> — le même choix, et l'équipe commence par cette tâche ; si elle est déjà là, elle commence tout de suite
/team again — l'équipe attend ta décision et essaie encore une fois
/team take — elle reprend le travail tel quel, dès que quelque chose est construit
/team drop — elle le laisse de côté : rien n'arrive dans ton dossier
/team stop — terminer l'équipe (demande d'abord si quelque chose serait perdu)

Guidée, l'équipe suit des étapes que Glut enchaîne lui-même. La session planifie, avec une liste en mots simples de ce qui montre que c'est fini, et tu acceptes le plan ou le renvoies. Pour une grande tâche, le critique dit d'abord ce qui ne va pas dans le plan, et le relecteur écrit les tests avant toute réalisation ; aucun développeur ne peut les modifier ensuite. Puis vient la réalisation, Glut lance lui-même les vérifications du plan, et le relecteur relit le travail. Deux tours au plus le corrigent, ensuite tu décides. Tout n'arrive dans ton dossier qu'à la fin, sans commit ; jusque-là, le travail se trouve dans des copies de ton dépôt.

Libre, l'équipe a les mêmes agents, prêts à travailler, mais Glut ne guide pas : la session répartit le travail, et tu écris à chacun directement.

Au-dessus de la saisie se trouvent les étapes et chaque membre avec son modèle, ce qu'il fait et ce qu'il a coûté ; un clic l'ouvre. Celui qui attend n'utilise aucun token. /budget vaut pour tous ensemble. La sandbox et les autorisations valent comme dans toute session, et aucun membre n'a plus de droits que son responsable.

Une équipe guidée a besoin d'un dépôt Git avec un commit et de la sandbox ; s'il en manque un, lance-la libre. Chaque nouvelle tâche commence dans des copies neuves. Les vérifications du plan tournent elles aussi dans une copie neuve, sans rien de ce que Git ignore : ce qu'il leur faut, comme les paquets installés, une vérification le récupère d'abord (npm ci).

/team les envois doivent reprendre après une connexion perdue
