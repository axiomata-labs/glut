Si Glut busca una vez al día una versión más nueva y la muestra en el pie.

/update on — una vez al día, en segundo plano, Glut lee el número de la versión más nueva de `https://glut-ai.com/latest.txt`; si es más nueva que esta, el pie la muestra discretamente (`↑ 0.2.0`)
/update off — Glut no pregunta nada y el pie no muestra nada

/update solo dice si hay un Glut más nuevo y el comando que actualiza este, según cómo se instaló (`brew upgrade glut`, `cargo install glut-tui` o el script de instalación). Glut nunca se actualiza solo y nunca pregunta en la ejecución de un plan, una ronda de un bucle, `glut run`, `glut acp` o la arena. Guardado en `~/.glut/prefs.json`; `"updateCheck": false` en `~/.glut/settings.json` lo apaga donde /update no dijo otra cosa.

La misma palabra vale para tus plugins: una vez al día Glut pregunta de donde vino cada uno si hay una release más nueva — solo el manifiesto, el plugin solo cuando es más nuevo. Uno que no pide nada más se instala solo donde dijiste `glut plugin auto <id> on` (nunca uno de una carpeta); los demás esperan, y el pie los cuenta (`↑ plugins: 1`) hasta `glut plugin update`.
