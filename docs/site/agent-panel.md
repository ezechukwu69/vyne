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

Every button of the panel can be clicked, or reached with `TAB` and pressed with `RET`.

## Agents

Claude, Codex and Gemini CLI are set up (they are started with `npx`, which needs Node).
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
so **undo takes the agent's whole turn back in one step** and its changes are marked as its
own. On version 2 an agent owns its files, so Vyne cannot split what it writes: you allow or
refuse its whole edit.

## What is left out

The panel updates once a second while it is shown; the sessions list likewise. Agents that
run in terminals, one worktree per agent, and links to cards belong to the Board.
