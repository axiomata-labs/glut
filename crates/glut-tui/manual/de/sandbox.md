Wie die Befehle gehalten werden, die Glut ausführt, und ob sie Git-Ordner schreiben dürfen.

/sandbox — die Sandbox hier (macOS: Seatbelt; Linux: bubblewrap und seccomp) und der Git-Schalter
/sandbox git read-only — kein Befehl schreibt in einen Git-Ordner: aus der Sandbox committet keiner
/sandbox git writable — Befehle dürfen wieder in Git-Ordner schreiben, auch committen
/sandbox required on — kein Befehl läuft, wo es keine Sandbox gibt (bubblewrap fehlt, ein Container ohne das Recht); off lässt sie laufen, nur von den Regeln gehalten
/sandbox windows on — Befehle dürfen auf macOS Fenster öffnen (ein Programm mit Fenster, Electron); sie können dann auch deine Maus bewegen und über andere Fenster zeichnen, auch über Gluts Fragen. off beendet das
/sandbox service allow <name> — Befehle erreichen einen weiteren Dienst von macOS; /sandbox service remove <name> schließt ihn wieder

Die Sandbox lässt einen Befehl nur in deinen Ordnern schreiben, alles lesen außer deinen Geheimnissen und .env-Dateien, und ins Netz nur über Gluts Proxy. Unter Linux kann sie einen Namen, den es noch nicht gibt, nicht verbieten: Was ein Befehl anlegt, das macOS verweigert — ein neues .envrc, ein .git, eine .git/commondir —, kommt nach ~/.glut/quarantine, sobald es auftaucht, und nach dem Befehl noch einmal. Ein Werkzeug von dir, das genau in diesem Moment läuft, könnte es trotzdem antreffen; sind Git-Ordner schreibgeschützt, entsteht darin gar keins.

macOS: Ein Programm kann die Dienste des Systems etwas für sich tun lassen, und das geschieht außerhalb der Sandbox. Befehle erreichen davon eine kurze Liste, die Glut geprüft hat, der Rest ist zu. Scheitert ein Befehl, dem ein Dienst verwehrt wurde, nennt Glut ihn hinter der Ausgabe; die Ursache muss er nicht sein. Du öffnest einen Dienst bei seinem Namen, für jede Session und jedes Projekt. Zu bleiben die, über die ein Befehl aus der Sandbox kam oder dich beobachten könnte.

Der Schalter gilt in jeder Session und jedem Fenster ab dem nächsten Befehl und liegt in ~/.glut/sandbox.json — kein Befehl schreibt ihn. glut sandbox show und glut sandbox git read-only|writable tun dasselbe außerhalb von Glut.
