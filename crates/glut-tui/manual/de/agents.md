Die Subagenten sehen, die Glut in dieser Session gestartet hat.

/agents — die Liste der Subagenten, jeder unter dem, der ihn gestartet hat; ⏎ öffnet den Stream eines Subagenten
/agents stop — hält alle Subagenten an, die gerade arbeiten

Auch ein Klick auf die Kachel eines Subagenten öffnet ihn. ⌃X A öffnet den Reiter Agenten: jeder Agent dieses Fensters mit seinen Subagenten darunter, live — ⏎ öffnet einen, x hält einen Subagenten dieser Session an.

Glut gibt einem Subagenten seine Aufgabe und macht mit dir weiter. Was er findet, kommt von selbst zurück: in die laufende Antwort, oder Glut macht damit weiter, sobald nichts anderes ansteht. Solange einer arbeitet, steht das in einer ruhigen Zeile unter der Eingabe. ⎋ hält nur die Antwort an, X im Reiter alle Subagenten.

So ein Subagent liest, sucht und führt Tests aus, ändert aber keine deiner Dateien. Einer, der Dateien ändern soll, arbeitet in einer eigenen Kopie des Repos, und die Zeile sagt es. Danach übernimmt Glut seine Änderungen in deinen Ordner: Dein Modus und deine Regeln entscheiden über jede Datei, als würde Glut sie dort ändern, und wo beides nicht zusammenpasst, kommt nichts herüber. Bis dahin sagen die Zeile und der Reiter, wie viele Dateien noch nicht übernommen sind.

Ohne Git-Repo oder ohne Sandbox arbeitet einer, der Dateien ändern soll, während du wartest, ebenso jeder mit einem Modell auf deinem eigenen Rechner. Solange ein Subagent auf deine Antwort wartet, läuft seine Zeit nicht ab. Bevor /clear, eine andere Session oder ein Zurückspulen einen beendet oder etwas mitnimmt, das noch nicht in deinem Ordner ist, nennt Glut ihn und fragt.
