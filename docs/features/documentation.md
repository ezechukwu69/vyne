# The documentation website

The user documentation in `docs/site` is built into a website with
[mdBook](https://rust-lang.github.io/mdBook/) and published with GitHub Pages. The notes
for collaborators (`docs/features`, `docs/decisions`) are read in the repository.

| Part | Where |
|---|---|
| The book's settings | `book.toml` |
| The pages and their order | `docs/site/SUMMARY.md` |
| Building and checking | `scripts/book.sh`, `scripts/check-book.py` |
| Publishing | `.github/workflows/docs.yml` |
| The function reference pages | Generated: `vyne-script/src/documentation.rs` |

## Building it

With mdBook 0.5.4 installed (`cargo install mdbook --version 0.5.4 --locked`):

```sh
./scripts/book.sh
```

The book is written to `target/book`; `MDBOOK` names another `mdbook` to use. The script
fails if mdBook warns, if a page is missing from `SUMMARY.md`, or if a link or heading
named within the book is not there. mdBook shows only the pages `SUMMARY.md` lists, so
add a new page there, including a new category of the function reference.

A page must not link out of `docs/site` by a relative path, since the file would not be
in the website: link to it in the repository by its full address.

## Publishing

The workflow builds the book for every pull request that touches it, and publishes it
from `main`. The repository's Pages setting must have **GitHub Actions** as its source.
The version of mdBook and the checksum of its download are in the workflow; change both
together.

## Limits

- The site has the latest documentation only, none for earlier versions.
- Links that leave the website are not checked.
