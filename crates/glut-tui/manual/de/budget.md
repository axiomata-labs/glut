Ein Limit für das, was diese Session kosten darf.

/budget — das jetzige Limit und was davon verbraucht ist
/budget <usd> — ein Limit in Geld, etwa 2, $2, 2.50 oder 2,50
/budget <tokens> — ein Limit in Tokens, etwa 500k oder 5M, für ein Abo oder ein Modell ohne Preis
/budget off — kein Limit

Das Budget zählt, was die Session von Anfang an gekostet hat — die Zahl in der Fußzeile —, und die Fußzeile zeigt es neben den Kosten (`0,84 $ / 2 $`). Ist es erreicht, hält Glut vor dem nächsten Aufruf des Modells an: der letzte Aufruf kann etwas über das Limit gehen. Es sagt, dass das Budget verbraucht ist, wie viel es war, und dass `/budget <mehr>` und dann ⏎ weitermacht. Ohne ein höheres Limit geht auch die nächste Nachricht nicht hinaus: sie bleibt in der Eingabe stehen.

Es gilt immer das kleinste Limit: das der Session, das einer Schleife und das aus deinen Einstellungen. Unteragenten, `/compact` und `/btw` zählen mit, soweit sie in den Kosten der Session stehen. Auf einem Abo oder einem Modell ohne bekannte Preise wird Geld nicht gezählt: `/budget 2` sagt das und wie man Tokens angibt.

Das Limit gehört zur Session: es wird mit ihr gespeichert und gilt nach `/resume` weiter; `/clear` beginnt ohne Limit. Ein Limit, das während eines Turns gesetzt wird, gilt ab der nächsten Nachricht. Eine Abzweigung der Session (aus `/rewind`) beginnt ohne Limit. Eine Schleife, ein Helfer oder ein Agent im Hintergrund, den die Session startet, hat eigene Kosten: jeder bekommt als eigenes Limit, was in dem Moment vom Limit der Session noch übrig ist.

Ein Team (/team) hat ein Limit für alle zusammen, egal in welcher seiner Sessions du es setzt: Bei 80 % sagt es dir die Leitung, und am Limit halten alle nach ihrem Schritt an.
