# 0035: Headings carry Org's states and dates in notes and Org files, and an agenda lists them by day

Date: 2026-12-06. Status: accepted (the owner asked for deadlines on headings and an
agenda, as Org has them, on 2026-12-06).

## Context

Notes ([0034](0034-markdown-notes.md)) are a folder of Markdown files with an index in
Vyne's state, followed by a watcher. The plan asked for headings of notes to carry a
`TODO` or `DONE` keyword and `DEADLINE:` and `SCHEDULED:` dates, as Org's do, listed by an
agenda with those of Org files, laid out as the Agenda design canvas
(`docs/design/canvas/Agenda.dc.html`) shows. Vyne has an `org-mode` with a grammar, but
none of Org's own features yet ([M11](../../PLAN.md)).

## Decision

**Syntax, the same in Markdown and Org.** A heading (`#`… in Markdown, `*`… in Org) may
start with a keyword of the setting `todo-keywords`, default `("TODO" "NEXT" "|" "DONE")`
(those after `|` are done ones), and end with tags `:a:b:`. The line right under it may
hold `SCHEDULED: <2026-12-10 Thu>` and/or `DEADLINE: <2026-12-10 Thu>`, in either order;
a time `<2026-12-10 Thu 09:00>` or a span `09:00-10:00` may follow the day, and a
repeater `+1d`, `+2w`, `+1m`, `+1y` may end it. The weekday name is optional when read
and always written. Obsidian shows all of this as text, so a vault stays readable there.

**Index.** The notes index ([0034]) also keeps, for each heading with a keyword, a date
or tags: its line, level, keyword, title, tags, scheduled and deadline dates (with time
and repeater). Org files (`.org`) in an indexed folder are indexed for their headings
(they hold no wiki links). The setting `agenda-files` is a list of further files and
folders (empty: only the notes folder); each folder gets its own index, reconciled and
watched as the notes folder is.

**Parsing and dates in Rust** (`vyne-core/src/agenda.rs`): headings, timestamps,
repeaters, the items of a span of days, and reading a date as typed (`2026-12-10`,
`12-10`, `today`, `tomorrow`, `+3d`, `-1w`, `fri` the next Friday, `+2fri`). Writing
a state or a date edits the heading's lines in the buffer (opened if needed), so undo
works and the watcher sees the save.

**What the agenda lists for a day:**
- items scheduled on it, and deadlines on it, not done, plus done ones of that day
  greyed; with a repeater, every day it falls on;
- on today: deadlines due within `agenda-deadline-warning-days` (default 14) with `in N d`,
  deadlines past with `▲ N d late` (and `▲ due today`), and scheduled items past and not
  done with `Sched. N×`;
- ordered by time of day, then deadlines before scheduled, then by keyword order, then by
  file and line.

**The agenda buffer** (`agenda`, `C-c a`), laid out as the canvas shows:
- a heading "Week 49" and the dates of the week, then each day as a heading (today in
  its own face and `· today`), and days with nothing joined into one muted line with
  "nothing";
- each item: the time, `Scheduled` or `Deadline` in the first column; the keyword in its
  face (`agenda-todo`, `agenda-next`, `agenda-done`, by keyword order: the first, other
  not-done ones, done ones); the title; the tags; the warning;
- the item at the cursor highlighted, and beside the list, on the right, the outline of
  its file: its headings with keywords, tags and dates, the item's ancestors and the item
  open and the rest folded, drawn as the canvas draws it;
- a footer of key hints as the canvas has: `t` state, `s` schedule, `d` deadline, `TAB`
  fold (the outline beside: open or fold its heading at the cursor), `f`/`b` week, and
  the count of items and "Agenda";
- keys also: `RET` opens the heading in its file, `.` goes to today, `g` reads again,
  `q` closes;
- it follows changes: the watcher's refresh redraws it.

**In a note or Org file:** `C-c C-t` cycles the heading's keyword (`notes-todo-cycle`),
`C-c C-s` sets its scheduled date and `C-c C-d` its deadline, asking for a date read as
above (empty removes it); these keys are bound in `markdown-mode` and `org-mode` only.
Live Markdown draws the keywords in the agenda's faces and the dates line muted. Org
files get the keyword faces by font lock.

**Terminal.** The same buffer; the outline beside is a panel as the TUI draws panels.

## Consequences

- An agenda for Org files before the rest of Org (M11 phase 1): it reads headings and
  dates only, not Org's properties drawers, priorities, clocking or habits.
- One parser for both syntaxes keeps them in step; Org's own outline editing comes later.
- Repeaters only show an item on the days it falls on; marking a repeating item done does
  not move its date on yet, as Org does; it is marked done.

## Notes from building

- **The key is `C-c n a`, not `C-c a`.** `C-c a` is the prefix of the agent keys (`C-c a s`,
  `C-c a a`…), so it cannot be a command too. `C-c n` is notes' prefix.
- **Settings are strings.** A setting holds a flag, a number or a string, not a list, so
  `todo-keywords` is `"TODO NEXT | DONE"` (words separated by spaces) and `agenda-files`
  is paths separated by commas.
- **The index keeps more than 0034's headings.** Every heading with a date, tags or a first
  word in capitals is kept, as parsed, and the keyword is told from the setting when the
  agenda is made, so changing `todo-keywords` needs no new index. The outline beside the
  list is read from the file as it is, not from the index. Org files are in the same index
  and are left out of what notes' prompts and links find.
- **Folders of `agenda-files` are walked, not watched.** Each has an index of its own,
  walked again at most every two seconds when the agenda asks, and the open agenda asks
  every three. The notes folder keeps its watcher.
- **The agenda's edits go through the buffer of the file**, which is shown in the other window,
  edited and saved there; the keyboard comes back to the agenda. In a note, the keys edit the
  buffer and leave saving to you.
- **The table has a header row** (`When State Item Tags`), which the canvas has not: a table
  element always draws one.
- **Today.** The local date by `date`; `VYNE_TODAY=2026-12-02` replaces it for checks.
- Scheduled and deadline warnings are not shown for repeating items.
- **Dates are read as they are said** (2026-12-12, asked for by the owner: "similar to emacs
  such that it can figure out the date entered on its own"). `vyne-core/src/agenda/dates.rs`
  takes a time, a weekday, a date and a repeater in any order and in many forms
  ([Typing a date](../site/agenda.md#typing-a-date)), and the prompt lists what it reads under
  what is typed, as Org does after `=>`. The answer is that date, written out, so what is shown
  is what is written. `3/4` is listed both ways round, the day first, in place of a setting. Org's
  calendar beside the prompt is not there; the days near today are listed instead.
- **Keywords and tags** are drawn by font lock in Markdown and Org (also in live Markdown,
  where the heading's face stays and the keyword takes its own on top), so the Rust of
  live Markdown is unchanged.
