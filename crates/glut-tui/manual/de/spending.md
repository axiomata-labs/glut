Was alle Sessions von Glut in diesem Monat gekostet haben, und eine Warnung, bevor es zu viel wird.

/spending — dieser Monat: die Summe, die Modelle dahinter, der Monat davor
/spending <month> — ein anderer Monat, etwa 2026-11
/spending warn <usd> — eine Warnung, wenn der Monat sich dieser Summe nähert, etwa 20
/spending warn off — keine Warnung

Glut schreibt auf, was jede Antwort eines Modells kostet, egal woher sie kam: ein Turn, ein Subagent, eine Zusammenfassung, `glut run`, ein Plan, der nachts lief. Alle Fenster und Terminals auf diesem Rechner zählen zusammen. Was ein Abo bezahlt oder ein Modell ohne bekannten Preis, steht dort in Tokens. Modelle auf diesem Rechner oder in deinem Netz werden nicht gezählt, außer du hast ihnen in `settings.json` einen Preis gegeben.

Die Warnung kommt höchstens zweimal im Monat: bei 80 % der Summe und wenn sie erreicht ist. Sie sagt es nur und hält nichts an; um eine Session anzuhalten, gibt es `/budget`.

Glut rechnet mit den Preisen aus der Liste des Anbieters. Die Rechnung stellt der Anbieter: sie kann etwas abweichen — eine Antwort, die du anhältst, wird nicht gezählt, obwohl viele Anbieter das schon Geschriebene berechnen. Gezählt wird ab der Version, die diesen Befehl gebracht hat, und nur auf diesem Rechner, in `~/.glut/spending`; `glut spending` zeigt es in der Shell.
