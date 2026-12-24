Tus plugins: sus derechos, las autorizaciones dadas en sus tarjetas, la actualización automática, un paso atrás, la página de cada plugin.

/plugins — la pestaña Plugins (⌃X P): cada plugin instalado, activado o no, con una actualización pendiente
/plugins add <owner/repo> — trae un plugin y muestra lo que pide antes de tu sí

Un plugin abierto (⏎) muestra quién lo publica y qué hace, y luego filas que recorre el cursor:
- cada derecho que pide — ⏎ lo concede o lo retira
- la actualización automática — ⏎ la cambia (nunca para un plugin de una carpeta)
- un paso atrás — ⏎ vuelve a la versión anterior, cuando dices y
- cada autorización duradera — ⏎ la retira: su próximo comando se vuelve a preguntar
- la página del plugin: ⏎ cambia un interruptor, pulsa un botón, recorre una elección o escribe en un campo (⏎ guarda, ⎋ descarta)

o activa o desactiva el plugin, u busca su actualización (una que pide más muestra por qué y espera y), d lo elimina con todo lo que ha guardado cuando dices y. Un «siempre» en la tarjeta de un plugin dice «este plugin, desde ahora»: vale solo para ese plugin, en cada sesión en la que estás (no en glut run ni en un plan), hasta que lo retires aquí o cambie el código del plugin — nunca para los comandos del modelo, nunca más amplio que un subcomando, nunca para un comando pesado. Lo que la pestaña instala, las sesiones ya abiertas lo ven desde su próximo inicio. Desde la shell es glut plugin add <owner/repo>.

Uno para empezar: glut plugin add axiomata-labs/glut-test-summary ejecuta las pruebas del proyecto a través de Glut y solo le da al modelo lo que falló, cada fallo con su archivo y su línea. Para escribir el tuyo, parte de la plantilla axiomata-labs/axiomata-plugin-template (su carpeta glut/); glut plugin wit <folder> escribe la interfaz que habla este Glut.
