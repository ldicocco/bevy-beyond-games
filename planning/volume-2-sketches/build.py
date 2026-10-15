#!/usr/bin/env python3
"""Build the Volume 2 chapter sketches as PDFs.

    python3 planning/volume-2-sketches/build.py            # all chapter PDFs + the combined PDF
    python3 planning/volume-2-sketches/build.py --only 26  # one chapter PDF

Pipeline, as for Volume 1 (tools/pdf_build.py):
    src/NN-x.md --(pandoc + tools/pandoc/filters.lua)--> .build/NN-x.typ
                --(typst + sketch.typ, which reuses tools/typst/book.typ)--> pdf/NN-x.pdf
and Volume-2-Sketches.pdf is assembled from the same Typst fragments.
"""

from __future__ import annotations

import argparse
import datetime
import shutil
import subprocess
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parent.parent
SRC = HERE / "src"
OUT = HERE / "pdf"
BUILD = HERE / ".build"
COMBINED = HERE / "Volume-2-Sketches.pdf"
FILTER = ROOT / "tools" / "pandoc" / "filters.lua"
FONT_PATH = ROOT / "code" / "examples" / "assets" / "fonts"

# Reuse Volume 1's helpers (fence normalization, table alignment, Typst strings).
sys.path.insert(0, str(ROOT / "tools"))
import build_book as bb  # noqa: E402
import pdf_build as pb  # noqa: E402

# Parts of Volume 2: label, title, introduction file, chapter numbers.
PARTS = [
    ("Part I", "Building Tools", "part-1.md", range(1, 7)),
    ("Part II", "Data and the Outside World", "part-2.md", range(7, 11)),
    ("Part III", "Simulation", "part-3.md", range(11, 13)),
    ("Part IV", "Physics with Avian", "part-4.md", range(13, 19)),
    ("Part V", "Visualization", "part-5.md", range(19, 26)),
    ("Part VI", "Sensors and Actuators", "part-6.md", range(26, 33)),
    ("Part VII", "Many Users, and a Capstone", "part-7.md", range(33, 35)),
]
FRONT = "00-about.md"


def run(cmd: list[str], cwd: Path | None = None) -> None:
    res = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    if res.returncode != 0:
        sys.stderr.write(res.stdout + res.stderr)
        raise SystemExit(f"command failed: {' '.join(map(str, cmd))}")
    if res.stderr.strip():
        sys.stderr.write(res.stderr)


def chapter_file(number: int) -> Path | None:
    found = sorted(SRC.glob(f"{number:02d}-*.md"))
    return found[0] if found else None


def to_typst(src: Path) -> Path:
    """Convert one Markdown source into a Typst fragment in .build/."""
    stem = src.stem
    md = BUILD / f"{stem}.md"
    md.write_text(bb.normalize_fences(src.read_text()))
    typ = BUILD / f"{stem}.typ"
    run(
        [
            "pandoc", "-f", "gfm", "-t", "typst", "--wrap=preserve",
            "--lua-filter", str(FILTER),
            "-M", f"idprefix={stem}-",
            md.name, "-o", typ.name,
        ],
        cwd=BUILD,
    )
    body = pb.fix_table_alignment(typ.read_text())
    typ.write_text('#import "../../../tools/typst/book.typ": callout, learn-box\n' + body)
    return typ


def compile_typst(main: Path, pdf: Path) -> None:
    run(["typst", "compile", "--root", str(ROOT), "--font-path", str(FONT_PATH), str(main), str(pdf)])


def chapter_pdf(number: int, typ: Path) -> Path:
    main = BUILD / f"{typ.stem}.main.typ"
    main.write_text(
        '#import "../sketch.typ": *\n'
        f"#show: sketch-chapter.with(number: {number})\n"
        f'#include "{typ.name}"\n'
    )
    pdf = OUT / f"{typ.stem}.pdf"
    compile_typst(main, pdf)
    return pdf


def combined_pdf(front: Path | None, intros: dict[str, Path], chapters: dict[int, Path], date: str) -> None:
    lines = [
        '#import "../sketch.typ": *',
        "#show: sketch-doc",
        f"#sketch-title-page({pb.typst_str(date)})",
        "#toc()",
        '#set page(numbering: "i")',
        "#set heading(numbering: none)",
    ]
    if front:
        lines.append(f'#include "{front.name}"')
    lines += ['#set page(numbering: "1")', "#counter(page).update(1)"]
    for label, title, intro_file, numbers in PARTS:
        intro = intros.get(intro_file)
        intro_arg = f'include "{intro.name}"' if intro else "[]"
        lines.append(f"#part-page({pb.typst_str(label)}, {pb.typst_str(title)}, {intro_arg})")
        lines.append("#set heading(numbering: chapter-numbering, supplement: [Chapter])")
        for n in numbers:
            if n in chapters:
                lines.append(f"#start-chapter({n})")
                lines.append(f'#include "{chapters[n].name}"')
            else:
                lines.append(f"// missing: chapter {n}")
    main = BUILD / "volume-2-sketches.main.typ"
    main.write_text("\n".join(lines) + "\n")
    compile_typst(main, COMBINED)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--only", type=int, help="build only this chapter's PDF")
    args = ap.parse_args()
    for tool in ("pandoc", "typst"):
        if not shutil.which(tool):
            raise SystemExit(f"{tool} is required")
    BUILD.mkdir(exist_ok=True)
    OUT.mkdir(exist_ok=True)

    chapters: dict[int, Path] = {}
    for _, _, _, numbers in PARTS:
        for n in numbers:
            if args.only is not None and n != args.only:
                continue
            src = chapter_file(n)
            if src is None:
                print(f"warning: no sketch for chapter {n}")
                continue
            chapters[n] = to_typst(src)
            pdf = chapter_pdf(n, chapters[n])
            print(f"pdf: {pdf.relative_to(ROOT)}")
    if args.only is not None:
        return 0

    front = to_typst(SRC / FRONT) if (SRC / FRONT).exists() else None
    intros = {f: to_typst(SRC / f) for _, _, f, _ in PARTS if (SRC / f).exists()}
    date = datetime.date.today().strftime("%-d %B %Y")
    combined_pdf(front, intros, chapters, date)
    print(f"pdf: {COMBINED.relative_to(ROOT)} ({len(chapters)} chapters)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
