Elige el editor en el que Glut abre archivos y la entrada.

/editor — los editores que se encuentran en tu sistema
/editor <command> — tu propio comando, con `{file}` y `{line}` donde van

Sin `{file}` el archivo se añade al final. Un editor con ventana propia debe esperar hasta que se cierre el archivo (`code --wait`). /todo open y /memory open también lo usan. Se guarda en `~/.glut/prefs.json`.

Tu mensaje en el editor: ⌃X E en el terminal, ⇧⌘E en la ventana de Glut (Alt+E en Linux). Allí, un editor sin ventana propia se abre en uno de tus terminales, que eliges en Ajustes → Escritura. Lo que guardas cuenta, termine como termine el editor. Si Glut termina antes, el mensaje queda una semana en `~/.glut/tmp`.

/editor nvim +{line} {file}
