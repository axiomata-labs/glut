Imposta un obiettivo e lascia lavorare il modello finché non è raggiunto, giro dopo giro.

/goal <goal> — imposta un obiettivo con parole tue; una scheda chiede come misurarlo prima che cominci qualcosa
/goal — a che punto è
/goal pause — lo mette in pausa: il giro in corso arriva ancora alla fine; Esc ferma anche quello
/goal resume — continua, prima guardando come stanno le cose
/goal stop — lo termina; ciò che è costruito resta

La scheda indica un comando che mostra l’obiettivo, proposto dal modello: cambialo o lascia vuoto il campo. Glut lo esegue da sé prima del primo giro e dopo ognuno, e l’obiettivo è raggiunto appena termina senza errori. Senza comando il critico legge il lavoro dopo ogni giro e decide. Con entrambi legge appena il comando passa. Il modello che ha costruito non decide mai. Se il comando passa prima che sia costruito qualcosa, se i suoi test sono stati cambiati strada facendo o se Glut non può vederlo, il critico legge sempre anche lui. Se qui il comando non può proprio partire, Glut ne chiede un altro.

Il tuo sì alla scheda lascia eseguire questo solo comando senza chiedere. Per un comando che Glut non sa leggere (cicli, subshell) o uno pesante chiede ogni volta: mettilo in uno script, o usa Auto. Tutto il resto viene chiesto, rifiutato e tenuto nella sandbox come in ogni sessione.

Puoi scrivere nel frattempo: il tuo messaggio va prima, poi Glut guarda il lavoro. Se il modello deve chiederti qualcosa, l’obiettivo aspetta la tua risposta.

L’obiettivo si ferma da sé dopo i suoi giri (20 se non dici altro), dopo tre giri di fila che non hanno portato nulla di nuovo, al limite della scheda o di /budget, quando il comando non può partire o un turno fallisce. Allora decidi tu. Un nuovo Glut lo riapre in pausa.

Il critico gira sul modello scelto per il critico del tuo /team, altrimenti su quello di questa sessione. Nessun obiettivo in modalità piano, in una squadra guidata, in un ciclo o in un’arena.

/goal cargo test passa e nessun test è ignorato
/goal il README spiega ogni opzione del programma
