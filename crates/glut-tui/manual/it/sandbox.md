Come sono tenuti i comandi che Glut esegue, e se possono scrivere nelle cartelle git.

/sandbox — la sandbox qui (macOS: Seatbelt; Linux: bubblewrap e seccomp) e l’interruttore git
/sandbox git read-only — nessun comando scrive in una cartella git: nessuno fa commit dalla sandbox
/sandbox git writable — i comandi possono di nuovo scrivere nelle cartelle git, anche fare commit
/sandbox required on — nessun comando gira dove non c’è una sandbox (manca bubblewrap, un container senza il diritto); off li lascia girare, tenuti solo dalle regole
/sandbox windows on — i comandi possono aprire finestre su macOS (un programma con finestra, Electron); possono allora anche muovere il tuo mouse e disegnare sopra altre finestre, anche sopra le domande di Glut. off lo termina
/sandbox service allow <name> — i comandi raggiungono un servizio di macOS in più; /sandbox service remove <name> lo richiude

La sandbox lascia che un comando scriva solo nelle tue cartelle, legga tutto tranne i tuoi segreti e i file .env, e raggiunga la rete solo tramite il proxy di Glut. Su Linux non può rifiutare un nome che ancora non c’è: ciò che un comando crea e macOS rifiuta — un nuovo .envrc, un .git, un .git/commondir — va in ~/.glut/quarantine appena compare, e ancora una volta dopo il comando. Uno strumento tuo che gira proprio in quel momento potrebbe ancora trovarlo; con le cartelle git in sola lettura, lì non se ne crea nessuno.

macOS: un programma può chiedere ai servizi del sistema di fare qualcosa per lui, e questo avviene fuori dalla sandbox. I comandi ne raggiungono un breve elenco controllato da Glut, il resto è chiuso. Se un comando fallisce e gli è stato negato un servizio, Glut lo nomina dopo l’output; non è detto che sia la causa. Ne apri uno per nome, per ogni sessione e progetto. Restano chiusi quelli da cui un comando è uscito dalla sandbox o potrebbe osservarti.

L’interruttore vale in ogni sessione e finestra dal prossimo comando, ed è tenuto in ~/.glut/sandbox.json — mai scritto da un comando. glut sandbox show e glut sandbox git read-only|writable fanno lo stesso fuori da Glut.
