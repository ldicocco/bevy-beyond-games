#!/usr/bin/env python3
"""Build the chapter sketches of the volumes being planned as PDFs.

    python3 tools/build_sketches.py                         # every volume with sketches
    python3 tools/build_sketches.py --volume 2              # one volume
    python3 tools/build_sketches.py --volume 2 --only 6     # preview one chapter

A volume's sketches live in volume-N/sketches/src/: `00-about.md` (front matter),
the part introductions and one sketch per chapter, under the file names that the
volume's book/src/SUMMARY.md gives its chapters. The SUMMARY also gives the parts and
the chapter numbers. Pipeline, as for the books (tools/pdf_build.py):
    sketches/src/NN-x.md --(pandoc + tools/pandoc/filters.lua)--> sketches/.build/NN-x.typ
and sketches/Volume-N-Sketches.pdf, the only PDF that is kept, is assembled from those
Typst fragments (typst + tools/typst/sketch.typ). `--only` typesets one chapter on its
own as a preview, into sketches/.build/NN-x.pdf (ignored by git).
"""

from __future__ import annotations

import argparse
import datetime
import shutil
import sys
from pathlib import Path

import build_book as bb
import pdf_build as pb
import volumes
from volumes import ROOT, Volume

FRONT = "00-about.md"
SKETCH_IMPORT = '#import "/tools/typst/sketch.typ": *'


def to_typst(vol: Volume, src: Path) -> Path:
    build = vol.sketches / ".build"
    return pb.to_typst(build, src, src.stem, idprefix=f"v{vol.number}-{src.stem}-", includes=False)


def chapter_preview(vol: Volume, number: int, typ: Path) -> Path:
    main = typ.with_name(f"{typ.stem}.main.typ")
    main.write_text(
        f"{SKETCH_IMPORT}\n"
        f"#show: sketch-chapter.with(volume: {vol.number}, number: {number})\n"
        f'#include "{typ.name}"\n'
    )
    pdf = typ.with_suffix(".pdf")
    pb.compile_typst(main, pdf)
    return pdf


def combined_pdf(vol: Volume, entries: list[bb.Entry], front: Path | None,
                 intros: dict[str, Path], chapters: dict[int, Path], date: str) -> None:
    lines = [
        SKETCH_IMPORT,
        f"#show: sketch-doc.with(volume: {vol.number})",
        f"#sketch-title-page({vol.number}, {pb.typst_str(vol.title)}, {pb.typst_str(date)})",
        "#toc()",
        '#set page(numbering: "i")',
        "#set heading(numbering: none)",
    ]
    if front:
        lines.append(f'#include "{front.name}"')
    lines += ['#set page(numbering: "1")', "#counter(page).update(1)"]
    for e in entries:
        if e.kind == "part":
            label, title = pb.split_part_title(e.title)
            intro = intros.get(e.part_intro or "")
            intro_arg = f'include "{intro.name}"' if intro else "[]"
            lines.append(f"#part-page({pb.typst_str(label)}, {pb.typst_str(title)}, {intro_arg})")
            lines.append("#set heading(numbering: chapter-numbering, supplement: [Chapter])")
        elif e.kind == "chapter":
            n = int(e.label)
            if n in chapters:
                lines.append(f"#start-chapter({n})")
                lines.append(f'#include "{chapters[n].name}"')
            else:
                lines.append(f"// missing: chapter {n}")
    main = vol.sketches / ".build" / f"volume-{vol.number}-sketches.main.typ"
    main.write_text("\n".join(lines) + "\n")
    pb.compile_typst(main, vol.sketches_pdf)


def build_volume(vol: Volume, only: int | None) -> None:
    src = vol.sketches / "src"
    (vol.sketches / ".build").mkdir(parents=True, exist_ok=True)
    entries = bb.read_summary(vol)

    chapters: dict[int, Path] = {}
    for e in entries:
        if e.kind != "chapter" or (only is not None and int(e.label) != only):
            continue
        sketch = src / e.file
        if not sketch.exists():
            print(f"warning: {vol.name} has no sketch for chapter {e.label} ({e.file})")
            continue
        chapters[int(e.label)] = to_typst(vol, sketch)
        if only is not None:
            pdf = chapter_preview(vol, int(e.label), chapters[int(e.label)])
            print(f"preview: {pdf.relative_to(ROOT)}")
    if only is not None:
        return

    front = to_typst(vol, src / FRONT) if (src / FRONT).exists() else None
    intros = {
        e.part_intro: to_typst(vol, src / e.part_intro)
        for e in entries
        if e.kind == "part" and e.part_intro and (src / e.part_intro).exists()
    }
    date = datetime.date.today().strftime("%-d %B %Y")
    combined_pdf(vol, entries, front, intros, chapters, date)
    print(f"pdf: {vol.sketches_pdf.relative_to(ROOT)} ({len(chapters)} chapters)")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    volumes.add_argument(ap, help="only this volume (default: every volume with sketches)")
    ap.add_argument("--only", type=int, help="preview only this chapter (needs --volume)")
    args = ap.parse_args()
    if args.only is not None and args.volume is None:
        raise SystemExit("--only needs --volume")
    for tool in ("pandoc", "typst"):
        if not shutil.which(tool):
            raise SystemExit(f"{tool} is required")
    selected = [v for v in volumes.select(args.volume) if (v.sketches / "src").is_dir()]
    if not selected:
        raise SystemExit("no sketches to build")
    for vol in selected:
        build_volume(vol, args.only)
    return 0


if __name__ == "__main__":
    sys.exit(main())
