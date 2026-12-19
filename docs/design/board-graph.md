# Vyne Board, rewritten: design (M56)

Written 2026-12-17, for the owner to see before anything is built. It goes with
[the plan](../board/graph-plan.md), and replaces [the kanban's design](board.md) when M56 cuts
over. It follows the [design scheme](design-scheme.md): text first, keyboard first, faces rather
than colours, and colour never the only signal (every status has a glyph and a word). The parts
come from the UI toolkit: `ui-card`, `ui-chip`, `ui-keycaps`, `ui-row-button` and `ui-fill`. No new
face is added. Decisions marked **(chosen)** were made here and can be changed.

The screens are drawn on the owner's design canvas, which is kept privately like the rest. They
are on the **Agents** page, in the row under the kanban, at y 3080: `BoardNewTask.dc.html`,
`BoardGraph.dc.html` (the goal, its master and the swarm) and `BoardAgents.dc.html`.

## Two rules for every screen (asked for by the owner)

1. **In the editor, as buffers.** Every screen is a buffer in the editor's own window: there is no
   Board window. The canvases show it in the tab line beside a code buffer (`session.rs`,
   `*goal: session restore*`). It opens in the current window, splits like any buffer, and is found
   with `C-x b`. `vyne board` and the launcher entry open the buffer in the running editor.
2. **The keyboard always works.** Every element can be reached and used from the keyboard at all
   times. Every action has a key drawn as a keycap. Focus is always visible and never lost to a live
   update. There are no modal dialogs, and `C-g` always cancels. The global editor keys stay
   available. The mouse is optional.

## Statuses: a glyph, a word and a face **(chosen)**

| Status | Chip | Face |
|---|---|---|
| pending | `○ pending` | `subtle` |
| ready | `◇ ready` | `type` |
| running | `⟳ running` | `info` |
| blocked | `⏸ blocked` | `warning` |
| needs review | `◆ needs review` | `keyword` |
| done | `✓ done` | `success` |
| failed | `✖ failed` | `error` |

The agent's live state is a second, muted line under a node's title (for example `Claude Code ·
running tests`). When the agent waits on the user, that line takes the node's face. A run that
Vyne reattached after a restart has a `↻` chip.

## 1. New goal (`C-c b n`, from any buffer)

```
┌ New goal · vyne ─────────────────────────── fields TAB S-TAB ┐ ┌ WHAT HAPPENS NEXT ─────────┐
│ TITLE        [Session restore█                             ] │ │ 1 a master agent plans     │
│ DESCRIPTION  ┌──────────────────────────────────────────────┐│ │ 2 you approve the graph: A │
│              │ Restore the windows, buffers and workspaces… ││ │ 3 it runs the swarm; m     │
│              └──────────────────────────────────────────────┘│ ├ AGENTS OUTLIVE VYNE ───────┤
│ CONTEXT · 4      C-c f file  C-c s selection  C-c l  C-c n   │ │ each under its own host    │
│  file       crates/vyne-core/src/editor/workspaces.rs  412 l │ ├ CAME FROM ─────────────────┤
│  selection  session.rs:18–64 fn snapshot(&self)         47 l │ │ s took session.rs's region │
│  link       docs/site/workspaces.md                          │ └────────────────────────────┘
│  note       Don't save buffers over ssh…                     │
│ MASTER AGENT C-c p  [Claude Code · opus ▾]  START THE PLAN [After I approve it ▾] │
│ [Create and plan] C-c C-c    [Cancel] C-c C-k               │
└──────────────────────────────────────────────────────────────┘
```

- It is a form in a `ui-card` and not a dialog, opened as the `*board: new goal*` buffer.
  **(chosen)**
- Context is a list of rows, each with a kind chip. `C-c s` takes the region of the buffer you came
  from, with its file and lines. `C-c f` uses the project's file finder. `C-c l` takes a URL, or a
  file for a doc. `C-c n` opens a one-line note in the minibuffer. With focus in the context list,
  where nothing is typed, the same keys work without `C-c`. **(chosen)** Bare keys would type into
  the title and description.
- *Start the plan* is either *After I approve it* (the default) or *At once*.

## 2. The goal: the master at the centre (`RET` on a goal)

The owner's main goal is "a single master to control everything and know what's happening". So
the master is the first thing on the screen, and the graph and the swarm sit around it.
**(chosen)**

```
 Session restore ⟳ running   10 nodes: 2 done, 2 running, 1 to review, …        ⎇ task/session-restore
┌◉ MASTER Claude Code · opus ↻ ─────┐┌ LAYER 1 ────── LAYER 2 ──────── LAYER 3 ──────── LAYER 4 ─────────┐
│ ⟳ watching 3 workers · up 1 h     ││ ✓ Snapshot ─┬─ ✓ Save on quit ─┬─ ◆ Restore on start ┄┬┄ ○ Docs page  │
│ 10 nodes  3 workers  1 needs you  ││             ├━ ⟳[Serializer]━━━┿━┄ ○ Scheme API ┄┄┄┄┄┄┴┄ ○ Check      │
│ TIMELINE (newest first)           ││             │                  └─ ⏸ Window layout ┄┄┄┄┄┄┄ ○ Migrate  │
│ 11:24 ⚑ Escalated to you: …       ││             └─ ◇ Restore terminals (attempt 2)                     │
│       why: it changes the format  │└────────────────────────────────────────────────────────────────────┘
│ 11:23 ✉ You → master: "…"         │ SWARM · 3 workers around the master
│ 11:22 ⇄ Overlap workspaces.rs →   │┌ ⟳ working Serializer ↻ ┐┌ ? asked Window layout ↻ ┐┌ ◇ starting Restore… ┐
│       messaged window layout      ││ files: session.rs, …   ││ files: layout.rs, ⇄ …  ││ note: folders only  │
│ 11:19 + New work → added node 10  ││ peek (3 rows, live)    ││ peek                   ││ peek                │
│ 11:15 ✖ Restore terminals → sent  ││ m msg p pause o K stop ││ RET answer  m  o       ││ m  o  K             │
│ 11:09 ↻ Vyne restarted: caught up │└────────────────────────┘└────────────────────────┘└─────────────────────┘
│ [m message the master…] o  H      │
└───────────────────────────────────┘
 M master  m message  h l edges  RET detail  a accept  b send back  p pause  H hold master  v outline
```

- **The master panel** (a `ui-card` about 30% wide, with an `accent` border) shows the master's
  agent and model, its live state, how long it has been up and `↻` if it was reattached. Below
  that are four counts: nodes, workers, what needs you, and events read. Then its **timeline**.
- **The timeline** is the master's event feed and its decisions, newest first. Each entry has a
  time, a glyph and face for its kind, what happened, and `→` what the master did, with a muted
  `why:` line from the decision's `reason`. The kinds are ✓ accepted, ✖ failed, ⚑ escalated,
  ⇄ overlap, + new work, ✉ message, ↻ restart, ◆ plan and ⏸ hold. `RET` on an entry goes to its
  node or worker. Messages show as one line each.
- **`m` messages the master** from anywhere on the screen. On a worker or a node, `m` messages
  that worker, and the master sees it in its feed. `o` opens the agent's own terminal. `H` holds
  the master: the panel turns `warning` and says *held: workers go on, nothing new starts*.
- **The graph**: layers run left to right in dependency order **(chosen)**, so everything a node
  needs is to its left. Within a layer, nodes are ordered to cut crossings. The layout is Rust in
  `board-core`, and Scheme draws it. A node is a `ui-card` 180 wide and 2 lines tall: the status
  chip and title, then the agent's live state, or the master's verdict when the node waits for
  review. A node the master added while the goal ran has a dashed border and *added by master*.
  An edge from a done node is solid `subtle`, and one that still waits is dashed. The focused
  node's edges are `accent`. In the terminal, edges are box-drawing characters on the same grid.
- **The swarm** has one card per live worker, under the graph. Each card shows the live state,
  the node, the agent, its pid and how long it has run, the **files it has touched** (a file
  another worker also touches is marked `⇄` in `error`), and a **peek** of the last rows of its
  screen, live. Its keys are on the card.
  *Since 2026-12-18 the cards are replaced by **AGENTS**: one row per agent (master first) with
  its state, node, kind and model, latest step and how long ago; `j k` choose, `RET` goes to its
  node, `o` its terminal, `m` a message. `T t`, `T g` and `T a` hide or show the timeline, the
  graph and the agents (the engine setting `goal_panels`).*
- **The chat with the master** *(2026-12-19; no canvas draws it: the composer and the labels are
  AgentPanel's, the frame BoardGraph's)* is beside the agents' list from 100 columns, under it in
  a narrower window with rows for both, and else only in its own buffer (`c`). From the top: the
  summary (nodes done, running, to review, blocked, what needs you); the text, oldest first, with
  `MASTER` and `YOU` in `ui-muted` over `ui-text`, and a major action as a glyph in its kind's
  face and muted words, two lines at most (whole in the large chat); one line of state, which
  says what is below when scrolled up; and the field. The field is there only while it is typed
  in, as a field takes every plain key. The chat needs 9 rows and leaves the graph 12; a window
  short of that gives up the gaps and all but a line of the keys first.
- `TAB` moves between the master, the graph and the swarm. In the graph, `h` and `l` move along
  edges and `j` and `k` move within a layer. `v` switches the graph to an **outline**: one row per
  node in dependency order, with `needs: 1, 2` written out, for narrow terminals and screen
  readers. **(chosen)**
- **A proposed plan** draws the same graph with every node `○` and a banner: `Plan proposed by the
  master: A approve · e edit · R ask again (with a note)`.
- **Needs review** shows the master's verdict on the node. `RET` opens the diff and the handoff
  in the review view that exists. `a` accepts and `b` sends back with a note.

## 3. Agents (`C-c b a`)

```
 Agents   master + 3 workers live · 1 needs you · 1 orphan · 2 ended
 State              Agent        Goal · node                         Host       Up   Now
◉⟳ watching ↻       Claude Code  session restore · master            pid 47990   1 h waiting on events · read 212
▶⟳ working ↻        Claude Code  session restore · serializer        pid 48211  23 m running tests
 ? asked you ↻      Gemini CLI   session restore · window layout     pid 48390  19 m "Keep split sizes…"
 ◇ starting         Claude Code  session restore · restore terminals pid 49102   4 s attempt 2 · reading context
 ⚠ orphan           Claude Code  no node: store restored             pid 41877   3 h a adopt  K kill…
 ✓ exited 0         Codex        session restore · snapshot format   ended            completed
 ✖ exited 1         Claude Code  session restore · restore terminals ended            r restart  x dismiss
┌ PEEK · serializer  RET open its terminal ┐┌ WHEN VYNE WAS KILLED AT 11:02 ─────┐
│ ⏺ Bash(cargo test -p vyne-core session)  ││ ↻ 3 reattached  ⚠ 1 orphan  ○ 0 lost│
└──────────────────────────────────────────┘└────────────────────────────────────┘
 RET open terminal  m message  p pause  SPC peek  g go to node  K kill (asks first)  r restart  a adopt  x dismiss
```

- The master's row comes first, marked `◉`. It is a table in the style of the agent sessions list, so the board's agents and the ACP
  panel's sessions look alike. **(chosen)**
- The *Now* column is the live state: the agent's `report_status`, its question, or what its
  hooks say.
- An **orphan** is a host with no node, for example after the store was restored. It is drawn
  in `error` with *adopt* and *kill*.
- **The mode line** shows `● master + 3 workers · 1 needs you` in any buffer. It turns `warning` when
  something needs you, and `C-c b a` opens this list.

## In the terminal client

All the screens are the same Scheme, so the terminal client draws them with the same
faces. Edges are box-drawing characters (`─ │ ┬ ┴ ├ ┤ ┄`), and cards are boxes. The peek is the
same text. Nothing on these screens needs the window.
