# 0006: Licence

Date: 2026-11-28. Status: accepted by the project owner. Not reviewed by a lawyer.

## Decision

Vyne is **open source** under the **GNU Affero General Public License, version 3 or
later** (`AGPL-3.0-or-later`, [LICENSE](../../LICENSE)). "Or later" matches Emacs's
choice of its own licence version.

- Anyone may use, change, share **and sell** Vyne.
- Whoever distributes it must provide the source under the same licence.
- Whoever lets others use a **modified** version over a network must offer those users
  its source. This matters for a client-server editor.

## How we got here

All on 2026-11-28, at the owner's direction:

1. The owner wanted Vyne free to use under the GPL.
2. The owner then required that nobody, themselves included, could resell it. Vyne
   moved to Apache-2.0 with the Commons Clause.
3. The owner then required a licence GitHub recognises. None of the 47 licences in
   [GitHub's list](https://github.com/github/choosealicense.com/tree/gh-pages/_licenses)
   forbids commercial use, so **the ban on resale was dropped** in favour of the AGPL,
   which asks the most of anyone who resells or hosts Vyne.

## Earlier versions

Each stays available under the licence it was published with, to anyone who has it:
`95c5752` and `92805fa` under GPL-3.0-or-later, `25e7eea` under Apache-2.0 with the
Commons Clause. History was not rewritten.

## Dependencies

- Dependencies must be compatible with AGPL-3.0. Permissive, LGPL, GPL-3.0 and
  AGPL-3.0 code is fine. **GPL-2.0-only and non-commercial or other source-available
  code is not.**
- Dependencies keep their own licences.
- Check the tree when adding a dependency or moving the locked Zed commit.

The check made on 2026-11-28 (`cargo tree --target all` over normal and build
dependencies of the workspace and spikes) found only permissive choices besides Zed's
`rope` crate (GPL-3.0-or-later), which has since been removed and is compatible.

## Consequences

- Zed's GPL crates, its rope among them, may be used again: see
  [0003](0003-text-rope.md).
- Some organisations do not allow AGPL software, which may limit who uses or
  contributes to Vyne.
- Once others contribute without assigning their rights, changing the licence again
  would need their agreement.
