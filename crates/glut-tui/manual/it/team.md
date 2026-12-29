Metti una squadra sui tuoi compiti: questa sessione guida, altri sviluppano, rivedono e dubitano.

/team — la scelta: guidata o libera, da uno a tre sviluppatori, quando guarda il critico e il modello di ciascuno; viene ricordata
/team <task> — la stessa scelta, e la squadra comincia con questo compito; se c'è già, comincia subito
/team again — la squadra aspetta la tua parola e riprova
/team take — prende il lavoro così com'è, appena qualcosa è costruito
/team drop — lo lascia stare: nella tua cartella non arriva niente
/team stop — termina la squadra (prima chiede, se qualcosa andrebbe perso)

Guidata, è Glut stesso a portare ogni compito attraverso le sue tappe. La sessione fa il piano, con un elenco in parole semplici di che cosa mostra che è finito, e tu lo approvi o lo rimandi. Per un compito grande il critico dice prima che cosa non va nel piano, e il revisore scrive i test prima dello sviluppo; dopo nessuno sviluppatore può cambiarli. Poi si sviluppa, Glut esegue da sé le verifiche del piano e il revisore rilegge il lavoro. Al massimo due giri lo correggono, poi decidi tu. Solo alla fine tutto arriva nella tua cartella, senza commit; fino ad allora sta in copie del tuo repository.

Libera, la squadra ha gli stessi agenti pronti, ma Glut non guida: la sessione distribuisce il lavoro e tu scrivi a ciascuno direttamente.

Sopra l'input stanno le tappe e ogni membro con il suo modello, che cosa fa e quanto è costato; un clic lo apre. Chi aspetta non usa token. /budget vale per tutti insieme. La sandbox e i permessi valgono come in ogni sessione, e nessun membro può più della sua guida.

Una squadra guidata ha bisogno di un repository Git con un commit e della sandbox; se manca uno dei due, avviala libera. Ogni nuovo compito comincia in copie nuove. Anche le verifiche del piano girano in una copia nuova, senza nulla di ciò che Git ignora: quello che serve, come i pacchetti installati, lo scarica prima una verifica (npm ci).

/team gli upload devono riprendere dopo una connessione persa
