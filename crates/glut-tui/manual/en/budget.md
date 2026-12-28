A limit for what this session may cost.

/budget — the limit now and what of it is spent
/budget <usd> — a limit in money, such as 2, $2, 2.50 or 2,50
/budget <tokens> — a limit in tokens, such as 500k or 5M, for a subscription or a model without a price
/budget off — no limit

The budget counts what the session cost from its start — the number in the footer — and the footer shows it beside the cost (`$0.84 / $2`). Reached, Glut stops before the model's next call: the last call may go a little over the limit. It says that the budget is spent, how much it was, and that `/budget <more>` and then ⏎ goes on. Without a higher limit the next message does not go out either: it stays in the input.

The smallest limit holds: the session's, a loop's and your settings'. Subagents, `/compact` and `/btw` count as far as they stand in the session's cost. On a subscription or a model without known prices, money is not counted: `/budget 2` says so and names the token form.

The limit belongs to the session: it is kept with it and stands after `/resume`; `/clear` begins without one. A limit set while a turn runs applies from the next message. A fork of the session (from `/rewind`) begins without one too. A loop, a helper or a background agent the session starts has a cost of its own: each gets as its own limit what is left of the session's at that moment.

A team (/team) has one limit for all of it, whichever of its sessions you set it in: at 80 % the lead tells you, and at the limit everybody stops after their step.
