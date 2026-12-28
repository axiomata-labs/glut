Guarda i subagenti che Glut ha avviato in questa sessione.

/agents — l’elenco dei subagenti, ciascuno sotto quello che l’ha avviato; ⏎ ne apre il flusso
/agents stop — ferma tutti i subagenti al lavoro

Anche un clic sulla tessera di un subagente lo apre. ⌃X A apre la scheda Agenti: ogni agente di questa finestra con i suoi subagenti sotto, dal vivo — ⏎ ne apre uno, x ferma un subagente di questa sessione.

Glut affida a un subagente il suo compito e continua con te. Quello che trova torna da solo: nella risposta in corso, oppure Glut prosegue da lì appena non c’è altro in attesa. Finché uno lavora, lo dice una riga discreta sotto l’input. ⎋ ferma solo la risposta; X nella scheda li ferma tutti.

Un subagente così legge, cerca ed esegue test, ma non modifica nessun tuo file. Quello che deve modificarne lavora in una copia del repository tutta sua, e la riga lo dice. Poi Glut riporta le sue modifiche nella tua cartella: la tua modalità e le tue regole giudicano ogni file, come se Glut lo modificasse lì, e se le due cose non combaciano non arriva nulla. Fino ad allora la riga e la scheda dicono quanti file non sono ancora stati ripresi.

Senza un repository git o senza sandbox, quello che deve modificare file lavora mentre aspetti, come tutti quelli con un modello sul tuo computer. Mentre un subagente aspetta la tua risposta, il suo tempo non scorre. Prima che /clear, un’altra sessione o un ritorno indietro ne termini uno, o porti via ciò che non è ancora nella tua cartella, Glut lo nomina e chiede.
