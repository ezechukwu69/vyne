# The Board

> **The Board window has been removed.** The board is being rebuilt as buffers in the
> editor's own window, around one master agent and the agents it starts. Until it is back,
> `vyne board`, `C-c v`, the start screen's Board controls and `vyne://board` links say so.
> The *Vyne Board* launcher entry, the menu-bar icon, import from the codebase, and the
> Rules screen's commands were removed too. The rest of this page describes the old window,
> for reference.

Vyne Board is a kanban of the work your coding agents do. `vyne board`, the **Vyne Board**
launcher entry, `C-c v` and the start screen's **Open Board** tile open it. Every screen
works from the keyboard and with the mouse.

## Lanes, columns and drafts

The Workflow screen has three lanes, **Plan**, **Build** and **Test**. Each has the columns
**Drafts**, Queued, Waiting for agent, Ongoing, Needs you, Completed and Failed. A card's
column is its state; Drafts, Completed and Failed are narrow until they hold the card in
focus (Drafts: until they hold any card).

A **draft** is a card that is not ready. No routing rule, no orchestrator and no agent sees
it: it is never assigned, offered or claimed. When it is ready, promote it: it joins the
queue, and the rules give it an agent as they do any new card. A draft can be given an agent
ahead (its menu's give to an agent): it stays a draft, and once promoted it goes straight to
that agent and model, not the rules'; if no session of it is running, the Board starts one (Claude Code or Codex). A
queued card that is not held can go back among the drafts; it loses its agent.

A queued card no rule gives an agent waits for the orchestrator, when it is on. When it is
off (as it is at first), any agent of the card's project may take it: `next_work` offers it,
and the agent that claims it has it. Claude Code is told so when it starts and with each of
your prompts in that project, as context, since it never asks the board by itself; that
prompt hook comes with `vyne integrations install` (run it again after updating Vyne).

A Claude Code or Codex in a Vyne terminal that waits at its prompt is reused: the Board types the next
card of its project into it, also after it finished others, and starts no new agent there. A
card with a model picked for it goes to a new agent, unless the idle one reported that exact
model. Reuse relies on the agent's hooks: run `vyne integrations install` for Claude Code,
and `vyne integrations install --agent codex` for Codex, then trust the two new hooks once
with `/hooks` in Codex, which skips them until you do. Vyne starts Codex with `--no-daemon`,
so a Codex you started before this is not reused, and neither is one on another host.

- `n` (or **New draft** in the right-click menu) asks for a title and makes a draft in the
  lane of the card in focus, in the project shown. With **All projects** shown, a draft
  needs a card in focus to know its project.
- `L` promotes the draft in focus; `H` puts the queued card in focus back among the drafts.

## Moving cards

Cards keep the order you give them.

| Keys | What it does |
|---|---|
| `K` / `J` | Move the card up or down its column; at the top or bottom, on into the lane above or below (its stage changes) |
| `H` | A queued card goes to Drafts |
| `L` | A draft is promoted to Queued |

With the mouse, **drag a card**. While you drag, a line shows where it lands: above the card
under the pointer, or at the end of a column. The column under the pointer is tinted green
if the card can land there and red if it cannot. A card can be dropped:

- in **Drafts** or **Queued** of any lane, which makes it a draft or queues it;
- in its own column, to reorder it, or in the same column of another lane.

A card in another column, such as Ongoing, keeps its column: its state is the agent's.
`p` in a card's panel puts it in plan, build or test from a menu, without carrying it across
the lanes. A card an agent holds keeps its stage. Moving a card to another stage queues it again with
no agent, because the rules that chose its agent go by its stage. A drag and the keys save
the same move.

## The mouse

| Where | Click | Double click | Right click |
|---|---|---|---|
| A card | Focus it | Open its panel | Its menu: open, promote or draft, put in a stage, attach, move, answer, retry, give to an agent, terminal, cancel, turn into a rule |
| A row of a list | Choose it | Press `RET` on it | The screen's menu |
| A lane's title | Fold or unfold it | | |
| A screen or project in the sidebar | Go to it (a click on the project shown shows all) | | |
| The project's name in the header | The project menu (`C-x p p`) | | |
| A tab (Rules, Deliverables) | Go to it | | |
| A key in the card's panel (retry, reassign, cancel, close…) | Press that key | | |
| **⋯ Actions** in the header | The screen's menu | | |
| Anywhere else | | | The screen's menu |

Each menu lists what the keys do there and presses the key of the item you choose; a click
outside a menu closes it. The wheel (or a trackpad) scrolls the lanes, both ways, and every
list.

## Agents on another machine

`s` in a card's panel starts its agent in a Vyne terminal. To start it on another machine
instead, set **Agents run on** in Settings to a host as the [agent picker](agent-panel.md#agents-on-another-machine)
takes one (`ssh:name`, `tailscale:name`, `user@name` or a name of your `~/.ssh/config`), and
**Projects there** to the folder there that projects go in (`~` if empty). The card's project
is cloned there by its folder's name, when it is not there yet, and the agent runs in it
over `ssh -t`. The agents the Board starts by itself for waiting cards go there too.

Each card can name its own host: `o` in a card's panel opens a menu of the machines, the
hosts of your `~/.ssh/config` and your tailnet's machines as the agent picker lists them, with
**default**, **local** (this machine) and **other…**, which types a host (`user@name` works),
and a deliverable has a **Runs on** field that its cards follow. Its **Agent**, **Model**
and **Runs on** are chosen from menus (`RET`), each with an item to type one instead. A card's own host beats its
deliverable's, which beats **Agents run on**; empty follows the next. The agents the Board
starts by itself for waiting cards go to the card's host too, and the panel's **Runs on**
line shows where.

The agent there is given the Board's tools, so it claims, reports and completes its card as
one here does. For that, Vyne installs its own build in `~/.vyne/bin/` on that host (on the
first start, and again when Vyne changes) and tunnels the Board to it over `ssh` for as long
as Vyne's server runs. A host of another OS or CPU needs a build for it in
`builds/<target triple>/vyne` in Vyne's data directory.

If the host asks for a password, a key's passphrase or whether to trust its key, Vyne asks
in the editor, in a prompt that shows dots, once for the shared connection the agent's
terminal then uses (kept 10 minutes after the last use). The Board's tools need a login that
asks nothing (a key or an agent): where there is none, or there is no build for the host,
`s` still starts the agent and says why it has no tools, and you move the card yourself.

## Attachments

A card or a draft can carry what its agent needs to read: screenshots and other pictures,
files, pieces of text and links. Its agent is given them with the card when it takes it,
pictures and files as paths it can open; a draft's wait with it until it is promoted.

- Drop files from the Finder on a card or on its open panel.
- Or press `A` in the panel (or choose **Attach…** in the card's right-click menu): **A
  picture or file…** opens the file picker, **A piece of text** and **A link** ask for one.
  Links must start with `http://` or `https://`.
- The panel lists them: pictures are shown, texts begin there, and a click opens a link
  in the browser or a file with its app. `✕` removes one.

A picture or file is copied into the project, in `.vyne/attachments`, so it stays when the
original goes; that folder holds a `.gitignore` that keeps the copies out of git. A project
Vyne has no folder for takes texts and links only. Attachments belong to their card's
project: no other project's agent is given them.

## Its look

The Board draws with Vyne's own settings, the ones editor windows use: the
`interface-font-family` (else `font-family`), the `interface-font-size` (else `font-size`),
the `line-height`, the `text-scale`, and the theme chosen for each appearance
(`theme-dark`, `theme-light`), from its faces `bg`, `surface`, `raised`, `menu-selected`,
`border`, `text`, `muted`, `subtle`, `accent`, `key`, `error`, `warning`, `info`,
`success`, `keyword`, `type`, `diff-added` and `diff-removed`. When you change a setting or
the theme, the Board follows. A face a theme does not give is Vyne Night's or Day's. See
[Themes and settings](themes.md).

## Projects stay apart

Each project's cards, drafts and import settings are its own: a project's cards move only
among its own, and the import settings (sources, depth, threshold, write-back) are kept per
project. An agent works only on cards of the project it started in (by `--project`, or by
its directory); an agent started outside every project is offered nothing. Shared-file
warnings compare a card only with the cards of its own project. Routing rules can be
global (`*`) or a project's; the orchestrator, its budget and the background-sync settings
are yours, for all projects.
