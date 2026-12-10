#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
"""Build the website's documentation pages from the user guide, so the site and GitHub
always say the same thing.

  docs/07-user-guide/**/*.md  ->  OUT/docs/**/*.html, OUT/docs/search.json, OUT/sitemap.xml

The fix list in the command-line page comes from crates/deecure-core/src/fix.rs, so it
always matches the code.

Usage: scripts/gen-site-docs.py OUT     write the pages into OUT (a copy of site/)
       scripts/gen-site-docs.py --check build them in a temporary folder, and fail on a
                                        broken link, a missing anchor, or a missing image

Only the Markdown the user guide uses is supported: headings, paragraphs, lists (nested),
fenced code, tables, block quotes, images, links, bold, inline code, and rules. No
third-party packages are needed.
"""

from __future__ import annotations

import html
import json
import re
import sys
import tempfile
from dataclasses import dataclass, field
from pathlib import Path

REPO = Path(__file__).resolve().parent.parent
GUIDE = REPO / "docs" / "07-user-guide"
IMAGES = GUIDE / "images"
FIX_RS = REPO / "crates" / "deecure-core" / "src" / "fix.rs"
SITE_URL = "https://krisskad0.github.io/DeeCure/"
GITHUB = "https://github.com/krisskad0/DeeCure"

# The order of the side menu. A guide page not listed here is added at the end of its
# section, with its own title, so a new page is never left out.
SECTIONS: list[tuple[str, list[tuple[str, str]]]] = [
    ("Start here", [
        ("install.md", "Install, update, uninstall"),
        ("using-deecure.md", "Using DeeCure"),
        ("command-line.md", "Command line"),
        ("testing-and-reporting.md", "Test and report problems"),
    ]),
    ("Problems and fixes", [
        ("problems/README.md", "All problems"),
        ("problems/01-battery-and-sleep.md", "Battery and sleep"),
        ("problems/02-disk-space.md", "Disk space"),
        ("problems/03-slow-or-frozen.md", "Slow or frozen"),
        ("problems/04-heat-and-fans.md", "Heat and fans"),
        ("problems/05-updates-and-apt.md", "Updates and apt"),
        ("problems/06-network-wifi-bluetooth.md", "Wi-Fi, internet, Bluetooth"),
        ("problems/07-security-and-privacy.md", "Security and privacy"),
        ("problems/08-services-jobs-and-time.md", "Services, jobs, and time"),
        ("problems/09-developers-and-containers.md", "Developers and Docker"),
        ("problems/10-drivers-kernel-and-firmware.md", "Drivers, kernel, firmware"),
        ("problems/11-hardware-health.md", "Hardware health"),
    ]),
    ("Who it is for", [
        ("use-cases/README.md", "Find your page"),
        ("use-cases/01-new-to-linux.md", "New to Linux"),
        ("use-cases/02-laptop-owners.md", "Laptop owners"),
        ("use-cases/03-developers.md", "Developers"),
        ("use-cases/04-gamers-and-creators.md", "Gamers and creators"),
        ("use-cases/05-looking-after-other-pcs.md", "Family and office helpers"),
        ("use-cases/06-sysadmins-and-servers.md", "Sysadmins and servers"),
        ("use-cases/07-security-and-privacy.md", "Security and privacy"),
    ]),
]

# The landing page: the problems people ask about most, each a link into the guide.
COMMON = [
    ("Battery drains fast", "Which app uses the battery, and the savings to turn on.",
     "problems/01-battery-and-sleep.md#ubuntu-battery-drains-fast-find-which-app-is-using-the-battery"),
    ("Battery dies overnight in sleep", "The sleep type, and what woke the laptop.",
     "problems/01-battery-and-sleep.md#ubuntu-laptop-battery-dies-overnight-while-asleep"),
    ("The fan is loud when idle", "What heats the CPU, and the power mode.",
     "problems/04-heat-and-fans.md#ubuntu-laptop-fan-is-loud-even-when-idle"),
    ("One CPU core is always busy", "A single-thread loop, or a device that sends too many interrupts.",
     "problems/03-slow-or-frozen.md#one-cpu-core-is-always-busy-on-ubuntu"),
    ("A Docker container uses CPU", "The CPU of each container, its logs, and Stop.",
     "problems/09-developers-and-containers.md#a-docker-container-always-uses-high-cpu"),
    ("Docker filled the disk", "Unused images, build cache, and what you can get back.",
     "problems/09-developers-and-containers.md#docker-uses-too-much-disk-space"),
    ("The disk is full", "What fills it, when it will be full, and safe clean-ups.",
     "problems/02-disk-space.md#ubuntu-says-the-disk-is-full-or-low-on-space"),
    ("An unknown job keeps running", "Every cron job and timer, when it runs, and when it was added.",
     "problems/08-services-jobs-and-time.md#a-cron-job-or-timer-i-do-not-know-keeps-running-on-ubuntu"),
    ("The computer is slow", "CPU, memory, disk, or heat: the real cause first.",
     "problems/03-slow-or-frozen.md#why-is-my-ubuntu-computer-so-slow"),
]

ICON = ('<svg aria-hidden="true" viewBox="0 0 16 16" width="16" height="16"><path fill="currentColor" d="M8 0C3.58 0 0 3.58 0 8a8 8 0 0 0 '
        '5.47 7.59c.4.07.55-.17.55-.38v-1.34c-2.23.48-2.7-1.07-2.7-1.07-.36-.92-.89-1.17-.89-1.17-.73-.5.05-.49.05-.49.8.06 1.23.83 '
        '1.23.83.72 1.22 1.87.87 2.33.66.07-.52.28-.87.5-1.07-1.78-.2-3.65-.89-3.65-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 '
        '0 0 .67-.21 2.2.82a7.6 7.6 0 0 1 4 0c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 '
        '3.95.29.25.54.73.54 1.48v2.2c0 .21.15.46.55.38A8 8 0 0 0 16 8c0-4.42-3.58-8-8-8Z"/></svg>')


# ---------------------------------------------------------------------------------------
# Pages


def out_path(rel: str) -> str:
    """docs/07-user-guide/<rel>.md -> docs/<rel>.html, with README.md as index.html."""
    p = rel[:-3] + ".html"
    return p[: -len("README.html")] + "index.html" if p.endswith("README.html") else p


@dataclass
class Page:
    rel: str  # guide path, such as problems/02-disk-space.md
    label: str  # side-menu text
    section: str
    title: str = ""
    lead: str = ""
    body: str = ""
    toc: list[tuple[str, str]] = field(default_factory=list)  # (id, text) of each h2
    anchors: set[str] = field(default_factory=set)

    @property
    def out(self) -> str:
        return out_path(self.rel)


def pages() -> list[Page]:
    listed = {rel for _, items in SECTIONS for rel, _ in items}
    found = sorted(p.relative_to(GUIDE).as_posix() for p in GUIDE.rglob("*.md"))
    result = [Page(rel, label, name) for name, items in SECTIONS for rel, label in items]
    for rel in found:
        if rel not in listed and rel != "README.md":
            section = {"problems": "Problems and fixes", "use-cases": "Who it is for"}.get(rel.split("/")[0], "Start here")
            result.append(Page(rel, "", section))
    missing = [p.rel for p in result if not (GUIDE / p.rel).exists()]
    if missing:
        sys.exit(f"gen-site-docs: listed but missing: {', '.join(missing)}")
    return result


# ---------------------------------------------------------------------------------------
# Markdown


def slug(text: str, seen: dict[str, int]) -> str:
    """GitHub's heading anchor: lower case, only letters, digits, spaces, - and _."""
    s = re.sub(r"[^\w\- ]", "", text.lower()).replace(" ", "-")
    n = seen.get(s, 0)
    seen[s] = n + 1
    return s if n == 0 else f"{s}-{n}"


def plain(md: str) -> str:
    """Markdown inline text as plain text."""
    md = re.sub(r"!\[([^\]]*)\]\([^)]*\)", r"\1", md)
    md = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", md)
    return md.replace("**", "").replace("`", "")


class Renderer:
    def __init__(self, page: Page, links: list[tuple[str, str, str]]):
        self.page = page
        self.links = links  # (page, target guide path or "", anchor) to check later
        self.seen: dict[str, int] = {}
        self.depth = page.out.count("/") + 1  # docs/ itself is one level
        self.root = "../" * self.depth  # the site root

    # -- inline ---------------------------------------------------------------------------

    def href(self, target: str) -> str:
        if re.match(r"^[a-z]+:", target):
            return target
        path, _, anchor = target.partition("#")
        if not path:
            self.links.append((self.page.rel, self.page.rel, anchor))
            return "#" + anchor
        here = (GUIDE / self.page.rel).parent
        full = (here / path).resolve()
        try:
            rel = full.relative_to(GUIDE).as_posix()
        except ValueError:
            rel = None
        if rel is not None and rel.endswith(".md"):
            self.links.append((self.page.rel, rel, anchor))
            url = f"{self.root}docs/{out_path(rel)}".removesuffix("index.html")
            return f"{url}#{anchor}" if anchor else url
        # Anything else in the repository: on GitHub.
        try:
            repo_rel = full.relative_to(REPO).as_posix()
        except ValueError:
            sys.exit(f"gen-site-docs: {self.page.rel}: link outside the repository: {target}")
        if not full.exists():
            self.links.append((self.page.rel, "!missing:" + repo_rel, ""))
        kind = "tree" if full.is_dir() else "blob"
        return f"{GITHUB}/{kind}/main/{repo_rel}" + (f"#{anchor}" if anchor else "")

    def image(self, alt: str, src: str) -> str:
        full = ((GUIDE / self.page.rel).parent / src).resolve()
        if full.parent != IMAGES or not full.exists():
            self.links.append((self.page.rel, "!missing:" + src, ""))
            return ""
        alt = html.escape(alt, quote=True)
        if full.suffix == ".png":
            light = f"{self.root}assets/screens/{full.name}"
            dark = full.with_name(full.stem + "-dark.png")
            pic = f'<img src="{light}" alt="{alt}" loading="lazy">'
            if dark.exists():
                pic = (f'<picture><source srcset="{self.root}assets/screens/{dark.name}" media="(prefers-color-scheme: dark)">'
                       f"{pic}</picture>")
            return f'<figure class="shot">{pic}</figure>'
        self.links.append((self.page.rel, "!missing:" + src + " (only PNG pictures are published)", ""))
        return ""

    def inline(self, text: str) -> str:
        keep: list[str] = []

        def stash(s: str) -> str:
            keep.append(s)
            return f"\x00{len(keep) - 1}\x00"

        text = re.sub(r"`([^`]+)`", lambda m: stash(f"<code>{html.escape(m.group(1))}</code>"), text)
        text = re.sub(r"!\[([^\]]*)\]\(([^)\s]+)\)", lambda m: stash(self.image(m.group(1), m.group(2))), text)
        links: list[tuple[str, str]] = []

        def link(m: re.Match[str]) -> str:
            links.append((m.group(1), m.group(2)))
            return f"\x01{len(links) - 1}\x01"

        text = re.sub(r"\[([^\]]+)\]\(([^)\s]+)\)", link, text)
        text = html.escape(text, quote=False)
        text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", text)

        def unlink(m: re.Match[str]) -> str:
            label, target = links[int(m.group(1))]
            url = self.href(target)
            ext = ' rel="noopener"' if url.startswith("http") else ""
            # The label's code spans are still placeholders: the last step below fills them in.
            text = re.sub(r"\*\*(.+?)\*\*", r"<strong>\1</strong>", html.escape(label, quote=False))
            return f'<a href="{html.escape(url, quote=True)}"{ext}>{text}</a>'

        text = re.sub(r"\x01(\d+)\x01", unlink, text)
        return re.sub(r"\x00(\d+)\x00", lambda m: keep[int(m.group(1))], text)

    # -- blocks ---------------------------------------------------------------------------

    def blocks(self, lines: list[str]) -> str:
        out: list[str] = []
        i = 0
        while i < len(lines):
            line = lines[i]
            s = line.strip()
            if not s:
                i += 1
            elif s.startswith("```"):
                lang = s[3:].strip()
                j = i + 1
                while j < len(lines) and not lines[j].strip().startswith("```"):
                    j += 1
                code = html.escape("\n".join(lines[i + 1 : j]))
                cls = f' class="lang-{lang}"' if lang else ""
                copy = '<button class="copy" type="button" aria-label="Copy">Copy</button>' if lang in ("bash", "sh") else ""
                out.append(f'<div class="code">{copy}<pre><code{cls}>{code}</code></pre></div>')
                i = j + 1
            elif m := re.match(r"^(#{1,4})\s+(.*)$", s):
                level, text = len(m.group(1)), m.group(2).strip()
                if level == 1:
                    self.page.title = plain(text)
                    i += 1
                    continue
                hid = slug(plain(text), self.seen)
                self.page.anchors.add(hid)
                if level == 2:
                    self.page.toc.append((hid, plain(text)))
                out.append(f'<h{level} id="{hid}">{self.inline(text)}<a class="anchor" href="#{hid}" aria-label="Link to this part">#</a></h{level}>')
                i += 1
            elif re.match(r"^(-{3,}|\*{3,})$", s):
                out.append("<hr>")
                i += 1
            elif s.startswith("<!--"):
                if s == "<!-- fix-list -->":
                    out.append(fix_list())
                i += 1
            elif s.startswith("|"):
                j = i
                while j < len(lines) and lines[j].strip().startswith("|"):
                    j += 1
                out.append(self.table([lines[k].strip() for k in range(i, j)]))
                i = j
            elif s.startswith(">"):
                j = i
                while j < len(lines) and lines[j].strip().startswith(">"):
                    j += 1
                inner = [re.sub(r"^\s*> ?", "", lines[k]) for k in range(i, j)]
                out.append(f"<blockquote>{self.blocks(inner)}</blockquote>")
                i = j
            elif re.match(r"^\s*(?:[-*]|\d+\.)\s+", line):
                i = self.list(lines, i, out)
            else:
                j = i
                para: list[str] = []
                while j < len(lines) and lines[j].strip() and not self.starts_block(lines[j]):
                    para.append(lines[j].strip())
                    j += 1
                text = " ".join(para)
                if text.startswith("[Docs](") and j == i + 1:
                    i = j  # the GitHub breadcrumb; the site draws its own
                    continue
                if not self.page.lead:
                    self.page.lead = plain(text)
                rendered = self.inline(text)
                out.append(rendered if rendered.startswith("<figure") else f"<p>{rendered}</p>")
                i = j
        return "\n".join(out)

    @staticmethod
    def starts_block(line: str) -> bool:
        s = line.strip()
        return bool(s.startswith(("```", "#", "|", ">", "<!--")) or re.match(r"^\s*(?:[-*]|\d+\.)\s+", line))

    def list(self, lines: list[str], i: int, out: list[str]) -> int:
        first = re.match(r"^(\s*)([-*]|\d+\.)\s+", lines[i])
        assert first
        base = len(first.group(1))
        ordered = first.group(2)[0].isdigit()
        items: list[list[str]] = []
        while i < len(lines):
            line = lines[i]
            m = re.match(r"^(\s*)([-*]|\d+\.)(\s+)", line)
            if m and len(m.group(1)) == base and m.group(2)[0].isdigit() == ordered:
                width = len(m.group(0))
                items.append([line[width:]])
                i += 1
                # The item goes on while lines are indented under it, or blank before such a line.
                while i < len(lines):
                    nxt = lines[i]
                    if not nxt.strip():
                        k = i
                        while k < len(lines) and not lines[k].strip():
                            k += 1
                        if k < len(lines) and len(lines[k]) - len(lines[k].lstrip()) > base:
                            items[-1].extend([""] * (k - i))
                            i = k
                            continue
                        break
                    indent = len(nxt) - len(nxt.lstrip())
                    if indent > base:
                        items[-1].append(nxt[min(indent, width):])
                        i += 1
                    elif not self.starts_block(nxt):
                        items[-1].append(nxt.strip())  # a lazy continuation line
                        i += 1
                    else:
                        break
                # A blank line between two items of the same list does not end it.
                k = i
                while k < len(lines) and not lines[k].strip():
                    k += 1
                if k > i and k < len(lines):
                    m2 = re.match(r"^(\s*)([-*]|\d+\.)\s+", lines[k])
                    if m2 and len(m2.group(1)) == base and m2.group(2)[0].isdigit() == ordered:
                        i = k
            else:
                break
        tag = "ol" if ordered else "ul"
        start = ""
        if ordered and first.group(2) != "1.":
            start = f' start="{first.group(2)[:-1]}"'
        rendered = []
        for item in items:
            inner = self.blocks(item)
            if inner.startswith("<p>") and inner.count("<p>") == 1 and inner.endswith("</p>"):
                inner = inner[3:-4]
            elif inner.startswith("<p>"):
                inner = inner.replace("<p>", "", 1).replace("</p>", "", 1)
            rendered.append(f"<li>{inner}</li>")
        out.append(f"<{tag}{start}>{''.join(rendered)}</{tag}>")
        return i

    def table(self, rows: list[str]) -> str:
        def cells(row: str) -> list[str]:
            row = row.strip().strip("|")
            parts, cur, code = [], "", False
            k = 0
            while k < len(row):
                c = row[k]
                if c == "\\" and k + 1 < len(row) and row[k + 1] == "|":
                    cur += "|"
                    k += 2
                    continue
                if c == "`":
                    code = not code
                if c == "|" and not code:
                    parts.append(cur.strip())
                    cur = ""
                else:
                    cur += c
                k += 1
            parts.append(cur.strip())
            return parts

        head = cells(rows[0])
        body = [cells(r) for r in rows[2:]] if len(rows) > 1 and re.match(r"^\|?\s*:?-", rows[1]) else [cells(r) for r in rows[1:]]
        th = "".join(f"<th>{self.inline(c)}</th>" for c in head)
        trs = "".join("<tr>" + "".join(f"<td>{self.inline(c)}</td>" for c in r) + "</tr>" for r in body)
        return f'<div class="table-wrap"><table><thead><tr>{th}</tr></thead><tbody>{trs}</tbody></table></div>'


def fix_list() -> str:
    """Every fix from fix.rs, as a table grouped by area."""
    src = FIX_RS.read_text()
    block = src[src.index("pub const ACTIONS"): src.index("];", src.index("pub const ACTIONS"))]
    found = re.findall(r'\(\s*"([a-z_]+\.[a-z_]+)",\s*"((?:[^"\\]|\\.)*)",\s*(None|Some\("((?:[^"\\]|\\.)*)"\))\s*,?\s*\)', block)
    if len(found) < 10:
        sys.exit("gen-site-docs: could not read the fix list from fix.rs")
    areas = {"storage": "Disk space", "packages": "Packages", "security": "Security", "system": "System",
             "services": "Services", "processes": "Processes", "power": "Power and battery", "containers": "Docker"}
    rows = []
    for fid, title, _, target in found:
        area = areas.get(fid.split(".")[0], fid.split(".")[0])
        tgt = f"<code>{html.escape(target)}</code>" if target else "-"
        rows.append(f"<tr><td>{area}</td><td><code>{fid}</code></td><td>{tgt}</td><td>{html.escape(title)}</td></tr>")
    return (f'<h3 id="every-fix">Every fix ({len(found)})<a class="anchor" href="#every-fix" aria-label="Link to this part">#</a></h3>'
            "<p>This list comes from the code of this version. <code>deecure fix --list</code> shows the same list for the version you have.</p>"
            '<div class="table-wrap"><table><thead><tr><th>Area</th><th>Fix</th><th>Target</th><th>What it does</th></tr></thead>'
            f"<tbody>{''.join(rows)}</tbody></table></div>")


# ---------------------------------------------------------------------------------------
# Layout


def header(root: str) -> str:
    return f"""<a class="skip" href="#main">Skip to content</a>
  <header class="nav" id="top">
    <div class="wrap nav-in">
      <a class="brand" href="{root}" aria-label="DeeCure home">
        <img src="{root}assets/icon-192.png" alt="" width="32" height="32">
        <span>DeeCure</span>
      </a>
      <nav aria-label="Main">
        <ul class="nav-links">
          <li><a href="{root}#features">Features</a></li>
          <li><a href="{root}docs/use-cases/">Who it is for</a></li>
          <li><a href="{root}docs/problems/">Problems</a></li>
          <li><a href="{root}docs/" aria-current="page">Docs</a></li>
          <li><a href="{root}#faq">FAQ</a></li>
        </ul>
      </nav>
      <div class="nav-cta">
        <a class="btn ghost small" href="{GITHUB}" rel="noopener">{ICON} GitHub</a>
        <a class="btn primary small" href="{root}#download">Download</a>
      </div>
    </div>
  </header>"""


def footer(root: str, edit: str | None) -> str:
    edit_link = f'<a href="{GITHUB}/blob/main/docs/07-user-guide/{edit}" rel="noopener">Edit this page on GitHub</a>' if edit else ""
    return f"""<footer class="foot">
    <div class="wrap foot-in">
      <nav aria-label="Footer">
        <a href="{root}">Home</a>
        <a href="{root}docs/">Documentation</a>
        {edit_link}
        <a href="{GITHUB}/issues" rel="noopener">Report a problem</a>
        <a href="{GITHUB}/blob/main/CHANGELOG.md" rel="noopener">Changelog</a>
      </nav>
      <p>DeeCure is free and open source, under the Apache 2.0 license. Ubuntu is a trademark of Canonical Ltd.; DeeCure is not made by Canonical.</p>
    </div>
  </footer>"""


def shell(*, title: str, desc: str, url: str, root: str, main: str, edit: str | None) -> str:
    return f"""<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>{html.escape(title)}</title>
  <meta name="description" content="{html.escape(desc, quote=True)}">
  <link rel="canonical" href="{url}">
  <meta name="robots" content="index, follow">
  <meta name="theme-color" content="#2563c9">
  <meta name="color-scheme" content="light dark">
  <meta property="og:type" content="article">
  <meta property="og:site_name" content="DeeCure">
  <meta property="og:title" content="{html.escape(title, quote=True)}">
  <meta property="og:description" content="{html.escape(desc, quote=True)}">
  <meta property="og:url" content="{url}">
  <meta property="og:image" content="{SITE_URL}assets/og-image.png">
  <link rel="icon" type="image/png" sizes="32x32" href="{root}assets/favicon-32.png">
  <link rel="apple-touch-icon" href="{root}assets/apple-touch-icon.png">
  <link rel="preload" href="{root}assets/fonts/ubuntu-sans-latin-wght-normal.woff2" as="font" type="font/woff2" crossorigin>
  <link rel="stylesheet" href="{root}style.css">
  <link rel="stylesheet" href="{root}docs.css">
  <script src="{root}docs.js" defer></script>
</head>
<body class="docs-body" data-root="{root}">
  {header(root)}
{main}
  {footer(root, edit)}
</body>
</html>
"""


def side(all_pages: list[Page], current: Page | None, root: str) -> str:
    parts = ['<div class="d-search"><label class="sr" for="d-q">Search the docs</label>'
             '<input id="d-q" type="search" placeholder="Search: battery, docker, fan…" autocomplete="off">'
             '<ul class="d-results" hidden></ul></div>',
             f'<a class="d-home{" on" if current is None else ""}" href="{root}docs/">Documentation home</a>']
    for name, _ in SECTIONS:
        items = [p for p in all_pages if p.section == name]
        here = ' aria-current="page"'
        lis = "".join(
            f'<li><a href="{root}docs/{p.out.removesuffix("index.html")}"{here if p is current else ""}>{html.escape(p.label or p.title)}</a></li>'
            for p in items)
        open_ = " open" if current is None or current.section == name else ""
        parts.append(f"<details class=\"d-group\"{open_}><summary>{name}</summary><ul>{lis}</ul></details>")
    return ('<button class="d-menu" type="button" aria-expanded="false" aria-controls="d-side">Menu</button>'
            f'<nav class="d-side" id="d-side" aria-label="Documentation">{"".join(parts)}</nav>')


def page_html(p: Page, all_pages: list[Page]) -> str:
    root = "../" * (p.out.count("/") + 1)
    crumbs = [f'<a href="{root}docs/">Docs</a>']
    if p.rel.endswith("README.md") and "/" in p.rel:
        crumbs.append(f"<span>{p.section}</span>")
    elif "/" in p.rel:
        index = next(q for q in all_pages if q.rel == p.rel.split("/")[0] + "/README.md")
        crumbs.append(f'<a href="{root}docs/{index.out}">{p.section}</a>')
    toc = ""
    if len(p.toc) > 2:
        toc = ('<aside class="d-toc" aria-label="On this page"><p>On this page</p><ul>'
               + "".join(f'<li><a href="#{i}">{html.escape(t)}</a></li>' for i, t in p.toc) + "</ul></aside>")
    k = all_pages.index(p)
    nav = []
    if k > 0:
        q = all_pages[k - 1]
        nav.append(f'<a class="prev" href="{root}docs/{q.out}"><small>Previous</small>{html.escape(q.label or q.title)}</a>')
    if k + 1 < len(all_pages):
        q = all_pages[k + 1]
        nav.append(f'<a class="next" href="{root}docs/{q.out}"><small>Next</small>{html.escape(q.label or q.title)}</a>')
    main = f"""  <main id="main" class="wrap docs">
    {side(all_pages, p, root)}
    <article class="doc">
      <p class="d-crumbs">{" › ".join(crumbs)}</p>
      <h1>{html.escape(p.title)}</h1>
{p.body}
      <nav class="d-pager" aria-label="More pages">{"".join(nav)}</nav>
    </article>
    {toc}
  </main>"""
    desc = p.lead if len(p.lead) <= 160 else p.lead[:157].rsplit(" ", 1)[0] + "…"
    return shell(title=f"{p.title} · DeeCure docs", desc=desc, url=f"{SITE_URL}docs/{p.out}".removesuffix("index.html"),
                 root=root, main=main, edit=p.rel)


def home_html(all_pages: list[Page]) -> str:
    root = "../"
    by = {p.rel: p for p in all_pages}

    def link(rel: str) -> str:
        path, _, anchor = rel.partition("#")
        return f"{by[path].out}" + (f"#{anchor}" if anchor else "")

    cards = [
        ("Install", "One command on Ubuntu 24.04 or 26.04. Update and uninstall too.", "install.md"),
        ("Using DeeCure", "The home screen, fixing a problem, undo, notifications, and settings.", "using-deecure.md"),
        ("Problems and fixes", "More than 60 Ubuntu problems: what you see, why, and the fix.", "problems/README.md"),
        ("Who it is for", "One page for each kind of user, from new to Linux to sysadmins.", "use-cases/README.md"),
        ("Command line", "The deecure command: status, history, report, fix, and undo.", "command-line.md"),
        ("Test and report", "Try DeeCure on your computer and tell us what went wrong.", "testing-and-reporting.md"),
    ]
    card_html = "".join(f'<li><a href="{link(r)}"><strong>{t}</strong><span>{d}</span></a></li>' for t, d, r in cards)
    common = "".join(f'<li><a href="{link(r)}"><strong>{t}</strong><span>{d}</span></a></li>' for t, d, r in COMMON)
    people = [p for p in all_pages if p.section == "Who it is for" and not p.rel.endswith("README.md")]
    people_html = "".join(f'<li><a href="{p.out}">{html.escape(p.label)}</a></li>' for p in people)
    main = f"""  <main id="main" class="wrap docs">
    {side(all_pages, None, root)}
    <article class="doc d-home-page">
      <h1>DeeCure documentation</h1>
      <p class="lead">How to install DeeCure, use it, and fix real problems on Ubuntu. Every page is written in plain English, with the technical names where they help.</p>
      <ul class="d-cards">{card_html}</ul>
      <h2 id="common-problems">Common problems<a class="anchor" href="#common-problems" aria-label="Link to this part">#</a></h2>
      <p>Each one says what you see, why it happens, where DeeCure finds it, how DeeCure fixes it, and the command to do it by hand.</p>
      <ul class="d-cards d-problems">{common}</ul>
      <h2 id="by-user">By kind of user<a class="anchor" href="#by-user" aria-label="Link to this part">#</a></h2>
      <ul class="d-pills">{people_html}</ul>
    </article>
  </main>"""
    return shell(title="DeeCure documentation: install, use, and fix Ubuntu problems",
                 desc="How to install and use DeeCure, the deecure command, and more than 60 Ubuntu problems with their causes and fixes.",
                 url=f"{SITE_URL}docs/", root=root, main=main, edit=None)


# ---------------------------------------------------------------------------------------


def build(out: Path) -> list[str]:
    all_pages = pages()
    links: list[tuple[str, str, str]] = []
    for p in all_pages:
        text = (GUIDE / p.rel).read_text()
        p.body = Renderer(p, links).blocks(text.splitlines())
        if not p.title:
            sys.exit(f"gen-site-docs: {p.rel} has no # title")
    errors = []
    anchors = {p.rel: p.anchors for p in all_pages}
    known = set(anchors) | {"README.md"}
    for src, target, anchor in links:
        if target.startswith("!missing:"):
            errors.append(f"{src}: missing file {target[9:]}")
        elif target not in known:
            errors.append(f"{src}: link to {target}, which is not a page of the guide")
        elif anchor and target in anchors and anchor not in anchors[target]:
            errors.append(f"{src}: link to {target}#{anchor}, which has no such heading")
    docs = out / "docs"
    docs.mkdir(parents=True, exist_ok=True)
    for p in all_pages:
        f = docs / p.out
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text(page_html(p, all_pages))
    (docs / "index.html").write_text(home_html(all_pages))
    index = [{"t": t, "p": p.title, "u": f"{p.out}#{i}"} for p in all_pages for i, t in p.toc]
    index += [{"t": p.label or p.title, "p": p.section, "u": p.out} for p in all_pages]
    (docs / "search.json").write_text(json.dumps(index, ensure_ascii=False, separators=(",", ":")))
    urls = [SITE_URL, f"{SITE_URL}docs/"] + [f"{SITE_URL}docs/{p.out}".removesuffix("index.html") for p in all_pages]
    (out / "sitemap.xml").write_text(
        '<?xml version="1.0" encoding="UTF-8"?>\n<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">\n'
        + "".join(f"  <url><loc>{u}</loc></url>\n" for u in dict.fromkeys(urls))
        + "</urlset>\n")
    return errors


def main() -> None:
    args = sys.argv[1:]
    if args == ["--check"]:
        with tempfile.TemporaryDirectory() as tmp:
            errors = build(Path(tmp))
    elif len(args) == 1 and not args[0].startswith("-"):
        errors = build(Path(args[0]))
    else:
        sys.exit(__doc__)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        sys.exit(f"gen-site-docs: {len(errors)} broken link(s)")
    print("gen-site-docs: ok")


if __name__ == "__main__":
    main()
