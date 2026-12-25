An answer suggested where the model ends its turn with a question: it stands grey in the empty field.

/suggest on — a suggestion after each question
/suggest off — none

⇥ puts it into the field, where you can still change it; writing overwrites it; ⏎ alone never sends it. Glut asks the session's model for it, beside the conversation: neither the question nor the suggestion enters it, and what it costs counts into the session's cost. Where the model offers choices, the suggestion is the one it recommends.

There is none for a card that asks for your approval, for a plan or a form, in a loop, for a helper, nor after another agent's message. With a provider it is on by default. A model on your own machine can only do one thing at a time, so there it is off until you switch it on. /suggest alone shows the choice now. Kept in `~/.glut/prefs.json`.
