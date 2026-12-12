# Language servers

How Vyne talks to language servers. What it does for the user is in
[the user page](../site/language-servers.md), and why it is built so in
[decision 0022](../decisions/0022-language-servers.md) and
[decision 0023](../decisions/0023-servers-that-work-together.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-core/src/language.rs` | Declarations, which buffers are documents, diagnostics |
| `vyne-server/src/lsp.rs` | The processes and what is said to and by them |
| `vyne-server/src/lsp/text.rs` | Positions, incremental changes and URIs |
| `vyne-server/src/lsp/ask.rs` | Questions and what answers say |
| `vyne-server/src/lsp/symbols.rs` | A document's symbols, and searching a project's |
| `vyne-core/src/editor/found.rs` | A prompt that searches the project |
| `vyne-server/src/lsp/bridge.rs` | Requests of one server that another answers |
| `vyne-core/src/editor/questions.rs` | Questions that wait for an answer |
| `vyne-server/src/view.rs` | The marks, the margin symbols and the line at the cursor |
| `vyne-script/src/language.scm` | The default servers and the commands |

## From buffer to server

After each event the core decides which buffers are documents: those of a file whose major
mode and path a declared server serves, while `language-servers` is on. It decides again
only when the path, the mode, the declarations or the setting change. It says so with
`Effect::Document`: `Open` (with the text), `Saved`, `Close` and `Restart`. Changes need
nothing of their own: the server crate takes them from `Effect::Changed`, which every
change already sends, and applies each to its own copy of the text.

The server crate finds each project's root on a thread of its own, then starts one process
for each declaration and root. A thread writes to each process and another reads it; what
is read comes back to the core thread, where all the state is.

## Keeping text in step

A server that takes incremental changes gets one `didChange` for each change, at once, with
only the ranges replaced. A change that replaces several stretches lists them from the last
to the first, so that each range is right in the text the earlier ones leave. A server
that takes only whole documents gets one 150 ms after typing pauses, or before a save.

Each change must follow on from the copy kept, one version later. If one does not, or
cannot be applied, the server crate closes the document, says so on standard error and
asks the core to open it again with its text as it is (`Event::ReopenDocument`).

Positions are in UTF-8 bytes if the server agrees, otherwise in UTF-16 units. Vyne ends
lines with LF alone while the protocol also counts a CR, so a server is given each CR as a
space.

## What a server says

Diagnostics name a version of the text, or are taken to be of the last text sent. The last
eight texts are remembered, to turn positions into offsets; anything older is dropped. The
core moves the ranges along later changes, as it does cursors.

A server with a `diagnosticProvider` is also asked (`lsp/pull.rs`), half a second after a
text is opened or changed, about every open file after a change where it says files depend
on each other, and when it sends `workspace/diagnostic/refresh`. The answer is read as a
published one is, but kept in a slot of its own (`name (asked)`), since a server such as
`rust-analyzer` does both and neither replaces the other; code actions are asked with both.
Errors saying to ask later are heeded ten times. Not done: `workspace/diagnostic`,
previous results, related documents, related places, tags and formatted messages. Findings
with the same place, severity and message are shown once, however they came.

What a server publishes of a file with no buffer is kept as it said it, per server and
file (500 files, 1000 of each), and told to the core as `Event::UnopenedDiagnostics`, for
the list. Opening the file takes it: it is turned into offsets in the text as read, what no
longer fits is left out, and it goes to the buffer as any other. Closing a document keeps
what was last published for it, as a server need not say it again. A server that stops,
is restarted or leaves takes with it all that was kept. `diagnostics-changed-hook` is owed
once however often any of this changes, which is how the open list follows.

## Questions

A command asks with `Action::AskServer`. The core keeps the question with the session,
buffer, version and cursor it was asked at, and emits `DocumentJob::Ask`; nothing waits
(`vyne-core/src/editor/questions.rs`). The server crate sends any text still due, then
asks the first server of the document that says it answers that kind of question
(`vyne-server/src/lsp/ask.rs`). Places in files that are not documents are read on a
thread of their own, for their line and column. The answer comes back as
`Event::ServerAnswered`. Once the session is free the command is run again with it as its
`command-data`, unless the text or the cursor has changed, when it is dropped. A new
question drops the session's last one, with `$/cancelRequest`. The command's universal
argument is kept with the question and given to it again.

`imenu` asks `symbols`, which is `textDocument/documentSymbol`. `lsp/symbols.rs` reads
either shape of answer into name, kind, depth and byte offsets, at most 5,000. A failure
is handed to the command rather than shown, so that it can use the grammar's symbols
(`%symbols-wanted` in `syntax.scm`). The list is kept as the prompt's data.

Unlike other questions, this one holds the session's input (`Session::listing`), since
what is typed next is meant for the prompt its answer opens: keys would otherwise go
into the text. `C-g` drops the question and what waited. So that a server that hangs does
not hold it, the question is given up after three seconds and answered as failed, which
leaves `imenu` the grammar's symbols.

## Searching the project

A command has the prompt it asks for search the project with `%prompt-search-symbols!`.
The core then asks about the prompt's input as it changes (`editor/found.rs`), one
question at a time, with `DocumentJob::Search`. The server crate sends `workspace/symbol`
to the first server of the buffer that offers `workspaceSymbolProvider`. No way to
resolve a symbol later is announced, so each comes with its place; places are found in
their files as those of questions are. The deprecated tag is announced, and noted beside
such a symbol. At most 200 are kept, and a search is given up after three seconds.

What is found follows the prompt's own candidates, and is not matched again: the server
did that. Letters that narrow by kind still apply. A candidate reads
`name  path:line:column`, which is all the command is told, and `%project-place` reads the
place back from it. Symbols of the buffer's own file are left out, being listed already.
While nothing matches and a search is under way, `RET` says that it is still
looking, and takes nothing.

## Several servers of a document

They are kept in the order of their names. Each is told of the document, and what each
says is wrong is kept apart from the others'.

- A question goes to the first that offers its kind. If the answer is an error, null, an
  empty list or an empty hover, it goes on to the next (`ask::goes_on`). `prepareRename`
  and code actions do not go on, as the server that answers them is the one asked to act.
- Renaming and formatting go on likewise when the answer is null or an empty list, but not
  on an error (`left_to_others` in `lsp/edit.rs`).
- Completion asks all that offer it. Their candidates are gathered into one answer, which
  waits a second after the first for the rest (`lsp/completion.rs`).
- Signature help comes from the first that has reason to be asked.

## A server's settings

`set-language-server-settings!` keeps JSON with the declaration (`LanguageServer`), so
that changing it is a new declaration and buffers move to a new process. The settings are
sent in `workspace/didChangeConfiguration` after `initialized`, and
`workspace/configuration` is answered from them: a section's dots go into the object, and
what is not set is null.

What `override-language-server-settings!` gives is kept beside it and merged over it as
the server is told (`merge`), since the core reads no JSON. Both it and the parts turned
off stay with the declaration when the server is declared again.

## Parts a server goes without

`lsp/features.rs` lists the parts of the protocol that can be left out: what announces
each in `initialize`, what a server calls it among its capabilities and which requests
are its. The names are `SERVER_FEATURES` in the core, which Scheme checks. A client goes
without what the declaration turns off and what it has found the server to refuse
(`Client::refused`), by taking it out of both sets of capabilities, so no other code
asks whether a part is there. Diagnostics, which a server sends unasked, are dropped as
they arrive.

A part is refused when `initialize` fails (what the error names, else those least
missed, one at a time, then all), when the process ends before it has started (from the
second time: those least missed, then all, within the restarts allowed), when a request
is answered with `MethodNotFound`, and when the server ends twice, each within a minute
of starting, with the same part's request the oldest unanswered. `lsp-restart` and a
changed declaration forget what was refused.

A notification gets no answer, so a link remembers the part of the last one it could do
without (`features::telling`: the settings, `did-save` and `willSave`) until the server next says
anything. A server that ends meanwhile has that blamed before any request still waiting,
and twice running it is no longer told. This is a guess from order: a server that was
still at work on an earlier request when it was told, and ends over that, has the
notification blamed. What a server is to go without is said to every user and kept in
`*language-server-log*` (`Out::Refused`).

## Before saving

A write the core has begun for a document is held back at the end of `Editor::handle`
(`hold_writes`): its `Effect::WriteFile` waits in the `Write`, and `DocumentJob::Saving`
goes out in its place. The buffer counts as being written meanwhile, so killing, reverting
and quitting wait as they do for any write. `lsp/saving.rs` sends `textDocument/willSave`
to the servers whose sync options ask for it, and `willSaveWaitUntil` to the first of
those that would change the text. Every `Saving` is answered with `Event::ServerSaving`:
at once if none is asked, else with the server's answer, or with nothing after a second
(`SAVING`) or as Vyne stops (`release_saves`). The core makes the changes only to the
version the server saw, as it makes any server's changes, and writes the result; otherwise
it writes what was to be written. `will-save` is the part that can be left out.

## Semantic tokens

`lsp/tokens.rs` asks for the whole document's tokens once its text is left alone, and on
`workspace/semanticTokens/refresh`. An answer about the last text sent becomes
`Event::SemanticTokens`, each kind named as the part of the syntax drawn like it. The
core keeps them with the buffer's diagnostics and moves them with changes;
`view.rs` draws those in sight over the grammar's, with the faces `syntax_faces` would
give. A kind whose first part names a face a theme has is drawn in it too (`token_face`),
except comments, where the grammar's colours mark tags. Of the modifiers `readonly`,
`defaultLibrary` and `documentation` are asked for and change the kind (`modified`);
`deprecated` adds a second token in the same place, drawn with the face `deprecated`, as
the tag of that name does for a diagnostic.

A server that offers `full.delta` is asked for `full/delta` after its first answer, with
that answer's `resultId`. The numbers of the answer are kept (`Told::colors`), also where
the text has changed since, and the edits are applied to them. Where they do not fit,
everything is asked for again. Ranges are not asked for.

## Folds and selections

`folds` and `selections` are questions like the others, answered with `ranges`. A
fold's stretch runs from where its first line starts to where its last does, so that a
script gets its lines with `line-at`; the server is asked for whole lines. Selections
are the chain of parents of the one position asked about. `syntax.scm` asks only in a
buffer without a grammar.

`linked-ranges` is answered the same way, and `select-linked-names` makes selections of
what comes back. Nothing keeps them linked afterwards: they are several selections like
any others.

## Inlay hints

A buffer's `inlay-hints` setting reaches the server as `DocumentJob::Hints`, sent by
`Languages::settle` when it changes and after each opening. For the buffers that want
them, `lsp/hints.rs` asks about the whole document at the same quiet moment as for
semantic tokens, and words each hint to read away from its place. The core keeps them
as it keeps lenses, moving them with edits. In a window that does not wrap, `view.rs`
sends each as a note with a place within its line (`Note::within`), in the server's own
words and padding, which the client's `layout.rs` splices into the row, moving the
cursors and highlights after it. A cursor stays on the character it is at, so it is
drawn after what is written before that character, but before what follows a line's
last. The note also carries the form that reads at the end of a line, for wrapping
windows, whose rows are counted without the hints, and for the line-based client. Hints
are not resolved, so they have
no tooltips and cannot be clicked. A server that answers hints or semantic tokens with
"content modified", as `rust-analyzer` does while it loads, is asked again, up to ten
times and each after longer (`tokens::Due`).

## Progress

`window.workDoneProgress` is announced. `lsp/progress.rs` follows `$/progress` and tells
the core one line for each server when it changes (`Event::ServerProgress`), which the
view writes in the status segment `progress`.

## Logs

`window/logMessage`, and `window/showMessage` below a warning, become `Event::ServerLog`,
which the core adds to the read-only buffer `*language-server-log*`, made at the first
one and bounded as `*messages*` is. One buffer holds every server's, each line named by
its server. A server declared with a trace level (`set-language-server-trace!`) is given
it as `trace` in `initialize`, and its `$/logTrace` goes into the same log.

## Requests between servers

A declaration may carry a `Forward`: a notification, a partner, a command and a
notification to reply with. `lsp/bridge.rs` takes that notification from the server, runs
the command on the partner that has one of the same documents, with
`workspace/executeCommand`, and replies with the `body` of the result. A request waits
while the partner starts, and is answered with null if there is none or it stops, since
the one that asked waits for every answer. At most 1,000 are under way.

`${package-of:program}` in a declaration's options is replaced, as the server is started,
by the nearest directory holding `package.json` above what the program on `PATH` links to.
A server whose options name a program that is not there is not started, and a message says
why.

## Margin symbols

The view of a window carries `signs`, at most one for each line shown: the text of the
setting for the worst diagnostic beginning on that line, in its face. A client draws it in
the margin beside the line's first row. Nothing about them is particular to diagnostics.

## Inline diagnostics

The view of a window carries `notes`. The server writes the first line of the worst
diagnostic of each line shown at that line's end, or only of the cursor's line where
`inline-diagnostics-lines` is `current`. In the focused window the cursor's line
has instead every diagnostic in full on rows below it, which the core counts
(`vyne-core/src/editor/inline.rs`): `follow` keeps them in view with the cursor, and they
take at most half the window and twelve rows. Rows below the cursor move nothing above it,
so no other counting of rows knows of them. A client puts the notes among its rows and
drops what no longer fits.

## Signature help

The core asks (`vyne-core/src/editor/signature.rs`): after a character typed in a served
buffer, and while a signature is shown or awaited, after the cursor or text has changed. No
script runs for it. The server crate (`vyne-server/src/lsp/signature.rs`) sends a request
only for a command, a trigger character of the server's, or one already under way, and
otherwise answers at once with nothing. `signature-help` governs asking on typing only.

The view gives the focused window a `popup` of rows, which a client draws over its text at
the cursor, and puts the signature in the documentation line, before a diagnostic or an
argument hint. A row has the faces of its stretches, which the window draws and the
command-line client leaves out. Under the label are at most two rows of what is said of the
argument and three of the function: the first paragraph of each, 80 columns wide
(`Rendered::opening`).

Every signature of an answer is kept, up to twenty: the active one, with the rest after
it in `others`. `signature-help` run where one is shown steps to the next without
asking again, and later answers are turned to the label stepped to.

## Markdown

Servers are asked for Markdown first. `ask::markdown` makes Markdown of anything a server
says: plain text goes in a block fenced with tildes, which keeps its marks, and a marked
string with a language becomes a block of that language.

`vyne-core/src/markdown.rs` ([decision 0024](../decisions/0024-markdown.md)) makes text
and faces of it. `signature::read` renders the rows of the popup, and `*documentation*` is
written rendered by `document_cursor` and, for `C-h .`, by `set-markdown-text!`. The faces
of such a text are kept with the buffer, for the version they were written in
(`OpenBuffer::faces`), and the view sends them where syntax's would go. An edit by hand
drops them.

## Beside the cursor

`describe-at-cursor` asks `hover` as `C-h .` does and hands the answer to
`show-markdown-at-cursor!`; without a server it hands over the help page of the name, as
plain text. The core keeps the rendered text with the session and the buffer, version and
cursor it was shown at (`Hovered::beside`). The next key drops it, and `C-g` goes no
further. The view draws it only while the place is the same, in place of a signature but
not of completions, wrapped to the window up to 80 columns (`Rendered::rows`).

## Code lenses

A server that offers them is asked for a document's lenses half a second after it was last
told of its text, and again when it sends `workspace/codeLens/refresh`
(`vyne-server/src/lsp/lens.rs`). Those without a command are resolved, up to 200 of at most
500. An answer about a text since changed is dropped. A request that fails as
"content modified" (-32801), as `rust-analyzer`'s do while it loads, has them asked for
again, waiting half a second longer each time and at most 10 times for a text. The core keeps them as it keeps
diagnostics, moving them with edits, and the view writes them at the ends of lines.

`run-code-lens`, or a click (`Request::Lens`), ends in `workspace/executeCommand` for a
command the server lists among those it runs. The commands Vyne carries out itself are
announced in `experimental.commands` to `rust-analyzer` alone (Dart's server takes the
property to be wrong), since it offers a lens only to a client that names its command: `rust-analyzer.showReferences` and `editor.action.showReferences`,
whose third argument is a list of places. The server crate finds those in their files and
sends `Event::ServerPlaces`, and the core hands them to `run-code-lens` as data, which
chooses among them as `find-references` does. A session that is busy by then gets a
message instead.

`rust-analyzer.runSingle` is announced too. `runnable` turns what it says to run, of the
kind `cargo` or `shell`, into a directory, a quoted line to show, assignments of the
environment, the program and its arguments, and `run-code-lens` starts them as
`compile` does, with `env` and no shell. An environment name that is not letters, digits
and `_`, or a program with `=` in it, is refused.

A `window/showMessageRequest` with actions, within that minute, becomes
`Event::ServerQuestion`; the core hands it to `answer-language-server`, which prompts and
ends in `Action::AnswerServer`, and `DocumentJob::Chosen` answers the server with the
action as it was offered, or null. Like a code lens's places, it waits for a command under
way, such as a mode's hooks; one that then finds the session busy with anything else is
only read out. A question stays unanswered until something is chosen: one asked at any
other time, one that found the session busy and one left with `C-g` are put to whoever
runs `answer-language-server` (`DocumentJob::Waiting`), the latest first. A server's
oldest is answered null beyond eight, and all go with the server. One with no actions is
only read out and answered null.

`window/showDocument` takes the same way as a code lens's places, with one place: only for a `file` URI that is
not marked `external`, and only within a minute of a command a user gave the server, who
is the one shown it. The server is answered before the file is read, `takeFocus` is not
heeded, and the cursor goes to the start of the selection without selecting it. The
capability is left out with the `commands` part.

## Libraries

Scheme alone (`language.scm`). `%go-to-found`, which the commands that go where a server
says use, keeps the name of the file and the project it is gone to from. A
`file-opened-hook` makes that file read-only if it is under a directory a package manager
or toolchain keeps, or outside that project. The path is judged as it was opened, with
links followed, so a workspace's own package linked into `node_modules` stays writable.
The name alone matches the jump to the file, for the same reason. A file already open is
not opened again, so it is left as it is. One jump is waited for, whichever session made
it, and only by the next file opened: where the jump opened none, as when the file was
open under another spelling of its path or could not be read, the next file of the same
name could still be taken for it. Imenu's project symbols are not judged: they are of the project.

## Hierarchies, links and monikers

Each is a `Query` like going to a definition, and all but monikers are answered as
places, so they share the list, `go-back` and read-only libraries. A hierarchy is asked
twice: `prepareCallHierarchy` or `prepareTypeHierarchy` names what is at the cursor, and
its first item is then asked about (`ask::further`), under the same `RequestId`.
`find-callers` goes to each call (`fromRanges`), the others to the name of what is
related. A link holding the cursor is picked from `documentLink`, resolved if it has no
target, and followed only to a file; a fragment such as `#L12` names the line. Not
done: choosing among several prepared items, going further up or down a hierarchy
than one step, link tooltips, and the later details of workspace symbols (no
`workspaceSymbol/resolve` or tags).

## At a pause

On `Event::Paused` the core asks `hover` about each session's cursor that has come to rest
somewhere new in a document (`vyne-core/src/editor/hover.rs`). One line of the answer, the
first declaration in a code block or else the first line that says something, is shown while the buffer's version and the cursor are those asked about; a
newer question cancels an unanswered one, and a failure is not remarked on. A server that
is still starting is not asked again until the cursor moves.

`document_cursor` writes the signature shown, in whole, and the hover answer for the
cursor into `*documentation*`, only where that buffer holds what the same session was
last given there, by this or by `describe-symbol-at-point`. At most 64 KiB of a
signature's documentation is kept.

At the same pause the core asks `documentHighlight` (`Query::Highlights`), unless the
cursor is still on a use already marked. The ranges come back in bytes of the text asked
about, and `Editor::symbol_highlights` gives them only while the buffer's version is that
one and the cursor is on one of them; the server draws them as font lock of the window
with the focus. What is read and what is written are not told apart.

## Changes

With `format-on-type`, a character typed (or a new line) is noted in the session and,
once its command has run, sent as `DocumentJob::TypedFormat` (`editor/on_type.rs`). The
server asks the first server of the document whose trigger characters name it
(`lsp/typing.rs`). The answer comes back as `Event::TypedFormat` and is made as changes
before a save are: only if the text is still the one asked about, without preview or
message, and as an undo step of its own.

`rename-symbol` and `format-buffer` become `Action::Rename` and `Action::Format`, which the
core turns into `DocumentJob::Rewrite` with the buffer's version (`ask_rewrite`). Renaming
first asks `prepareRename`, where a server has it, for the name to offer; otherwise it is
the word at the cursor.

A server's changes, from an answer or from `workspace/applyEdit`, are read in
`vyne-server/src/lsp/edit.rs` into a `ServerEdit` and sent to the core as
`Event::ServerEdit`. Every file carries the version its positions are in, where the server
has the document: the one it names, which must be the last it was sent, or else the one
sent when the request was made. `vyne-core/src/editor/rewrite.rs` reads the files that are
not open, then checks every file before changing any: a version must still be the buffer's,
and a file without one must have nothing unsaved. Each buffer gets one change, which is one
step of undo, and the files are left unsaved. `DocumentJob::Edited` then tells the server
crate how it went, which answers `applyEdit` or runs the command that follows a code
action.

Creating, renaming and deleting (`FileOperation`) go with the text changes as
`ServerEdit::operations`, in the server's order. `edit.rs` takes only paths within the
server's root, resolves the links in their directories, and names an edit of a renamed
file by what it was called before, so the core changes text first and does the operations
after. `guard_files` refuses, before anything changes, what would lose a buffer's unsaved
text. `Effect::OperateFiles` runs them on the writing thread through
`FileStore::operate`, stopping at the first that fails (`failureHandling: abort`), and
`Event::FilesOperated` has buffers follow: a created file's buffer takes its stamp, a
renamed one visits the new path, a deleted one is killed. Creating over a file that is
there leaves it on disk and puts the new text in its buffer.

What a user does to files is told the other way. `apply-file-changes` keeps what it did,
dired and the explorer take it (`take-file-changes`) and give it to
`tell-servers-of-files!`, which becomes `DocumentJob::FilesChanged`. Each server with the
ability (`workspace.fileOperations.didCreate`, `didRename`, `didDelete`) hears of the
files under its root; the filters it registers are not read. `willCreateFiles` is not
sent, nor is anything said of the operations a server itself asked for.

Before they rename or delete, dired and the explorer call `ask-servers-before-files!`,
which becomes `DocumentJob::FilesWillChange`. `lsp/operating.rs` sends
`willRenameFiles`, `willDeleteFiles` and `willCreateFiles` to every server that offers
them, for each kind of change with files under its root that its registered filters
match (`lsp/glob.rs`), one question at a time: the next is asked once the last answer's
changes are made, so each is computed against the text the one before left. Changes it answers with go the way of `ServerEdit`, against the versions
it had when asked. Then `Event::TaskFinished` runs the command again with `"asked"`, a
note for the message and the command's own data, and the command acts on the files. It is
run just the same where no server asks to be asked, and after two seconds without an
answer. Buffers follow renames made this way, all at once (`follow_renames`), so names
that are swapped keep their texts.

Change annotations that changes or operations are marked with, and that ask for
confirmation, are listed in `ServerEdit::confirm`. A set with any is held as a preview
whatever the setting says, and is refused where changes are made quietly, before a save
or after typing.

With `preview-server-changes` on, changes are first written as a diff in
`*server changes*` (`Held`, `hold`), after being checked as they would be made.
`apply-server-changes` checks them again, against the versions the diff was made of, and
makes them; `discard-server-changes` refuses them. Either answers the server and removes
the buffer, and buffers opened only for changes that were not made are closed again. One
set waits at a time: a newer one refuses the older.

`applyEdit` is taken only within a minute of a command a user gave the server, and is for
that user.

The offers are listed under a heading for each kind (`ServerOffer`, `%offer-candidate`),
with an icon, and noted with whether the server prefers them and what they put right.

The diff of changes to be seen first is written by [the diff writer](diffs.md), which
colours it by the grammar of each file's buffer.

A code action is offered through the question `code-actions`, asked with what the server
last said is wrong on the cursor's line. `run-code-action!` resolves it where the server
does that, makes its changes and runs its command, in that order.

## Failures

A server whose queue of 4096 messages fills is ended. One that ends is started again after
1, 4 and 16 seconds; one that then runs for a minute is counted afresh. One with no
documents is ended after ten seconds. As Vyne stops it sends `shutdown` and `exit`, and
ends what has not left within a second.

## Limits

- Of the code lenses and code actions that are the editor's to carry out, only lenses
  that list places and `rust-analyzer`'s run lenses are. Its debug lenses need a
  debugger (milestone M16) and are not asked for.
- A server that stops over a notification, such as a change to a document, is not
  spared anything: only requests are watched.
- What a server said is wrong before its diagnostics were turned off goes as the server
  is started again.
- A snippet in a change goes in as its text, its lines as written, with no place
  selected. Changes to several files are undone one buffer
  at a time, and files made, renamed or deleted are not undone. A folder with files open
  is not renamed.
- A diff shown with `preview-server-changes` that is killed by hand leaves the server
  unanswered until newer changes come or the session ends.
- Code actions are asked for at the cursor, not for a selection, and are not offered
  unasked.
- Rows under the cursor's line are brought into view when the cursor moves, not when a
  server's words arrive. Paging counts the window as if they were not there.
- The note at the end of a line that is wider than the window is not seen.
- Only what is announced to a server works: opening, changing, saving and closing
  documents, diagnostics, going to definitions, declarations, type definitions and
  implementations, references, the symbols of a document and of a project, hover, completion, signature help, code lenses, renaming,
  formatting, code actions, changes before saving, changes that create, rename and
  delete files, and what is asked before files are renamed or deleted. The rest of the
  protocol is listed in the plan.
- The order in which servers are asked cannot be chosen.
- A partner that never answers leaves the request to it open until it stops.
- One server searches the project, also where several serve the buffer. Symbols of
  several roots are not searched together. A path outside the buffer's directory is
  listed in full.
- One signature is shown; the others of a name cannot be chosen.
- Every character typed in a served buffer becomes a message to the server crate, which
  drops those that are no trigger.
- A server that never answers a question leaves it waiting until the next is asked.
- A server that gives `textDocumentSync` as a bare number other than none is told of
  opening, closing and saving, without the text.
- A server's settings are the same for every project. Changing them starts the server
  again.
- Files changed outside the editor's documents are not told to servers.
- A server's progress is shown as a title and a percentage, the first of those under way
  in any server, and cannot be cancelled. The message that comes with it is left out.
- A server's standard error is not kept.
- Nothing holds back a server that sends faster than the editor reads.
- A server is not waited for to answer `shutdown` before `exit`.

## Testing

`vyne-server/src/lsp/text.rs` makes thousands of random changes and checks that applying
what is sent gives the same text. `vyne-server/tests/language.rs` runs a server written in
the test over pairs of sockets, so that no real one is needed. Other server tests are
given servers that say nothing. One test waits out the delays between starts, so takes
some twenty seconds.

Another, run only when asked for, gives each default server that is installed a project
with a mistake in it. On 2026-11-30 it passed with `rust-analyzer`, `gopls`, `clangd`,
`typescript-language-server`, Dart's, the JSON and YAML servers and `taplo`; Vue's was
tried in a window. Those for Python, shell, HTML and CSS have not been run.

```bash
cargo test -p vyne-server --test all language::the_servers_installed_here -- --ignored --nocapture
```

## Health

`vyne health` and `M-x language-health` are written from the same rows:
`%health-facts` (`health.scm`) says what is declared and by whom, and `health.rs` in
vyne-script looks for each program and writes the text. Nothing is loaded, fetched or
started while it looks.

Who declared a thing is `%origin` (`prelude.scm`) at the time: `vyne`, `helix` while
`catalogue.scm` loads, and `yours` once the engine has loaded what comes with Vyne.
Each declaration of a mode, server, debug adapter or grammar notes it, so one declared
again is the user's, in the editor as in the command. A package that comes with Vyne
and is turned on later counts as the user's.

The command's side is `health.rs` in vyne-server. As `vyne api` does, it starts a
`Runtime` with no server, and hands what it reports to an `Editor` that nothing runs,
which gives the choice within each group of servers. Before the user's files load, the
functions of Vyne's that write, send or start something and need no command to run them
(agents, Git and forge actions, HTTP, project and bookmark files, grammar and package
fetches) are replaced by ones that refuse. The init file is otherwise run as at startup:
Steel's own file and process functions work in it, and a grammar built before is loaded
by `grammar-source!`, as `load-grammar!` loads its library.
