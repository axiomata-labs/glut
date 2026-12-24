Den Editor wählen, in dem Glut Dateien und die Eingabe öffnet.

/editor — die Editoren, die auf deinem System gefunden wurden
/editor <command> — dein eigener Befehl, mit `{file}` und `{line}` an den passenden Stellen

Fehlt `{file}`, wird die Datei am Ende angehängt. Ein Editor mit eigenem Fenster muss warten, bis die Datei geschlossen wird (`code --wait`). /todo open und /memory open nutzen ihn ebenfalls. Bleibt in `~/.glut/prefs.json` erhalten.

Deine Nachricht im Editor: ⌃X E im Terminal, ⇧⌘E in Gluts Fenster (Alt+E unter Linux). Dort öffnet sich ein Editor ohne eigenes Fenster in einem deiner Terminals, wählbar unter Einstellungen → Schreiben. Was du speicherst, zählt, egal wie der Editor endet. Endet Glut selbst vorher, bleibt die Nachricht eine Woche in `~/.glut/tmp`.

/editor nvim +{line} {file}
