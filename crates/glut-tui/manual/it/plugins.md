I tuoi plugin: i loro diritti, le autorizzazioni date sulle loro schede, l'aggiornamento automatico, un passo indietro, la pagina di ogni plugin.

/plugins — la scheda Plugin (⌃X P): ogni plugin installato, attivo o no, con un aggiornamento in attesa
/plugins add <owner/repo> — scarica un plugin e mostra che cosa chiede prima del tuo sì

Un plugin aperto (⏎) mostra chi lo pubblica e cosa fa, poi righe su cui passa il cursore:
- ogni diritto che chiede — ⏎ lo concede o lo revoca
- l'aggiornamento automatico — ⏎ lo commuta (mai per un plugin da una cartella)
- un passo indietro — ⏎ torna alla versione precedente, quando dici y
- ogni autorizzazione duratura — ⏎ la revoca: il suo prossimo comando viene di nuovo chiesto
- la pagina del plugin: ⏎ commuta un interruttore, preme un pulsante, scorre una scelta o scrive in un campo (⏎ tiene, ⎋ scarta)

o attiva o disattiva il plugin, u cerca il suo aggiornamento (uno che chiede di più mostra perché e aspetta y), d lo rimuove con tutto ciò che ha salvato quando dici y. Un «sempre» sulla scheda di un plugin dice «questo plugin, d'ora in poi»: vale solo per quel plugin, in ogni sessione in cui sei presente (non in glut run né in un piano), finché non lo revochi qui o il codice del plugin cambia — mai per i comandi del modello, mai più ampio di un sottocomando, mai per un comando pesante. Ciò che la scheda installa, le sessioni già in corso lo vedono dal prossimo avvio. Dalla shell è glut plugin add <owner/repo>.

Un primo: glut plugin add axiomata-labs/glut-test-summary esegue i test del progetto attraverso Glut e dà al modello solo ciò che è fallito, ogni errore con il suo file e la sua riga. Per scriverne uno tuo, parti dal modello axiomata-labs/axiomata-plugin-template (la sua cartella glut/); glut plugin wit <folder> scrive l'interfaccia che parla questo Glut.
