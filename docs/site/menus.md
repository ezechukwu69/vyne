# Menus

A menu is a panel at the bottom of the window that gathers a command and its options. It
stays open while you set switches and options, until you choose an action. `C-h C-h` opens
the one built in, for [help](help.md).

## Using a menu

| Press | To |
|---|---|
| An entry's keys | Switch it on or off, type its value, open its menu, or run its action |
| `?`, then an entry's keys | Hear what the entry is, without choosing it |
| `C-x s` | [Save what is set](#defaults-and-earlier-arguments) as the menu's defaults |
| `M-p`, `M-n` | Set the menu as it was used before, or after |
| `DEL` | Go back from a menu opened from another |
| `C-g` | Leave |

A switch or option shows, in brackets, what it passes to the actions; it is highlighted
while set. Choosing a set option again clears it. While a menu is open, other keys type
nothing.

In the help menu, `- c` limits the search to commands, and `a` asks what to look for.

## Defaults and earlier arguments

`C-x s` saves the switches and options now set as the menu's defaults: the menu starts
with them every time, in later runs of Vyne too. To have none again, clear everything and
press `C-x s`. Defaults are saved in `~/.local/state/vyne/menus/defaults`, apart from
your configuration, in a file only you can read.

Each time you choose an action, the menu remembers what was set. `M-p` sets the menu as it
was the last time, and again the time before; `M-n` goes back the other way, ending with
nothing set. These are kept as [answers to prompts](prompts.md#saved-history) are: until
the server stops, or from run to run if `save-history` is on, and `M-x forget-history`
forgets them.

Both apply to the switches and options of the menu you are looking at, so a menu with
none does not offer them.

## Making a menu

`define-menu` makes the menu and the command of its name that opens it:

```scheme
(define-menu 'greet-menu "Greet" "Choose a greeting."
  (list
    (list "How"
          (menu-switch "- l" "Loudly" "loud")
          (menu-option "- n" "Name" "name=")
          (menu-action "g" "Greet"
                       (lambda (cx arguments)
                         (message! cx (string-join arguments " ")))))))
(bind-key "C-c g" 'greet-menu)
```

An action is given a command's context and the arguments set, in the order the menu lists
them: `("loud" "name=Ada")` here.

Each group is a heading followed by its entries: `menu-switch`, `menu-option`,
`menu-action` and `menu-submenu`. Every entry needs a description. A menu keeps `C-g`, and
`?`, `DEL`, `C-x`, `M-p` and `M-n` as first keys, for itself, and no entry's keys may be,
or start, another's.
`menu-destructive` marks an entry that destroys something: the menu draws its label in the
error colour with a note beside it, "asks first" unless another is given, which only an
action that does ask before it does anything should say.
`menu-unavailable` marks one that cannot act now: the menu draws it muted with a reason beside
it, and its keys say the reason and leave the menu open.

In an open menu the arrow keys and `C-n` and `C-p` choose a row, which is drawn highlighted,
and `RET` runs it as if its keys were typed. An entry keyed by one of those keys itself keeps
it. The menu begins on the entry keyed `RET` if it has one, else on its first action, below its
arguments. A menu taller than its window shows the rows about the chosen one and says how many
more there are.

Defining a menu again replaces it. To add to a menu that
exists, such as a built-in one:

```scheme
(add-menu-entry! 'help-menu "Describe"
  (menu-action "g" "The greeting menu"
               (lambda (cx arguments) (run-command! cx 'greet-menu))))
```

See the [function reference](reference/menus.md).

## Limits

- Defaults belong to a menu's name and its entries' keys: change an entry's keys, and
  what was saved for it no longer applies.
- A menu opened from another has its own defaults and history; an action is given, and
  remembers, only what is set in the menu it is in.
- An option's value is typed; it cannot be chosen from a list.
- Defining menus has no way to remove an entry, other than defining the menu again.
