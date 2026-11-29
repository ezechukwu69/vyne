# Menus

A menu is a panel at the bottom of the window that gathers a command and its options. It
stays open while you set switches and options, until you choose an action. `C-h C-h` opens
the one built in, for [help](help.md).

## Using a menu

| Press | To |
|---|---|
| An entry's keys | Switch it on or off, type its value, open its menu, or run its action |
| `?`, then an entry's keys | Hear what the entry is, without choosing it |
| `DEL` | Go back from a menu opened from another |
| `C-g` | Leave |

A switch or option shows, in brackets, what it passes to the actions; it is highlighted
while set. Choosing a set option again clears it. While a menu is open, other keys type
nothing.

In the help menu, `- c` limits the search to commands, and `a` asks what to look for.

## Making a menu

`define-menu` makes the menu and the command of its name that opens it:

```scheme
(define-menu "greet-menu" "Greet" "Choose a greeting."
  (list
    (list "How"
          (menu-switch "- l" "Loudly" "loud")
          (menu-option "- n" "Name" "name=")
          (menu-action "g" "Greet"
                       (lambda (cx arguments)
                         (message! cx (string-join arguments " ")))))))
(bind-key "C-c g" "greet-menu")
```

An action is given a command's context and the arguments set, in the order the menu lists
them: `("loud" "name=Ada")` here.

Each group is a heading followed by its entries: `menu-switch`, `menu-option`,
`menu-action` and `menu-submenu`. Every entry needs a description. A menu keeps `C-g`, and
`?` and `DEL` as first keys, for itself, and no entry's keys may be, or start, another's.
Defining a menu again replaces it. To add to a menu that
exists, such as a built-in one:

```scheme
(add-menu-entry! "help-menu" "Describe"
  (menu-action "g" "The greeting menu"
               (lambda (cx arguments) (run-command! cx "greet-menu"))))
```

See the [function reference](reference/menus.md).

## Limits

- Switches and options are forgotten when the menu closes: they cannot be saved as
  defaults or recalled.
- An option's value is typed; it cannot be chosen from a list.
- Defining menus has no way to remove an entry, other than defining the menu again.
- Tried through simulated keys and the command-line client, not on a physical keyboard.
