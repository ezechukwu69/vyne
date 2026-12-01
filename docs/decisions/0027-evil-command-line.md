# 0027: Evil's command line is a prompt, and its leader keys are prefixes

Date: 2026-11-30. Status: accepted.

## Context

The owner asked for Neovim's default keys, a leader and a local leader key, and a command
line on `:` with suggestions as you type, which also runs Vyne's commands.

## Options

For the command line:

- **A line of the core's own**, with its own completion: closest to Neovim, and a second
  way of asking beside prompts.
- **A prompt whose candidates a script computes**, with the typed line first.

For the leader:

- **A command on the key that reads the keys after it** and looks them up in a table.
- **Prefix bindings** in the states' keymaps, once the key's own command is taken off.

## Decision

The prompt, and prefix bindings. The core gained `accept-any-input!`, so that a line can
be run before its candidates come, a keymap for one command's prompt
(`prompt:<command>`), and `unbind-key-in`. Leader mappings then show in help and in the
list of keys that may follow, as any other binding does.

As in Neovim, there are no mappings after the leader until the user makes one. Keys that
Vyne's users rely on in every state stay: `C-x`, `C-c` and `C-h`.

## Consequences

- The command line looks and answers as other prompts do.
- A leader key stops doing what it did alone once it has a mapping.
- Changing `evil-leader` later does not move bindings already made.
- `C-x` takes no number down and `C-c` does not leave insert state.
