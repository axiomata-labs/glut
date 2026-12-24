Modifica il messaggio alla maniera di vi, nel terminale e nella finestra di Glut.

/vim on — i tasti di Vim: ⎋ passa alla modalità Normal
/vim off — i consueti tasti di modifica

⎋ passa alla modalità Normal, `i a I A o O gi` tornano a scrivere. Ciò che conosce la modalità Normal:

- `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `%`, `f F t T` + `; ,` — andarci; un numero davanti lo ripete (`3w`)
- `d c y`, `gu gU g~`, `> <` — con un movimento (`dw`), un oggetto (`ciw`, `di"`, `da(`, `yip`) o doppi (`dd`)
- `x r R ~ J D C Y s S p P` — cambiano subito; `.` ripete l’ultima modifica, `u` e ⌃R annullano e ripristinano
- `v V`, `gv` — selezionare per caratteri o per righe: il comando seguente prende ciò che è selezionato

Non ci sono riga di comando né ricerca, e un solo registro. ⎋ nella modalità Normal ferma Glut. Conservato in `~/.glut/prefs.json`.
