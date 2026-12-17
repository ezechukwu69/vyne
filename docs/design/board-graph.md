# Vyne Board, rewritten: design (M55)

Written 2026-12-17, for the owner to see before anything is built. It goes with
[the plan](../board/graph-plan.md), and replaces [the kanban's design](board.md) when M56 cuts
over. It follows the [design scheme](design-scheme.md): text first, keyboard first, faces rather
than colours, and colour never the only signal (every status has a glyph and a word). The parts
come from the UI toolkit: `ui-card`, `ui-chip`, `ui-keycaps`, `ui-row-button` and `ui-fill`. No new
face is added. Decisions marked **(chosen)** were made here and can be changed.

The screens are drawn on the owner's design canvas, which is kept privately like the rest. They
are on the **Agents** page, in the row under the kanban, at y 3080: `BoardNewTask.dc.html`,
`BoardGraph.dc.html` and `BoardAgents.dc.html`.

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

## 1. New task (`C-c b n`, from any buffer)

```
┌ New task · vyne ─────────────────────────── fields TAB S-TAB ┐ ┌ WHAT HAPPENS NEXT ─────────┐
│ TITLE        [Session restore█                             ] │ │ 1 a planner agent starts   │
│ DESCRIPTION  ┌──────────────────────────────────────────────┐│ │ 2 it proposes a graph: A   │
│              │ Restore the windows, buffers and workspaces… ││ │ 3 agents take ready nodes  │
│              └──────────────────────────────────────────────┘│ ├ AGENTS OUTLIVE VYNE ───────┤
│ CONTEXT · 4      C-c f file  C-c s selection  C-c l  C-c n   │ │ each under its own host    │
│  file       crates/vyne-core/src/editor/workspaces.rs  412 l │ ├ CAME FROM ─────────────────┤
│  selection  session.rs:18–64 fn snapshot(&self)         47 l │ │ s took session.rs's region │
│  link       docs/site/workspaces.md                          │ └────────────────────────────┘
│  note       Don't save buffers over ssh…                     │
│ PLANNER AGENT C-c p [Claude Code · opus ▾]  START THE PLAN [After I approve it ▾] │
│ [Create and plan] C-c C-c    [Cancel] C-c C-k               │
└──────────────────────────────────────────────────────────────┘
```

- It is a form in a `ui-card` and not a dialog, opened as the `*board: new task*` buffer.
  **(chosen)**
- Context is a list of rows, each with a kind chip. `C-c s` takes the region of the buffer you came
  from, with its file and lines. `C-c f` uses the project's file finder. `C-c l` takes a URL, or a
  file for a doc. `C-c n` opens a one-line note in the minibuffer. With focus in the context list,
  where nothing is typed, the same keys work without `C-c`. **(chosen)** Bare keys would type into
  the title and description.
- *Start the plan* is either *After I approve it* (the default) or *At once*.

## 2. The task graph (`RET` on a task)

```
 Session restore ⟳ running   9 nodes: 2 done, 1 running, 1 to review, …      ⎇ task/session-restore
 ↻ Reattached 2 agents that kept running while Vyne was closed (11:02 → 11:09). Nothing was lost.
┌ LAYER 1 ──────── LAYER 2 ───────────── LAYER 3 ─────────────── LAYER 4 ──────────┐┌ NODE 3 ─────────────┐
│ ✓ Snapshot fmt ─┬─ ✓ Save on quit ───┬─ ◆ Restore on start ┄┬┄ ○ Docs page       ││ Serializer          │
│                 ├━ ⟳[Serializer]━━━━━┿━┄ ○ Scheme API ┄┄┄┄┄┄┴┄ ○ Check: round trip││ ⟳ running ↻         │
│                 │                    └─ ⏸ Window layout                          ││ steps …             │
│                 └─ ✖ Restore terminals                                           ││ PEEK (6 rows, live) │
│ ○ pending ◇ ready ⟳ running ⏸ blocked ◆ needs review ✓ done ✖ failed              ││ o open  K kill…     │
└──────────────────────────────────────────────────────────────────────────────────┘└─────────────────────┘
 h l along edges  j k in layer  RET detail  a accept  b send back  r retry  + = node, edge  v outline
```

- **Layers run left to right** in dependency order **(chosen)**: each column is a layer of
  the longest-path layering, so everything a node needs is to its left. Within a layer, nodes are
  ordered to cut crossings. The layout is Rust in `board-core`, and Scheme draws it.
- A node is a `ui-card` 190 wide and 2 lines tall: the status chip and the title, then the agent
  and its live state. The focused node has an `accent` border and a `menu-selected` ground.
- **Edges**: an edge from a done node is solid `subtle`. One that still waits is dashed. The
  edges of the focused node are `accent` and thicker. In the terminal, edges are box-drawing
  characters routed on the same grid. **(chosen)**
- `h` and `l` move along edges, to what the node needs and to what needs it (with a choice
  when there are several). `j` and `k` move within a layer. `v` switches to the **outline**: one
  row per node in dependency order, with `needs: 1, 2` written out. It is for narrow terminals and
  screen readers. **(chosen)**
- **Node detail** is a panel on the right, about 30% wide: the kind, the attempt, the status, the
  agent, the run (host pid, how long it has been up, `↻` if reattached), the worktree and branch,
  what the node needs and what needs it, its steps, and a **peek**: the last 6 rows of the agent's
  screen, live. `SPC` makes the peek bigger and `o` opens the agent's terminal.
- **A proposed plan** draws the same graph with every node `○` and a banner: `Plan proposed by
  Claude Code: A approve · e edit · R ask again (with a note)`.
- **Needs review** shows the diff's size (`+212 −18`) on the node. `RET` opens its diff in the
  review view that exists, and `a` accepts, `b` sends back with a note.
- **Banner**: after a restart, a line in `info` says how many agents were reattached, lost or
  orphaned. It stays until the next change. **(chosen)**

## 3. Agents (`C-c b a`)

```
 Agents   3 live · 1 asked you · 1 orphan · 2 ended
 State              Agent        Task · node                         Host       Up   Now
▶⟳ working ↻        Claude Code  session restore · serializer        pid 48211  23 m running tests
 ? asked you ↻      Gemini CLI   session restore · window layout     pid 48390  19 m "Keep split sizes…"
 ◌ thinking         Codex        test runner · plan                  pid 49102   2 m planner · reading 6 files
 ⚠ orphan           Claude Code  no node: store restored             pid 41877   3 h a adopt  K kill…
 ✓ exited 0         Codex        session restore · snapshot format   ended            completed
 ✖ exited 1         Claude Code  session restore · restore terminals ended            r restart  x dismiss
┌ PEEK · serializer  RET open its terminal ┐┌ WHEN VYNE WAS KILLED AT 11:02 ─────┐
│ ⏺ Bash(cargo test -p vyne-core session)  ││ ↻ 2 reattached  ⚠ 1 orphan  ○ 0 lost│
└──────────────────────────────────────────┘└────────────────────────────────────┘
 RET open terminal  SPC peek  g go to node  K kill (asks first)  r restart  a adopt  x dismiss
```

- It is a table in the style of the agent sessions list, so the board's agents and the ACP
  panel's sessions look alike. **(chosen)**
- The *Now* column is the live state: the agent's `report_status`, its question, or what its
  hooks say.
- An **orphan** is a host with no node, for example after the store was restored. It is drawn
  in `error` with *adopt* and *kill*.
- **The mode line** shows `● 3 agents · 2 need you` in any buffer (a question and a review). It turns `warning` when
  something needs you, and `C-c b a` opens this list.

## In the terminal client

All three screens are the same Scheme, so the terminal client draws them with the same
faces. Edges are box-drawing characters (`─ │ ┬ ┴ ├ ┤ ┄`), and cards are boxes. The peek is the
same text. Nothing on these screens needs the window.
