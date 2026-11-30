# 0022: The core says which documents servers see; the server process talks to them

Date: 2026-11-29. Status: accepted.

## Context

Vyne is to work with language servers: programs it runs and talks to in JSON, which hold
their own copy of each open file. They may be slow, hang or crash, and what they answer
is about the text as it was when they were asked. The core of Vyne never waits and does
no input or output.

## Options

- **The client in Scheme,** over a function that runs a process. Every message would
  cross into the interpreter, and keeping copies of text in step is critical logic,
  which belongs in Rust.
- **The client in the core,** with only bytes passed out. The core would have to read
  and write JSON and keep processes' state.
- **The core decides, the server process carries out.** The core knows the buffers,
  their modes and their changes. It says which documents are open, with which servers,
  and takes what comes back as it takes a file that was read.

## Decision

The last.

- **Servers are declared from Scheme** with their command, the major modes they serve,
  an optional pattern of file names, the files that mark a project's root and their
  options. Only the user's own Scheme declares them. A project's settings file is data
  and cannot name a program to run.
- **The core says which buffers are documents** of which servers, and when one is saved.
  An opened one carries its text; changes reach the server crate as every change does,
  as what was replaced, and it keeps its own copy of the text in step.
- **The server crate runs one process for each declaration and root,** with a thread to
  read it and a thread to write it. Its state stays on the core's thread, which waits
  for neither. A server whose queue of messages fills is taken to be hung, and ended.
- **Only what changed is sent,** as it is typed, to a server that takes changes so. One
  change of the core's may replace several stretches: they are sent from the last to the
  first, so that each position is right in the text before. A server that takes only
  whole documents gets one after a short quiet or before a request.
- **Positions are in UTF-8 bytes** where a server agrees to that, and otherwise in
  UTF-16 units, converted against the text the server has.
- **An answer names its version.** The core moves what it says along the changes made
  since, and drops it if those are no longer known. Edits computed against another
  version than the buffer's are refused.
- **A server that stops is started again** after 1, 4 and 16 seconds, and then left
  until a command asks.
- **The client is written here** over `serde_json`, which the server crate uses already:
  no other library is added.

## Consequences

- The server crate keeps the text each server has, to convert positions. It shares
  what it can with the buffer's own.
- A server runs with the user's permissions and may run a project's own code, as
  rust-analyzer does with build scripts. The setting `language-servers` turns them off.
- Tests talk to a server written in the tests, over a pair of sockets, and no real one.
