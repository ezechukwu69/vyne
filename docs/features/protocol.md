# The client protocol

`crates/vyne-protocol`, added in M1: what the server and its clients say to each other.
The encoding and transport were chosen in
[decision 0004](../decisions/0004-wire-protocol.md). A client needs only this crate, not
the editor.

## Parts

| File | Holds |
|---|---|
| `message.rs` | Every message, and the view elements |
| `frame.rs` | Framing, encoding and decoding, with their limits |
| `client.rs` | A client's end of a connection, used by the command line and tests |

## A connection

A frame is a 4-byte little-endian length and a MessagePack value with field names. Frames
over 16 MiB, and values nested more than 64 deep, are refused.

1. The client sends `Hello`: the protocol `VERSION`, what it wants (`New` session, an
   existing `Session`, or `Control`) and its capabilities.
2. The server answers `Welcome` with the session number (0 for control), or `Closed`
   with `Refused` and why.
3. The client sends requests, each with a number that only grows. The server sends views,
   messages and errors as they happen. There is no reply per request. A `Message` reports
   a line as it is said; `View::message` is what the message area shows now, which also
   reaches a client that attaches later. A client with a message area draws the latter.
4. `Closed` is the last message, and says why: `Detached`, `Replaced`, `Ended`,
   `Stopping` or `Refused`.

| Request | Meaning |
|---|---|
| `Key` | One key, written as in Emacs, such as `C-x` |
| `Text` | Text entered as a whole, as a paste or an input method gives it |
| `Command` | Run a command by name |
| `Open` | Show a file, by absolute path |
| `Resize`, `Scroll` | How many lines the window shows; move by whole lines |
| `Detach`, `End` | Disconnect and keep the session, or end it |
| `Shutdown` | Stop the server; refused while files are unsaved unless `force` |

A control connection has no session and can only `Detach` or `Shutdown`.

Requests are their own type. A client has no way to name another author or session, to
define commands or to answer for a script: the server makes those events itself.

## Views

A `View` is everything the client is to show now, so a client that missed earlier views
loses nothing.

| Field | Meaning |
|---|---|
| `seen` | The number of the last request the server has taken from this client |
| `root` | The tree of elements. So far one `Window` |
| `running` | The script command that the session's input is waiting for |
| `opening` | The file being read to be shown |
| `keys` | The keys of a sequence not yet complete |
| `prompt` | The [prompt](prompts.md#the-view) the session is asked, with a page of candidates |

A client knows that what it sent has taken effect when `seen` has reached its number,
neither `running` nor `opening` is set and no prompt is `loading`. A command that saves a
file may still be writing: its message follows.

A `TextWindow` carries only the lines the window shows, never the whole buffer. Positions
are a line and a byte offset in it. A line longer than the server's limit is sent in part:
`start` says where the part begins and `cut` that more follows. Views name elements and
state, not fonts, colours or pixels, so a terminal client can draw them too.

## Changing the protocol

- Add a field only as `Option` or with a serde default, so that older peers still read it.
- A new element or message variant is refused by older peers. Add it to what
  `Capabilities` can declare and send it only to a peer that declared it.
- Otherwise raise `VERSION`. Nothing has been released, so version 1 still changes freely.

## Limits

- Only whole views are sent. Each key press sends the visible lines again.
- A scroll position is a whole line. A client may draw offset within a line itself, but
  the protocol cannot hold or restore that offset yet.
- The one element is a text window: no mode line or splits yet. The message area and the
  prompt are fields of the view, not elements.
- `Capabilities` lists the elements a client can draw, and the server does not yet read
  it.

## Testing

`crates/vyne-protocol/tests/wire.rs` covers round trips, unknown fields and
variants, truncated, oversized and randomly damaged frames, and the client's greeting.
The server's tests speak the protocol from end to end.
