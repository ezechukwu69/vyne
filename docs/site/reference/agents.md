<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: agents

## `acp-agents`

```scheme
(acp-agents)
```

Return the agents that can be started, as rows of text: the name, the program, its arguments, yes or no for whether version 2 is asked for, and yes or no for whether the program is found on the PATH.

Example:

```scheme
(map car (acp-agents))
```

## `acp-answer!`

```scheme
(acp-answer! session ask answer)
```

Answer a question the agent put: answer is "once", "always" (for a command, until the session ends) or "deny". Nothing is done to a file or run until it is allowed.

Example:

```scheme
(acp-answer! 1 3 "once")
```

## `acp-cancel!`

```scheme
(acp-cancel! session)
```

Ask the agent to stop what it is doing this turn. The session stays.

Example:

```scheme
(acp-cancel! 1)
```

## `acp-cancel-tool!`

```scheme
(acp-cancel-tool! session tool)
```

Ask the agent to cancel one tool call (version 2 only; an error says so on version 1).

Example:

```scheme
(acp-cancel-tool! 1 "call-1")
```

## `acp-decide!`

```scheme
(acp-decide! session ask file hunk accept)
```

Accept (#t) or reject (#f) one hunk of a proposed edit. When every hunk is decided the agent is told, and only the accepted hunks are written.

Example:

```scheme
(acp-decide! 1 3 0 0 #t)
```

## `acp-define-agent!`

```scheme
(acp-define-agent! name command args v2)
```

Add an ACP agent that can be started, or replace the one of this name: its program, its arguments (a list of texts) and whether protocol version 2 is asked for (#t) or only version 1 (#f). Returns the name.

Example:

```scheme
(acp-define-agent! "mine" "my-agent" (list "--acp") #t)
```

## `acp-login!`

```scheme
(acp-login! session method)
```

Sign in to the agent with one of the methods it offers.

Example:

```scheme
(acp-login! 1 "oauth")
```

## `acp-logout!`

```scheme
(acp-logout! session)
```

Sign out of the agent (version 2 only).

Example:

```scheme
(acp-logout! 1)
```

## `acp-overlay!`

```scheme
(acp-overlay! session buffers)
```

Give the agent the unsaved text of open files to read in place of the disk: a list of lists of a whole path and the text.

Example:

```scheme
(acp-overlay! 1 (list (list "/home/ada/work/a.rs" "fn main() {}")))
```

## `acp-prompt!`

```scheme
(acp-prompt! session text attachments)
```

Send the agent a prompt. Attachments are lists of a file's path and its text. Returns at once; the answer arrives in the session's state.

Example:

```scheme
(acp-prompt! 1 "Fix the failing test" (list))
```

## `acp-read-file`

```scheme
(acp-read-file path)
```

Return the text of the file at the whole path, to mention it to an agent: an error if it is not text or is over 200,000 bytes.

Example:

```scheme
(acp-read-file "/home/ada/work/a.rs")
```

## `acp-resume!`

```scheme
(acp-resume! session saved)
```

Load or resume an earlier session of the agent by its identifier, as the version of the connection does it.

Example:

```scheme
(acp-resume! 1 "sess-1")
```

## `acp-revision`

```scheme
(acp-revision session)
```

Return how many times the state of this agent session has changed, to see whether to draw it again.

Example:

```scheme
(acp-revision 1)
```

## `acp-sessions`

```scheme
(acp-sessions)
```

Return the agent sessions as rows of text: the number, the agent, the protocol version, the state (starting, idle, running, needs-you or ended), the folder, how many files it changed, the question it waits on, why it ended, how many seconds ago it was started, and the host it runs on ("" for this machine).

Example:

```scheme
(length (acp-sessions))
```

## `acp-set-config!`

```scheme
(acp-set-config! session option value)
```

Set an option of the session, such as the model or the mode, to one of its choices.

Example:

```scheme
(acp-set-config! 1 "model" "opus")
```

## `acp-set-v2!`

```scheme
(acp-set-v2! name v2)
```

Set whether ACP version 2 is asked for when the agent of this name is started. An agent that only speaks version 1 is served as version 1 either way.

Example:

```scheme
(acp-set-v2! "Claude" #f)
```

## `acp-snapshot`

```scheme
(acp-snapshot session)
```

Return all that the panel of an agent session shows as rows of text whose first cell says what the row is: meta, msg, tool, change, note, plan, ask, hunk, config, choice or auth. See agent.scm for the cells of each.

Example:

```scheme
(length (acp-snapshot 1))
```

## `acp-start!`

```scheme
(acp-start! name folder)
```

Start the agent of this name with the whole path of a folder as its project, and open a session in it. It waits for the agent, so call it from a task. Returns the session's number, or an error that says why the agent did not start, including the versions asked and offered when they do not meet.

Example:

```scheme
(acp-start! "Claude" "/home/ada/work")
```

## `acp-start-on!`

```scheme
(acp-start-on! name folder host)
```

Start the agent of this name on another machine: host is ssh:name or tailscale:name (a plain name is ssh), and folder is a path there (~ is its home). Its program is run over ssh with no terminal, after checking it is installed there; the files it reads and writes and the commands it runs are those of that machine. A host may name the user, user@name. If the host asks for a password, a passphrase or whether to trust its key, the user is asked in a prompt that shows dots, once for the shared connection that every later call uses. It connects and waits, so call it from a task. Returns the session's number, or an error that says why, such as that the host could not be reached or refused the login.

Example:

```scheme
(acp-start-on! "Claude" "~/work" "ssh:devbox")
```

## `acp-stop!`

```scheme
(acp-stop! session)
```

End an agent session and its process. What it was doing is lost, so ask the user first.

Example:

```scheme
(acp-stop! 1)
```

## `acp-take-changed!`

```scheme
(acp-take-changed! session)
```

The paths of the files an ACP v2 agent says it has changed itself since the last call: those of its completed tool calls. Vyne writes none of them.

Example:

```scheme
(acp-take-changed! 1)
```

## `acp-take-writes!`

```scheme
(acp-take-writes! session)
```

Return the edits the user accepted that are not in place yet, as rows of the write's number, the whole path and the whole new text, and forget them.

Example:

```scheme
(acp-take-writes! 1)
```

## `acp-write-to-disk!`

```scheme
(acp-write-to-disk! session write)
```

Write an accepted edit to its file, for a file no buffer holds, and tell the agent. Only inside the agent's project.

Example:

```scheme
(acp-write-to-disk! 1 4)
```

## `acp-wrote!`

```scheme
(acp-wrote! session write why)
```

Tell the agent that an accepted write was put in place, with an empty why, or that it was not, and why.

Example:

```scheme
(acp-wrote! 1 4 "")
```

## `agent-terminal-ended!`

```scheme
(agent-terminal-ended! tab gone)
```

Record that the agent terminal of this buffer name ended (gone is #f) or that its buffer is no longer open (gone is #t).

Example:

```scheme
(agent-terminal-ended! "*Claude Code*" #f)
```

## `agent-terminal-jump-asked`

```scheme
(agent-terminal-jump-asked)
```

Return, once, the name of the agent terminal that a Board window asked to jump to, as a list that is empty if none was asked.

Example:

```scheme
(agent-terminal-jump-asked)
```

## `agent-terminal-launch!`

```scheme
(agent-terminal-launch! title program args directory)
```

Queue a coding agent for a terminal: the program with its arguments (a list of texts), started in the folder at the whole path directory with the variable that tells \`vyne mcp\` the board session is of a Vyne terminal. Returns the name of the terminal's buffer; agent-terminal-take! gives what to start.

Example:

```scheme
(agent-terminal-launch! "Claude Code" "claude" (list) "/home/ada/work")
```

## `agent-terminal-launch-on!`

```scheme
(agent-terminal-launch-on! title program args directory host)
```

Queue a coding agent for a terminal that runs it on another machine: ssh -t host (or tailscale ssh) starts the program with its arguments in the folder there. A host of "" is this machine, as agent-terminal-launch!. Returns the name of the terminal's buffer, which names the host.

Example:

```scheme
(agent-terminal-launch-on! "Claude Code" "claude" (list) "~/work" "ssh:devbox")
```

## `agent-terminal-take!`

```scheme
(agent-terminal-take!)
```

Return the agent terminals that wait to be started, as rows of the buffer's name, the folder and the command, and forget them. Start each with start-terminal!.

Example:

```scheme
(agent-terminal-take!)
```

## `agent-terminal-wakes-take!`

```scheme
(agent-terminal-wakes-take!)
```

Return the text the Board's wake-up asked to type into agent terminals, as rows of the buffer's name and the text, and forget it.

Example:

```scheme
(agent-terminal-wakes-take!)
```

## `agent-terminals`

```scheme
(agent-terminals)
```

Return the terminals started for agents as rows of the buffer's name, its state (running, exited or gone) and the host it runs on ("" for this machine).

Example:

```scheme
(agent-terminals)
```

## `agent-undo!`

```scheme
(agent-undo! cx agent group command)
```

After the command ends, undo what agent-write! of the named agent did with the group number, in every buffer, or in none if a later change is in the way in one of them or it is read-only. Then run the command with the command-data "agent-undone" and either "done" and how many buffers changed, or "blocked" and the name of the buffer in the way.

Example:

```scheme
(agent-undo! cx "Claude" 1 "show-undone")
```

## `agent-write!`

```scheme
(agent-write! cx agent group path text command)
```

After the command ends, put text as the whole text of the open buffer of the file at the whole path, as a change of the named agent that undo takes back with the others of the same group number. Then run the command with the command-data "agent-wrote", the path, "done", "not-open" or "refused", and why. Nothing is saved.

Example:

```scheme
(agent-write! cx "Claude" 1 "/home/ada/work/a.rs" "fn main() {}" "show-wrote")
```

## `program-on-path?`

```scheme
(program-on-path? program)
```

Return whether a program of this name is found on the PATH Vyne runs with.

Example:

```scheme
(program-on-path? "claude")
```

## `remote-check!`

```scheme
(remote-check! host program)
```

Check that a program is installed on the host, as its login shell finds it. Returns nothing, or an error that says it is not, or why the host could not be reached. It connects, so call it from a task.

Example:

```scheme
(remote-check! "ssh:devbox" "claude")
```

## `remote-hosts`

```scheme
(remote-hosts)
```

Return the machines an agent can run on, as rows of the host as acp-start-on! takes it, a name and what it is: the hosts of ~/.ssh/config, then the tailnet's machines when the tailscale program is there (tailscale: for those with Tailscale SSH on, else ssh: to their MagicDNS name). It runs tailscale status, so call it from a task.

Example:

```scheme
(map car (remote-hosts))
```

## `remote-prepare!`

```scheme
(remote-prepare! host project folder clone carry branch)
```

Ready the folder on the host that an agent works in, for the project at the whole path here: with clone #t, a folder that is not there is cloned from the project's origin (or sent whole when it has none); a branch other than "" makes a new worktree beside the folder; carry #t brings the uncommitted work over, as uncommitted changes, to a new clone or worktree only. Commits the host has already are not sent again. Returns the folder the agent works in, the folder named with ~ made whole, and the new worktree's folder and branch ("" when none). It connects, so call it from a task.

Example:

```scheme
(remote-prepare! "ssh:devbox" "/home/ada/work" "~/work" #t #f "")
```

## `remote-unmake-worktree!`

```scheme
(remote-unmake-worktree! host root folder branch)
```

Take away a worktree made on the host, and its branch, as for an agent that did not start. Git's checks stay: a worktree with changes is kept, and the error says so.

Example:

```scheme
(remote-unmake-worktree! "ssh:devbox" "/home/ada/work" "/home/ada/work-wt/agent-x" "agent/x")
```
