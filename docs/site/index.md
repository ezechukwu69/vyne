# Vyne documentation

Vyne is an Emacs-style editor built with GPUI and configured in Scheme. It is early in
development: it can be tried, but is not ready for daily work.

## Guides

- [Running Vyne](running.md): the server and the command-line client
- [The window](gui.md): the basic graphical client
- [Editing](editing.md): files, recovery, selections, undo and redo
- [Commands and keys](keys.md): what the built-in commands do
- [Prompts](prompts.md): running commands and finding buffers and files
- [Windows](windows.md): splitting the screen and switching buffers
- [Recent keys](recent-keys.md): the last keys pressed and the commands they ran, on `C-h l`
- [Repeat maps](repeat-maps.md): keys that work alone after `C-x o`, resizing, undo
- [Where buffers open](display-rules.md): rules for the window a buffer appears in
- [Killing and saving buffers](buffers.md): closing buffers and saving several files
- [Searching](search.md): finding text in a buffer as you type
- [Killing and yanking](killing.md): selecting, moving text, words and pages
- [Going to a line](goto-line.md): moving by line number
- [Writing to another file](write-file.md): saving under another name
- [Directories](dired.md): listing, deleting, copying and renaming files
- [The explorer](explorer.md): a folder as a tree at the side
- [The start screen](start-screen.md): Open Board, recent projects, each with its board
- [Scheme](scheme.md): how commands are written
- [Configuring Vyne](configuration.md): the init file, trying code live, and fonts
- [Packages](packages.md): installing Scheme shared from Git, and safe start
- [Changing Vyne while it runs](live.md): running Scheme to change the editor
- [What can follow a key](which-key.md): the list shown after a prefix such as `C-x`
- [Modes and hooks](modes.md): keys and behaviour for one kind of buffer
- [Tasks](tasks.md): long work beside the editor
- [Help](help.md): what commands, functions, keys and settings do
- [Menus](menus.md): panels of keys that gather a command and its options
- [Themes and settings](themes.md): colours, fonts and sizes

## Scheme function reference

[The functions Vyne gives Scheme](reference/index.md), one page per category.
