Your plugins: their rights, the allowances their cards were given, updating by itself, one step back, each plugin's page.

/plugins — the Plugins tab (⌃X P): every installed plugin, on or off, with an update waiting
/plugins add <owner/repo> — fetches a plugin and shows what it asks for before your yes

A plugin opened (⏎) shows who publishes it and what it does, then rows the cursor goes over:
- each right it asks for — ⏎ grants it or takes it back
- updating by itself — ⏎ switches it (never for a plugin from a folder)
- one step back — ⏎ goes back to the version before, once you say y
- each lasting allowance — ⏎ takes it back: its next command is asked again
- the plugin's own page: ⏎ switches a switch, presses a button, goes round a choice or types into a field (⏎ keeps it, ⎋ drops it)

o switches the plugin on or off, u looks for its update (one that asks for more shows why and waits for y), d removes it with everything it stored once you say y. An "always" on a plugin's card says "this plugin, from now on": it holds for that plugin alone, in every session you sit at (not in glut run or a plan), until you take it back here or the plugin's code changes — never for the model's own commands, never wider than one sub-command, never for a heavy command. What the tab installs, sessions already running see from their next start. From the shell it is glut plugin add <owner/repo>.

A first one: glut plugin add axiomata-labs/glut-test-summary runs the project's tests through Glut and hands the model only what failed, each failure with its file and line. To write your own, start from the template axiomata-labs/axiomata-plugin-template (its folder glut/); glut plugin wit <folder> writes the interface this Glut speaks.
