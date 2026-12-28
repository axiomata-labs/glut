Scrivere alle altre finestre Glut di questa macchina.

/sessions — i loro pane e agenti: indirizzo, progetto, modello, modalità, al lavoro o in attesa; ⏎ mette /send <address> nell'input
/sessions off — questa finestra non accetta i loro messaggi
/sessions on — e di nuovo

Un messaggio del proprietario lì entra subito; quello di un modello lì solo se lavora nella modalità del pane che raggiunge, altrimenti attende sopra l'input: ⏎ lo fa entrare, Esc lo scarta. Nessuno è la tua parola al modello qui. Solo Glut parla con le altre finestre — un comando del modello non le raggiunge mai.

Anche i modelli si vedono tra loro: il loro strumento `who` elenca ogni agente qui e nelle altre finestre — ruolo, modello, cartella, branch, occupato o libero — e la riga che ciascuno ha impostato su ciò che sta facendo, con parole sue.

Un modello può chiedere qualcosa a un altro, qui o in un'altra finestra: il turno che la sua richiesta avvia lì gli risponde — l'ultima risposta di quel turno torna come risposta, mentre lui prosegue con altro. Un agente occupato la prende appena finisce il suo turno; chi non può dirlo lo dice. Se nessuno risponderà — hai messo da parte la richiesta con Esc, il pane è stato chiuso, la finestra è terminata — Glut lo dice a chi ha chiesto.

Vedi tutto nella scheda Agenti (⌃X A): ogni agente qui con i suoi subagenti — prima chi ti aspetta, poi chi lavora, poi chi ha finito o è libero, ognuno con ciò che fa, il suo modello e il suo costo —, gli agenti delle altre finestre, e cosa è passato tra loro: messaggi, richieste, risposte, e chi è arrivato e andato. ⏎ su un agente in background che chiede mostra la sua domanda lì stesso, e i tuoi tasti rispondono; ⏎ su un agente di un'altra finestra gli scrive con /send.

Dove due agenti si intralciano, Glut lo dice loro: un agente al lavoro nello stesso albero di lavoro e sullo stesso branch di un altro che vi lavora, o uno che modifica un file che un altro ha modificato nell'ultimo quarto d'ora, lo sente una volta prima del passo successivo — e tu vedi la nota nel suo flusso e nella scheda Squadra.

Un agente che hai avviato può guidare: con `start_helpers` avvia aiutanti propri in background — ognuno con un ruolo, un modello, il primo compito, nella sua cartella o in una copia del repository tutta sua — e le loro risposte tornano a lui. Un aiutante ha la modalità e le regole «sempre» del suo capo, più strette secondo il ruolo, e non avvia aiutanti. In modalità build dici sì una volta per tutta la squadra; in auto partono subito; in ask e plan il capo li propone soltanto. Con `take_work` il capo porta il lavoro di un aiutante dalla sua copia — controllato come il vincitore dell'arena, non committato — e lo chiude.
