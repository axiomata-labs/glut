# Agents, copies, loops, schedules and the arena

For whoever changes this code; the rules in short stand in [`AGENTS.md`](../../AGENTS.md).

## Subagents: offering `task` and judging `task` are two layers

*HS8*

The tool is *offered* when the run configures it (`RunConfig.subagents`, default on) and the gate does not hold it back
(`Gate::offers`, a role that names no `task`), but whether a call *runs* is the gate's word like any change
(`Access::Other` under `task`, rules then mode; headless an unanswered ask refuses it). A declaration alone never
allows, a subagent within the turn gets the parent's toolbox minus `task` (one level only; one beside the turn is held
as below), and its events arrive wrapped as `Event::Sub { depth, event }` — sinks must recurse (`Notes`, `Readable`) or
they drop them.

## A subagent beside the turn only reads, or writes in a copy of its own

*#135, `background.rs` `apart`, `hold`, `refusal`, `withholds`*

Two would else write in one folder at once, and no snapshot tells their changes apart. That it runs beside the turn
(`apart`) and what holds it (`hold`: `Reads` or `Copy`) are two things; ask for the one meant. One that only reads is
held four times, keep all: the tools that change files are not offered (`Toolbox::offers`), the gate refuses them before
any rule (`weigh`), a toolbox without a gate too (`call_reporting`, `rename`), and its commands run under
`Policy::reading` (`Sandboxing::On { reads }`), never outside the sandbox nor as a direct program.

What a build fills is `sandbox/built.rs`, never where a held name leads. Where commands run in no sandbox
(`Toolbox::sandboxes_commands`) none works beside the turn, and one with `edits` runs within it. Its loss check sees the
last snapshot, sets nothing aside, and asks nothing about a file its sandbox keeps from it (`Tool::keeps_from_readers`).

An MCP server is a program outside the sandbox, so none is called there whatever it says of itself (`readOnlyHint`), and
an agent whose file names one runs within the turn, unless the call itself says it needs none. It sees and stops its own
background jobs alone (`Job::is_ours`).

Left as they are: the owner's hooks, a language server's own files, and a host's own tool judged as `Access::Other`.

## A subagent's copy gives it no right its session has not

*#135, `crates/glut-app/src/beside/copies.rs`, the copy itself a helper's: `own_copy.rs`*

Only where `SubagentHost::copies` says so — a session that may lead, in a git repository Glut copies, its commands in
the sandbox, no loop —, else one with `edits` runs within the turn; the folder is looked at once per conversation, since
`task`'s description hangs on it and the provider's cache with that.

Its gate is the session's own (`Gate::for_copy`: mode, rules, "always", role and the row of questions shared, never
copied), its toolbox is built for the copy alone: no server, plugin, Keychain, folder beside, memory or screen's tool,
and `Hold::Copy` refuses the sandbox's escape and direct programs. The session's repository is hidden from its commands
for reads and writes (`Toolbox::hide`), from what else runs there by `deny_read`.

What an open question shows is read in the copy (`ask::folder`), never by the same path in the session's folder; the
paths it writes are none of the session's (`Step::Did`'s `in_copy`).

Its work comes over by `take_work` alone, as `subagent-<number>` (a name no helper may have), once: then the copy goes.
What is not taken is named wherever the conversation could go (`Beside::named`) — a new way to drop a conversation goes
through `close` or `rewound`. File names it chose reach the model through `plain` (cleaned, cut, unforged).

A copy is held by a lock (`worktree::hold`); one nobody holds was left by a Glut that ended at once, and `glut clean`
removes it after a week — a helper's has no such file and is never removed so.

## A subagent goes on as a session only where the owner says so

*`crates/glut/src/talks.rs`, `crates/glut-app/src/goes_on.rs`*

A run keeps what each of its subagents said once it is done (`RunConfig::talks`, the last sixteen, in memory alone, the
system prompt left out). `goes_on::subagent` makes a session of one: the terminal's `c` (`Panes::go_on`) and the
window's key (`GlutWindow::go_on_with`) are the only ways to it — no tool, no command a model could send.

- What it may do is `Rights::of` the session that sent it, read at that moment: never what the subagent was held to, nor
  what an agent's file would allow. What is left of its budget and its `/rule` lines go along, and a Keychain shut there
  is shut (`Rights::shut`). That session's role goes before the agent's. Where the role cannot be given
  (`Rights::give`), no session begins. The same `Rights` set a session up again that the window ended by itself.
- Its task is the words of the model that sent it: they are wrapped as another pane's (`tell::wrapped_marked`), and only
  Glut's own note says that the owner writes from here on.
- A provider gives a call's id again. A new call of an id takes the old one's talk away before anything is judged
  (`Talks::asked_anew`), another conversation and a rewind take them all (`talk_anew`, `rewind`, `cut_subagents`), and a
  surface offers it for the latest call of an id alone.
- None begins from a copy (a helper's, an arena's), as no other session does.

## A turn on what subagents brought is no word of the owner's

*#135, `crates/glut-app/src/beside.rs`, `TurnInput::Returned`*

Only a surface whose `Host::beside` says so has a `Beside` per conversation, and it begins that turn where
`Beside::due_at` says when and nothing goes before it (`App::beside_due`, the window's `Live::answers_due`: a question,
a queue, a loop, a spent budget, a dialog over the page) — after a turn that went wrong not until the owner speaks or
another is back, or a failing provider is asked for ever.

`Beside::close` ends them; dropping it does not. A question outlives the turn where its reply is still awaited: it may
be a subagent's.

A request (#142) stays open until the subagents of whoever answers it are done (`team::Agent::goes_on`), and the owner's
next word there is no answer to it (`Mail::answered`).

In an editor (`acp/mod.rs` `with_what_comes_back`, `v1 only`) no turn begins outside a prompt, so the prompt stays open
until they are back; none works on past `GOES_ON` once it was answered.

A background job that ended by itself comes the same way (`Background::ended_jobs`, `JOB_ENDED`): told once, by its id
and its end alone — what it wrote the model reads with `bash_output`, never put into a line of Glut's, nor what the
sandbox says of it: both hold names the command chose —, only in the conversation that started it (`jobs_after`), at
most `MOST_BY_JOBS` turns in a row, and none in an arena or for a loop's.

A command past its time limit becomes such a job (`shell.rs` `Session::keep`): the same process in the same sandbox, the
rest of its output its own. Where nobody would look after it, or its caller would take it for done, it is stopped as
before (`Bash::call`, `ends`: a plugin's, a script's, an arena's, one of a subagent beside the turn, one outside the
sandbox or with the Keychain, a .NET build that hangs in the sandbox); a direct program and one past `MAX_JOBS` too.

Never two books: a surface counts what they use from their `Event::Usage`, at the prices `paid::SubPrices` tells. A
subagent is known by its number, never its call's id, which a provider gives again; what `Report::Beside` tells of a
closed conversation (`Beside::talk`) is dropped.

Whatever takes the conversation from under them asks first (`App::asks_to_stop_beside`; the window's `Goes` and its
dialogs name them).

In the library every limit in time goes through `background::{time_is_up,is_time_up,time_left}`: a subagent's stands
still while a card of its own waits.

## Glut windows talk through Glut alone

*T83, `crates/glut-app/src/sessions.rs`*

A socket per window under `~/.glut/sessions.d/`, the owner's user only; a sandboxed command must never reach it (`(deny
network*)` — keep any new network allowance off Unix sockets). A message brings no rights: a model's waits for the owner
unless it comes from the receiving pane's mode, from a sender no narrower than it and within the chain
(`deliver_letter`), and every one is wrapped (`tell::wrapped_session`) as no word of this window's owner.

## Glut keeps the books of requests, never a model

*#142, `crates/glut-app/src/{requests,mail,roles,team,who}.rs`; the window's side in
`glut-gui/src/window/{team,send}.rs`*

`tell` with `answer` marks the message `request="<token>"` in the wrapping's opening tag (only Glut writes it; `<` in
the text is escaped); the turn that starts from it sets `App::answering`, and `Panes::on_report` takes that token
*before* the app handles `Done` (which may start the next request) and sends `outcome.answer` back — only the token's
own pane (`Requests::take(token, pane)`).

An answer may start a turn in the asker whatever its mode (the asker asked, as a subagent's result returns; the turn
runs on the asker's rights), outside `MOST_CHAIN` and whatever the asker was granted since (each request is answered
once; the requests count) — keep the request itself under the "no wider" rule of `tell`.

Between windows a request travels by a random `nonce`, never the asker's count; an `answers` letter is taken only for an
open nonce.

Every way a request can end unanswered (Esc, `/clear`, a hook's refusal, an unfinished turn before it, a closed pane, a
window whose process ended, an hour) must answer the asker (`Unanswered` names a session's own reasons,
`Team::unanswered` tells every one) — a new path that drops a request must too.

`who`'s facts are Glut's; a model's `doing` line is bounded (`who::doing_line`) and shown as its words; an arena's
member is `contain`ed (neither tool offered).

Overlaps (`team::tell_overlaps`) reach the model only through `RunConfig::notes` (`Parts::glut_notes`), which the run
takes as `[glut]` lines with the rest unforged — never through the owner's inbox; a card's `tree` and `changed` paths
are compared, never shown to a model. Only `write_file`/`edit_file` count as a change of a file (a command's writes,
`glut_file`, an `lsp` rename do not yet): the tree-and-branch hint covers those.

A lead's helpers (`crates/glut-app/src/{helpers,team/helpers}.rs`, `ask_helpers`/`start_helper`/`take_work`) get the
lead's mode, granted rules (`Launch::granted`, through `Gate::hand_on` — never `Gate::allow`, which would show them
nowhere) and folders, narrower by their role — never more; only a pane the owner started leads (`tell::Link::may_lead`:
no helper, no arena member), never in plan, ask or `dontAsk` mode, past `BACKGROUND_ASKED` only with the owner's word,
and none past `MOST_CHAIN` (the answers are never held, so the chain ends a lead and its helpers starting each other).

A helper's copy is an arena clone (`clone_for_arena` + `mirror`), its work taken only through `worktree::apply` — never
a merge of the model's branch, never reading its git folder — on the base pinned when the copy was made, every file
first judged by the gate as an `Edit` of the lead's folder (`take_preview`, then `judge_all`, a snapshot before), none
outside that folder; the copy's commands never read the lead's repository (`Toolbox::hide`, the read-deny of a
confinement without the rest).

A lead that plays a role has helpers playing it as the lead knows it, and one that cannot be narrowed so does not start;
a loop's pane leads none. No session begins from a copy (a helper's, an arena's).

## A team goes from station to station by Glut, never by a model

*`crates/glut-app/src/squad.rs`, `squad/{line,words,said,jobs,chosen,view}.rs`, `team/{squads,purse}.rs`, `own_copy.rs`;
drawn by `glut-tui/src/{squad,panes/squad}.rs` and `glut-gui/src/window/squad.rs`*

`squad/line.rs` is the whole way of a task as a state machine without a side effect: `Line::takes(Came) -> Vec<Do>`. A new
station or a new way back is a change there with a test there; `team/squads.rs` only does what it says and hands back
what came. A member that does not answer, the critic too, stops the line: nothing passes unseen. Something that fits no
phase (a late answer, a word nobody asked for) changes nothing. What Glut does beside
the surface (`squad/jobs.rs`) comes back as `Report::Squad(mark, Did)` through the lead's reports: with the `mark` of the
team, for a team that ended meanwhile must not be answered into the next one.

Members are helpers (`Queued::sits`): what holds for a helper's rights holds for them. In a guided team nobody may change
anything before the owner's yes: every member sits in plan mode, and `fits_seat` alone lifts it, to the mode the yes
named. The lead stays in plan mode the whole task (`RunConfig::team_plan`), and `Gate::in_mode` judges what Glut brings
over in the mode of the yes. The plan's checks are allowed through `Gate::allow_exactly`, which gives nothing for a heavy
command or one no rule names exactly — never widen a check to a scope.

**The work is a tree, never a folder** (`squad::jobs::Work`). The first copy is the *desk*: the reviewer and the critic
sit there, no builder writes there, and its git store holds the work. After every round `worktree::gather` puts what
each builder changed onto the tree so far, in an index of Glut's own in that store, with the reviewer's tests as they
were kept (`Work::tests`), and `worktree::lay` writes the result into a folder for somebody to read (`own::write_below`,
`remove_below`: through no link; what git ignores stays). The checks run in `Copy::afresh`, a copy made for them that
holds the tree and nothing git ignores, and `squad::Brings` brings over the tree that was checked and read
(`Look::now`). So nothing written meanwhile, by a job left running or a member that goes on, is ever taken: never read a
member's folder again after `gather`. No `git apply` runs in a folder a model writes to: a new way to change the work
makes a tree (`gather`, `hold_in`). Where two builders changed the same place, only that file stays out and goes to the
first as a diff (`Stuck::Files`); all else of both is in. What goes to a member is masked with its own session's masks
(`masks_of_hands`): each numbers what it hides itself. Known: a change that is no text, or too long to show, is only
named to it. Known: `gather` runs `git add` over a builder's live folder, with Glut's own index and settings.

Who builds does not judge: the reviewer's tests are shut for the builders twice (`Toolbox::keep_shut`: the gate for the
file tools, the sandbox for commands). Once something is built, the commands of reviewer and critic only read
(`Gate::set_only_reading_commands`), in every mode and whatever rule allows more, their subagents' in copies too:
`Gate::for_copy` keeps the bounds of the gate it comes from. Members other than the lead have no plan of their own
(`Gate::set_plans`): a critic in Plan mode once asked the owner to let it build. The lead of a guided team is offered no
helpers (`may_lead`) and keeps no task list: it only plans, Glut turns to the members. A member whose turn ends at its
time or its steps is told to go on, up to `MOST_GOING_ON` times in a row, before the owner hears of it. The team hears
of a turn's end before the surface does, so that word waits behind a turn that did not finish, where all else is
declined or held: `Mail::follows_anyhow` lets it through. A test plays that order, or it proves nothing. Members of a
guided team send no messages and get none, from this window or another (`Team::is_apart`, `LinkState::apart`): a builder
must not be able to talk to who judges it. Glut runs the checks in a shell of its own with the builder's confinement and
`Gate::for_checks`: the commands as `auto`, for the owner said yes to each, their hosts in the mode of the yes. A check
that went on in the background at its time limit has not passed (`Checks::one`). A builder can still weaken what a check
calls (`package.json`, a new `conftest.py`), or leave something in a package cache or the temporary folder: that is told
to the reviewer or in `security.md`, not prevented. A private home for the checks would shut it out, and fetch every
package anew at each check. Known too: a judge whose session was closed, and that comes anew while something built lies
on the desk, reads the `AGENTS.md` that lies there.

`rests_all` ends what members left running before each of these steps. The end of a team calls its jobs off (`runs`) and
sets `over`, which `Brings` reads right before it writes. An `Own` goes with its last holder, and never on the runtime's
threads (`Hold`).

What the surface asks for the team waits for no turn: the question whether the work comes over is Glut's own, and stands
after the lead's turn ended. A question goes when nobody waits for its answer (`reply.is_closed()`), in every surface.
What the owner writes with their yes to a plan reaches the builders too (`Team::owner_adds`, before the answer goes
out).

The copies stand for the lead's folder as it was when they were made (`worktree::stands_as`): before each plan is read
Glut looks whether it still is, and makes copies *and members* anew where not. After a task they are worn: a member
remembers a folder that is no more, and the plan's checks were allowed on its gate for that task alone.

What a model wrote stands quoted between tags in what another reads (`words.rs`, `quoted`), and a verdict or a rating is
read only from the last line that begins with its word.

`team/purse.rs` holds one limit for all of a team. It is counted after every report (`counts_squads`), told to each run
through `RunConfig::shared_budget_spent`, and set in any session it is the team's. A surface that sums a session's cost
for its limit asks its `Purse`, not only its own.

A free team is the same members and nothing of the line: each builder in a copy of its own, their work over
`take_work`, the lead told once who is there.

## A loop repeats the owner's words, never more

*T60a, `crates/glut-app/src/looping.rs`*

A round sends the task `/loop` was given, a command only of `looping::COMMANDS`; its agent takes the pane's mode,
granted rules and folders, and its asks wait for the owner like any. `end_loop` is a screen tool like `tell`: offered by
`RunConfig::loop_tool` at depth 0 only, never from a script.

## A plan runs with its own rights alone, and only the owner makes one

*T60b, `crates/glut-app/src/schedule.rs`, `scheduled.rs`*

A plan's run is the owner's session with nobody there — the plan's mode and rules, the folder never trusted,
`~/.glut/mcp.json` alone, every ask refused (`Unattended`), its budget and time limit always. Plans come only from `glut
schedule add`, `/schedule add` and the window's form (the owner's words; a loop's task never), and the sandbox keeps
`~/.glut` out of a command's writes and refuses to start `launchctl` — keep both.

What launchd starts (the program, every `PATH` folder) never lies where a plan's commands write, or a run would leave
the next one a program outside the sandbox. A plan's name is a file's and a launchd label's part: `check_name` before it
reaches a path.

launchd starts the program the plan was made with: the window answers `run_asked` and `serve_helper` first in its `main`
too.

A plan is kept through `Plan::over` (what another window wrote meanwhile is not written over), widened after a refusal
only by the dialog that shows every rule whole, and a run is stopped by its process only while its lock is held.

On Linux (T94) a plan is a systemd timer and service of the user (`schedule::Systemd`, behind the same `Agents` as
launchd — pick it through `schedule::system()`, never by name): every value written into a unit goes through
`unit_value`/`exec_quoted` (no line break, `%%`, `$$`), and the sandbox covers `systemctl`, `systemd-run`, `crontab` and
`at` as macOS refuses `launchctl`.

On Windows (`schedule/tasks.rs`) a plan is a task that starts `glut schedule begin`, which hands on no variable but the
plan's `PATH`; every value goes through `xml` and `ascii`, and a run is told to end by an event of the owner's
(`processes::ask_to_end`).

`/sandbox required on` (`sandbox::choices`, a broken file or an unknown home counting as on) refuses every shell command
and hook where there is no sandbox, the escape too — not a declared direct program nor the owner's MCP servers, which
never ran in it.

## An arena's winner is checked as the bytes git applies

*T61, `crates/glut-app/src/worktree.rs` `arena_patch`, `arena/run.rs` `launch`/`hold`/`check`/`check_in`*

Both surfaces only keep the sessions (`Seat`) and confine, start and check them through that file; every git call over a
model's worktree goes through `git_alone` (no global or system config, no attributes file — a model's `.gitattributes`
then names no filter that exists); the patch is made once from a written tree id, listed by `git apply
--numstat/--summary` and its own header lines, refused for any link or submodule mode (an edited link keeps its mode:
the `index` line says it), a protected, tool or key name at any depth, any `….git` part or a git folder's shape, then
applied from the same bytes on stdin — the yes is bound to the tree the owner was shown, and the owner's folder is in
the snapshots first (`arena/run.rs` `keep_what_goes`).

A member works in a full copy of its own (`worktree::clone_for_arena`: no hard links, no `origin`, no borrowed objects),
never a worktree — a worktree's git folder is the owner's, which the sandbox lets a worktree's command write. Glut's own
git over the copy (snapshot, diff, take, check copy) runs in a store of its own beside it (`<place>.store` in `~/.glut`:
its index follows the copy's files, its objects borrow the owner's) and never reads the copy's git folder, where a model
plants links and objects.

It runs in `auto` only where `session::sandboxed`, with no MCP server, `tell` denied, the Keychain shut (never given per
command either) and its toolbox contained (`Toolbox::contain`): its commands write the copy alone and read nothing of
the owner's repository, their temporary files and caches in the copy's private home (`sandbox::Confinement`, resolved
once — `Confined::intact` before every command, the home itself never moved —, `Policy::confined`, no localhost), its
gate asks no one — what would be asked is refused —, reaches the package registries alone on the web's ports
(`ARENA_HOSTS`), and runs a heavy command only where the confinement holds it (`kinds::reaches_out`: never `sudo`, a
system program, a publish, GitHub or `git push`).

Never let a heavy command through by its words alone: a link made earlier, an option or a moved `HEAD` hides where it
lands.

Its check (`/arena check`) runs through the member's own `bash` tool from the worktree's top — never the owner's `!!`,
which runs outside the sandbox: what it builds is a model's code. The test bench's tasks live in `~/.glut/arena/tasks`,
their start folders in `~/.glut/arena/starts` (no sandboxed command reads or writes `~/.glut`; never a temporary folder:
the daily clean goes over them), and a task's check runs only in `worktree::check_copy`'s folder in
`~/.glut/arena/checks` through a shell of its own (`arena::run::check_in`), confined and contained as the model was,
never in the worktree a model left (its jobs may outlive its turn and Glut writes the copy outside the sandbox).

A bench's `--background` builds its models through the same path (no shortcut past the confinement, the shut Keychain or
the denied `tell`); `/arena judge` sends the diffs masked, then through `planning::unforged`, with no tool, and only
after a take.

## A session's own worktree goes only when nothing of anybody's is in it

*`crates/glut-app/src/worktree.rs` `look`, `mark`, `remove`, `remove_unused`*

Looked at with `--untracked-files=all` right before, ignored files counted (`look`; `remove` and `take_over` themselves
count what is uncommitted or only there, so a surface names what git ignores before it asks: the window's dialog, the
terminal's `Held`); only the branch Glut made (the file `glut-branch` names it) goes along; `glut clean` leaves a
session alone whose worktree still stands. `take_over` merges its branch only after judging what the branch holds, never
what lies in the worktree (a command commits through the index alone what no folder ever showed): `sandbox::keeps_out`
and `MORE_NAMES` at any depth, links that lead out, a folder that becomes a repository with what lies there already, a
file of the owner's git ignores and would overwrite — a new way into the owner's folder goes through `kept_out` and
`overwritten` too.
