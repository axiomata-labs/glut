Die Nachricht wie in vi bearbeiten, im Terminal und in Gluts Fenster.

/vim on — die Tasten von Vim: ⎋ wechselt in den Normal-Modus
/vim off — die üblichen Bearbeitungstasten

⎋ wechselt in den Normal-Modus, `i a I A o O gi` zurück zum Schreiben. Was der Normal-Modus kennt:

- `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `%`, `f F t T` + `; ,` — dorthin gehen; eine Zahl davor wiederholt es (`3w`)
- `d c y`, `gu gU g~`, `> <` — mit einer Bewegung (`dw`), einem Objekt (`ciw`, `di"`, `da(`, `yip`) oder doppelt (`dd`)
- `x r R ~ J D C Y s S p P` — sofort ändern; `.` wiederholt die letzte Änderung, `u` und ⌃R nehmen zurück und stellen wieder her
- `v V`, `gv` — nach Zeichen oder Zeilen markieren: Der nächste Befehl gilt dem Markierten

Es gibt keine Befehlszeile, keine Suche und nur ein Register. ⎋ im Normal-Modus hält Glut an. Bleibt in `~/.glut/prefs.json` erhalten.
