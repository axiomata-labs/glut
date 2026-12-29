Fijar un objetivo y dejar que el modelo trabaje hasta alcanzarlo, ronda tras ronda.

/goal <goal> — fija un objetivo con tus propias palabras; una tarjeta pregunta cómo medirlo antes de empezar nada
/goal — cómo va
/goal pause — lo pausa: la ronda en marcha todavía termina su trabajo; Esc la detiene también
/goal resume — continúa, mirando primero cómo están las cosas
/goal stop — lo termina; lo construido se queda

La tarjeta nombra un comando que muestra el objetivo, propuesto por el modelo: cámbialo o deja el campo vacío. Glut lo ejecuta él mismo antes de la primera ronda y después de cada una, y el objetivo se alcanza en cuanto termina sin error. Sin comando, el crítico lee el trabajo después de cada ronda y decide. Con ambos, lee en cuanto el comando pasa. El modelo que construyó nunca decide. Si el comando pasa antes de que se construya nada, si sus tests se cambiaron por el camino o si Glut no puede verlo, el crítico siempre lee también. Si el comando no puede ejecutarse aquí, Glut pide otro.

Tu sí a la tarjeta deja que este único comando se ejecute sin preguntar. Por un comando que Glut no sabe leer (bucles, subshells) o uno pesado pregunta cada vez: ponlo en un script, o usa Auto. Todo lo demás se pregunta, se rechaza y se queda en la sandbox como en cualquier sesión.

Puedes escribir entretanto: tu mensaje va primero, y después Glut mira el trabajo. Si el modelo tiene que preguntarte algo, el objetivo espera tu respuesta.

El objetivo se detiene solo después de sus rondas (20 si no dices otra cosa), tras tres rondas seguidas que no aportaron nada nuevo, en el límite de la tarjeta o de /budget, cuando el comando no puede ejecutarse o un turno falla. Entonces decides tú. Un Glut nuevo lo abre en pausa.

El crítico funciona con el modelo elegido para el crítico de tu /team, si no, con el de esta sesión. No hay objetivo en modo plan, en un equipo guiado, en un bucle ni en una arena.

/goal cargo test pasa y ningún test está ignorado
/goal el README explica cada opción del programa
