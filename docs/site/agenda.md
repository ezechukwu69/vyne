# Agenda and deadlines

Headings of [notes](notes.md) and of Org files may carry a state and dates, as Org's do. The
agenda lists them by day. The decision is [0035](https://github.com/ezechukwu69/vyne/blob/main/docs/decisions/0035-agenda.md).

## What a heading holds

The syntax is the same in Markdown (`#`) and in Org (`*`):

```markdown
## TODO Write the design canvas :vyne:design:
SCHEDULED: <2026-12-10 Thu> DEADLINE: <2026-12-12 Sat 09:00>
```

- A **state** is the first word, one of the setting `todo-keywords`.
- **Tags** end the line: `:vyne:design:`.
- The line under the heading may hold `SCHEDULED:` and `DEADLINE:`, in either order. A date
  may have a time (`<2026-12-10 Thu 09:00>`), a span (`09:00-10:00`) and a repeater that
  ends it (`+1d`, `+2w`, `+1m`, `+1y`). The weekday is written by Vyne and optional when
  read.

Obsidian shows all of this as ordinary text, so a vault stays readable there. Only the
headings of files in the notes folder and in `agenda-files` are read; Org's properties
drawers, priorities, clocking and habits are not.

## Settings

| Setting | Default | Means |
|---|---|---|
| `todo-keywords` | `"TODO NEXT \| DONE"` | The states, separated by spaces; those after `\|` are done ones. Without it the last is a done one |
| `agenda-files` | empty | More files and folders to read besides the notes folder, separated by commas |
| `agenda-deadline-warning-days` | 14 | How far ahead a deadline is shown on today's list |

A folder of `agenda-files` is read for its `.md` and `.org` files, in folders too, and is
walked again every few seconds while the agenda is open; the notes folder is followed by
its watcher, as [notes](notes.md#limits) are.

## In a note or an Org file

| Keys | Command | Does |
|---|---|---|
| `C-c C-t` | `notes-todo-cycle` | The next state of the heading the cursor is in: none, `TODO`, `NEXT`, `DONE`, none |
| `C-c C-s` | `notes-schedule` | Asks for the date and writes `SCHEDULED:`; if there is one, an empty answer removes it |
| `C-c C-d` | `notes-deadline` | The same for `DEADLINE:` |

The keys are bound in `markdown-mode` and `org-mode`. The edit is made in the buffer, so
undo works, and the file is saved when it is the agenda that asks.

### Typing a date

Type the date as you would say it. Under what you type, the prompt shows the date it reads,
as it will be written, and how far off it is: `6pm monday` shows `<2026-12-14 Mon 18:00>  in
2 days`. `RET` writes that. Before you type, it lists the days near today; if the heading has
a date already, `No date` is first, which takes it away.

The parts may come in any order, in capitals or not:

| Part | Typed as |
|---|---|
| Day | `today`, `tonight`, `tomorrow` (`tom`, `tmr`), `monday` (`mon`), `next friday` |
| Date | `21/12`, `21.12.2026`, `2026-12-21`, `12-21`, `21 dec`, `December 21st, 2027`, `the 5th`, `14` |
| From today | `in 3 days`, `two weeks`, `next week`, `next month`, `friday in 2 weeks`, `+3d`, `-1w`, `+2m`, `+2fri` |
| Time | `6pm`, `6:30 pm`, `18:00`, `18h30`, `at 6`, `noon`, `midnight` |
| Span of time | `6-8pm`, `9:00-10:30`, `9 to 10:30`, `11am+2:15` (how long it lasts) |
| Repeater | `+1w` after the date |

- A weekday is the next one, so on a Monday `monday` is a week away. `next friday` is the
  Friday of next week, from Monday on.
- A date without its year is the next such day, today included; a day of the month alone, too.
- With `/` and `.` the day comes first, and with `-` the month, as in `2026-12-21`. When both
  could be meant (`3/4`), both dates are listed, for you to choose.
- A time alone keeps the day the heading has, or else is today. `++2d` and `--1w` count from
  the day the heading has.
- A weekday beside a date says nothing more. Two different dates (`12/12 tomorrow`) are an error.

States are drawn in the agenda's faces (`agenda-todo` for the first state, `agenda-next` for
the other open ones, `agenda-done`), tags in `agenda-tag` and the dates line in
`agenda-muted`, in Markdown (also as it is shown formatted) and in Org files.

## The agenda

`C-c n a` (`agenda`) shows the week, laid out as the design has it: a heading with the week's
number and dates, each day under it (today in its own colour and marked `· today`; days with
nothing are joined in one muted line), and the outline of the file of the item at the cursor
in a pane at the right, with the headings above it open and the rest folded.

Each item has, in turn, the time or `Scheduled` / `Deadline`, the state, the title, the tags
and a note. For a day:

- what is scheduled on it, and deadlines on it, not done; done ones of that day are greyed;
  a repeating item is on every day it falls on;
- on today, deadlines due within `agenda-deadline-warning-days` (`in 3 d`), deadlines past
  (`▲ 4 d late`, `▲ due today`) and scheduled items past and not done (`Sched. 2×`);
- ordered by time of day, then deadlines before scheduled, then by state, then by file and
  line.

| Key | Does |
|---|---|
| `t` | The next state of the heading, in its file, which is saved |
| `s`, `d` | Ask for a schedule or a deadline, as above |
| `TAB` | Open or fold the heading in the outline |
| `f`, `b` | The next week, the week before |
| `.` | Today's week |
| `RET` | Open the heading in its file in another window |
| `g` | Read again |
| `q` | Close |

The agenda follows changes: it is drawn again when the files change, also those written by
another program.

## Limits

- Marking a repeating item done does not move its date on, as Org does.
- Late and coming deadlines and missed scheduled items are shown for items that do not repeat.
- `VYNE_TODAY=2026-12-02` (a date) makes today that day, for checks that need one.
