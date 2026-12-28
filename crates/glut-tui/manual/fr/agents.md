Voir les sous-agents que Glut a lancés dans cette session.

/agents — la liste des sous-agents, chacun sous celui qui l’a lancé ; ⏎ ouvre le flux propre de l’un d’eux
/agents stop — arrête tous les sous-agents au travail

Un clic sur la tuile d’un sous-agent l’ouvre aussi. ⌃X A ouvre l’onglet Agents : chaque agent de cette fenêtre avec ses sous-agents en dessous, en direct — ⏎ en ouvre un, x arrête un sous-agent de cette session.

Glut confie sa tâche à un sous-agent et continue avec toi. Ce qu’il trouve revient tout seul : dans la réponse en cours, ou Glut continue avec dès que rien d’autre n’attend. Tant qu’un sous-agent travaille, une ligne discrète sous la saisie le dit. ⎋ n’arrête que la réponse ; X dans l’onglet les arrête tous.

Un tel sous-agent lit, cherche et lance des tests, mais ne modifie aucun de tes fichiers. Celui qui doit en modifier travaille dans une copie du dépôt à lui, et la ligne le dit. Glut reprend ensuite ses changements dans ton dossier : ton mode et tes règles jugent chaque fichier, comme si Glut le modifiait là, et si les deux ne s’accordent pas, rien n’est repris. D’ici là, la ligne et l’onglet disent combien de fichiers ne sont pas encore repris.

Sans dépôt git ou sans sandbox, celui qui doit modifier des fichiers travaille pendant que tu attends, comme tous ceux dont le modèle tourne sur ta propre machine. Tant qu’un sous-agent attend ta réponse, son temps ne court pas. Avant que /clear, une autre session ou un retour en arrière en termine un, ou emporte ce qui n’est pas encore dans ton dossier, Glut le nomme et demande.
