Choose the editor Glut opens files and the input in.

/editor — the editors found on your system
/editor <command> — your own command, with `{file}` and `{line}` where they go

Without `{file}` the file is added at the end. An editor with a window of its own must wait until the file is closed (`code --wait`). /todo open and /memory open use it too. Kept in `~/.glut/prefs.json`.

Your message in the editor: ⌃X E in the terminal, ⇧⌘E in Glut's window (Alt+E on Linux). There an editor without a window opens in a terminal of yours, chosen in Settings → Writing. What you save counts, however the editor ends. If Glut itself ends first, the message stays in `~/.glut/tmp` for a week.

/editor nvim +{line} {file}
