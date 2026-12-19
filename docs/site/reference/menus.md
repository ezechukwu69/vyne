<!-- Generated from the functions' documentation; do not edit. -->

# Scheme functions: menus

## `add-menu-entry!`

```scheme
(add-menu-entry! name heading entry)
```

Add an entry to the menu of a name, under a heading, which is added if the menu has none of it. An entry of the same keys there is replaced. A menu there is none of is an error.

Example:

```scheme
(add-menu-entry! 'help-menu "Find"
  (menu-action "u" "Undo" (lambda (cx arguments) (undo! cx))))
```

## `define-menu`

```scheme
(define-menu name title description groups)
```

Define a menu, or replace the one of its name, with the command of its name that opens it, which is returned. Each group is a list of a heading and then its entries, made with menu-switch, menu-option, menu-action and menu-submenu. In every menu ? shows what the next key chosen is, DEL goes back from a submenu, and C-g leaves.

Example:

```scheme
(define-menu 'greet-menu "Greet" "Choose a greeting."
  (list (list "How"
              (menu-switch "- l" "Loudly" "loud")
              (menu-action "g" "Greet"
                (lambda (cx arguments)
                  (message! cx (if (null? arguments) "hello" "HELLO")))))))
```

## `menu-action`

```scheme
(menu-action keys description procedure)
```

Return a menu entry that closes the menu and calls a procedure with a command's context and the arguments of the switches and options that are set, in the order the menu lists them.

Example:

```scheme
(menu-action "c" "Count" (lambda (cx arguments) (message! cx (to-string (length arguments)))))
```

## `menu-destructive`

```scheme
(menu-destructive entry . note)
```

Return the menu entry marked as one that destroys something, which a menu shows with its label in the error colour and the note beside it ("asks first" if none is given). Say "asks first" only of an action that asks before it does anything.

Example:

```scheme
(menu-destructive (menu-action "k" "Drop" (lambda (cx arguments) (message! cx "dropped"))))
```

## `menu-option`

```scheme
(menu-option keys description argument)
```

Return a menu entry that holds a value the user types. While it has one, the argument followed by the value is among those given to the menu's actions. Choosing it again clears it.

Example:

```scheme
(menu-option "- m" "Message" "message=")
```

## `menu-submenu`

```scheme
(menu-submenu keys description name)
```

Return a menu entry that goes to the menu of a name. DEL there comes back.

Example:

```scheme
(menu-submenu "h" "Help" 'help-menu)
```

## `menu-switch`

```scheme
(menu-switch keys description argument)
```

Return a menu entry that is on or off. While it is on, the argument is among those given to the menu's actions.

Example:

```scheme
(menu-switch "- v" "Say more" "verbose")
```

## `menu-unavailable`

```scheme
(menu-unavailable entry why)
```

Return the menu entry as one that cannot act now: the menu draws it muted with why beside it, and its keys say why and leave the menu open.

Example:

```scheme
(menu-unavailable (menu-action "p" "Pause" (lambda (cx arguments) (message! cx "paused"))) "nothing runs")
```
