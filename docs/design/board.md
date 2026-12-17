# Vyne Board: design (M35, M36, M39, M40)

Written 2026-12-02 for the owner to see **before** anything is built. The plan was
approved on 2026-12-02. The design scheme has no board screen, so this follows
its principles: text first, keyboard first, one interface for asking (no dialogs), faces
not colours, and colour never the only signal. **Everything can be driven by the
keyboard** (asked for by the owner on 2026-12-02): every action has a key, shown as a
keycap, and focus is always visible; the pointer is optional. Sizes and faces are the scheme's; no new
colour is introduced. Decisions made here are marked **(chosen)** and can be changed.

The screens are drawn on the owner's design canvas (kept privately, like the design
itself): page **Agents**, row **Vyne Board**, beside the ACP agent screens they link to.
Icons there are stroke icons on a 24-unit grid, drawn in face colours, as the window
will draw them; the terminal client keeps its glyphs.

Sections 1 to 7 cover the Workflow screen, the detail panel, Needs You, Import review, the
start screen and the tray. The Agents, Deliverables, Rules, Knowledge, Projects and
Settings screens are designed with their milestones (M37 to M47), from the same parts.

The spec is [docs/board/CLAUDE.md](../board/CLAUDE.md). It rules out any chat surface:
the only text the user writes to an agent is an answer to its question, or a plan edit.

## 1. The Board window

```
┌──────────────┬───────────────────────────────────────────────────────────────────────┐
│ ◆ Vyne Board │ vyne ▾   Orchestrator ● VyneAcp idle   ● 3 sessions   ? 2 need you  ⏸ │
│              ├───────────────────────────────────────────────────────────────────────┤
│ PROJECTS     │ ▾ PLAN     Queued 1 │ Waiting 0 │ Ongoing 1   │ Needs you 1 │ Done 4 │✖0│
│ ● vyne       │            ┌───────┐             ┌─────────┐   ┌─────────┐            │
│   dotfiles   │            │ ...   │             │ ...     │   │ ...     │            │
│              │ ▾ BUILD    Queued 2 │ Waiting 1 │ Ongoing 3   │ Needs you 1 │ Done 9 │✖1│
│ Workflow   1 │            ...                                                         │
│ Deliverables2│ ▾ TEST     ...                                                         │
│ Agents     3 │                                                                       │
│ Rules      4 │                                         ┌ detail panel, 34% ─────────┐│
│ Knowledge  5 │                                         │                            ││
│ Import     6 │                                         └────────────────────────────┘│
│ Settings   7 ├───────────────────────────────────────────────────────────────────────┤
│              │ board: 14 cards · 3 sessions · synced 2 s ago                 message │
└──────────────┴───────────────────────────────────────────────────────────────────────┘
```

- **Sidebar** 200 px on `surface`, with a `border` line at its right. It holds projects
  (switch with `C-x p p`, as in the editor), then the seven screens of the spec, each with
  a number key `1` to `7` drawn as a keycap. **(chosen)**
- **Header** 40 px on `bg`: the project, the orchestrator's state, live sessions, the
  Needs You count and Pause sync, each a status label (20 px, `raised` with a `border`, 4 px
  corners) as on Vyne's status line. **(chosen)**
- **Message line** at the bottom, as in the editor, and the **command menu** in the
  editor's style for every choice (reassign, pick an agent, choose a rule). There are no
  dialogs. **(chosen)** Because `board-ui` must not depend on Vyne's crates, it draws its
  own menu with the same faces and sizes.

## 2. Workflow: three lanes, six columns

- The lanes Plan, Build and Test are stacked top to bottom, and each folds with `▾`/`▸`
  like a section in Git's status. Each lane's name has a word and a face: Plan `keyword`,
  Build `info`, Test `type`. **(chosen)**
- The columns are Queued · Waiting for agent · Ongoing · Needs you · Completed · Failed,
  the same in every lane, so they line up down the screen. Completed and Failed show only
  a count until opened (`o` on the column), which keeps the width for work in flight.
  **(chosen)**
- Each column's state is a symbol and a word as well as a face: `○` queued `muted`, `◌`
  waiting `subtle`, `⟳` ongoing `info`, `?` needs you `warning`, `✓` completed `success`,
  `✖` failed `error`.

### A card

```
╭──────────────────────────────────────╮
│ Wire the stdio MCP relay        ▲ 2  │   ▲ 2: two files overlap another claim
│ ⌂ claude-code · opus   R             │   ⌂ Vyne, ↗ external; R rule, O orchestrator, ✎ override
│ ⟳ step 4 of 7 · cargo test · 12 s    │   the latest step, and the heartbeat's age
╰──────────────────────────────────────╯
```

- 10 px corners on `raised` with a `border`; the chosen card has an `accent` border, like
  the focused tab. **(chosen)**
- A card that needs you has a 3 px `warning` bar at its left and the word "needs you", so
  that colour is not the only signal. **(chosen)**
- The agent·model chip is a status label. The source marker is a letter, never only a
  colour.
- Keys: arrows or `h j k l` move between cards, `RET` opens the detail panel, `/` filters
  the board through the command menu.

## 3. The detail panel

Opens at the right, 34% of the window, on `surface`, with a `border` line at its left.
`q` closes it. **(chosen)**

```
Build · Ongoing                                   q close
Wire the stdio MCP relay
⌂ claude-code · opus   R  rule "Rust in crates/board-*"   Why this agent? ▸

STEPS
 ✓ edit     crates/board-mcp/src/relay.rs          +84 −3
 ✓ command  cargo build -p vyne-cli
 ⟳ test     cargo test -p board-mcp               12 s
 ○ visual   (screenshot when it runs)

SOURCES
 PLAN.md:2374   crates/vyne-cli/src/main.rs:12        open in Vyne

[r] retry  [a] reassign  [u] turn into rule  [c] cancel
```

- Steps use the spec's kinds, each with an icon and a word. A visual step shows its
  screenshot inline, at the panel's width.
- "Why this agent?" unfolds the assignment: its source, reason, confidence and the
  alternatives, as rows.
- Source links are `file:line` and open in Vyne's main window.
- Actions are keycaps, as in the command menu.

## 4. Needs You

A card in Needs You shows the question in the panel with its answer box:

```
? claude-code asks · 3 min ago
Should the relay start the engine when none is running, or fail?
 1  start it in the background        (default in the spec)
 2  fail and tell the user
 ▌ or type an answer                                  RET send
```

- Choices are numbered keys; a free answer is one line, sent with `RET`. This is the
  "answer box" the spec allows, not a chat: there is no history of messages, only the
  question and its answer, which are kept on the card. **(chosen)**
- Desktop notifications use the same text, and open `vyne://board/<project>/<card>`.

## 5. Import review (M40)

*Removed 2026-12-17 with `board-import`: kept as history.*

```
IMPORT REVIEW · vyne · 41 found · 12 new · 3 changed · 1 gone
Accept everything above  [ 0.80 ]  ████████░░   a accept   r reject   e edit   m merge   s split

▾ [x] One vyne binary and the window shell            deliverable   0.92   new
    [x] fold vyne-gui into vyne                        plan item     0.90   PLAN.md:2280
    [x] headless subcommands load no GUI libraries     plan item     0.88   PLAN.md:2284
▾ [ ] M22 Kitty keyboard protocol                      deliverable   0.61   changed
    [ ] Kitty keyboard protocol                        plan item     0.61   PLAN.md:2257
▸ [x] Done: project search and replace                 knowledge     0.97   833a4f0
```

- A tree of deliverables, then plan items, then their sources, folded like a Git status.
- Confidence is a number and a bar in `accent`. New, changed and gone are words.
- Nothing reaches the board until accepted, unless auto-accept above the threshold is
  turned on in Settings.

## 6. Vyne's start screen (M35)

```
            Vyne
            ─────────────────────────────────────────
            Open Board                      C-x B b
            Open file                       C-x C-f
            Open project                    C-x p p

            RECENT PROJECTS
            vyne          ~/development/rust/vyne      b board
            dotfiles      ~/dotfiles                   b board
```

- Drawn with M20's framework in Scheme, centred in the window, 480 px wide. Rows are 28
  px, like the command menu's. **(chosen)**
- "Open Board" is the first row. `b` on a recent project opens that project's board.

## 7. Tray and menu bar

*Removed 2026-12-17 with `board-tray`: kept as history.*

```
◆ 3 sessions · 2 need you
──────────────────────────
Open Board
Pause sync
──────────────────────────
Quit Vyne
```

The tray icon is Vyne's mark, with a dot in `warning` and a count when something needs
you. Quitting asks first if agents are connected.

## 8. In the terminal client

The board is drawn only in the window, because `board-ui` is GPUI. The terminal client
shows the line `Vyne Board opens in the window: vyne board`. **(chosen; drawing it in the
terminal would need a second renderer, which the owner can ask for later.)**
