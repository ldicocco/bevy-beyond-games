#!/usr/bin/env python3
"""Build the chapter sketches of Volumes 2 and 3 as PDFs.

    python3 planning/sketches/build.py                        # both volumes
    python3 planning/sketches/build.py --volume 2             # one volume
    python3 planning/sketches/build.py --volume 2 --only 6    # one chapter PDF

Pipeline, as for Volume 1 (tools/pdf_build.py):
    volume-N/src/NN-x.md --(pandoc + tools/pandoc/filters.lua)--> .build/volume-N/NN-x.typ
                         --(typst + sketch.typ, which reuses tools/typst/book.typ)--> volume-N/pdf/NN-x.pdf
and volume-N/Volume-N-Sketches.pdf is assembled from the same Typst fragments.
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
FILTER = ROOT / "tools" / "pandoc" / "filters.lua"
FONT_PATH = ROOT / "code" / "examples" / "assets" / "fonts"

# Reuse Volume 1's helpers (fence normalization, table alignment, Typst strings).
sys.path.insert(0, str(ROOT / "tools"))
import build_book as bb  # noqa: E402
import pdf_build as pb  # noqa: E402


class Volume:
    """One volume's sketches: its title, its parts, and where its files live."""

    def __init__(self, number: int, title: str, parts: list[tuple[str, str, str, range]]):
        self.number = number
        self.title = title
        # Parts: label, title, introduction file, chapter numbers.
        self.parts = parts
        self.dir = HERE / f"volume-{number}"
        self.src = self.dir / "src"
        self.out = self.dir / "pdf"
        self.build = HERE / ".build" / f"volume-{number}"
        self.combined = self.dir / f"Volume-{number}-Sketches.pdf"


VOLUMES = {
    2: Volume(2, "Simulation, Physics and Devices", [
        ("Part I", "Foundations", "part-1.md", range(1, 7)),
        ("Part II", "Physics with Avian", "part-2.md", range(7, 13)),
        ("Part III", "Sensors and Actuators", "part-3.md", range(13, 19)),
        ("Part IV", "Closing the Loop", "part-4.md", range(19, 21)),
    ]),
    3: Volume(3, "Engineering Tools and Visualization", [
        ("Part I", "Building Tools", "part-1.md", range(1, 7)),
        ("Part II", "Geometry and Visualization", "part-2.md", range(7, 14)),
        ("Part III", "Many Users, and a Capstone", "part-3.md", range(14, 16)),
    ]),
}
FRONT = "00-about.md"


def run(cmd: list[str], cwd: Path | None = None) -> None:
    res = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    if res.returncode != 0:
        sys.stderr.write(res.stdout + res.stderr)
        raise SystemExit(f"command failed: {' '.join(map(str, cmd))}")
    if res.stderr.strip():
        sys.stderr.write(res.stderr)


def chapter_file(vol: Volume, number: int) -> Path | None:
    found = sorted(vol.src.glob(f"{number:02d}-*.md"))
    return found[0] if found else None


def to_typst(vol: Volume, src: Path) -> Path:
    """Convert one Markdown source into a Typst fragment in .build/volume-N/."""
    stem = src.stem
    md = vol.build / f"{stem}.md"
    md.write_text(bb.normalize_fences(src.read_text()))
    typ = vol.build / f"{stem}.typ"
    run(
        [
            "pandoc", "-f", "gfm", "-t", "typst", "--wrap=preserve",
            "--lua-filter", str(FILTER),
            "-M", f"idprefix=v{vol.number}-{stem}-",
            md.name, "-o", typ.name,
        ],
        cwd=vol.build,
    )
    body = pb.fix_table_alignment(typ.read_text())
    typ.write_text('#import "../../../../tools/typst/book.typ": callout, learn-box\n' + body)
    return typ


def compile_typst(main: Path, pdf: Path) -> None:
    run(["typst", "compile", "--root", str(ROOT), "--font-path", str(FONT_PATH), str(main), str(pdf)])


def chapter_pdf(vol: Volume, number: int, typ: Path) -> Path:
    main = vol.build / f"{typ.stem}.main.typ"
    main.write_text(
        '#import "../../sketch.typ": *\n'
        f"#show: sketch-chapter.with(volume: {vol.number}, number: {number})\n"
        f'#include "{typ.name}"\n'
    )
    pdf = vol.out / f"{typ.stem}.pdf"
    compile_typst(main, pdf)
    return pdf


def combined_pdf(vol: Volume, front: Path | None, intros: dict[str, Path], chapters: dict[int, Path], date: str) -> None:
    lines = [
        '#import "../../sketch.typ": *',
        f"#show: sketch-doc.with(volume: {vol.number})",
        f"#sketch-title-page({vol.number}, {pb.typst_str(vol.title)}, {pb.typst_str(date)})",
        "#toc()",
        '#set page(numbering: "i")',
        "#set heading(numbering: none)",
    ]
    if front:
        lines.append(f'#include "{front.name}"')
    lines += ['#set page(numbering: "1")', "#counter(page).update(1)"]
    for label, title, intro_file, numbers in vol.parts:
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
    main = vol.build / f"volume-{vol.number}-sketches.main.typ"
    main.write_text("\n".join(lines) + "\n")
    compile_typst(main, vol.combined)


def build_volume(vol: Volume, only: int | None) -> None:
    vol.build.mkdir(parents=True, exist_ok=True)
    vol.out.mkdir(exist_ok=True)

    chapters: dict[int, Path] = {}
    for _, _, _, numbers in vol.parts:
        for n in numbers:
            if only is not None and n != only:
                continue
            src = chapter_file(vol, n)
            if src is None:
                print(f"warning: volume {vol.number} has no sketch for chapter {n}")
                continue
            chapters[n] = to_typst(vol, src)
            pdf = chapter_pdf(vol, n, chapters[n])
            print(f"pdf: {pdf.relative_to(ROOT)}")
    if only is not None:
        return

    front = to_typst(vol, vol.src / FRONT) if (vol.src / FRONT).exists() else None
    intros = {f: to_typst(vol, vol.src / f) for _, _, f, _ in vol.parts if (vol.src / f).exists()}
    date = datetime.date.today().strftime("%-d %B %Y")
    combined_pdf(vol, front, intros, chapters, date)
    print(f"pdf: {vol.combined.relative_to(ROOT)} ({len(chapters)} chapters)")


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--volume", type=int, choices=sorted(VOLUMES), help="build only this volume")
    ap.add_argument("--only", type=int, help="build only this chapter's PDF (needs --volume)")
    args = ap.parse_args()
    if args.only is not None and args.volume is None:
        raise SystemExit("--only needs --volume")
    for tool in ("pandoc", "typst"):
        if not shutil.which(tool):
            raise SystemExit(f"{tool} is required")
    for number in [args.volume] if args.volume else sorted(VOLUMES):
        build_volume(VOLUMES[number], args.only)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
