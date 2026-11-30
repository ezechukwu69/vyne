# Workspaces

How workspaces work inside Vyne. What they do for the user is in
[the user page](../site/workspaces.md), and why they work this way in
[decision 0021](../decisions/0021-workspaces.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-core/src/editor/workspaces.rs` | The workspaces, building windows from them, and what commands do |
| `vyne-script/src/workspaces.scm` | The commands |
| `vyne-server/src/workspaces.rs` | The file that keeps them between runs |
| `vyne-server/src/view.rs` | The bar sent to a client |
| `vyne-gui/src/app/panels.rs` | Drawing the bar, and clicks |

## Descriptions

A `Workspace` has a name, a directory, its member buffers and, once someone has left it,
`Windows`: a layout numbered by place, and a `Pane` for each. A pane names buffers as
`Shown`, which is an open buffer or a file yet to be read.

A session builds new windows from the description as it comes (`enter_workspace`) and
writes one back as it goes (`leave_workspace`). One that nobody has left is copied from a
session on it. A new session takes the windows of the workspace another was last on,
if it has been left, and otherwise starts as it always has.

After each event, `settle_workspace` counts what a session's windows show among the
members, so that every way of showing a buffer does.

## Between runs

`Editor::stored_workspaces` gives each workspace as the latest session on it has it, or
as it was left, with paths for buffers. The server compares that with what it wrote last
after a pause and as it stops, and writes the file on its copying thread, whole or not at
all. A file it cannot read is left alone for as long as it runs.

On starting, the server leaves out files that are gone, since opening one would make an
empty buffer, and sends `Event::RestoreWorkspaces` before any client is served. The core
asks for the files at once. A window whose file has not arrived shows the scratch buffer,
and its pane waits in `Session::awaited` to fill it.

## Protocol

`View.workspaces` lists them, each with an `id`, a `name` and whether it is `current`,
when there is more than one. `Request::SwitchWorkspace` asks for one, and is taken in
with the keys, in order. An unknown number is ignored.

## Display rules

A place written `workspace:NAME` is taken out of a rule's places as it is declared.
`display` switches there before choosing a window, or for a showing in the background
only adds the buffer to the members.
