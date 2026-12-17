import html
import json
import re
import subprocess
import sys
from pathlib import Path

SITE = "https://magnetite.rishon.systems/"
REPO = Path(__file__).resolve().parents[2]
NOINDEX = '<meta name="robots" content="noindex">'
OPENING = re.compile(r"<main>\s*<h1[^>]*>(.*?)</h1>\s*((?:<p>.*?</p>\s*)*)", re.S)


def plain(fragment):
    return " ".join(html.unescape(re.sub(r"<[^>]+>", "", fragment)).split())


# Takes as many whole sentences from the start of the page as a search result shows.
def describe(opening):
    short = ""
    for sentence in re.split(r"(?<=[.!?])\s+", plain(opening)):
        if short and len(short) + len(sentence) >= 160:
            break
        short = f"{short} {sentence}".strip()
    return short


def breadcrumbs(heading, url):
    steps = [("Magnetite", SITE), ("Docs", SITE + "introduction.html")]
    if url != steps[-1][1]:
        steps.append((heading, url))
    items = [
        {"@type": "ListItem", "position": i, "name": name, "item": item}
        for i, (name, item) in enumerate(steps, 1)
    ]
    data = {"@context": "https://schema.org", "@type": "BreadcrumbList", "itemListElement": items}
    return json.dumps(data, ensure_ascii=False).replace("<", "\\u003c")


def warn(message):
    print(f"::warning::{message}")


def complete(page, url):
    chapter, book = re.search(r"<title>(.*) - (.*?)</title>", page).groups()
    start = OPENING.search(page)
    heading, opening = start.groups() if start else (chapter, "")
    heading = plain(heading)
    description = describe(opening)
    if not description:
        warn(f"{url} needs a sentence between its heading and its first section")
        description = html.unescape(re.search(r'<meta name="description" content="(.*?)"', page)[1])
    title = f"{html.escape(heading)} - {book}"
    text = html.escape(description)
    tags = f"""<meta name="description" content="{text}">
        <link rel="canonical" href="{url}">
        <meta property="og:title" content="{title}">
        <meta property="og:description" content="{text}">
        <meta property="og:url" content="{url}">
        <script type="application/ld+json">{breadcrumbs(heading, url)}</script>"""
    page = re.sub(r"<title>.*?</title>", lambda _: f"<title>{title}</title>", page, count=1)
    page = re.sub(r'<meta name="description"[^>]*>', lambda _: tags, page, count=1)
    # The hidden book title must not pass for the heading of the page.
    return re.sub(r'<h1 class="menu-title">(.*?)</h1>', r'<p class="menu-title">\1</p>', page)


def git(*args):
    return subprocess.run(["git", "-C", str(REPO), *args], capture_output=True, text=True, check=True).stdout.strip()


def main():
    root = Path(sys.argv[1])
    shallow = git("rev-parse", "--is-shallow-repository") == "true"
    entries = []
    titles = {}
    for file in sorted(root.rglob("*.html")):
        page = file.read_text(encoding="utf-8")
        if NOINDEX in page:
            continue
        path = file.relative_to(root)
        url = SITE + re.sub(r"(^|/)index\.html$", r"\1", path.as_posix())
        source = REPO / "site" / path
        if not source.exists():
            source = REPO / "docs/src" / path.with_suffix(".md")
            page = complete(page, url)
            file.write_text(page, encoding="utf-8", newline="\n")
        title = re.search(r"<title>(.*?)</title>", page)[1]
        if title in titles:
            warn(f"{url} and {titles[title]} share the title {title}")
        titles[title] = url
        date = "" if shallow else git("log", "-1", "--format=%cI", "--", str(source))
        entries.append(f"<url><loc>{html.escape(url)}</loc>" + (f"<lastmod>{date}</lastmod>" if date else "") + "</url>")
    sitemap = "\n".join(entries)
    (root / "sitemap.xml").write_text(
        f'<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n{sitemap}\n</urlset>\n',
        encoding="utf-8",
        newline="\n",
    )
    print(f"{len(entries)} pages in the sitemap")


main()
