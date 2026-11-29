# 0014: The directory editor

Date: 2026-11-29. Status: accepted.

## Decision

- **Rust reads and changes the disk; Scheme draws and asks.** The checks that keep files
  safe are in `vyne-script/src/directories.rs`, behind functions that take a listing's
  number and names in it. The mode, keys, marks and questions are Scheme, as
  [decision 0009](0009-features-in-scheme.md) asks.
- **Disk work runs in [tasks](0011-tasks.md),** so that a slow disk holds up no key.
- **Deleting is permanent,** after a question that answers no by default. A trash is not
  built.
- **Nothing is replaced,** whether by renaming or by copying.
- **No moving to another file system.** It would be a copy followed by a deletion, which
  can fail halfway; the user does both and sees each.
- **Check everything, then do what can be done.** A problem seen beforehand stops the
  whole set. A failure after that leaves the other changes to happen, and is reported
  for its file. Nothing is rolled back.
- **The listing is a buffer of text** until the interface framework of M20 exists
  (milestone M28 moves it).

## Consequences

- A program that changes a file between its check and its change is not detected.
- Copying or deleting a large tree takes one of the three task threads until it is done,
  and cannot be interrupted partway.
- Anything Scheme can call can delete files. This is as true of the rest of Vyne's
  Scheme, which can write files.
