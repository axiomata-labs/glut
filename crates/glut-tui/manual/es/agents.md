Mira los subagentes que Glut inició en esta sesión.

/agents — la lista de subagentes, cada uno bajo el que lo inició; ⏎ abre el flujo propio de uno
/agents stop — detiene todos los subagentes que trabajan

Un clic en la ficha de un subagente también lo abre. ⌃X A abre la pestaña Agentes: cada agente de esta ventana con sus subagentes debajo, en vivo — ⏎ abre uno, x detiene un subagente de esta sesión.

Glut le da su tarea a un subagente y sigue contigo. Lo que encuentra vuelve solo: a la respuesta en curso, o Glut continúa con ello en cuanto no haya nada más pendiente. Mientras uno trabaja, lo dice una línea discreta bajo la entrada. ⎋ detiene solo la respuesta; X en la pestaña, todos ellos.

Un subagente así lee, busca y ejecuta pruebas, pero no cambia ningún archivo tuyo. El que deba cambiar archivos trabaja en una copia propia del repositorio, y la línea lo dice. Después Glut pasa sus cambios a tu carpeta: tu modo y tus reglas juzgan cada archivo, como si Glut lo cambiara allí, y si no encajan entre sí, no pasa nada a tu carpeta. Hasta entonces, la línea y la pestaña dicen cuántos archivos faltan por pasar.

Sin repositorio git o sin sandbox, el que deba cambiar archivos trabaja mientras esperas, igual que todos los que usan un modelo en tu propio equipo. Mientras un subagente espera tu respuesta, su tiempo no corre. Antes de que /clear, otra sesión o volver atrás termine uno, o se lleve lo que aún no está en tu carpeta, Glut lo nombra y pregunta.
