# Process monitor

What it does for the user is in [the user page](../site/process-monitor.md). The plan is
M30 in `PLAN.md`.

## Where things are

| Part | Holds |
|---|---|
| `vyne-script/src/monitor.rs` | The list of what Vyne started (`track`, `forget`), reading figures with `ps` (`sample`), and stopping (`stop`); the Scheme functions of `process-*` |
| `vyne-script/src/monitor.scm` | The view: the `process-monitor` component, its commands |
| `vyne-server/src/processes.rs`, `lsp.rs`, `launch.rs` | Say what each process is when started: script processes, language servers, the server |
| `vyne-script/src/repository.rs` | Says it for Git (`list_git`), which package fetches use too |

## Decisions

- **`ps`, not a crate.** `ps -ax -o pid=,ppid=,rss=,pcpu=,time=,lstart=,comm=` is read
  once for each reading, with `LC_ALL=C`. macOS and Linux both have it; `unsafe` is
  forbidden in the workspace, so `libproc` calls are out, and no crate is added. The
  only change to `Cargo.toml` is the `process` feature of `rustix`, already used by the
  server, for signals.
- **CPU is from CPU time, not `pcpu`.** `pcpu` is an average over the process's life
  (Linux) or a decaying one (macOS). Between two readings less than ten seconds apart
  the use is the change in CPU time over the time between; otherwise `pcpu` is shown.
- **Nothing is read unless a window shows the view.** The timer of `ui-every!` is the
  only caller; the engine itself never reads.
- **GPU is not read.** Per-process GPU use needs root on macOS (`powermetrics`) and each
  maker's own tool on Linux; the columns say `n/a` and the view says why.
- **A number is not an identity.** Each listed process records when the system says it
  started, at the first reading; if that changes the entry is dropped, and `stop` checks
  it again just before signalling.
- **Only what is listed can be signalled**, and only if its starter said it may be
  stopped (`Stop::Allowed(what is lost)`). `Stop::Never(reason)` is for the server.
- **Force is Rust's rule, not the view's.** `stop(pid, true)` refuses unless the process
  was asked, at least three seconds ago, and is still there.
- **Handlers can reach the context.** A handler is given no `cx`, but filling the table
  needs one, so `ui-event-context` returns that of the `ui-event` command running it.

## Clients and grammar builds

A client says its process number in its hello (`Hello::pid`) and is listed while it is
connected, as `client`, and never stopped from the view: it is closed from its own window
or terminal. A client in the server's own process (the window with its server inside) is
the server's line, and a control connection is not listed.

The `git` and C compiler a grammar's build runs are listed as `grammar build` while they
run: `vyne-grammar-loader` tells whatever `watch_builds` gave it, which `vyne-script`
fills with the monitor's own functions before the first build. Stopping one leaves the
grammar not installed.
