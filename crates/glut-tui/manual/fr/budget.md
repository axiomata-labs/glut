Une limite pour ce que cette session peut coûter.

/budget — la limite actuelle et ce qui en est dépensé
/budget <usd> — une limite en argent, comme 2, $2, 2.50 ou 2,50
/budget <tokens> — une limite en tokens, comme 500k ou 5M, pour un abonnement ou un modèle sans prix
/budget off — pas de limite

Le budget compte ce que la session a coûté depuis son début — le chiffre du pied de page — et le pied de page l'affiche à côté du coût (`0,84 $ / 2 $`). Atteint, Glut s'arrête avant l'appel suivant du modèle : le dernier appel peut dépasser un peu la limite. Il dit que le budget est épuisé, combien il était, et que `/budget <plus>` puis ⏎ reprend. Sans une limite plus haute, le message suivant ne part pas non plus : il reste dans la saisie.

C'est toujours la plus petite limite qui compte : celle de la session, celle d'une boucle et celle de tes réglages. Les sous-agents, `/compact` et `/btw` comptent dans la mesure où ils figurent dans le coût de la session. Sur un abonnement ou un modèle sans prix connus, l'argent n'est pas compté : `/budget 2` le dit et indique la forme en tokens.

La limite appartient à la session : elle est gardée avec elle et vaut après `/resume` ; `/clear` commence sans limite. Une limite fixée pendant qu'un tour tourne s'applique à partir du message suivant. Une bifurcation de la session (depuis `/rewind`) commence aussi sans limite. Une boucle, un assistant ou un agent en arrière-plan que la session lance a son propre coût : chacun reçoit comme limite propre ce qui reste à ce moment de celle de la session.

Une équipe (/team) a une seule limite pour tous, quelle que soit la session où tu la fixes : à 80 %, le responsable te le dit, et à la limite tous s'arrêtent après leur étape.
