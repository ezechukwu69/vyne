# Spelling

What the user sees is in [the user page](../site/spelling.md); why it is built so is
[decision 0031](../decisions/0031-spelling.md) and its licences
[the notices](../spelling-notices.md).

## Where things are

| Part | Holds |
|---|---|
| `vyne-script/src/spell.rs` | The Rust: Hunspell dictionaries (the `spellbook` crate), checking, suggesting, the personal dictionary |
| `vyne-script/src/spelling.scm` | The Scheme: settings, what is checked and when, the marks, the commands |
| `vyne-script/dictionaries` | The `en_US` files, `include_str!`ed |
| `vyne-core/src/editor/beside.rs` | Lets an idle hook's marks on text be kept |

## How it is bounded

- Checking runs in `idle-hook`, beside typing, so no key waits for it. It reads only the
  lines the window shows, and `%spell-check` stops after 3,000 words.
- A hook may not ask for what only a command may, but marks on text change none: a run's
  `Decorate` and `Undecorate` are kept, and only if the buffer is still as the run read
  it, since they are placed by bytes (`beside_done`). Otherwise they are dropped, and the
  next pause makes them again. The idle hook is shared with linting, so the spelling hook
  catches its own errors and says each once: a third failure would turn off the linters.
- The marks are the owner `spelling`'s decorations, one `range` of the face `misspelling`
  for each word, replaced together at each pause.
- `syntax-captures` is asked for the whole buffer, then cut to the lines in sight.
  shortcut: that runs the query over the whole tree on each pause; ask for a byte range
  if a very large file shows it.
- Next and previous go through the buffer 200 lines at a time, until one is found.
- A dictionary is read the first time it is wanted, in the hook, so the first pause
  after starting is slower than the rest.

## Measured

`crates/vyne-server/examples/latency.rs`, scenarios `spelling` and `spelling-off`: bursts of
20 letters in a text file of 10,000 lines with three misspellings in each, each burst
beginning as the pause after the one before runs the check beside it. In a debug build
(not `--release`), 20 seconds each, on this Mac on 2026-12-06:

| Scenario | Keys | Median | 99th | 99.9th | Slowest | Over 16 ms |
|---|---|---|---|---|---|---|
| `spelling-off` | 640 | 3.84 ms | 13.52 ms | 37.34 ms | 86.36 ms | 5 |
| `spelling` | 620 | 4.11 ms | 11.23 ms | 17.45 ms | 57.36 ms | 3 |

The check made no difference that the noise of a debug build does not hide. It is the
time to the view that shows the key, not painting.
