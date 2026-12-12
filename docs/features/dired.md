# The directory editor

For users, see [directories](../site/dired.md). The choices and their risks are in
[decision 0014](../decisions/0014-directory-editor.md).

**State:** a first slice of M3. Listing, marks, delete, copy, rename, editing names,
watching the disk and a [tree explorer](#the-explorer) work. In a test build on the
development Mac, 100,000 files were listed in about a second, and applying the listing held
the script thread for about a tenth of one; drawing it in a client was not measured.

## Parts

| Part | Where |
|---|---|
| Listings, checking and applying changes, the functions Scheme calls | `vyne-script/src/directories.rs` |
| The mode, its keys, marks, questions and editing names | `vyne-script/src/dired.scm` |
| Telling a directory from a file when one is opened | `FileStore::directory` in `vyne-server/src/files.rs` |
| `Event::DirectoryFound`, which runs `find-directory` | `vyne-core/src/editor.rs` |
| Rewriting a read-only buffer | `ScriptOutcome::edit_read_only`, `Action::SetText` and `Action::SetReadOnly` |
| Tests | `directories.rs`, `vyne-script/tests/dired.rs`, one in `vyne-server/tests/server.rs` |

## From opening to a listing

1. A read job finds that the path is a directory and reports its canonical name.
2. The core runs `find-directory` in each session that was waiting for the path.
3. `dired.scm` shows a buffer named after the directory, ending in `/`, which the mode's
   file pattern `*/` puts in `dired-mode`. It starts a [task](tasks.md).
4. The task calls `list-directory` and renders the text; `dired-revert` puts it in the
   buffer.

## Listings and changes

Rust keeps each listing under a number, with the device, inode, size and time of every
entry. A change names a listing and one of its entries, never a path to act on, and:

- a listing is applied only once, and only while the latest reading of its directory
  holds the same files, so that two views of a folder do not put each other out of date;
- the whole set is checked first, and nothing is done if the check fails;
- one set has one kind of change: move, copy, delete or create;
- an entry that is no longer the same file is left alone, as is one to be deleted whose
  size or time changed;
- a rename or copy never replaces anything;
- moves are ordered so that no file lands on one still to move, with a temporary name
  `name.vyne-PID-N` for cycles.

A question keeps the listing's number and the changes themselves as its data, so what is
done is what was shown. It lists `no` first and turns
[history order](prompts.md#history-order) off for itself.

## Watching

`watch-directories!` gives a buffer the directories it shows (`OpenBuffer::watched`).
The server asks for them once a second, off the core thread, and compares each one's
device, number and time of change with the last look; a difference becomes
`Event::DirectoryChanged`. The core keeps it with the buffer until a session that shows
the buffer is free, then runs `directory-changed-hook` there. `dired.scm` lists again,
unless names are being edited; while a listing or a change is under way it only notes
that it must list once more.

## The buffer

The line of an entry is a mark, a space, ten characters of mode, the size, the age, and
from column 40 the name, all ASCII before the name. Line *n* is entry *n* − 1. A name
with control characters is shown with `?` and cannot be edited as text.

`%dired` in `prelude.scm` holds, by buffer name, the listing's number, the rendered text
and whether names are being edited. It is there rather than in `dired.scm` because
`default-directory` reads it.

## The explorer

For users, see [the explorer](../site/explorer.md); the choices are in
[decision 0015](../decisions/0015-directory-explorer.md). It is
`vyne-script/src/explorer.scm`, with tests in `vyne-script/tests/explorer.rs`.

- One buffer, `*explorer*`, for the server. `%explorer-rows` holds the path of each line,
  and a command acts only while the text is the one those rows were drawn as.
- Folders are listed in tasks. A listing's entries are copied when it arrives; if a
  later listing of the folder has replaced it by then, it is listed again.
- Rename, copy, move and delete name the listing the line was drawn from. Create and
  paste list in the task that makes the change, since they replace nothing.
- Before dired or the explorer renames or deletes,
  [a language server is asked](language-servers.md) what it would change, and the files
  are acted on when the command is run again. Open buffers follow the renames.
- `buffer-switched-hook` follows the file, and is added when the explorer is first shown.
- `find-directory` shows the explorer if `directory-view` says so, unless the session
  asked for a listing with `%dired-want!`, as the dired commands do.
- `refresh-buffer-text-at!` puts the cursor on the followed file's line.
- The listing task also asks `ignored-entries` which names the `.gitignore` files leave
  out. The matcher is in `directories.rs`: no process is run and nothing but `.gitignore`
  files is read, none through a link or larger than 1 MiB.
- A path asked for with `C-x C-f` or `C-x d` in the explorer opens in another window.
  `default-directory` there is the folder at the cursor.

## Known limits

- The time between the check of an entry and the change to it is not closed: another
  program can act in between. Renaming and copying still refuse to replace.
- Polling sees entries added, removed and renamed, not files written to. A directory
  that hangs when looked at ends the watching of all of them.
- A change made while a question is open can, through another session, replace the
  listing asked about; the change confirmed is then refused as out of date.
- The last eight readings of each directory listed are kept, also after their buffers are
  killed. A ninth view of one folder that lags behind has to be read again.
- A listing that arrives while names are being edited is dropped, and finishing the edit
  then reports that the listing is out of date.
- Rendering a listing builds one string per entry in Scheme.
- The explorer draws every line of the open folders again for each key of its filter,
  and has not been timed with more than a few entries.
- Ignored files: git's global excludes and `.git/info/exclude` are not read, tracked
  files that a pattern names are hidden, and a change to a `.gitignore` is seen when its
  folder is listed again.
- Other commands that show a buffer, such as `C-x b`, show it in the explorer's panel
  when given there.
