How the commands Glut runs are held, and whether they may write git folders.

/sandbox — the sandbox here (macOS: Seatbelt; Linux: bubblewrap and seccomp) and the git switch
/sandbox git read-only — no command writes a git folder: none commits from the sandbox
/sandbox git writable — commands may write git folders again, commits too
/sandbox required on — no command runs where there is no sandbox (a missing bubblewrap, a container without the right); off lets them run, held by the rules alone
/sandbox windows on — commands may open windows on macOS (a program with a window, Electron); they can then also move your mouse and draw over other windows, Glut's questions too. off ends it
/sandbox service allow <name> — commands reach one more of macOS's services; /sandbox service remove <name> shuts it again

The sandbox lets a command write only in your folders, read everything but your secrets and .env files, and reach the network only through Glut's proxy. On Linux it cannot refuse a name that is not there yet: what a command makes that macOS refuses — a new .envrc, a .git, a .git/commondir — goes to ~/.glut/quarantine the moment it appears, and once more after the command. A tool of yours that runs at that very moment could still meet it; with git folders read-only, none is made in them at all.

macOS: a program can ask the system's services to do something for it, and what they do is done outside the sandbox. Commands reach a short list of them that Glut checked, the rest is shut. Where a command fails and a service was refused to it, Glut names the service behind the output; it need not be the cause. You open one by its name, for every session and project. Those through which a command got out of the sandbox or could look at you stay shut.

The switch counts in every session and window from the next command on, and is kept in ~/.glut/sandbox.json — never written by a command. glut sandbox show and glut sandbox git read-only|writable do the same outside Glut.
