Edita el mensaje al estilo de vi, en la terminal y en la ventana de Glut.

/vim on — las teclas de Vim: ⎋ pasa al modo Normal
/vim off — las teclas de edición habituales

⎋ pasa al modo Normal, `i a I A o O gi` vuelven a escribir. Lo que conoce el modo Normal:

- `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `%`, `f F t T` + `; ,` — ir allí; un número delante lo repite (`3w`)
- `d c y`, `gu gU g~`, `> <` — con un movimiento (`dw`), un objeto (`ciw`, `di"`, `da(`, `yip`) o dobles (`dd`)
- `x r R ~ J D C Y s S p P` — cambian al momento; `.` repite el último cambio, `u` y ⌃R deshacen y rehacen
- `v V`, `gv` — marcar por caracteres o por líneas: la siguiente orden toma lo marcado

No hay línea de comandos ni búsqueda, y solo un registro. ⎋ en el modo Normal detiene a Glut. Se guarda en `~/.glut/prefs.json`.
