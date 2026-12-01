<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: git

## `git-branch`

```scheme
(git-branch cx)
```

Return the branch checked out where the buffer's file is, or the start of the commit's name where none is, or #f if the file is in no repository or Git is not asked about it.

Example:

```scheme
(message! cx (or (git-branch cx) "no repository"))
```

## `git-change-texts`

```scheme
(git-change-texts cx change)
```

Return two texts for one change of git-changes, by its place in that list counted from zero: the file as the last commit has it, and that text with this change alone made to it.

Example:

```scheme
(unless (null? (git-changes cx)) (git-change-texts cx 0))
```

## `git-changes`

```scheme
(git-changes cx)
```

Return how the buffer's text, as the command began, differs from its file in the last commit, in the order of its lines (in a status line segment, as last found, which may be of the text a moment before): each change a list of its kind ("added", "changed", "removed" for lines gone from before a line, or "removed-after" for lines gone from the end), the line it is marked on, counted from zero, how many lines it has now and had then, the positions its lines start and end at, and the text it had. The list is empty where there are no changes or none are counted, as for a file Git does not track.

Example:

```scheme
(message! cx (number->string (length (git-changes cx))))
```

## `git-file-state`

```scheme
(git-file-state cx)
```

Return how the buffer's file stands in its repository: "committed", "added" for one to be committed, "untracked" or "ignored", or #f as git-branch does.

Example:

```scheme
(message! cx (or (git-file-state cx) "unknown"))
```

## `git-statuses`

```scheme
(git-statuses path)
```

Return what has changed since the last commit of what the directory at a full path holds, each as a list of its name and "modified", "added", "untracked" or "conflicted". A directory in it is "untracked" if all of it is, and otherwise "modified" if anything in it has changed. The list is empty outside a repository. Nothing a repository's configuration names is run, so a file that a filter of its own would make the same as the commit's is said to be modified. It runs Git: call it in a task (see start-task!).

Example:

```scheme
(start-task! cx "git" "say" (lambda () (git-statuses "/")))
```
