Set a goal and let the model work until it is reached, round after round.

/goal <goal> — sets a goal in your own words; a card asks how it is measured before anything begins
/goal — how it stands
/goal pause — pauses it: the round under way still works to its end; Esc stops that as well
/goal resume — goes on, first with a look at how things stand
/goal stop — ends it; what was built stays

The card names a command that shows the goal, proposed by the model: change it, or leave it empty. Glut runs it itself before the first round and after each one, and the goal is reached once it ends without an error. Without a command the critic reads the work after each round and decides. With both, the critic reads once the command passes. The model that built never decides. If the command passes before anything is built, or if its tests were changed on the way or Glut cannot tell, the critic always reads as well. If the command cannot run here at all, Glut asks for another one.

Your yes to the card lets this one command run unasked. A command Glut cannot read (loops, subshells) or a heavy one is asked about each time: put it into a script, or use Auto. Everything else is asked, refused and kept in the sandbox as in any session.

You can write in between: your message goes first, and Glut looks at the work afterwards. If the model has to ask you something, the goal waits for your answer.

The goal stops by itself after its rounds (20 unless you say otherwise), after three rounds in a row that brought nothing new, at the limit of the card or of /budget, when the command cannot run, or when a turn fails. Then you decide. A new Glut opens it paused.

The critic runs on the model you chose for the critic of your /team, else on this session's. No goal in plan mode, in a guided team, a loop or an arena.

/goal cargo test passes and no test is ignored
/goal the README explains every option of the program
