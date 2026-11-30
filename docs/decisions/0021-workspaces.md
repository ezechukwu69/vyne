# 0021: A workspace is a description that sessions build windows from

Date: 2026-11-29. Status: accepted.

## Context

A workspace keeps a window layout, a list of buffers and a working directory, so that one
task's windows can be put away while another is done. A server has several sessions, each
with its own windows, and the plan asks for each client to choose its workspace, for what
two clients on one workspace see to be defined, and for workspaces to survive a restart.

## Options

- **A session owns its workspaces,** each a set of live windows. Switching is cheap, but
  clients share nothing, a restart has no session to give them back to, and everything
  that walks a session's windows, such as killing a buffer, would have to walk the hidden
  ones too.
- **Workspaces are shared and live:** two sessions on one workspace move each other's
  windows. A client's size differs from another's, so the layouts could not be the same
  in lines, and one user's split would appear under another's hands.
- **Workspaces are shared descriptions.** A session builds windows from one when it comes
  to it, and writes them back when it leaves.

## Decision

The last.

- **Workspaces belong to the editor.** Each session is on one.
- **A description holds** the layout of the ordinary windows, and for each its buffer,
  cursor, scrolling and tabs, and which had the keyboard.
- **Coming to a workspace builds new windows** from it, leaving out buffers that are
  gone. Panels stay with the session as it moves between workspaces; popups are put away.
- **Leaving writes the description, and the last to leave wins.** Two clients on one
  workspace each have their own windows, built from it as it was last left, and nothing
  either does changes the other's windows while they stay.
- **A session starts in the workspace** another was last on, or the first.
- **Persistence stores the same description** with paths for buffers. Buffers with no
  file, unsaved text, folds and marks are not stored.

## Consequences

- Folds and marked places are lost when a window leaves its workspace.
- A client that wants to see what another sees must wait until that one leaves, or use
  the same session.
- Closing a workspace that others are on moves them to a neighbour.
