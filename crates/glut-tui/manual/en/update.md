Whether Glut looks once a day for a newer version and shows it in the footer.

/update on — once a day, in the background, Glut reads the newest version's number from `https://glut-ai.com/latest.txt`; when it is newer than this one, the footer shows it quietly (`↑ 0.2.0`)
/update off — Glut asks nothing, and the footer shows nothing

/update alone says whether a newer Glut is out and the command that updates this one, by how it was installed (`brew upgrade glut`, `cargo install glut-tui` or the install script). Glut never updates itself, and never asks in a plan's run, a loop's round, `glut run`, `glut acp` or the arena. Kept in `~/.glut/prefs.json`; `"updateCheck": false` in `~/.glut/settings.json` turns it off wherever /update did not say otherwise.

The same word holds for your plugins: once a day Glut asks where each came from whether a newer release is out — the manifest alone, the plugin only when it is newer. One that asks for nothing more installs itself where you said `glut plugin auto <id> on` (never one from a folder); every other waits, and the footer counts them (`↑ plugins: 1`) until `glut plugin update`.
