<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: projects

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

Take a project out of those known, trust its settings file no longer, and take back the settings it gave.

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

## `project-buffers`

```scheme
(project-buffers cx root)
```

Return the names of the buffers whose file, or the directory they list, is in the project of this root, and not in one inside it.

Example:

```scheme
(project-buffers cx "/home/ada/work")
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

Return the root of the project that an absolute path is in, without a / at its end, or #f. A finder of add-project-finder! counts first. Otherwise it is the nearest directory, from the path up, that holds .git, .hg, .jj, .svn or .vyne-project, or if none does, the nearest that holds a file the project-markers setting names. Only what is on disk is looked at; nothing is run.

Example:

```scheme
(project-root "/home/ada/work/notes.txt")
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
