# 0015: The directory explorer

Date: 2026-11-29. Status: accepted.

## Decision

- **A tree drawn as lines of a read-only buffer,** in a panel, written in Scheme over
  the helpers of [the directory editor](0014-directory-editor.md). It moves to the
  interface framework with milestone M28.
- **The filter reads keys one at a time** with `read-key-sequence!`, so that typing
  narrows the tree without any change to prompts. Text composed with an input method
  ends it.
- **Changes go through the same checked functions as the directory editor.** Creating a
  file is a fourth kind of change, `create`, which never replaces anything.
- **One explorer for the server,** as there is one `*help*` buffer.
- **Ignored files are matched in Rust from `.gitignore` files,** without running `git`,
  which a repository's settings can make run other programs, and without a new
  dependency. They are hidden until `I` asks for them.
- **No hook until it is used.** Following the file adds its hook when the explorer is
  first shown, so that others pay nothing for it.

## Consequences

- A prefix argument, an input method and the mouse do not take part in filtering.
- Two sessions see and change the same tree.
- The explorer and the directory editor list the same folders: listing a folder in one
  puts the other's listing out of date, and a change asked of it is refused until it
  has listed again.
