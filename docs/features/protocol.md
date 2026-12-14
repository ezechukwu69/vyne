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
| `client.rs` | A client's end of a connection, used by both clients and tests. `split` parts sending from receiving, for two threads |

## A connection

A frame is a 4-byte little-endian length and a MessagePack value with field names. Frames
over 16 MiB are refused, and so is a message with more than 63 arrays and maps one inside
another. The one-entry map that names an enum variant, such as `Node`, is not counted.

1. The client sends `Hello`: the protocol `VERSION`, what it wants (`New` session, an
   existing `Session`, or `Control`) and its [capabilities](#capabilities), which hold
   for the whole connection. A greeting without them declares nothing beyond what every
   client draws. It may also give the client's process number and the folder the client
   was started in. The server takes the folder only if it is one on its own machine, and
   the session asks for file names there when a buffer and its workspace have none.
2. The server answers `Welcome` with the session number (0 for control), or `Closed`
   with `Refused` and why.
3. The client sends requests, each with a number that only grows. The server sends views,
   messages and errors as they happen. There is no reply per request. A `Message` reports
   a line as it is said; `View::message` is what the message area shows now, which also
   reaches a client that attaches later. A client with a message area draws the latter,
   so a `Message` alone is seen by no one at a window: the server pushes one only as the
   answer to a request (to the program that asked) and alongside the view that holds it.
4. `Closed` is the last message, and says why: `Detached`, `Replaced`, `Ended`,
   `Stopping` or `Refused`.

A client that declared `style` is also sent `Style`, between the welcome and the first
view and again after each change: the themes for a light and a dark appearance and every
setting, the whole of them each time ([themes and settings](style.md)).

| Request | Meaning |
|---|---|
| `Key` | One key, written as in Emacs, such as `C-x` |
| `Text` | Text entered as a whole, as a paste or an input method gives it |
| `Command` | Run a command by name |
| `Open` | Show a file, by absolute path |
| `Resize`, `Scroll` | How many lines of text one window would have, which [windows](windows.md) share; move a window by whole lines, to start `offset` into the line come to. `Scroll` may name a window, or means the focused one |
| `Columns` | How many columns of text a window has room for, which it is [wrapped](windows.md#wrapping) at. It can also say how many it takes beside those. An added request: a client that never sends it is sent whole lines |
| `Width` | How many columns wide the room windows share is, which widths given in columns are worked out from. A client that never sends it cannot give them |
| `Divide` | Move a division, as dragging it does: it names the first window of the second part it divides, and the percent that part is to get, or in `fine` ten-thousandths. Ignored if no division comes before the window |
| `Float` | Give the floating window named these ten-thousandths of the room's width, of its lines, or both, as dragging its edges does. The server keeps it within what it allows, and ignores a window that does not float |
| `Focus` | Give a window the focus, as a click does |
| `Click` | Put a window's cursor at a line and a column in bytes of it, as a click in the text does (added in M13; a server without it ignores it) |
| `Tab` | Show the buffer of a tab of a window, or with `close` take the tab off, as a click does. Ignored if the window has no such tab by then |
| `SwitchWorkspace` | Go to a [workspace](workspaces.md) by its number, as a click on its name does |
| `Choose` | Choose a prompt's candidate, by its place among those matching and its text, as a click on it does |
| `Detach`, `End` | Disconnect, leaving the session to the server, or end it |
| `Shutdown` | Stop the server; refused while files are unsaved unless `force` |
| `OpenWindow` | Ask a connected window process (one that declared `open_windows`) to open a window on `path` and `session`; the server passes it on as `ServerMessage::OpenWindow`, and answers the asker with a message, or an error if there is no such process |

A client that declared `clipboard` is sent `SetClipboard` with text to put on its
clipboard, and `ReadClipboard` with a number, which it answers with the request
`Clipboard`: that number, and the text if it could read it
([the clipboard](clipboard.md)).

A control connection has no session and can only `Detach`, `Shutdown` or `OpenWindow`.

Requests are their own type. A client has no way to name another author or session, to
define commands or to answer for a script: the server makes those events itself.

## Views

A `View` is everything the client is to show now, so a client that missed earlier views
loses nothing.

| Field | Meaning |
|---|---|
| `seen` | The number of the last request the server has taken from this client |
| `root` | The tree of [elements](#elements): one `Window`, or `split` nodes over several |
| `running` | The script command that the session's input is waiting for |
| `opening` | The file being read to be shown |
| `keys` | The keys of a sequence not yet complete |
| `hints` | What can follow them: each next key, with the command it would run or none if more keys would be wanted. At most 200. Added later, so it may be absent |
| `prompt` | The [prompt](prompts.md#the-view) the session is asked, with a page of candidates |
| `search` | The [search](search.md) under way in the focused window: its query and what it has come to |

A client knows that what it sent has taken effect when `seen` has reached its number,
neither `running` nor `opening` is set, no prompt is `loading` and no search is `pending`.
A search's `total` may follow later, as may the message of a command that saves a file,
which may still be writing.

A `TextWindow` has an `id`, by which requests name it, and `rows`, the lines it has
room for. It carries only the lines the window shows, never the whole buffer. Positions
are a line and a byte offset in it. A line longer than the server's limit, which is lower
in a view of [very many lines](windows.md#on-the-wire), is sent in part:
`start` says where the part begins and `cut` that more follows. Views name elements and
state, not fonts, colours or pixels, so a terminal client can draw them too.

A window's `changes` are the lines of it that differ from the file's last commit, at
most one for a line, in order: each its `line`, a `kind` (`added`, `changed`, `removed`
for lines gone from before it, or `removed-after` for lines gone from the end, after
it) and a `face`. A client marks them between the line numbers and the text.

`menu`, in a `View`, is a [menu](menus.md) the session is shown: a title, then entries,
each with its heading, keys, description, value and whether it is set. While there is one,
keys choose from it.

`documentation` is a line about the function whose call is being typed at the cursor, for
the message area when it has nothing else to say.

`workspaces` lists the [workspaces](workspaces.md) when there is more than one, each with its
`id`, `name` and whether it is the `current` one.

A candidate's `faces` lists stretches of its `text` to show in a face, in bytes of it,
each drawn over those before it. It is left out when there are none, so a client or server
of before reads and writes the same messages.

A prompt's candidate may have a `group`, a heading it is listed under. Those with one
heading are next to each other, and a client puts the heading above the first of them
that it shows.

A `Prompt`'s `preview` is more about the selected candidate, in lines, which a client may
show beside the list or leave out. `preview_faces` lists stretches of it to show in a
face, in bytes of it, each drawn over those before it: the server fills it in when the
preview is text of the buffer that a grammar has parsed.

`modes` names the buffer's [modes](modes.md) as a user reads them, the major one first.

`highlights` lists stretches to show in a named [face](style.md#faces), in order and not
overlapping, that reach into the lines sent: a search's matches, or help's links.
`font_lock` lists those of [font lock](font-lock.md), which may overlap, each drawn over
the ones before it and all under the selections and `highlights`. A client that does not
draw either loses nothing else.

`status` lists the parts of the window's [status line](status-line.md), each a `Segment`:
its `name`, its `text`, the `spans` of it that have a face each, whether it stands at the
`right` and its `priority`, the highest of which gives way first. The text of `buffer`, `position` and `modes` is empty unless a
script gives one: the client writes those from the rest of the window. A client sent no
segments, as by an older server, shows a line of its own, and one that ignores them
loses what scripts say there.

`tabs` is the window's [tab line](tabs.md), each a `Tab`: the `buffer`, a `label`, and
whether it is `modified`, a `preview` or `active`. Only a client that declared the
element `tab-line` is sent any. Such a window's `rows` is `TAB_ROWS` (2) fewer than it
would be, which the client draws the line in; a window too low has no tabs and keeps its
lines.

Both lists are left out when empty.

`settings` holds the [settings](style.md) that differ in this window from those of the
`Style` message, by name. A client that ignores it draws every window alike.

A scroll position is `first_line` and `offset`, the part of that line scrolled past in
65,536ths of its height, never a number of pixels
([decision 0002](../decisions/0002-gpui.md)). With an offset, `lines` holds one line more
than the window is high, if there is one. A client that cannot draw part of a line ignores
it.

## Elements

An element is one of two things:

| Element | Holds | Sent to |
|---|---|---|
| `Window` | A `TextWindow`: lines of a buffer, and `focused`, which marks the window with the focus | Every client |
| `Node` | A `kind` (a name), a `version` (from 1), `attributes` by name and `children`, which are elements | A client that declared the kind at that version or a later one |

An attribute's value is a boolean, a signed 64-bit integer, text or a list of values. The
version says what a node's attributes and children mean.

One kind of node is defined, `split`, at version 1: two children, each a window or a
further split, with the attribute `divide`, which is `below` or `right`, saying where the
second is. The parts are equal, except that the part above gives a line to its status
line ([windows](windows.md)).
The attribute `share`, an integer, is the percent of the room for the second child;
without it the two are equal. The attribute `fine-share` says the same in
ten-thousandths, enough to give any number of lines or columns; a client rounds down
what the second child gets of them.

The other is `float`, at version 1: two children, the first the windows as laid out and
the second a window drawn over them, with the attribute `share`, the percent of the lines
it is high, and `wide-share`, the ten-thousandths of the width it takes, four fifths if
not said ([display rules](display-rules.md#popups)).

### Capabilities

| Field | Meaning |
|---|---|
| `elements` | Kinds the client can draw, besides windows. One named only here is drawn at version 1 |
| `versions` | The highest version the client can draw of each kind named in it. This declares the kind, with or without `elements` |
| `style` | Whether the client draws with [themes and settings](style.md), and so is sent `Style` |

`versions` is a field of its own, with a default, so that a greeting that has only
`elements` is still read ([decision 0004](../decisions/0004-wire-protocol.md)).
Naming `tab-line` among the elements asks for [tab lines](#views); it is no kind of
node. `vyne attach` declares none of these: it draws only text windows, as plain text. Given a node all the same, it
names the kind and shows what is inside. [`vyne-gui`](gui.md) declares `style`,
`split`, `float` and `tab-line`.

### What a client is sent

Before sending a view, the server cuts its tree to what the client declared:

- A node of a kind the client did not declare, or of a later version than it declared, is
  left out with everything inside it.
- So is a node that nests too deeply: more than `MAX_ELEMENT_DEPTH` (24) elements deep,
  counting the root, or with more than `MAX_VALUE_DEPTH` (8) lists one inside another in an
  attribute. A window deeper than that is left out too. These bounds keep a view's elements
  within what the decoder reads, which the encoder does not check.
- If this would leave out the window with the focus, that window alone is sent as the root.
  So a client that declares no container still gets the window it types into. The focus is
  on the first window marked `focused`, or if none is, on the first window.

## Changing the protocol

- Add a field only as `Option` or with a serde default, so that older peers still read it.
- Make a new element a kind of `Node`. Raise its version when its attributes or children
  change meaning. A client declares both, so neither changes the messages.
- A new `Element`, `Value` or message variant is refused by older peers. Add it to what
  `Capabilities` can declare and send it only to a peer that declared it. A new `Value`
  variant may go with a new version of the kinds that use it.
- A field that adds a level of arrays or maps around elements takes from the room under
  the decoder's depth limit: the deepest view now uses 57 of 63.
- Otherwise raise `VERSION`. Nothing has been released, so version 1 still changes freely.

## Limits

- Only whole views are sent. Each key press sends the visible lines again.
- The command-line client cannot draw part of a line; it says what the offset is. The
  [graphical client](gui.md) draws it.
- The offset is of one row's height. Where a window [wraps](windows.md#wrapping) and
  starts partway into a line, its first line is marked `continues`.
- A line's `folded` says how many lines after it are [folded away](syntax.md#folding),
  which a client counts in the numbers of those that follow. It is left out when none
  are, and an older client then numbers them wrongly.
- The server makes no node but `split`: a status line is not an element, and the client
  lays it out from the window's fields. The message area and the prompt are fields of the
  view, not elements.
- A node has no identity, and no request names one, so a client cannot send an event back
  to a node. Only windows are named.
- When the focused window is sent alone, the rest of the tree is lost, including parts the
  client could draw.
- A view of which nothing can be sent is not sent. That takes a tree with no window, which
  the server does not make.

## Testing

`crates/vyne-protocol/tests/wire.rs` covers round trips, the deepest tree allowed, unknown
fields and variants, greetings that say less or more about capabilities, truncated,
oversized and randomly damaged frames, and the client's greeting. The server's tests speak
the protocol from end to end.
[Cutting views to capabilities](server.md#testing) is tested on trees built by hand, and
splits through a server.

## Surfaces

`Surface` carries a tree of `Node`s and `Dropped` takes it away; both go before the view that names the surface, and only to a client that declared `surface` version 1. See [plugin surfaces](ui.md).
