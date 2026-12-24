Edit the message the vi way, in the terminal and in Glut's window.

/vim on — Vim's keys: ⎋ goes to Normal mode
/vim off — the usual editing keys

⎋ goes to Normal mode, `i a I A o O gi` back to writing. What Normal mode knows:

- `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `%`, `f F t T` + `; ,` — go there; a number before it repeats it (`3w`)
- `d c y`, `gu gU g~`, `> <` — with a motion (`dw`), an object (`ciw`, `di"`, `da(`, `yip`) or doubled (`dd`)
- `x r R ~ J D C Y s S p P` — change at once; `.` does the last change again, `u` and ⌃R undo and redo
- `v V`, `gv` — mark by character or by line: the next command takes what is marked

There is no command line, no search and one register alone. ⎋ in Normal mode stops Glut. Kept in `~/.glut/prefs.json`.
