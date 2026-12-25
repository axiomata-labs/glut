Una respuesta sugerida cuando el modelo termina su turno con una pregunta: queda en gris en el campo vacío.

/suggest on — una sugerencia tras cada pregunta
/suggest off — ninguna

⇥ la pone en el campo, donde aún puedes cambiarla; escribir la reemplaza; ⏎ por sí solo nunca la envía. Glut se la pide al modelo de la sesión, al margen de la conversación: ni la pregunta ni la sugerencia entran en ella, y lo que cuesta se suma al coste de la sesión. Si el modelo ofrece opciones, la sugerencia es la que recomienda.

No la hay para una tarjeta que pide tu permiso, para un plan o un formulario, en un bucle, para un ayudante ni tras el mensaje de otro agente. Con un proveedor está activada de entrada. Un modelo en tu propio equipo solo puede hacer una cosa a la vez, así que allí está desactivada hasta que la actives. /suggest solo muestra la elección actual. Se guarda en `~/.glut/prefs.json`.
