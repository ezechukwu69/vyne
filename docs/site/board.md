# The Board

The Board is where coding agents work on a goal for you. It is a set of buffers in the
editor's own window. You never need the mouse.

You give a **goal**. One **master** agent (a terminal agent such as Claude Code or Codex)
plans it as a graph of **nodes**. You read the plan and approve it. Then Vyne starts a
**worker** for each node that is ready. Each worker has its own git worktree, on the branch
`task/<goal>/<node>`. When you accept a node, its work is merged into the goal's branch,
`task/<goal>`.

The Board's commands exist only in a build with the `board` feature, which is off by
default for now. Without it, none of the commands below is there.

## Opening the Board

| Key | Command | What it does |
|-----|---------|--------------|
| `C-c b t` | `board-goals` | The list of goals |
| `C-c b g` | `board-goal` | Pick a goal by name and open it |
| `C-c b n` | `board-new-goal` | The form for a new goal |
| `C-c b a` | `board-agents` | Every agent the Board started |
| `C-c b m` | `board-message-master` | Message a master |

Each opens in this window. With `C-u` first, it opens in another window.

From a shell, `vyne board` opens the list of goals in the running editor, and starts a
window if none runs. `vyne board --project FOLDER --goal NAME` opens one goal.
A link, `vyne://board/<project>/<goal>`, does the same. The project is its folder, or the
folder's name.

The start screen's **Board** tile shows the goals.

## The goals list

One row for each goal: its status, title, project, how many nodes are done, how many need
you, and whether its master runs. The list reads again every 5 seconds.

| Key | Does |
|-----|------|
| `j` `k` | Move to the next or earlier goal |
| `RET` | Open the goal |
| `n` | A new goal |
| `A` | Approve the plan the goal's master proposed |
| `R` | Start the master of a goal that is waiting for one |
| `D` | Drop the goal, after asking. Its branches and worktrees are kept |
| `W` | List the worktrees left behind, to remove them |
| `a` | The agents |
| `g` | Read the Board again |
| `?` | Every key, as a menu |

## Worktrees left behind

Each agent works in a git worktree under `.vyne/worktrees` in your project. Two of them go by
themselves: a node's when you accept it, and the master's when its goal is complete and its
agent has ended. The others stay until you remove them.

`W` in the goals list, or `M-x board-worktrees`, lists those that nothing needs any more, in
every project: of goals dropped or completed, and of nodes done or removed. One that an agent
still runs in is not listed. Each row says what the worktree holds: *clean*, *uncommitted
changes*, or how many commits were not merged into the goal's branch. The box below shows the
one at the cursor in full.

| Key | Does |
|-----|------|
| `j` `k` | Move to the next or earlier worktree |
| `m` `RET` | Choose it, or leave it out again |
| `a` | Choose every *clean* one, or none |
| `x` | Remove the chosen ones, or the one at the cursor, after asking |
| `g` | Read the list again |

Branches are always kept, so commits that were not merged are still on them. A worktree with
uncommitted or new files is kept: the message says why, and the box names it until your next
move. Files that git ignores, such as build output, go with the worktree.

## A new goal

`n` in the list, or `C-c b n`, opens a form. If you came from a file, the project is that
file's project.

- **Title** and **Description**. `TAB` and `M-TAB` move between the fields.
- **Context**: what the master should know. Add a file, the selection you came from, a
  link, or a note. `x` takes out the item at the cursor.
- **Master agent**: Claude Code, Codex or OpenCode.
- **Start the plan**: *After I approve it* or *At once*.
- **Who accepts nodes**: *The master if unmarked* or *Me, every node*. See
  [Who accepts a node](#who-accepts-a-node).

| Key | Does |
|-----|------|
| `C-c C-c` | Make the goal and start its master |
| `C-c C-k` | Leave without making it |
| `C-c f` | Add a file |
| `C-c s` | Add the selection you came from |
| `C-c l` | Add a link |
| `C-c n` | Add a note |
| `C-c p` | Choose the next master agent |
| `C-c w` | Let every node wait for your review, or only those marked for it |
| `f` `s` `l` `n` `p` `w` `x` | The same, and remove, when the cursor is in the context list rather than a field |

The goal needs a title and a project. The goal's screen opens at once and fills in when
the master has started. If the master cannot start, you are told why; `R` starts it again.

## The goal screen

Open it with `RET` on a goal, or `C-c b g`. It reads the chat every 2 seconds and the rest every 6. It has:

- A **header**: the goal's name and status, a count of its nodes (done, running, to
  review, with the master, blocked), and its branch. *To review* are those that wait for you.
- When the plan waits for you, a line **Plan proposed by the master**. Press `A` to
  approve it, or `b` to ask the master again, with a note.
- The **master panel** at the left. It shows whether the master runs, how long it has,
  and a **timeline**, newest first: decisions the master made, what you did, messages,
  merges, conflicts, overlaps of files, and runs starting and ending. The panel keeps its
  width; an event too long for it ends in …, and `t` shows the whole timeline in full.
- The **graph** at the right: each node is a box, joined to the nodes it needs by lines.
  A node shows its status and, when a worker runs, the agent and what it does now.
  One that will stop for you when it is done says *◆ you review*, in a proposed plan too.
  The node in focus is highlighted.
- The **agents** below: the master, then each running worker, with its node, its state and
  what it does now.
- The **chat** with the master, beside the agents, or under them in a narrow window. See
  [The chat with the master](#the-chat-with-the-master).

`v` swaps the graph for an **outline**: one row for each node, in the order it can be
done, with what it needs.

Everything fits the window the goal is shown in. The timeline shows as many entries as its
panel holds and says how many are newer or older; press `TAB` to give it the keys, and `j`
and `k` scroll it (`TAB` again gives them back to the graph). Cards are as wide as the
panel's share for a layer, and a long title takes two lines. A graph wider or taller than its
panel scrolls to keep the node in focus in view, and its title says how many layers are left
or right of what shows and how many rows are above or below. Under the graph, the node in
focus is written out whole: its title, its status and its worker. At the foot are the
few keys that fit what is in focus; `?` shows them all. In a short window the agents are one line
and the chat is only in its own buffer (`c`).

A node's status is one of: pending, ready, running, blocked, needs review, done, failed,
removed. A node that you (`D`) or the master takes out of the graph is removed: it is not drawn, holds up no
other node and does not count toward the goal's status; the timeline says why it went.
A goal is also planning, plan proposed, or needs you.

`?` opens a [menu](menus.md) of every key of the screen, in groups. A key runs its action on the
node in focus. What cannot be done to it now is muted, with why beside it; its key says why and
leaves the menu open. The goals list, the agents screen and the large chat have the same menu.

| Key | Does |
|-----|------|
| `?` | Every key, as a menu |
| `h` `l` | Go to a node the node in focus needs, or one that needs it |
| `j` `k` | Go to the next or earlier node in the layer; with the timeline's keys, scroll it |
| `TAB` | Give the keys to the master's timeline, or back to the graph |
| `RET` | Show the node: its detail, handoff, review note and changes; with the keys on the timeline, the whole timeline |
| `t` | Show the whole timeline, each event in full (the card cuts long ones with …) |
| `SPC` | Peek at the worker's screen: its last 40 rows |
| `o` | Open the agent's own terminal |
| `v` | Graph or outline |
| `i` | Type to the master in the chat |
| `c` | Open the chat large, in a buffer of its own |
| `PageUp` `PageDown` | Scroll the chat (the wheel does too) |
| `G` | Go to the chat's newest text, and follow it |
| `m` | Message the worker of the node, or the master if none runs |
| `M` | Message the master from the minibuffer |
| `a` | Accept the node |
| `b` | Send the node back to its worker, with a note |
| `w` | Mark the node to wait for your review, or let the master accept it; on a proposed node too |
| `W` | The same for every node of the goal, those to come too |
| `r` | Retry the node |
| `p` | Pause the worker, or resume it |
| `K` | Stop the worker, after asking |
| `A` | Approve the plan |
| `H` | Hold the master, or let it go |
| `R` | Start the master again |
| `P` | Ask the master to plan the node again |
| `F` | Ask the master to fix the node's merge conflict |
| `e` | Change the node's title, then who accepts it |
| `+` | Add a node, which needs the node in focus |
| `=` | Make the node need another node |
| `-` | Take a node out of what the node needs |
| `D` | Remove the node, after asking |
| `g` | Read again |

`D` asks before it removes a node: it names the node, says whether a worker is stopped, and which
nodes can start without it. The node's branch and worktree are kept. A done node cannot be removed,
as its work is merged, nor can the goal's plan; drop the goal (`D` in the list) for that.

When the master is held, workers go on and nothing new starts. `RET` and `SPC` show their
text in a buffer of its own, `*board: node*` and `*board: peek*`.

## The agents screen

`a` in the list, or `C-c b a`. One row for each agent: its state, the agent, its goal and
node, how long it has run, and what it does now. Masters come first, then live workers,
then ended ones. The last rows of the screen of the agent at the cursor show in a panel.

An **orphan** is an agent still running that no node owns. It is marked with a warning.

| Key | Does |
|-----|------|
| `j` `k` | Move |
| `RET` | Open the agent's terminal |
| `SPC` | Peek at its screen |
| `m` | Message it |
| `p` | Pause it, or resume it |
| `g` | Go to its node in the goal screen |
| `K` | Stop it, after asking. On an orphan, kill it |
| `r` | Start it again |
| `x` | Take an ended agent out of the list |
| `a` | Adopt an orphan onto a node of its own |
| `?` | Every key, as a menu |

## The chat with the master

The chat shows what the master says, what you said to it, and the goal's major actions: plans,
workers started, nodes accepted, sent back, merged or failed, questions, conflicts, and the goal
done. It does not list every message or tool. While the master works, only the latest of what it
says is kept; the next replaces it. A summary stays on top, and `t` still shows every event.

Press `i` (or click the field) and type: `RET` sends to the master, `ESC` or `TAB` leaves the field
and keeps what you typed. Your message says *waits to be read* until it is typed in to the master. While
the master waits at a dialog, such as Claude Code's trust or permission prompt, messages to it
wait, so that none answers the dialog: `o` opens its terminal, where you answer it.
If the window has no room for the chat, `i` opens it large.

The chat follows its end. Scroll up and it stays where you are, says when there is newer text,
and `G` goes back. In the large chat (`*NAME · chat*`), `j` and `k` scroll a line, `o` opens the
master's terminal and `c` goes back to the goal.

The master's text appears when each of its messages is finished, not word by word: it is read
from the transcript its agent writes on this machine. With Claude Code this needs nothing
installed. With OpenCode it is read from the database it keeps its sessions in, and needs nothing
installed either. Codex does not let Vyne choose its session, so its words show only with Vyne's hooks in
Codex (`vyne integrations install`). Without the words, the chat has the major actions, your messages,
the steps the master reported, its status and the last rows of its screen, and says why; `o` opens
the terminal. Vyne keeps no copy of the transcript, and leaves
out the agent's thinking and its tools' input and output.

### Remote Control of the master

A Claude Code master can be driven from [claude.ai/code](https://claude.ai/code) or the Claude
mobile app, with Claude Code's own Remote Control. It is off until you turn it on, since it makes
the session reachable through your claude.ai account.

- `C c` on the goal's screen turns it on, under the goal's name. A line under the header then has the
  link: `C y` copies it, `C o` opens it, `C s` shows it in full. A window too short for the line
  says "remote on" beside the goal's status.
- `C c` again opens Claude Code's panel in the master's terminal. Choose *Disconnect this session*
  there: Claude Code has no other way to turn it off.
- `M-x board-remote-control` starts every new master with it.

A master that had it has it again when it is started again or replaced (`R`). Replaced, it is a new
session with a new link.

It needs a claude.ai login in Claude Code (`/login`), not an API key, and on a Team or Enterprise
plan an owner must allow it. When it cannot be turned on, the line shows Claude Code's reason. The
first time, Claude Code may ask you to confirm in the master's terminal (`o`). Nothing is typed
while the master waits at a question of its own. Codex and OpenCode have no such
Remote Control.

What you type there is you speaking to the master, and shows in the chat as your words. The link is
shown on the goal's screen only: Vyne does not keep it in the board's database or its events, and
agents are not told it. Claude Code prints it in the master's terminal too, whose recording, the one
`o` replays, is in a folder that only your account can open.

### Hooks and tools

Claude Code agents that the Board starts are given its hooks and tools as they start, from the
Vyne that runs the Board. They need no `vyne integrations install`, and your settings are not
changed. If you did install, your own hooks still run in those agents, and each event counts
once; sessions you start yourself work as before.

Codex agents are given the tools only. Codex asks you to trust every new hook before it starts,
which an agent working alone cannot answer. For Codex's hooks, run `vyne integrations install
--agent codex` and trust them with `/hooks`.

OpenCode agents are given the tools too, added to your own OpenCode configuration for that run
(through `OPENCODE_CONFIG_CONTENT`; one you set yourself is kept, if it is plain JSON). It uses the
model you set in OpenCode, unless the node names one. OpenCode has no hooks, so Vyne starts it with
its own server on, on this computer only (127.0.0.1) and behind a password made for that run, and
reads from it whether the agent works, waits at its prompt or waits for your answer. Nothing is
shared or published.

#### OpenCode beside Claude Code

Checked with OpenCode 1.19.6. Another version has live state if it is 1.19 or a later 1.x. An
older one, or OpenCode 2, runs as a master or worker without it: the chat says so, what it does is
read from its screen, and a master started again begins a new session.

| | OpenCode | |
|---|---|---|
| Master of a goal, worker on a node | Works | |
| Worker on another machine | Works | `opencode` must be installed there |
| The master's words in its chat | Works | A message at a time, as with Claude Code |
| A master started again goes on with its session | Works | A new one if its session is gone; `R` always starts a new one |
| Working, waiting for you, at its prompt | Works | From its server; a subagent's question counts too |
| Messages wait while it asks you something | Works | |
| The board's tools, for that run alone | Works | Your own configuration files are not written |
| Pause, resume, stop, `y`, notifications | Works | The same for every agent |
| Model of a node or a card | Works | `provider/model`, as `opencode models` lists them |
| A card outside goals starts an agent | Works | In a new tab each time: without hooks an idle one is not used again |
| The steps of sessions you start yourself | Missing | OpenCode takes hooks only as a plugin, which it installs from the network before it starts. With `vyne integrations install --agent opencode` it has the board's tools and reports its steps itself |
| Remote Control | Not possible | It is Claude Code's own. OpenCode's `opencode web` and session sharing are other things, and Vyne turns neither on |

To try another build beside the installed one, see
[a second instance](running.md#a-second-instance).

## Talking to agents

`m` sends a one-line message. On the master panel it goes to the master; otherwise to the
worker of the node in focus. `M` and `C-c b m` always go to the master. `C-c b m` works from
any buffer: in a goal's buffer it picks that goal, otherwise you choose one.

`o` opens the agent's own terminal. What it showed is replayed, and your keys go to it.
Leaving it leaves the agent running.

Only the master has a chat. With a worker, a message is one line, `y` answers what it asked, and its own terminal is for anything longer.

## Accepting, retrying and stopping

When a worker is done, its node is **needs review**. The goal's master checks it and accepts it
or sends it back, unless it waits for you (below). You can act on any of them:

- `a` **accept**: its work is merged into the goal's branch, and its worker, if it is
  still open, is stopped. If the merge conflicts, the
  node is blocked. `F` asks the master to have a worker fix it.
- `b` **send back**, with a note: the node goes to its worker again with your note.
- `r` **retry** a failed or blocked node. If its worker is still running (one that asked
  something and then sat idle, for one), `r` stops that worker first, as `K` does, and its
  worktree is kept. A new worker then starts on the node.
- `K` **stop** a worker. Its node fails; `r` retries it.

### Who accepts a node

The master accepts a finished node, and what needs it then starts. A node **marked for your
review** waits for you instead: nothing that needs it starts before you accept it, and the master's
verdict is shown as a recommendation. So what is marked is what stops for you once the plan is
approved. Look for *◆ you review* in the graph before you press `A`; `RET` on a node says who
accepts it, and why.

- `w` marks the node in focus or takes the mark off, `W` every node of the goal. `C-c w` in the New
  goal form marks every node the goal will have.
- The master is told to mark the node before any step that leaves this machine or cannot be undone:
  a push, a deploy, a migration, deleting data. It is an agent's judgement, so check it. It cannot
  take a mark off, remove a marked node, or let another node stop waiting on one.
- `M-x board-who-accepts` says who accepts the nodes that are *not* marked: the master (until you
  choose), the master but for paths you name, or you. A marked node waits for you whatever it says.
- While the master is held or paused, or none runs, finished nodes wait for you.

A node that waits for the master is not counted as needing you, and sends no notification. When
the master sits at its prompt with nodes to look at, Vyne tells it so.

Goals made before there were marks go on as they were: all their unfinished nodes, and those they
get later, are marked for your review, unless you had let the master accept. `W` lets the master
accept them.

Agents run under their own host process, so they go on if you quit Vyne. When you come
back, the Board finds them again.

## Notifications and the mode line

Vyne shows a desktop notification when a master or an agent needs you, and once when a goal
is done. Clicking one opens the goal. On macOS this is the system's notification; on
Linux it goes through `notify-send`, and clicking needs notify-send 0.7.10 or newer. `M-x
board-notifications` turns them on or off. They never take the keyboard.

The mode line shows a count while the Board is in use, such as `● master + 3 workers · 1
need you`. `C-c b t` is shown beside it.

## Agents on other machines

A node's worker can run on another machine, over ssh. `M-x board-agents-run-on` asks for the
host (such as `ssh:devbox`, or `local` for this machine) and the folder there that holds your
projects. Then:

- The project is cloned there, into the *Agents run on* folder, by its folder name.
- This build of Vyne is installed there.
- `vyne agent-host` runs the agent, so it goes on if Vyne quits.

- A worker there works in a worktree of its own, on the node's branch, as here. Accepting
  its node brings that branch here (committing what it left uncommitted) and merges it.
- You peek at it, open it with `o`, message it and stop it as one here: its socket is
  forwarded here over ssh.
- Vyne checks it every 10 seconds over ssh, without holding up anything else. One whose
  machine has not answered for 5 minutes is marked lost, and its place goes to the next node.

The master always runs on this machine.

## Settings

| Setting | What it is |
|---------|------------|
| Master agent | The master a new goal's form starts with: `M-x board-master-agent` |
| Who accepts nodes | Those not marked for your review: the master (the default), the master but for nodes touching paths you name, or you: `M-x board-who-accepts`. See [Who accepts a node](#who-accepts-a-node) |
| Remote Control | Start new Claude Code masters with it, or not (the default): `M-x board-remote-control`. See [Remote Control of the master](#remote-control-of-the-master) |
| Agents run on | The host (and folder) where workers run, instead of this machine: `M-x board-agents-run-on` |
| Notifications | On or off: `M-x board-notifications` |

