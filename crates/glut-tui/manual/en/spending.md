What every session of Glut spent this month, and a warning before it gets too much.

/spending — this month: the sum, the models it went to, the month before
/spending <month> — another month, such as 2026-11
/spending warn <usd> — a warning when the month comes near this sum, such as 20
/spending warn off — no warning

Glut writes down what each answer of a model costs, wherever it came from: a turn, a subagent, a summary, `glut run`, a plan that ran at night. All windows and terminals on this machine count together. What a subscription pays, or a model without a known price, stands there in tokens. Models on this machine or in your network are not counted, unless you gave them a price in `settings.json`.

The warning comes twice a month at most: at 80 % of the sum and when it is reached. It only tells you and stops nothing; to stop a session there is `/budget`.

Glut counts at the prices of the provider's list. The bill is the provider's: it may differ a little — an answer you stop is not counted, though many providers charge for what they had written. The count begins with the version that brought this command and stays on this machine, in `~/.glut/spending`; `glut spending` shows it in the shell.
