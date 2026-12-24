Modifie le message à la manière de vi, dans le terminal et dans la fenêtre de Glut.

/vim on — les touches de Vim : ⎋ passe en mode Normal
/vim off — les touches d’édition habituelles

⎋ passe en mode Normal, `i a I A o O gi` reviennent à l’écriture. Ce que connaît le mode Normal :

- `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `%`, `f F t T` + `; ,` — y aller ; un nombre devant le répète (`3w`)
- `d c y`, `gu gU g~`, `> <` — avec un déplacement (`dw`), un objet (`ciw`, `di"`, `da(`, `yip`) ou doublés (`dd`)
- `x r R ~ J D C Y s S p P` — changent aussitôt ; `.` répète le dernier changement, `u` et ⌃R annulent et rétablissent
- `v V`, `gv` — marquer par caractères ou par lignes : la commande suivante prend ce qui est marqué

Il n’y a ni ligne de commande ni recherche, et un seul registre. ⎋ en mode Normal arrête Glut. Gardé dans `~/.glut/prefs.json`.
