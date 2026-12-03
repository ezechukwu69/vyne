# HTTP for Scheme

For users, see [asking a web server](../site/tasks.md#asking-a-web-server). Decided in
[the M9 plan](../m9-git-plan.md) (H1).

**State:** done. `http-request` (blocking, for a task) and `http-request!` (starts the
task and runs a command with the reply). Board's orchestrator still runs `curl`.

## Parts

| Part | Where |
|---|---|
| The client, its limits and `http-request` | `vyne-script/src/http.rs` |
| `http-request!`, and the documentation of both | `vyne-script/src/tasks.scm` |
| Whether a thread is a task's (`on_task`), and `wanted` | `vyne-script/src/tasks.rs` |
| The listing of a running request | `vyne-script/src/monitor.rs` (`list_request`) |
| Tests | unit tests in `http.rs`; `vyne-script/tests/http.rs` (a server on `127.0.0.1`) |

## Choices

- **`ureq` 3 with `rustls`**, default features off (no gzip, no cookies, no proxy
  environment). Pure Rust apart from `ring`, so no OpenSSL. Roots are `webpki-roots`,
  Mozilla's list compiled in: the same on every platform, with no system calls. The cost
  is that a company's own root added to the system's store is not trusted.
- **Redirects by hand.** `ureq` is told to follow none, so that each hop passes the same
  URL check as the first (https, or http to loopback), never goes from https to http,
  and keeps only `Accept`, `Accept-Language` and `Content-Type` when the host changes,
  since any other header may be a key (GitLab's `Private-Token`). 301 and 302 on a POST, and 303, become a GET without a body.
- **Not on the command thread.** `http-request` is an error unless `tasks::on_task()`
  says the thread is a task worker.
- **Cancelling.** The request runs on a thread of its own, and the task thread polls
  `tasks::wanted()` every 50 ms. When the task is dropped it returns at once, and sets a
  flag the request reads between 16 KiB chunks of the body; a request still waiting on
  the network ends at its time limit. A hard limit of the timeout plus a second also
  frees the task.
- **Size.** The body is read in chunks and refused, not cut, past `max-bytes`; a
  `Content-Length` over it is refused before reading.
- **Errors** drop every header value (secret headers whole, others from four characters)
  and show a URL as its scheme and host only.
- **Binary bodies** come as base64, with the fourth element of the reply saying so.
- **Process monitor.** A request is not a process, so its row has number 0, no figures
  and cannot be stopped; it shows `METHOD host`, never the path, query or headers.
