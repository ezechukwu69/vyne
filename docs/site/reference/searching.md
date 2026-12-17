<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: searching

## `matching-lines`

```scheme
(matching-lines cx id pattern limit)
```

Return the lines of the buffer of a number that a regular expression matches, at most so many: each a list of strings, its number from zero, its text, and where each match starts and ends in it, in bytes, joined by spaces. Capitals count only if the pattern has one. A pattern that cannot be read is an error.

Example:

```scheme
(matching-lines cx (buffer-id cx (buffer-name cx)) "[0-9]+" 100)
```

## `project-lines-apply!`

```scheme
(project-lines-apply! cx id changes command)
```

After the command ends, change lines of the files of a project search as the list of strings changes say, four for each: the file's whole path, the line counted from one, the line as the search found it and the text it is to have, which has no line break. It is done as project-replace-apply! does it, to the buffers' own text, with a line that has changed since left alone and reported, in one step that project-replace-undo! undoes. It is how the lines of a results buffer that were edited by hand are made in the files. The command's command-data is as project-replace-apply! gives it.

Example:

```scheme
(project-lines-apply! cx 1 (list "/home/ada/work/a.txt" "3" "old" "new") "show-applied")
```

## `project-replace-apply!`

```scheme
(project-replace-apply! cx id command)
```

After the command ends, make the replacement planned for a project search, and run the command. Each file is changed in its buffer, which is opened if it is not, and left unsaved. A line whose buffer no longer holds the line the search found, unsaved changes included, is left as it is, as is one in a read-only buffer or a file that cannot be read. The changes to a buffer are one transaction, and those of every file of the search are undone together by project-replace-undo!. The command's command-data is "applied", the number, how many lines were changed and in how many buffers, and then three strings for each line that was left: the file's whole path, its line counted from one and why.

Example:

```scheme
(project-replace-apply! cx 1 "show-applied")
```

## `project-replace-discard!`

```scheme
(project-replace-discard! cx id)
```

After the command ends, drop the replacement planned for a project search without making it.

Example:

```scheme
(project-replace-discard! cx 1)
```

## `project-replace-plan!`

```scheme
(project-replace-plan! cx id matches template command)
```

After the command ends, work out what replacing in some of the matches of a project search would do, without changing anything, and run the command with it. matches are the numbers of those to replace, counted from zero as the search tells them, or none for all. In a regular expression search the template may use $1 and ${name} for the groups of what matched, and $$ for a $; otherwise it is the text as it is. The command's command-data is "plan", the number, how many lines would change, and then four strings for each: the file's whole path, its line counted from one, the line and what it would become. A line with several matches is changed once, with all that were chosen. A line whose replacement is no different, or that was too long to keep, is left out. A plan replaces the one before it.

Example:

```scheme
(project-replace-plan! cx 1 (list) "fixed" "show-plan")
```

## `project-replace-undo!`

```scheme
(project-replace-undo! cx id command)
```

After the command ends, undo every change the replacements of a project search made, in all the buffers, as one step, and run the command. If any of those buffers has been changed since, nothing is undone. The command's command-data is "undone", the number and how many buffers, or "not-undone", the number and why.

Example:

```scheme
(project-replace-undo! cx 1 "show-undone")
```

## `project-reserve!`

```scheme
(project-reserve! cx id)
```

After the command ends, keep a project search's number for lines you list yourself, such as the places a language server gives, so that project-lines-apply! and project-replace-undo! work on it. Nothing is searched, and project-replace-plan! says it cannot be planned. project-search-end! lets it go.

Example:

```scheme
(project-reserve! cx 1)
```

## `project-search!`

```scheme
(project-search! cx id root text options command)
```

After the command ends, search the files of the project at the whole path root for text on threads of their own, and run the command with what they find as they find it. id is a number you choose for the search, which a later search of the same number replaces, stopping it. The options are strings: "regex" or "literal" (the default), "ignore-case", "match-case" or "smart-case" (the default: capitals count if the text has one), "context" to give each match the lines that open the functions, types and blocks around it, "around=N" to add the N lines either side of it (up to 20), and "include=PATTERN" and "exclude=PATTERN", patterns written as in a .gitignore, of the files to search and to leave out. Files that .gitignore files and .git/info/exclude leave out, files over 4 MiB, and files that are not text are not searched; open buffers with unsaved changes are searched as they are. Lines are matched one at a time. The command's command-data is "hits", the number, how many matches came before, and then six strings for each: the file's path from the root, its line counted from one, the bytes into the line that the match starts and ends at, the line, and the context, which is lines of a number counted from one, a tab and the line, joined by line breaks. It is later "done", the number, how many files were searched, "true" if there were more matches than are kept, and why the search failed, which is empty if it did not. A search that is stopped says no more. A match is known by how many came before it, counting from zero.

Example:

```scheme
(project-search! cx 1 "/home/ada/work" "TODO" (list "context" "exclude=*.md") "show-matches")
```

## `project-search-end!`

```scheme
(project-search-end! cx id)
```

After the command ends, stop the project search of a number, if it is running, and forget what it found and any replacement planned. Nothing that was replaced is undone.

Example:

```scheme
(project-search-end! cx 1)
```

## `search-regexp`

```scheme
(search-regexp cx id pattern from)
```

As search-text, for the first stretch that a regular expression matches. A pattern that cannot be read is an error.

Example:

```scheme
(search-regexp cx (buffer-id cx (buffer-name cx)) "[0-9]+" 0)
```

## `search-regexp-backward`

```scheme
(search-regexp-backward cx id pattern before)
```

As search-regexp, for the last stretch that begins before a position.

Example:

```scheme
(search-regexp-backward cx (buffer-id cx (buffer-name cx)) "[0-9]+" (buffer-size cx))
```

## `search-text`

```scheme
(search-text cx id text from)
```

Return where a text first is, at or after a position, in the buffer of a number as it was when the command began, as a list of its start and end, or #f if it is not found. Capitals count. For the buffer shown, give (buffer-id cx (buffer-name cx)).

Example:

```scheme
(search-text cx (buffer-id cx (buffer-name cx)) "TODO" 0)
```

## `text-matches`

```scheme
(text-matches cx text start end words limit)
```

Return where a text is between two positions of the buffer, each place as a list of its start and end, none over another. Capitals count, and a text may run over the ends of lines. With words true, a text that is a word is not found inside a longer one. There are at most as many as the limit, the first ones in order; with a negative limit, the last ones, from the end.

Example:

```scheme
(text-matches cx "TODO" 0 (buffer-size cx) #t 100)
```
