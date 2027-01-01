"""Build the HelixDraw manual and API reference using Rust and the Python standard library."""
from graphlib import TopologicalSorter
from html import escape, unescape
from html.parser import HTMLParser
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile
import tomllib
from urllib.parse import quote, unquote, urlsplit
from xml.etree import ElementTree

from check_features import SIBLINGS

ROOT = Path(__file__).resolve().parents[1]
with (ROOT / "Cargo.toml").open("rb") as manifest:
    WORKSPACE = tomllib.load(manifest)["workspace"]
REPO = WORKSPACE["package"]["repository"]

GUIDES = {
    "docs/README.md": ("index.html", "概览"),
    "docs/DRAWING.md": ("drawing.html", "路径与画框"),
    "docs/TYPESETTING.md": ("typesetting.html", "文字与公式"),
    "docs/OUTPUT.md": ("output.html", "SVG 与 PDF"),
    "docs/RASTER.md": ("raster.html", "位图与终端"),
    "docs/ARCHITECTURE.md": ("architecture.html", "架构"),
    "docs/MAINTENANCE.md": ("maintenance.html", "维护"),
    "README.md": ("readme.html", "English"),
}


def guide_link(source, href):
    """Resolve repository links relative to the Markdown file, before flattening it."""
    url = urlsplit(href)
    if url.scheme or url.netloc or not url.path:
        return href
    path = (ROOT / Path(source).parent / unquote(url.path)).resolve()
    if not path.is_relative_to(ROOT) or not path.exists():
        raise ValueError(f"{source}: invalid repository link {unquote(href)}")
    relative = path.relative_to(ROOT).as_posix()
    if relative in GUIDES:
        target = GUIDES[relative][0]
    elif re.fullmatch(r"crates/helixdraw-[a-z]+/README\.md", relative):
        target = f"api/{path.parent.name.replace('-', '_')}/index.html"
    else:
        kind = "tree" if path.is_dir() else "blob"
        target = f"{REPO}/{kind}/main/{quote(relative)}"
    return url._replace(path=target).geturl()


class Links(HTMLParser):
    def __init__(self):
        super().__init__()
        self.ids = set()
        self.urls = []
        self.redirect = None

    def handle_starttag(self, tag, attrs):
        if tag == "meta":
            meta = dict(attrs)
            if meta.get("http-equiv", "").lower() == "refresh":
                self.redirect = meta["content"].split("URL=", 1)[1]
                self.urls.append(self.redirect)
        for key, value in attrs:
            if key == "id":
                self.ids.add(value)
            if key in ("href", "src"):
                self.urls.append(value)


def check_links(site):
    """Check the final HTML, including generated navigation and Unicode section IDs."""
    site = site.resolve()
    pages = {}
    for page in site.rglob("*.html"):
        links = Links()
        links.feed(page.read_text(encoding="utf-8"))
        pages[page] = links
    count = 0
    for page, links in pages.items():
        for href in links.urls:
            # urlsplit would treat the first Rust path component as a URL scheme.
            if re.match(r"\w+::", href):
                raise ValueError(f"{page.relative_to(site)}: unresolved Rust link {href}")
            url = urlsplit(href)
            if url.scheme or url.netloc:
                continue
            count += 1
            path = (page.parent / unquote(url.path)).resolve() if url.path else page
            if path not in pages and (not path.is_relative_to(site) or not path.is_file()):
                raise ValueError(f"{page.relative_to(site)}: missing destination {unquote(href)}")
            if not url.fragment or path not in pages:
                continue

            # Rustdoc emits redirect pages for re-exports and preserves the fragment.
            if pages[path].redirect:
                path = (path.parent / pages[path].redirect).resolve()
                if path not in pages:
                    raise ValueError(f"{page.relative_to(site)}: missing redirect for {href}")
            ids = pages[path].ids
            if url.fragment in ids or unquote(url.fragment) in ids:
                continue
            if path.is_relative_to(site / "api/src") and re.fullmatch(r"\d+-\d+", url.fragment):
                if set(url.fragment.split("-")) <= ids:
                    continue
            raise ValueError(f"{page.relative_to(site)}: missing section in {unquote(href)}")
    return count


def check_area(data):
    root = ElementTree.fromstring(data)
    label = root.find("{*}text")
    if not (root.tag == "{http://www.w3.org/2000/svg}svg"
            and root.get("role") == "img" and root.get("aria-label")
            and root.find("{*}circle") is not None and root.find(".//{*}path") is not None
            and label is not None and (label.text or "").strip() == "Area ="):
        raise ValueError("The area example must contain a labeled disk, text and a formula")


def navigation(current):
    links = []
    for filename, title in GUIDES.values():
        active = ' aria-current="page"' if filename == current else ""
        language = ' lang="en"' if filename == "readme.html" else ""
        links.append(f'<a href="{filename}"{language}{active}>{title}</a>')
    return (
        '<header><a class="brand" href="index.html">HelixDraw</a>'
        '<a href="api/index.html">Rust API</a>'
        f'<a href="{REPO}">GitHub</a></header>'
        '<div class="layout"><nav lang="zh-CN">' + "".join(links) + '</nav><main>'
    )


def render_api_index(site):
    """Provide the workspace index linked from rustdoc's help and settings pages."""
    rows = []
    for directory in (".", *WORKSPACE["members"]):
        with (ROOT / directory / "Cargo.toml").open("rb") as manifest:
            package = tomllib.load(manifest)["package"]
        name = package["name"]
        url = name.replace("-", "_") + "/index.html"
        rows.append(f'<tr><td><a href="{url}"><code>{escape(name)}</code></a></td>'
                    f'<td>{escape(package["description"])}</td></tr>')
    document = (
        '<!doctype html><html lang="en"><head><meta charset="utf-8">'
        '<meta name="viewport" content="width=device-width, initial-scale=1">'
        '<title>Rust API · HelixDraw</title><link rel="stylesheet" href="../guide.css"></head>'
        '<body><header><a class="brand" href="../index.html">HelixDraw</a>'
        f'<a href="{REPO}">GitHub</a></header><main><h1>Rust API</h1>'
        '<p>Start with <code>helixdraw</code> to use all four components. '
        'This reference includes the optional <code>png</code> feature.</p>'
        '<div class="table"><table><thead><tr><th>Package</th><th>Purpose</th></tr></thead>'
        '<tbody>' + "".join(rows) + '</tbody></table></div></main></body></html>\n'
    )
    (site / "api/index.html").write_text(document, encoding="utf-8", newline="\n")


def render_guide(source, site):
    output, _ = GUIDES[source]
    subprocess.run([
        "rustdoc", "--edition", "2024", "--markdown-no-toc", "--markdown-css", "guide.css",
        "-D", "warnings", str(ROOT / source), "-o", str(site),
    ], check=True)
    # Both READMEs produce README.html, so move each before rendering the next.
    page = site / Path(source).with_suffix(".html").name
    text = page.read_text(encoding="utf-8")
    page.unlink()

    def link(match):
        url = guide_link(source, unescape(match[1]))
        return f'<a href="{escape(url)}"'

    text = re.sub(r'<a href="([^"]+)"', link, text)
    if source != "README.md":
        text = text.replace('<html lang="en">', '<html lang="zh-CN">', 1)
    before, marker, content = text.partition('<h1 class="title">')
    if not marker or "</body>" not in content:
        raise ValueError(f"{source}: unexpected rustdoc page structure")
    if output == "index.html":
        content = content.replace("</p>", '</p><a class="drawing" href="area.svg">'
                                  '<img src="area.svg" alt="圆与图注，面积等于 πr²"></a>', 1)
    content = content.replace("</body>", "</main></div></body>", 1)
    (site / output).write_text(before + navigation(output) + marker + content,
                               encoding="utf-8", newline="\n")


def build():
    target = ROOT / "target"
    target.mkdir(exist_ok=True)
    output = target / "pages"
    with tempfile.TemporaryDirectory(dir=target) as directory:
        stage = Path(directory)
        site = stage / "pages"
        site.mkdir()
        shutil.copyfile(ROOT / "tools/guide.css", site / "guide.css")
        for source in GUIDES:
            render_guide(source, site)

        # Rustdoc links re-exports only if the other crate's pages already exist.
        env = {**os.environ, "RUSTDOCFLAGS": "-D warnings -D missing-docs"}
        for package in TopologicalSorter(SIBLINGS).static_order():
            subprocess.run([
                "cargo", "doc", "--locked", "-p", package, "--all-features", "--no-deps",
                "--target-dir", str(stage),
            ], cwd=ROOT, check=True, env=env)
        (stage / "doc").rename(site / "api")
        (site / "api/.lock").unlink(missing_ok=True)
        render_api_index(site)
        area = subprocess.check_output(
            ["cargo", "run", "--locked", "--quiet", "--example", "area"], cwd=ROOT,
        )
        check_area(area)
        (site / "area.svg").write_bytes(area)
        count = check_links(site)
        if output.exists():
            shutil.rmtree(output)
        site.rename(output)
        print(f"Built {len(GUIDES)} guides and checked {count} local links in {output}")


if __name__ == "__main__":
    build()
