Deine Plugins: ihre Rechte, die Freigaben ihrer Karten, sich selbst aktualisieren, einen Schritt zurück, die Seite jedes Plugins.

/plugins — der Reiter Plugins (⌃X P): jedes installierte Plugin, an oder aus, mit einem wartenden Update

Ein geöffnetes Plugin (⏎) zeigt, von wem es kommt und was es tut, dann Zeilen, über die der Cursor geht:
- jedes Recht, das es verlangt — ⏎ gibt es oder nimmt es zurück
- sich selbst aktualisieren — ⏎ schaltet es (nie bei einem Plugin aus einem Ordner)
- einen Schritt zurück — ⏎ geht zur Version davor, sobald du y sagst
- jede dauerhafte Freigabe — ⏎ nimmt sie zurück: sein nächster Befehl wird wieder gefragt
- die eigene Seite des Plugins: ⏎ schaltet einen Schalter, drückt einen Knopf, geht eine Auswahl weiter oder tippt in ein Feld (⏎ behält, ⎋ verwirft)

o schaltet das Plugin an oder aus, u sucht sein Update (eins, das mehr verlangt, zeigt warum und wartet auf y), d entfernt es samt allem, was es gespeichert hat, sobald du y sagst. Ein „immer“ auf der Karte eines Plugins heißt „dieses Plugin, ab jetzt“: Es gilt für dieses Plugin allein, in jeder Session, an der du sitzt (nicht in glut run oder einem Plan), bis du es hier zurücknimmst oder sich der Code des Plugins ändert — nie für die eigenen Befehle des Modells, nie weiter als ein Unterbefehl, nie für einen schweren Befehl. Was der Reiter installiert, sehen schon laufende Sessions ab ihrem nächsten Start. Installiert wird aus der Shell: glut plugin add <owner/repo>.
