Ce que toutes les sessions de Glut ont dépensé ce mois-ci, et un avertissement avant que ce soit trop.

/spending — ce mois-ci : la somme, les modèles concernés, le mois précédent
/spending <month> — un autre mois, comme 2026-11
/spending warn <usd> — un avertissement quand le mois approche de cette somme, comme 20
/spending warn off — pas d'avertissement

Glut note ce que coûte chaque réponse d'un modèle, d'où qu'elle vienne : un tour, un sous-agent, un résumé, `glut run`, un plan qui a tourné la nuit. Toutes les fenêtres et tous les terminaux de cette machine comptent ensemble. Ce que paie un abonnement, ou un modèle sans prix connu, y figure en tokens. Les modèles de cette machine ou de votre réseau ne sont pas comptés, sauf si vous leur avez donné un prix dans `settings.json`.

L'avertissement vient au plus deux fois par mois : à 80 % de la somme et quand elle est atteinte. Il le dit seulement et n'arrête rien ; pour arrêter une session, il y a `/budget`.

Glut calcule avec les prix de la liste du fournisseur. La facture est celle du fournisseur : elle peut différer un peu — une réponse arrêtée n'est pas comptée, alors que beaucoup de fournisseurs facturent ce qui était déjà écrit. Le compte commence avec la version qui a apporté cette commande et reste sur cette machine, dans `~/.glut/spending` ; `glut spending` le montre dans le shell.
