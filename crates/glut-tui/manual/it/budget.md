Un limite per quello che questa sessione può costare.

/budget — il limite attuale e quanto se ne è speso
/budget <usd> — un limite in denaro, come 2, $2, 2.50 o 2,50
/budget <tokens> — un limite in token, come 500k o 5M, per un abbonamento o un modello senza prezzo
/budget off — nessun limite

Il budget conta quello che la sessione è costata dall'inizio — il numero nel piè di pagina — e il piè di pagina lo mostra accanto al costo (`0,84 $ / 2 $`). Raggiunto, Glut si ferma prima della chiamata successiva del modello: l'ultima chiamata può superare un po' il limite. Dice che il budget è esaurito, quanto era, e che `/budget <più>` e poi ⏎ riprende. Senza un limite più alto non parte neppure il messaggio successivo: resta nell'input.

Vale sempre il limite più piccolo: quello della sessione, quello di un ciclo e quello delle tue impostazioni. I sottoagenti, `/compact` e `/btw` contano nella misura in cui stanno nel costo della sessione. Su un abbonamento o un modello senza prezzi noti il denaro non viene contato: `/budget 2` lo dice e come indicare i token.

Il limite appartiene alla sessione: viene salvato con essa e vale dopo `/resume`; `/clear` inizia senza limite. Un limite fissato mentre un turno gira vale dal messaggio successivo. Anche una diramazione della sessione (da `/rewind`) inizia senza limite. Un ciclo, un aiutante o un agente in background avviato dalla sessione ha un costo proprio: ognuno riceve come limite proprio quello che in quel momento resta del limite della sessione.

Una squadra (/team) ha un solo limite per tutti, in qualunque delle sue sessioni tu lo fissi: all'80 % te lo dice la guida, e al limite tutti si fermano dopo il loro passo.
