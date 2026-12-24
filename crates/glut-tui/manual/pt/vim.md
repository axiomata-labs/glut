Edita a mensagem no estilo do vi, no terminal e na janela do Glut.

/vim on — as teclas do Vim: ⎋ vai para o modo Normal
/vim off — as teclas de edição de sempre

⎋ vai para o modo Normal, `i a I A o O gi` voltam a escrever. O que o modo Normal conhece:

- `h j k l`, `w b e ge`, `W B E`, `0 ^ $`, `gg G`, `%`, `f F t T` + `; ,` — ir até lá; um número antes repete (`3w`)
- `d c y`, `gu gU g~`, `> <` — com um movimento (`dw`), um objeto (`ciw`, `di"`, `da(`, `yip`) ou dobrados (`dd`)
- `x r R ~ J D C Y s S p P` — mudam na hora; `.` repete a última mudança, `u` e ⌃R desfazem e refazem
- `v V`, `gv` — marcar por caracteres ou por linhas: o comando seguinte vale para o que está marcado

Não há linha de comando nem busca, e só um registro. ⎋ no modo Normal interrompe o Glut. Guardado em `~/.glut/prefs.json`.
