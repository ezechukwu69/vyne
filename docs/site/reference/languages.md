<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: languages

## `%declare-language-server-group!`

```scheme
(%declare-language-server-group! name servers)
```

Tell the core which declared language servers are alternatives for one language: see define-language-server-group!.

Example:

```scheme
(lambda () (%declare-language-server-group! "python" (list "ty" "pyright")))
```

## `%disable-language-server-features!`

```scheme
(%disable-language-server-features! name features)
```

Tell the core what a declared language server goes without: see disable-language-server-features!.

Example:

```scheme
(lambda () (%disable-language-server-features! "gopls" (list)))
```

## `%override-language-server-settings!`

```scheme
(%override-language-server-settings! name settings)
```

Tell the core what is set over a declared language server's settings: see override-language-server-settings!.

Example:

```scheme
(lambda () (%override-language-server-settings! "gopls" ""))
```

## `%set-language-server-settings!`

```scheme
(%set-language-server-settings! name settings)
```

Tell the core what is set for a declared language server: see set-language-server-settings!.

Example:

```scheme
(lambda () (%set-language-server-settings! "gopls" ""))
```

## `%set-language-server-trace!`

```scheme
(%set-language-server-trace! name level)
```

Tell the core how much a declared language server is to report of its working: see set-language-server-trace!.

Example:

```scheme
(lambda () (%set-language-server-trace! "gopls" ""))
```

## `answer-language-server!`

```scheme
(answer-language-server! cx number title)
```

After the command ends, tell the language server that asked the question of this number which of what it offered was chosen: nothing, if it offered no such title. The command answer-language-server is given the number.

Example:

```scheme
(unless (null? (command-data cx)) (answer-language-server! cx (string->number (car (command-data cx))) "Reload"))
```

## `apply-formatted!`

```scheme
(apply-formatted! cx id version text save command)
```

After the command ends, make the buffer of a number hold the text, as one change that keeps selections where their lines stay, if its text is still of the version given (see buffer-version). With save true, a buffer that changed is then written, without the hooks of saving. Then run the command, if its name is not empty, with the command-data "formatted" and "done", "unchanged", "stale" or "refused".

Example:

```scheme
(apply-formatted! cx (buffer-id cx "*scratch*") (buffer-version cx (buffer-id cx "*scratch*")) "text\n" #f "")
```

## `ask-all-diagnostics!`

```scheme
(ask-all-diagnostics! cx command)
```

After the command ends, run the command with the command-data "diagnostics" and then, for each thing said to be wrong, in the open buffers and in files a language server reports that are not open, six strings: its file or else buffer name, the line from one, the bytes into the line, the severity, the message and what found it.

Example:

```scheme
(ask-all-diagnostics! cx "show-diagnostics")
```

## `ask-language-server!`

```scheme
(ask-language-server! cx question command)
```

After the command ends, ask this buffer's language server about the cursor, and later run a command with the answer, without anything waiting. The question is "definition", "declaration", "type-definition", "implementation", "references", "hover", "highlights", "prepare-rename", "code-actions", "incoming-calls", "outgoing-calls", "supertypes", "subtypes", "document-link", "moniker", "folds", "selections" or "linked-ranges". The calls, the types and a link are places. For a moniker it is "told" and the name, or an empty string. For highlights it is "ranges" and then, for each use, the positions in the buffer where it starts and ends. Folds are "ranges" too, from where the first line of each part starts to where its last one does, and so are selections: what is at the cursor, then each larger part around it. Linked ranges are what is edited along with what is at the cursor, itself among them. For places the command's command-data is "places" and then, for each, its path, its line counted from one, the bytes into the line and what the line reads. For hover it is "told" and what the server says. For prepare-rename it is "told" and the name that would be changed. For code-actions it is "actions" and then, for each thing offered, its number, what it reads, its kind, which is "fix", "refactor", "source" or "other", and a note, which may be empty. The answer is dropped if the text or the cursor has changed meanwhile, and asking again drops what was asked before.

Example:

```scheme
(ask-language-server! cx "definition" "go-to-definition")
```

## `ask-language-server-question!`

```scheme
(ask-language-server-question! cx)
```

After the command ends, have the command answer-language-server run with the latest question of a language server that is yet to be answered, or say that none is asking.

Example:

```scheme
(ask-language-server-question! cx)
```

## `ask-project-diagnostics!`

```scheme
(ask-project-diagnostics! cx)
```

After the command ends, ask the language servers of this buffer for what is wrong in their whole project, not only in the open files. What they say is added to what ask-all-diagnostics! lists, and the diagnostics-changed-hook runs as it comes; a server that cannot say it is named in a message.

Example:

```scheme
(ask-project-diagnostics! cx)
```

## `ask-servers-before-files!`

```scheme
(ask-servers-before-files! cx changes command data)
```

After the command ends, ask each language server that asks to be asked, in turn and for each kind of change, what it would change before files are renamed, deleted or made, such as the lines that import them, and make that. Then, or at once where none does, and in two seconds at most where one does not answer, run the command. Its command-data is "asked", what to say of the server's changes, which is empty or a clause beginning with a semicolon, and then data. Changes are as for tell-servers-of-files!, and nothing is done to any file by this.

Example:

```scheme
(ask-servers-before-files! cx (list (list "/tmp/a.rs" "/tmp/b.rs")) "beginning-of-buffer" (list))
```

## `buffer-language-servers`

```scheme
(buffer-language-servers cx)
```

Return the names of the language servers this buffer is a document of, in the order of the names; none if no server serves it. A server that failed to start is among them.

Example:

```scheme
(unless (null? (buffer-language-servers cx)) (message! cx (car (buffer-language-servers cx))))
```

## `code-lenses`

```scheme
(code-lenses cx)
```

Return what language servers offer beside the lines of this buffer, such as running a test, in the order of its text: each a list of its line, counted from zero, what it reads, and the number run-code-lens! knows it by.

Example:

```scheme
(message! cx (number->string (length (code-lenses cx))))
```

## `define-formatter!`

```scheme
(define-formatter! mode commands)
```

Format buffers of a major mode with these programs, each a list of its name and arguments, run in order on the text, the one before's output being the next one's input. They run in the project's directory without a shell; {file} in a word is the buffer's file and the word {edition} its Rust edition. They are used instead of a language server's formatting. An empty list takes the mode's formatters away.

Example:

```scheme
(define-formatter! "python-mode" (list (list "ruff" "check" "--fix-only" "--stdin-filename" "{file}" "-") (list "ruff" "format" "--stdin-filename" "{file}" "-")))
```

## `define-language-server!`

```scheme
(define-language-server! name command modes roots [files options])
```

Declare a language server, in place of any of its name. The command is a list of the program and its arguments; an empty list takes the server away. Modes is a list of lists, each a major mode's name and what the protocol calls its language. Roots lists the files that mark a project's root, the first found above a file winning. Files, if given and not empty, is a regular expression a file's whole path must match. Options are the server's initialization options, written in JSON, in which ${package-of:program} stands for the directory of the package that a program on the path is part of. A server runs with all of your permissions, and may run a project's own code.

Example:

```scheme
(define-language-server! "zls" (list "zls") (list (list "zig-mode" "zig")) (list "build.zig"))
```

## `define-language-server-group!`

```scheme
(define-language-server-group! name servers)
```

Declare language servers, by name, as alternatives for one language, in the order they are tried, in place of any group of the name. Declare the servers first. Only the first whose program is on the path runs; the setting NAME-language-server names one outright, and NAME-language-servers-together, if true, runs every one found. Define both settings with define-setting for a group of your own. The command list-language-servers says which ran and why.

Example:

```scheme
(define-language-server-group! "python" (list "pyrefly" "ty"))
```

## `define-linter!`

```scheme
(define-linter! mode name command pattern fix)
```

Check buffers of a major mode with a program that reads the text on its input, in place of a linter of this name. The pattern is a regular expression tried on each line it prints, whose four groups are the line and column from one, the severity, which may be empty for a warning, and the message. The fix, if not an empty list, is a program that prints the text mended, for lint-fix. What a linter finds are diagnostics, with the linter's name as their source.

Example:

```scheme
(define-linter! "sh-mode" "shellcheck" (list "shellcheck" "-f" "gcc" "-") "^-:(\\d+):(\\d+): (\\w+): (.*)$" (list))
```

## `diagnostics`

```scheme
(diagnostics cx)
```

Return what language servers say is wrong in this buffer, in the order of its text: each a list of where it starts, where it ends, how bad it is ("error", "warning", "information" or "hint"), the message, what found it and its code, the last two empty where not said.

Example:

```scheme
(unless (null? (diagnostics cx)) (message! cx (list-ref (car (diagnostics cx)) 3)))
```

## `disable-language-server-features!`

```scheme
(disable-language-server-features! name features)
```

Have a language server go without parts of the protocol, in place of any given before: a list of experimental, progress, configuration, workspace-folders, diagnostics, code-lens, completion, signature-help, hover, highlights, code-action, rename, format, commands, definition, declaration, type-definition, implementation, references, symbols, did-save, call-hierarchy, type-hierarchy, document-links, monikers, pull-diagnostics, will-save, semantic-tokens, folding-ranges, selection-ranges, on-type-formatting, linked-editing and inlay-hints. An empty list brings all back. The server is started again.

Example:

```scheme
(disable-language-server-features! "gopls" (list "code-lens"))
```

## `format-with-server!`

```scheme
(format-with-server! cx)
```

After the command ends, have the language server lay out the buffer, or what is selected, with the indentation the setting indent-unit says. Nothing is changed if the text has changed meanwhile.

Example:

```scheme
(when (language-server-buffer? cx) (format-with-server! cx))
```

## `format-with-server-and-save!`

```scheme
(format-with-server-and-save! cx)
```

As format-with-server!, and then, once the server's changes are made, write the buffer without the hooks of saving. For formatting from file-saved-hook.

Example:

```scheme
(when (language-server-buffer? cx) (format-with-server-and-save! cx))
```

## `forward-server-requests!`

```scheme
(forward-server-requests! name notification partner command reply)
```

Have another server answer what a declared one cannot. When the server named sends the notification, holding a list of one list of a number, a command and its argument, run the partner's command with the last two, and send the server the reply with the number and the body of what came of it, or with nothing if the partner cannot say. Declaring the server again ends this.

Example:

```scheme
(forward-server-requests! "vue" "tsserver/request" "typescript-vue" "typescript.tsserverRequest" "tsserver/response")
```

## `language-server-buffer?`

```scheme
(language-server-buffer? cx)
```

Return whether a language server serves this buffer.

Example:

```scheme
(if (language-server-buffer? cx) (ask-language-server! cx "hover" "show-it"))
```

## `language-server-choices`

```scheme
(language-server-choices cx)
```

Return lines saying, for each language with several servers declared by define-language-server-group!, which of them run and why, then each candidate and whether it runs. None if there is no group.

Example:

```scheme
(for-each (lambda (line) (message! cx line)) (language-server-choices cx))
```

## `language-servers`

```scheme
(language-servers cx)
```

Return a list for each declared language server: its name, its program, "alternative" if it is a group's candidate that is not run or else an empty string, then the major modes it serves.

Example:

```scheme
(for-each (lambda (row) (message! cx (car row))) (language-servers cx))
```

## `override-language-server-settings!`

```scheme
(override-language-server-settings! name settings)
```

Set some of a language server's settings over what is set for it, as JSON: objects are gone into, and everything else replaces. They stay if the server is declared or its settings set again; an empty string takes them away. The server is started again.

Example:

```scheme
(override-language-server-settings! "gopls" "{\"gopls\": {\"gofumpt\": true}}")
```

## `rename-symbol!`

```scheme
(rename-symbol! cx name)
```

After the command ends, have the language server give what is at the cursor this name, in every file it finds it. The changes are made all together or not at all, and files are left unsaved. A message says what was done, or why nothing was.

Example:

```scheme
(when (language-server-buffer? cx) (rename-symbol! cx "total"))
```

## `restart-language-servers!`

```scheme
(restart-language-servers! cx)
```

After the command ends, stop the language servers of this buffer and start them again.

Example:

```scheme
(restart-language-servers! cx)
```

## `run-code-action!`

```scheme
(run-code-action! cx number)
```

After the command ends, have the language server do what it offered under this number, in answer to the question "code-actions": make its changes, all together or not at all, and run its command. A message says what was done, or why it was not.

Example:

```scheme
(when (pair? (command-data cx))
  (run-code-action! cx (string->number (cadr (command-data cx)))))
```

## `run-code-lens!`

```scheme
(run-code-lens! cx number)
```

After the command ends, have the language server carry out what the code lens of this number offers: see code-lenses. A message says why if it cannot.

Example:

```scheme
(unless (null? (code-lenses cx)) (run-code-lens! cx (list-ref (car (code-lenses cx)) 2)))
```

## `set-language-server-settings!`

```scheme
(set-language-server-settings! name settings)
```

Set what a declared language server is told is set, written in JSON as the server's own documentation names the settings, in place of anything set before; an empty string sets nothing. The server is given it as it starts and whenever it asks, and one that is running is started again. Declare the server first: declaring it again drops its settings.

Example:

```scheme
(set-language-server-settings! "gopls" "{\"gopls\": {\"staticcheck\": true}}")
```

## `set-language-server-trace!`

```scheme
(set-language-server-trace! name level)
```

Ask a declared language server to report its working, which goes into the log of what servers say: the level is messages, or verbose for more with each; an empty string asks for nothing. The server is started again. It stays if the server is declared again.

Example:

```scheme
(set-language-server-trace! "gopls" "messages")
```

## `set-linter-diagnostics!`

```scheme
(set-linter-diagnostics! cx id version source findings)
```

After the command ends, put what a linter of the name source found in the buffer of a number in place of what it found before, if the text is still of the version given. Each finding is a list of strings: the line and the column in characters, both from one, the severity ("error", "warning", "information" or "hint"), the message and the code. They are diagnostics like a language server's.

Example:

```scheme
(set-linter-diagnostics! cx (buffer-id cx "*scratch*") (buffer-version cx (buffer-id cx "*scratch*")) "mine" (list (list "1" "1" "warning" "unused" "")))
```

## `show-signature!`

```scheme
(show-signature! cx)
```

After the command ends, ask the language server for the signature of the function being called at the cursor, and show it until the cursor leaves the call. A message says if no server serves the buffer or none is known there.

Example:

```scheme
(when (language-server-buffer? cx) (show-signature! cx))
```

## `tell-servers-of-files!`

```scheme
(tell-servers-of-files! cx changes)
```

After the command ends, have the buffers of what was renamed visit it where it now is, and tell the language servers that files were made, renamed or deleted, those under a server's root that asks to hear of it. Each change is a list of the path that was, empty for a new file, and the path that is, empty for a deleted one, as take-file-changes returns them.

Example:

```scheme
(tell-servers-of-files! cx (take-file-changes))
```
