<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: projects

## `add-project!`

```scheme
(add-project! path)
```

Make the directory at a whole path a project, its root as a .vyne-project file in it would, and put it first among those known. It stays one from one run of Vyne to the next until forget-project!. Return its root, without a / at its end; a path that is not a directory there is an error.

Example:

```scheme
(lambda () (add-project! "/home/ada/notes"))
```

## `add-project-finder!`

```scheme
(add-project-finder! name procedure)
```

Find projects of a kind of your own, or replace the finder of its name. The procedure is given an absolute path and returns the root of the project it is in, an absolute path of a directory, or #f. Finders are asked in the order added, before Vyne looks for version control and markers.

Example:

```scheme
(add-project-finder! 'homes
  (lambda (path) (if (starts-with? path "/srv/site/") "/srv/site" #f)))
```

## `current-project`

```scheme
(current-project cx)
```

Return the root of the project of the directory file names are asked in, as default-directory says it, or #f.

Example:

```scheme
(current-project cx)
```

## `define-project-command!`

```scheme
(define-project-command! name description procedure)
```

Add something to offer once a project is chosen with project-switch-project, or replace what has its name. The procedure is given the command's context and the project's root. It may ask, open files and do what other commands do.

Example:

```scheme
(define-project-command! 'readme "Open the project's README.md."
  (lambda (cx root) (open-file! cx (string-append root "/README.md"))))
```

## `forget-project!`

```scheme
(forget-project! root)
```

Take a project out of those known, and out of those added with add-project!, trust its settings file and tools no longer, take back the settings it gave and what was kept or held for it with project-data and project-state.

Example:

```scheme
(lambda () (forget-project! "/home/ada/work"))
```

## `known-projects`

```scheme
(known-projects)
```

Return the roots of the projects known, the one a file was opened in last first. They are kept from one run of Vyne to the next, in the directory the project-state-directory setting names.

Example:

```scheme
(known-projects)
```

## `open-projects`

```scheme
(open-projects cx)
```

Return the roots of the projects that have a buffer, each once, in the order of buffer-names.

Example:

```scheme
(open-projects cx)
```

## `project-buffers`

```scheme
(project-buffers cx root)
```

Return the names of the buffers whose file, or the directory they list, is in the project of this root, and not in one inside it.

Example:

```scheme
(project-buffers cx "/home/ada/work")
```

## `project-data`

```scheme
(project-data root name)
```

Return the text kept for a project under a name, or #f. What is kept is Vyne's own, in the state directory, from one run to the next: not the project's, so nothing in it is a project's to run. Use it for what you set for a project, such as debug configurations.

Example:

```scheme
(project-data "/home/ada/work" "debug-configs")
```

## `project-data-keys`

```scheme
(project-data-keys root)
```

Return the names that text is kept under for a project, sorted.

Example:

```scheme
(project-data-keys "/home/ada/work")
```

## `project-data-remove!`

```scheme
(project-data-remove! root name)
```

Take what is kept for a project under a name away, if anything is.

Example:

```scheme
(project-data-remove! "/home/ada/work" "debug-configs")
```

## `project-data-set!`

```scheme
(project-data-set! root name text)
```

Keep text for a project under a name, from one run of Vyne to the next. Neither the name nor the text holds a NUL character. Forgetting the project takes it away.

Example:

```scheme
(project-data-set! "/home/ada/work" "debug-configs" "run
test")
```

## `project-directory`

```scheme
(project-directory cx)
```

Return the root of the current project, or if there is none the directory of the buffer, as buffer-directory says. This is where a program run for the buffer, such as a compiler, a formatter or a debugger, should run.

Example:

```scheme
(project-directory cx)
```

## `project-name`

```scheme
(project-name root)
```

Return what a project is called: the last part of its root.

Example:

```scheme
(project-name "/home/ada/work")
```

## `project-root`

```scheme
(project-root path)
```

Return the root of the project that an absolute path is in, without a / at its end, or #f. A finder of add-project-finder! counts first. Otherwise it is the nearest directory, from the path up, that holds .git, .hg, .jj, .svn or .vyne-project or was added with add-project!, or if none does, the nearest that holds a file the project-markers setting names. Only what is on disk is looked at; nothing is run.

Example:

```scheme
(project-root "/home/ada/work/notes.txt")
```

## `project-state`

```scheme
(project-state root name)
```

Return the value held for a project under a name, or #f. Held values last as long as Vyne runs and are shared by every client of the server; use project-data for what is to be kept.

Example:

```scheme
(project-state "/home/ada/work" 'adapter)
```

## `project-state-remove!`

```scheme
(project-state-remove! root name)
```

Stop holding what a project has under a name.

Example:

```scheme
(project-state-remove! "/home/ada/work" 'adapter)
```

## `project-state-set!`

```scheme
(project-state-set! root name value)
```

Hold any value for a project under a name while Vyne runs.

Example:

```scheme
(project-state-set! "/home/ada/work" 'adapter 3)
```

## `remember-project!`

```scheme
(remember-project! root)
```

Put a project first among those known, which holds up to 200.

Example:

```scheme
(lambda () (remember-project! "/home/ada/work"))
```
