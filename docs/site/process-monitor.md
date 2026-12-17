# The process monitor

`M-x process-monitor` shows every process Vyne has started, in the style of `btop`:
the use of memory and processor added up, with a short history drawn as two charts, and
below them a table of the processes. It is a [panel made from Scheme](plugin-ui.md), so
it can sit in a split, a tab or a side panel, and works from the keyboard and the mouse
in the window and in the terminal (where the charts are Kitty pictures, braille dots or a
line of text, as that page says). `M-x process-monitor-close` closes it.

## What is listed

| Kind | Started by |
|---|---|
| `server` | The first client that needed it. Listed so that you see what it uses; never stopped from here |
| `client` | The user: a window or a terminal that connected. Listed so that you see what it uses; never stopped from here |
| `language server` | The server, for the files of a language, under a project's root |
| `script process` | A script: a compilation, a test run, any `start-process!`, named by the buffer it writes in |
| `git` | The editor, reading a repository's state |
| `package fetch` | The package manager, fetching or cloning |

What a listed process started itself is shown under it, a few levels down, as `started by
a process`. Nothing else is listed: a process Vyne did not start is never shown, and
never stopped. Clients (the window and the terminal) are listed as `client`; grammars
compiled by the grammar loader are not.

## Figures

Memory, processor use and, where the system gives it, GPU use are read **only while a
window shows the monitor**, every two seconds, with one `ps`. Close it (or hide it) and
nothing is read. Processor use is of one core, so a busy process using two cores reads
200. A figure that could not be read says `n/a`; it is never shown as nothing used.

GPU use per process is **not read**: macOS gives it only to root and Linux only through
each maker's own tool, so the column says `n/a` and the view says why.

The keys are shown under the monitor: `RET` says what the process of the row is, what
started it and what stopping it would take away, `k` stops it, `K` forces one that did not
end, `s` sorts the table by the next column and `g` reads the figures now. The filter
field above the table narrows the rows to those with its text in any cell.

Under each chart the first reading's age and `now` are written, so that the history can be
read, and the view says in its head that GPU use is `n/a`, and why.

## Stopping a process

`k` on a row asks whether to stop it. The question says what will be affected: a
language server takes completion, diagnostics, hover and go to definition with it until
it is started again; a script's process leaves what it was running unfinished. A
process the interface cannot do without (the server) is refused with the reason, and one
Vyne did not start cannot be chosen at all.

Saying yes **asks the process to end** (`TERM`, to its whole group where it leads one).
If it is still there a few seconds later, the view offers a button to force it, as does
`K`, which asks again before sending `KILL`. Vyne will not force a process it has not asked first,
nor one it asked a moment ago, nor one whose number now belongs to another process.

## From Scheme

`process-sample`, `process-totals`, `process-stop-warning`, `process-stop!` and
`process-gpu-note` are in [the reference](reference/processes.md). The view itself is a
component, `process-monitor`, defined in Scheme on `ui-table` and `canvas`.
