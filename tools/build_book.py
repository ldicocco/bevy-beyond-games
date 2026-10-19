#!/usr/bin/env python3
"""Build tool for the books of the course, one per volume.

Sub-commands (each takes `--volume N`; without it, every volume)
    check [FILES...]   validate includes, anchors and image links (default: every book/src)
    md                 expand includes -> volume-N/book/chapters/NN-slug.md (numbered titles)
    diagrams           render volume-N/book/diagrams/*.dot -> volume-N/book/images/*.svg
    pdf [--only SLUG]  the whole volume's PDF (pandoc -> Typst); with --only, a preview of
                       one chapter in volume-N/book/.build/ instead (not kept)
    all                diagrams + md + readme + pdf
    readme             refresh the contents of each volume's README.md and the list of
                       volumes in the top-level README.md

Markdown sources live in volume-N/book/src and use mdBook-style includes:
    {{#include ../../code/examples/examples/ch05_x.rs:anchor}}
    {{#include ../../code/examples/examples/ch05_x.rs}}
    {{#include ../../code/examples/examples/ch05_x.rs:10:20}}
Anchors are delimited by `// ANCHOR: name` and `// ANCHOR_END: name` lines (or
`#`, `--`, `/*` and, for IEC 61131-3 Structured Text, `(*` comments).
A volume's SUMMARY.md lists every planned chapter; chapters without a source file yet
are skipped by the build and shown as planned in the README.
"""

from __future__ import annotations

import argparse
import re
import subprocess
import sys
import textwrap
from dataclasses import dataclass
from pathlib import Path

import volumes
from volumes import ROOT, TOOLS, Volume

INCLUDE_RE = re.compile(r"\{\{#include\s+([^}\s]+)\s*\}\}")
ANCHOR_RE = re.compile(r"^\s*(?://|#|--|/\*|\(\*)\s*ANCHOR(_END)?:\s*([A-Za-z0-9_\-]+)")
HARNESS_RE = re.compile(r"^\s*//\s*harness:")
IMAGE_RE = re.compile(r"!\[[^\]]*\]\(([^)\s]+)(?:\s+\"[^\"]*\")?\)")
FENCE_RE = re.compile(r"^(\s*)(`{3,}|~{3,})(.*)$")


# --------------------------------------------------------------------------------------
# Book structure
# --------------------------------------------------------------------------------------

@dataclass
class Entry:
    kind: str          # "preface" | "chapter" | "appendix" | "part"
    file: str | None   # source file name in book/src (None for parts)
    title: str         # part title, or fallback chapter title
    label: str = ""    # "1", "2", ..., "A", "B", ...
    part_intro: str | None = None  # source file for a part introduction page


def read_summary(vol: Volume) -> list[Entry]:
    """Parse a volume's SUMMARY.md (mdBook format) into an ordered list of entries."""
    summary = vol.src / "SUMMARY.md"
    if not summary.exists():
        return []
    entries: list[Entry] = []
    chapter_no = 0
    appendix_no = 0
    in_appendix = False
    for raw in summary.read_text().splitlines():
        line = raw.strip()
        if not line or line == "# Summary":
            continue
        m_part = re.match(r"^#\s+(.*)$", line)
        if m_part:
            title = m_part.group(1).strip()
            in_appendix = title.lower().startswith("appendi")
            entries.append(Entry("part", None, title))
            continue
        m_link = re.match(r"^(?:[-*]\s+)?\[(.*?)\]\((.*?)\)\s*$", line)
        if not m_link:
            continue
        title, file = m_link.group(1), m_link.group(2)
        if file.startswith("part-"):
            # Part introduction text attached to the preceding part heading.
            if entries and entries[-1].kind == "part":
                entries[-1].part_intro = file
            continue
        if not line.startswith(("-", "*")):
            entries.append(Entry("preface", file, title))
        elif in_appendix:
            label = chr(ord("A") + appendix_no)
            appendix_no += 1
            entries.append(Entry("appendix", file, title, label))
        else:
            chapter_no += 1
            entries.append(Entry("chapter", file, title, str(chapter_no)))
    return entries


def written(vol: Volume, entry: Entry) -> bool:
    return entry.file is not None and (vol.src / entry.file).exists()


# --------------------------------------------------------------------------------------
# Include expansion
# --------------------------------------------------------------------------------------

class IncludeError(Exception):
    pass


def extract(path: Path, selector: str | None) -> str:
    if not path.exists():
        raise IncludeError(f"included file not found: {path}")
    lines = path.read_text().splitlines()
    if selector is None:
        body = lines
    elif re.fullmatch(r"\d*:\d*", selector):
        a, b = selector.split(":")
        start = int(a) - 1 if a else 0
        end = int(b) if b else len(lines)
        body = lines[start:end]
    elif re.fullmatch(r"\d+", selector):
        body = lines[int(selector) - 1:]
    else:
        body, inside, found = [], False, False
        for ln in lines:
            m = ANCHOR_RE.match(ln)
            if m and m.group(2) == selector:
                if m.group(1):  # END
                    inside = False
                else:
                    inside, found = True, True
                continue
            if inside:
                body.append(ln)
        if not found:
            raise IncludeError(f"anchor '{selector}' not found in {path}")
        if inside:
            raise IncludeError(f"anchor '{selector}' has no ANCHOR_END in {path}")
    body = [ln for ln in body if not ANCHOR_RE.match(ln) and not HARNESS_RE.match(ln)]
    # Trim leading/trailing blank lines, then dedent.
    while body and not body[0].strip():
        body.pop(0)
    while body and not body[-1].strip():
        body.pop()
    return textwrap.dedent("\n".join(body))


def expand_includes(md_path: Path, text: str) -> str:
    def repl(m: re.Match) -> str:
        spec = m.group(1)
        parts = spec.split(":", 1)
        file_part = parts[0]
        selector = parts[1] if len(parts) > 1 else None
        target = (md_path.parent / file_part).resolve()
        code = extract(target, selector)
        # A directive indented inside a list item: indent every included line
        # like the directive, or the fence ends after the first line.
        line_start = text.rfind("\n", 0, m.start()) + 1
        indent = text[line_start : m.start()]
        if indent and not indent.strip():
            code = "\n".join(
                (indent + line) if line.strip() and i else line
                for i, line in enumerate(code.split("\n"))
            )
        return code

    return INCLUDE_RE.sub(repl, text)


def normalize_fences(text: str) -> str:
    """`rust,ignore` / `rust,no_run` -> `rust`; `wesl` -> `wgsl` (for highlighters)."""
    out = []
    for ln in text.splitlines():
        m = FENCE_RE.match(ln)
        if m and m.group(3).strip():
            info = m.group(3).strip()
            lang = info.split(",")[0].split()[0]
            if lang == "wesl":
                lang = "wgsl"
            if lang in ("console", "shell", "bash", "zsh"):
                lang = "sh"
            ln = f"{m.group(1)}{m.group(2)}{lang}"
        out.append(ln)
    return "\n".join(out) + ("\n" if text.endswith("\n") else "")


# --------------------------------------------------------------------------------------
# check
# --------------------------------------------------------------------------------------

def check_file(vol: Volume, md: Path) -> list[str]:
    errors: list[str] = []
    name = md.relative_to(ROOT)
    text = md.read_text()
    for m in INCLUDE_RE.finditer(text):
        spec = m.group(1)
        parts = spec.split(":", 1)
        target = (md.parent / parts[0]).resolve()
        try:
            content = extract(target, parts[1] if len(parts) > 1 else None)
            if not content.strip():
                errors.append(f"{name}: include '{spec}' is empty")
        except IncludeError as e:
            errors.append(f"{name}: {e}")
    for m in IMAGE_RE.finditer(text):
        ref = m.group(1)
        if re.match(r"^[a-z]+://", ref):
            continue
        p = (md.parent / ref).resolve()
        if not p.exists():
            dot = vol.diagrams / (p.stem + ".dot")
            if p.suffix == ".svg" and dot.exists():
                continue  # rendered at build time
            errors.append(f"{name}: image not found: {ref}")
    # Unbalanced fences
    fences = sum(1 for ln in text.splitlines() if FENCE_RE.match(ln))
    if fences % 2:
        errors.append(f"{name}: odd number of code fences ({fences})")
    if not re.search(r"^# ", text, re.M):
        errors.append(f"{name}: missing H1 title")
    if len(re.findall(r"^# ", strip_code(text), re.M)) > 1:
        errors.append(f"{name}: more than one H1 heading")
    return errors


def strip_code(text: str) -> str:
    out, inside = [], False
    for ln in text.splitlines():
        if FENCE_RE.match(ln):
            inside = not inside
            continue
        if not inside:
            out.append(ln)
    return "\n".join(out)


def cmd_check(vols: list[Volume], files: list[str]) -> int:
    if files:
        paths = []
        for f in files:
            p = Path(f).resolve()
            vol = volumes.containing(p)
            if vol is None:
                raise SystemExit(f"{f} is not in a volume's directory")
            paths.append((vol, p))
    else:
        paths = [(vol, p) for vol in vols for p in sorted(vol.src.glob("*.md"))]
    errors: list[str] = []
    checked = 0
    for vol, p in paths:
        if p.name == "SUMMARY.md" or p.name.startswith("part-"):
            continue
        errors += check_file(vol, p)
        checked += 1
    for e in errors:
        print("error:", e)
    print(f"checked {checked} file(s): {len(errors)} error(s)")
    return 1 if errors else 0


# --------------------------------------------------------------------------------------
# md
# --------------------------------------------------------------------------------------

def numbered_title(entry: Entry, text: str) -> str:
    def fix(m: re.Match) -> str:
        title = m.group(1).strip()
        if entry.kind == "chapter":
            return f"# Chapter {entry.label} · {title}"
        if entry.kind == "appendix":
            return f"# Appendix {entry.label} · {title}"
        return f"# {title}"

    return re.sub(r"^# (.*)$", fix, text, count=1, flags=re.M)


def render_md(vol: Volume, entry: Entry) -> str:
    src = vol.src / entry.file
    text = src.read_text()
    text = expand_includes(src, text)
    text = normalize_fences(text)
    return numbered_title(entry, text)


def cmd_md(vol: Volume) -> int:
    n = 0
    for e in read_summary(vol):
        if e.kind == "part" or not written(vol, e):
            continue
        vol.chapters.mkdir(parents=True, exist_ok=True)
        (vol.chapters / Path(e.file).name).write_text(render_md(vol, e))
        n += 1
    print(f"wrote {n} chapter file(s) to {vol.chapters.relative_to(ROOT)}")
    return 0


# --------------------------------------------------------------------------------------
# diagrams
# --------------------------------------------------------------------------------------

def cmd_diagrams(vol: Volume) -> int:
    n = 0
    for dot in sorted(vol.diagrams.glob("*.dot")):
        vol.images.mkdir(parents=True, exist_ok=True)
        svg = vol.images / (dot.stem + ".svg")
        if svg.exists() and svg.stat().st_mtime >= dot.stat().st_mtime:
            continue
        subprocess.run(["dot", "-Tsvg", str(dot), "-o", str(svg)], check=True)
        n += 1
    print(f"{vol.name}: rendered {n} diagram(s)")
    return 0


# --------------------------------------------------------------------------------------
# readme
# --------------------------------------------------------------------------------------

TOC_START, TOC_END = "<!-- toc:start -->", "<!-- toc:end -->"
VOLUMES_START, VOLUMES_END = "<!-- volumes:start -->", "<!-- volumes:end -->"


def replace_block(path: Path, start: str, end: str, lines: list[str]) -> None:
    block = start + "\n" + "\n".join(lines).strip("\n") + "\n" + end
    text = path.read_text()
    a, b = text.index(start), text.index(end) + len(end)
    path.write_text(text[:a] + block + text[b:])


def volume_toc(vol: Volume) -> list[str]:
    """The contents of one volume, with links relative to its README."""
    lines = []
    for e in read_summary(vol):
        if e.kind == "part":
            lines.append(f"\n**{e.title}**\n")
            lines.append("| | Chapter |")
            lines.append("|---|---|")
            continue
        md = f"book/chapters/{Path(e.file).name}"
        title = f"[{e.title}]({md})" if written(vol, e) else f"{e.title} (planned)"
        if e.kind == "preface":
            lines.append(f"{title}\n")
        else:
            lines.append(f"| {e.label} | {title} |")
    return lines


def volume_status(vol: Volume) -> str:
    entries = read_summary(vol)
    chapters = [e for e in entries if e.kind == "chapter"]
    appendices = [e for e in entries if e.kind == "appendix"]
    done = sum(written(vol, e) for e in chapters)
    if chapters and done == len(chapters):
        status = f"{len(chapters)} chapters"
        if appendices:
            status += f", {len(appendices)} appendices"
        return status
    if done == 0:
        return f"{len(chapters)} chapters planned"
    return f"{done} of {len(chapters)} chapters written"


def volumes_table() -> list[str]:
    """One row per volume, with links relative to the top-level README."""
    lines = ["| Volume | Title | Contents | Read |", "|---|---|---|---|"]
    for vol in volumes.VOLUMES:
        here = vol.dir.relative_to(ROOT)
        read = []
        if vol.pdf.exists():
            read.append(f"[PDF]({vol.pdf.relative_to(ROOT)})")
        if any(written(vol, e) for e in read_summary(vol) if e.kind != "part"):
            read.append(f"[chapters]({here}/README.md#contents)")
        if vol.sketches_pdf.exists():
            read.append(f"[sketches]({vol.sketches_pdf.relative_to(ROOT)})")
        lines.append(
            f"| [{vol.number}]({here}/README.md) | {vol.title} | {volume_status(vol)} | {' · '.join(read)} |"
        )
    return lines


def cmd_readme(vols: list[Volume]) -> int:
    for vol in vols:
        replace_block(vol.readme, TOC_START, TOC_END, volume_toc(vol))
        print(f"updated {vol.readme.relative_to(ROOT)}")
    replace_block(ROOT / "README.md", VOLUMES_START, VOLUMES_END, volumes_table())
    print("updated README.md")
    return 0


# --------------------------------------------------------------------------------------
# main
# --------------------------------------------------------------------------------------

def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    c = sub.add_parser("check")
    c.add_argument("files", nargs="*")
    volumes.add_argument(c)
    volumes.add_argument(sub.add_parser("md"))
    volumes.add_argument(sub.add_parser("diagrams"))
    p = sub.add_parser("pdf")
    p.add_argument("--only", help="preview only the chapter whose file name starts with this")
    volumes.add_argument(p)
    volumes.add_argument(sub.add_parser("all"))
    volumes.add_argument(sub.add_parser("readme"))
    a = ap.parse_args()
    vols = volumes.select(a.volume)
    if a.cmd == "readme":
        return cmd_readme(vols)
    if a.cmd == "check":
        return cmd_check(vols, a.files)
    if a.cmd == "md":
        return max(cmd_md(vol) for vol in vols)
    if a.cmd == "diagrams":
        return max(cmd_diagrams(vol) for vol in vols)
    if a.cmd in ("pdf", "all"):
        sys.path.insert(0, str(TOOLS))
        import pdf_build
        status = 0
        if a.cmd == "all":
            for vol in vols:
                cmd_diagrams(vol)
                cmd_md(vol)
            cmd_readme(vols)
            for vol in vols:
                status |= pdf_build.build(vol, read_summary(vol))
            return status
        for vol in vols:
            status |= pdf_build.build(vol, read_summary(vol), only=a.only)
        return status
    return 1


if __name__ == "__main__":
    sys.exit(main())
