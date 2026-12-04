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
(60 columns), and the picker of `C-c a s` floats over it. Change either with `display-rule!` for
`*agent*` and `*agent-start*`.

Every button of the panel can be clicked, or reached with `TAB` and pressed with `RET`.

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
- Each step has an arrow that folds its output; `f` (`C-c a f`) folds or unfolds all.
- `C-c a r` brings back an earlier agent session of this run.
- The mode line shows "N agents need you" while agents wait for an answer.

## Agents in terminals

`C-c a t` starts a coding agent in a Vyne terminal, in this project, with the Board's MCP
server set up. `C-c a o` shows the terminal of an agent (the Board's Agents screen asks for
one with `t`). `C-c b b`, `C-c b n` and `C-c b k` dock the Board, Needs You and Knowledge
panels below the text of the window; press them again to take the panel away.

## What is left out

The panel updates once a second while it is shown (changed files are read again then too);
the sessions list likewise. There is no redo for an undone agent turn. One worktree per
agent and links to cards belong to the Board.
