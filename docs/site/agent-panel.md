# Coding agents

Vyne can run a coding agent that speaks the [Agent Client Protocol](https://agentclientprotocol.com)
(ACP) and show what it does in a panel, in the window and in the terminal alike. The agent
can read your files, ask to change them and ask to run commands. **Nothing is written, and
nothing is run, until you accept it.**

| Keys | What it does |
|---|---|
| `C-c a s` | Start an agent: pick which, the project, and what to ask first |
| `C-c a a` | Show the panel of the agent you were working with |
| `C-c j` | The sessions: every agent, what it does, which wait for you |
| `C-c C-k` | Stop: interrupt this turn, or end the session. Always asked first |
| `C-c m` | Choose the model |
| `y` / `n` | In the panel: accept or reject the hunk it waits on, or allow or deny the command |
| `a` | Allow the command for the rest of the session |
| `A` / `R` | Accept or reject every hunk of the edit |
| `d` | Show the whole output of its tool calls |
| `u` | In the panel: undo the agent's last turn of edits, also the **Undo turn** button |

The panel opens beside the code you are in, at the right edge, as a [panel](display-rules.md#panels)
(60 columns), and the picker of `C-c a s` is docked there too (86 columns). Change either with `display-rule!` for
`*agent*` and `*agent-start*`.

Every button of the panel can be clicked, or reached with `Down`/`Up` (or `C-n`/`C-p`) and pressed with `RET`. In the panel `TAB` is not a move between controls: it folds a step (below).

## Agents

Claude, Codex and Gemini CLI are set up (they are started with `npx`, which needs Node),
and so is OpenCode (`opencode acp`, which needs OpenCode installed).
Add your own in your init file:

```scheme
(acp-define-agent! "mine" "my-agent" (list "--acp") #t)
```

The last argument says whether to ask for ACP **version 2**. Version 2 is a Preview of the
protocol, so each agent has a switch for it in the picker; an agent that only speaks version
1 is served as version 1 either way. If the two sides share no version, the error shows both.

## Approving edits

On version 1 an agent asks to write a whole file; Vyne shows the changes as hunks and writes
only those you accept. The accepted text goes into the file's buffer as the agent's change,
unsaved. Your own `undo` leaves it alone; `u` in the panel (or `M-x agent-undo-turn`) takes
back **the agent's whole last turn in one step**, in every buffer it touched, and keeps what
you did elsewhere. Press it again for the turn before. If you have since edited between the
first and last place a write changed in a file, nothing is undone and the buffer in the way
is named. A file that no buffer
held is written to disk, and that is not undone. On version 2 an agent owns its files, so
Vyne cannot split what it writes: you allow or refuse its whole edit.

When a version 2 agent finishes a tool call that says which files it changed, their open
buffers are read again (your `undo` brings the old text back). A buffer with unsaved changes
is not touched: the panel asks, with **Reload** and **Keep mine** buttons. The protocol has
no other notice of changed files, so a change made by a command the agent ran is not seen;
saving over it is still refused.

## Mentions, plans, folding and resuming

- `@` (in the panel, or `C-c a @` anywhere) adds what the agent should look at: the
  selection when a buffer has one, otherwise a file or an open buffer you choose. Each
  mention is a chip above the field (`x` removes it) and goes with the next message.
- `p` (`C-c a p`) asks the agent to stop when the plan step now running ends; ACP has no
  pause, so Vyne cancels the turn at that point. `e` (`C-c a e`) lets you retype the steps
  that are left, separated by semicolons, and tells the agent to go on from them.
- Each step is one line: `▸`/`▾`, what it does, its target, and at the right its state (`✓`, `✓ applied`, `◌ proposed · 1 hunk`, `○ queued`, `⏸ waiting for you`). Finished and queued steps start folded; an edit waiting for you is open, and an edit of one hunk shows that hunk right under its line with `y` accept, `n` reject, `d` full diff. The proposed text is also drawn in the file's buffer: the lines it replaces are marked `−` and drawn as removed lines, the new ones sit under them with `◌`, and a note says it is not in the file yet.
- `TAB` folds the newest open step; again, the one before; with every step folded it opens them all. A step's own line folds just that one (`RET`), and `f` (`C-c a f`) folds or unfolds all. A hunk says its line (`hunk 1 of 2 · line 40`).
- Typing `@` at the start of a word opens a list of the open files (`▣`) and `@file…` (`▤`); more letters narrow it, `Down`/`Up` choose, `RET` takes one. When the buffer you opened the panel from has a selection, the list offers `▌ @selection lines 40–41` first.
- `S-RET` starts another line of the message; `RET` sends all of it. A terminal that cannot report Shift with RET (one without the kitty keyboard protocol) sends `RET`; there `M-RET` or `C-j` is the newline. Elsewhere `S-RET` is `RET` unless you bind it.
- While a plan runs and nothing is typed, `p` pauses after the step and `e` edits the plan; `C-c a p` and `C-c a e` work always. The plan shows what the running step is doing at its right, and a NOW box with the agent's last words. The mode line says `◐ Claude step 3 of 5`.
- `C-c a r` brings back an earlier agent session of this run.
- The mode line shows "N agents need you  C-c a a" while agents wait for an answer. From any buffer, `C-c a y` allows the command or accepts the hunk the agent waits on, and `C-c a n` denies or rejects it.
- The sessions list shows its Card column only where a Board hosts cards.

## Agents in terminals

`C-c a t` starts a coding agent in a Vyne terminal, in this project, with the Board's MCP
server set up. `C-c a o` shows the terminal of an agent (the Board's Agents screen asks for
one with `t`). `C-c b b`, `C-c b n`, `C-c b k`, `C-c b d` and `C-c b s` dock the Board, Needs You, Knowledge,
Deliverables and Settings panels below the text of the window; press them again to take the panel away.

## Agents on another machine

When the project is itself on another machine (opened as `/ssh:…` or connected to with
`ssh:user@host` or `remote:NAME`), an agent that runs in a terminal runs there, in the
project's folder, with the port and key file kept for that machine; nothing needs choosing
under **Machine**. The program must be installed there. An agent of the panel runs on this
machine, so the picker asks for a terminal one instead.

An agent that runs in a terminal (Claude Code, Codex and the others of `C-c a t`) can run on
another machine, reached with your own `ssh`, so your
`~/.ssh/config`, keys, ssh agent and jump hosts apply. In the picker (`C-c a s`), **Machine**
lists this machine, the hosts of `~/.ssh/config` and, when the `tailscale` program is there,
the machines of your tailnet. Pick one, or press `h` and type a host in the **Host** row: `ssh:name`,
`tailscale:name` or just a name. **User** (`u`) is the user to log in as there; empty is the one
ssh would use (your `~/.ssh/config`'s `User`, else your own name). `ssh:user@name` works too. A tailnet machine with Tailscale SSH on is reached with
`tailscale ssh`, any other with `ssh` to its MagicDNS name. Tailscale SSH needs no keys,
passwords or sshd there: the tailnet's identity lets you in. It is on for a machine once
`sudo tailscale set --ssh` was run on that machine (`tailscale debug prefs` there says
`RunSSH: true`) and the tailnet policy has an ssh rule allowing you as that user; the
machine then advertises its host key, which is how Vyne knows. Typed as `tailscale:name`
for a machine where it is off, the picker says so.

- **Folder there** (`f`) is the project's folder on that machine: empty means the same path as
  here, and `~` is the home there.
- **Clone it there** (`c`), when the folder is missing, clones this project's `origin` into
  it and checks out the commit you are on (with no `origin`, the whole history is sent).
- **Bring my work** (`b`) carries your changes and new files (those `.gitignore`
  lets in) over, as uncommitted changes on the same commit, together with commits you have
  not pushed. Your own files and index here are not touched. Work is only carried to a new
  clone or a new worktree, so nothing there is overwritten, and what the folder there
  already has is not sent again.
- **Use a new worktree** makes the worktree there, with git on that machine.

**Project** (`p`) and **Folder there** (`f`) ask for the folder in the minibuffer. For
**Project** it is the file prompt of this machine. For **Folder there** the candidates are the folders on the host (hidden ones left out), listed
over the connection the agent will use as you type: the folder typed so far, then those in
it. `TAB` goes into one, `RET` picks it, and a folder that is not there yet can be typed
(ending with `/`) for **Clone it there** to make.

Before starting, Vyne checks that the agent's program is installed there (`command -v` in
your login shell, which is also what starts it, so the PATH your profile sets applies). If
ssh fails, the picker says why: the host is not known, it refused the login, it did not
answer in time or its host key is not trusted. All of this runs beside the editor, so it
never waits on the network.

**Passwords.** Keys and an ssh agent are used first. If the host asks for a password, a key's
passphrase, or whether to trust a host key it has not seen, Vyne asks you in a prompt that
shows dots, as it does for Git's remotes ([how](vc.md)), once: that login opens the one
shared connection, and everything after rides it without asking. The password is not kept.

With a host chosen, the picker lists only those agents: an ACP agent (the agent panel) runs
on this machine only, as the files, edits and commands it asks of the panel would otherwise
all have to be served over ssh. The agent runs in a Vyne terminal as `ssh -t host`, in your
login shell there, so the files it reads and writes and the commands it runs are all of that
machine. It rides the shared connection (`ControlMaster`, kept 10 minutes) when one is open,
else asks for its password in the terminal itself.

**Surviving a dropped connection.** When `tmux` is installed there, the agent runs in a tmux
session named `vyne-<program>-<folder>`, so a dropped connection, a closed tab or a sleeping
laptop leaves it running. Starting the same agent in the same folder again attaches to that
session, with the agent as it was, rather than starting a second one. Without tmux, or when
tmux cannot open your terminal, it runs in a plain session, which ends with the connection.
To stop it for good, quit the agent, or run `tmux kill-session -t vyne-…` there. The sessions list (`C-c j`) shows the host beside the project, and the
terminal's tab is named `*Agent @ host*`.

Vyne does not copy your project to the machine on each start: it uses the folder there, and
clones or carries only when you ask. Each new worktree is a checkout that stays until you
remove it (`git worktree remove` there).

## What is left out

The panel updates once a second while it is shown (changed files are read again then too);
the sessions list likewise. There is no redo for an undone agent turn. One worktree per
agent and links to cards belong to the Board.
