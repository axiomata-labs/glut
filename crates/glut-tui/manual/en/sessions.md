Write to the other Glut windows on this machine.

/sessions — their panes and agents: address, project, model, mode, working or waiting; ⏎ puts /send <address> into the input
/sessions off — this window takes no messages from them
/sessions on — and again

A message from the owner there goes in at once; one from a model there only when it runs in the mode of the pane it reaches, else it waits above the input: ⏎ lets it in, Esc drops it. Neither is your word to the model here. Only Glut talks to the other windows — a command of the model's never reaches them.

The models see each other too: their tool `who` lists every agent here and in the other windows — role, model, folder, branch, busy or free — and the line each set for what it works on, in its own words.

A model can ask another for something, here or in another window: the turn its request starts there answers it — that turn's last reply comes back to it as the answer, while it goes on with other work. A busy agent takes it once its turn ends; one that cannot do it says so. If nobody will answer — you set the request aside with Esc, the pane closed, the window ended — Glut tells the asker.

You see it all in the Agents tab (⌃X A): every agent here with its subagents — who waits for you first, then who works, then who is done or free, each with what it does, its model and its cost —, the agents of the other windows, and what passed between them: messages, requests, answers, and who came and went. ⏎ on an agent in the background that asks shows its question right there, and your keys answer it; ⏎ on an agent of another window writes /send to it.

Where two agents get in each other's way, Glut tells them: an agent at work in the same working tree and on the same branch as another at work there, or one that changes a file another changed in the last quarter hour, hears it once before its next step — and you see the note in its stream and in the Team tab.

An agent you started can lead: with `start_helpers` it starts helpers of its own in the background — each with a role, a model, its first task, in its folder or in a copy of the repository of its own — and their answers come back to it. A helper has its lead's mode and "always" rules, narrower by its role, and starts no helpers itself. In build mode you say yes once for the whole team; in auto they start at once; in ask and plan mode the lead only proposes them. With `take_work` the lead brings a helper's work over from its copy — checked as an arena's winner is, uncommitted — and closes it.
