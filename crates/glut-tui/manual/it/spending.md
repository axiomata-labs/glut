Quello che tutte le sessioni di Glut hanno speso questo mese, e un avviso prima che diventi troppo.

/spending — questo mese: la somma, i modelli a cui è andata, il mese prima
/spending <month> — un altro mese, come 2026-11
/spending warn <usd> — un avviso quando il mese si avvicina a questa somma, come 20
/spending warn off — nessun avviso

Glut annota quanto costa ogni risposta di un modello, da dovunque venga: un turno, un sottoagente, un riassunto, `glut run`, un piano partito di notte. Tutte le finestre e i terminali di questo computer contano insieme. Quello che paga un abbonamento, o un modello senza prezzo noto, compare in token. I modelli su questo computer o nella tua rete non vengono contati, a meno che tu non abbia dato loro un prezzo in `settings.json`.

L'avviso arriva al massimo due volte al mese: all'80 % della somma e quando è raggiunta. Lo dice soltanto e non ferma nulla; per fermare una sessione c'è `/budget`.

Glut calcola con i prezzi della lista del fornitore. La fattura è del fornitore: può differire un po' — una risposta che fermi non viene contata, anche se molti fornitori fanno pagare quanto già scritto. Si conta dalla versione che ha portato questo comando e solo su questo computer, in `~/.glut/spending`; `glut spending` lo mostra nella shell.
