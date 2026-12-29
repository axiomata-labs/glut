Pon un equipo en tus tareas: esta sesión dirige, otros desarrollan, revisan y dudan.

/team — la elección: guiado o libre, de uno a tres desarrolladores, cuándo mira el crítico y el modelo de cada uno; se recuerda
/team <task> — la misma elección, y el equipo empieza con esta tarea; si ya está, empieza enseguida
/team again — el equipo espera tu palabra y lo intenta otra vez
/team take — trae el trabajo tal como está, en cuanto hay algo construido
/team drop — lo deja: a tu carpeta no llega nada
/team stop — terminar el equipo (pregunta antes si se perdería algo)

Guiado, es Glut quien lleva cada tarea por sus estaciones. La sesión planifica, con una lista en palabras sencillas de cómo se ve que está terminado, y tú apruebas el plan o lo devuelves. En una tarea grande el crítico dice antes qué falla en el plan, y el revisor escribe las pruebas antes del desarrollo; después ningún desarrollador puede cambiarlas. Luego se desarrolla, Glut ejecuta él mismo las comprobaciones del plan y el revisor repasa el trabajo. Como mucho dos rondas lo corrigen, después decides tú. Solo al final llega todo a tu carpeta, sin commit; hasta entonces está en copias de tu repositorio.

Libre, el equipo tiene los mismos agentes listos, pero Glut no guía: la sesión reparte el trabajo y tú escribes a cada uno directamente.

Sobre la entrada están las estaciones y cada miembro con su modelo, lo que hace y lo que ha costado; un clic lo abre. Quien espera no gasta tokens. /budget vale para todos juntos. La sandbox y los permisos valen como en cualquier sesión, y ningún miembro puede más que su responsable.

Un equipo guiado necesita un repositorio Git con un commit y la sandbox; si falta alguno, inícialo libre. Cada tarea nueva empieza en copias nuevas. Las comprobaciones del plan también se ejecutan en una copia nueva, sin nada de lo que Git ignora: lo que necesitan, como los paquetes instalados, lo trae antes una comprobación (npm ci).

/team las subidas deben continuar tras perder la conexión
