# 0031: Spelling is checked by the `spellbook` crate over a bundled Hunspell dictionary

Date: 2026-12-06. Status: accepted (the owner approved both additions in chat on 2026-12-06).

## Context

M29 asks for Neovim's spelling (`]s`, `z=`). A spell checker needs the rules of a
language, not only a word list: `cats`, `running` and `files` must be right.

## Options

- **`spellbook`** (Hunspell-compatible, MPL-2.0) with the SCOWL `en_US` dictionary
  bundled: plurals and verb forms by the dictionary's own rules, any other language by
  pointing at a Hunspell `.aff` and `.dic`.
- **The same crate and no dictionary**: nothing works until the user finds one.
- **No crate, `/usr/share/dict/web2`**: no inflections, so most plurals and verb forms
  would be flagged, and a Linux machine may not have it.

## Decision

The first. `spellbook` is linked into `vyne-script` (its dependencies `hashbrown` and
`foldhash` were already there) and the `en_US` files are `include_str!`ed, about 550 KB,
with their licence in [spelling-notices.md](../spelling-notices.md).

## Consequences

- One new crate; MPL-2.0 is compatible with AGPL-3.0-or-later.
- Other languages are the user's to download: Vyne fetches no dictionary.
- Grammar is not checked: that would be a language server's work.
- A dictionary is read the first time it is wanted, off the interactive path.
