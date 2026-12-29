Ein Team an deine Aufgaben setzen: Diese Session leitet, andere entwickeln, prüfen und zweifeln.

/team — die Auswahl: geführt oder frei, ein bis drei Entwickler, wann der Kritiker hinsieht und das Modell für jeden; sie wird gemerkt
/team <task> — dieselbe Auswahl, und das Team beginnt mit dieser Aufgabe; ist es schon da, beginnt es gleich
/team again — das Team wartet auf dein Wort und versucht es noch einmal
/team take — es übernimmt die Arbeit, wie sie ist, sobald etwas gebaut ist
/team drop — es lässt sie liegen: In deinen Ordner kommt nichts
/team stop — das Team beenden (fragt vorher, wenn etwas verloren geht)

Geführt bringt Glut jede Aufgabe selbst durch ihre Stationen. Die Session plant, mit einer Liste in einfachen Worten, woran du siehst, dass es fertig ist, und du nimmst den Plan an oder gibst ihn zurück. Bei einer großen Aufgabe sagt der Kritiker vorher, was ihm am Plan nicht gefällt, und der Prüfer schreibt zuerst die Tests; kein Entwickler kann sie danach ändern. Dann wird gebaut, Glut lässt die Prüfungen aus dem Plan selbst laufen, und der Prüfer sieht die Arbeit durch. Höchstens zwei Runden bessern sie nach, danach entscheidest du. Erst am Ende kommt alles in deinen Ordner, nicht committet; bis dahin liegt es in Kopien deines Repositorys.

Frei stehen dieselben Agenten bereit, und Glut führt nicht: Die Session verteilt die Arbeit, und du schreibst jedem direkt.

Über der Eingabe stehen die Stationen und jedes Mitglied mit seinem Modell, was es gerade tut und was es gekostet hat; ein Klick öffnet es. Wer wartet, verbraucht keine Tokens. /budget gilt für alle zusammen. Sandbox und Freigaben gelten wie in jeder Session, und kein Mitglied darf mehr als seine Leitung.

Ein geführtes Team braucht ein Git-Repository mit einem Commit und die Sandbox; fehlt eines davon, starte es frei. Jede neue Aufgabe beginnt in frischen Kopien. Auch die Prüfungen aus dem Plan laufen in einer frischen Kopie, in der nichts liegt, was Git ignoriert: Was sie brauchen, etwa installierte Pakete, holt eine Prüfung zuerst (npm ci).

/team uploads sollen nach einem Verbindungsabbruch weitergehen
