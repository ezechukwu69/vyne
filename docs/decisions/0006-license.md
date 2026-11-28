# 0006: Licence

Date: 2026-11-28. Status: accepted by the project owner. Not reviewed by a lawyer.

**Requirement from the owner:** an open source, non-commercial licence under which
nobody, the owner included, can resell Vyne.

## Decision

Vyne is **source-available** under the **Apache License 2.0 with the
[Commons Clause](https://commonsclause.com/) condition** ([LICENSE](../../LICENSE)).
Anyone may read, use (including at work), change and share it. The licence grants
nobody the right to sell it. The clause defines selling to include paid hosting,
consulting or support whose value comes entirely or substantially from Vyne.

The licensor is named as `ezechukwu69`, the owner of the repository.

## What the requirement cannot get

- **It is not "open source".** The [definition](https://opensource.org/osd) forbids
  restricting sales or fields of use. Describe Vyne as source-available.
- **"Non-commercial" is limited to selling.** Businesses may use Vyne.
- **It does not bind the owner.** A licence sets terms for others, and the owner may
  license their own work differently. No pledge not to sell has been made. Once others
  contribute under this licence, without assigning their rights, selling their work
  would need their permission.

## Earlier versions

Commits `95c5752` and `92805fa` were published under GPL-3.0-or-later. Anyone who has
those copies may keep using them, selling included, under that licence. History was
not rewritten.

## Dependencies

- Only permissively licensed dependencies. **No GPL, AGPL or LGPL code**: their terms
  do not allow the added restriction. A crate offered as "A OR B" is fine if one of the
  choices is permissive.
- Dependencies keep their own licences.
- Zed's repository mixes licences (its `rope` crate is GPL), so check the tree again
  whenever the locked Zed commit moves.

Checked on 2026-11-28 with `cargo tree --target all` over normal and build
dependencies of the workspace and spikes: after removing Zed's rope, no crate requires
a GPL-family licence (`r-efi` and `self_cell` offer permissive alternatives).

## Alternative considered

[PolyForm Noncommercial](https://polyformproject.org/licenses/noncommercial/1.0.0/)
forbids all commercial use, which would stop people using Vyne for paid work.
