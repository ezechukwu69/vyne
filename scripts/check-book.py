"""Checks that every page is in the book and that links within the built book lead
somewhere. Usage: check-book.py SOURCE BUILT"""

import html.parser
import pathlib
import sys
import urllib.parse


class Page(html.parser.HTMLParser):
    def __init__(self):
        super().__init__()
        self.ids, self.links = set(), []

    def handle_starttag(self, tag, attributes):
        attributes = dict(attributes)
        if attributes.get("id"):
            self.ids.add(attributes["id"])
        if tag == "a" and attributes.get("href"):
            self.links.append(attributes["href"])


def main(source, built):
    source, built = pathlib.Path(source), pathlib.Path(built).resolve()
    summary = (source / "SUMMARY.md").read_text()
    wrong = []
    for page in sorted(source.rglob("*.md")):
        name = page.relative_to(source).as_posix()
        if name != "SUMMARY.md" and f"]({name})" not in summary:
            wrong.append(f"{name} is not listed in SUMMARY.md")
    pages = {}
    for path in built.rglob("*.html"):
        pages[path] = Page()
        pages[path].feed(path.read_text())
    for path, page in sorted(pages.items()):
        # These two are mdbook's own: one holds every page, the other links from the site's root.
        if path.name in ("print.html", "404.html"):
            continue
        for link in page.links:
            url = urllib.parse.urlsplit(link)
            if url.scheme or url.netloc:
                continue
            target = (path.parent / urllib.parse.unquote(url.path)).resolve() if url.path else path
            if target.is_dir():
                target /= "index.html"
            where = f"{path.relative_to(built)}: {link}"
            if not target.is_file():
                wrong.append(f"{where} leads nowhere")
            elif url.fragment and target in pages and url.fragment not in pages[target].ids:
                wrong.append(f"{where} names no heading there")
    print(f"checked {len(pages)} pages, {len(wrong)} wrong")
    for line in wrong:
        print(line)
    sys.exit(1 if wrong else 0)


main(*sys.argv[1:])
