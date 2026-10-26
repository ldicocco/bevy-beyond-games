"""The volumes of the course, and where each one keeps its files.

The course is one series in three volumes, and every volume has the same layout:

    volume-N/README.md          the volume's page: its contents (generated) and how to run it
    volume-N/book/src/          chapter sources, part introductions and SUMMARY.md
    volume-N/book/chapters/     generated: one .md per chapter, code included
    volume-N/book/diagrams/     Graphviz sources of the diagrams
    volume-N/book/images/       rendered diagrams and screenshots
    volume-N/book/Bevy-Beyond-Games-Volume-N.pdf   generated: the whole volume
    volume-N/code/              the volume's own Cargo workspace
    volume-N/code/twin/         Volume 3: the twin's pieces, a workspace of their own
    volume-N/code/preview/      Volume 3: Chapter 14's preview on an unreleased Bevy
    volume-N/sketches/          chapter sketches, while the volume is planned (optional)

Every tool takes `--volume N`; without it, it works on every volume. Paths inside a
volume's text (`code/examples/...`) are relative to the volume's directory.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TOOLS = ROOT / "tools"

# Also in tools/typst/book.typ, which typesets them.
SERIES_TITLE = "Bevy Beyond Games"
SERIES_SUBTITLE = "Building Simulations, Visualizations and Tools with Rust's Data-Driven Engine"
AUTHOR = "Luciano Di Cocco"


@dataclass(frozen=True)
class Volume:
    number: int
    title: str

    @property
    def name(self) -> str:
        return f"Volume {self.number}"

    @property
    def dir(self) -> Path:
        return ROOT / f"volume-{self.number}"

    @property
    def readme(self) -> Path:
        return self.dir / "README.md"

    @property
    def book(self) -> Path:
        return self.dir / "book"

    @property
    def src(self) -> Path:
        return self.book / "src"

    @property
    def chapters(self) -> Path:
        return self.book / "chapters"

    @property
    def images(self) -> Path:
        return self.book / "images"

    @property
    def screens(self) -> Path:
        return self.images / "screens"

    @property
    def diagrams(self) -> Path:
        return self.book / "diagrams"

    @property
    def build(self) -> Path:
        return self.book / ".build"

    @property
    def pdf(self) -> Path:
        return self.book / f"Bevy-Beyond-Games-Volume-{self.number}.pdf"

    @property
    def code(self) -> Path:
        return self.dir / "code"

    @property
    def manifest(self) -> Path:
        return self.code / "Cargo.toml"

    @property
    def has_code(self) -> bool:
        return self.manifest.exists()

    @property
    def workspaces(self) -> list[Path]:
        """The volume's Cargo workspaces: `code/`, and in Volume 3 also `code/twin/`,
        whose crates depend on a tagged release of Volume 2's twin
        (`tools/twin_release.py`), and `code/preview/`, Chapter 14's preview on an
        unreleased Bevy. Volume 2's firmware builds for another target and is not
        listed."""
        extra = [self.code / name for name in ("twin", "preview")]
        return [self.code] + [w for w in extra if (w / "Cargo.toml").exists()]

    @property
    def fonts(self) -> Path:
        """Fonts bundled with the volume's examples (also used to typeset the PDFs)."""
        return self.code / "examples" / "assets" / "fonts"

    @property
    def sketches(self) -> Path:
        return self.dir / "sketches"

    @property
    def sketches_pdf(self) -> Path:
        return self.sketches / f"Volume-{self.number}-Sketches.pdf"


VOLUMES = [
    Volume(1, "Foundations"),
    Volume(2, "Simulation, Physics and Devices"),
    Volume(3, "Engineering Tools and Visualization"),
]


def get(number: int) -> Volume:
    for vol in VOLUMES:
        if vol.number == number:
            return vol
    raise SystemExit(f"there is no volume {number}")


def select(number: int | None) -> list[Volume]:
    """The volume given with `--volume`, or every volume."""
    return [get(number)] if number is not None else list(VOLUMES)


def containing(path: Path) -> Volume | None:
    """The volume whose directory contains `path`, if any."""
    path = path.resolve()
    for vol in VOLUMES:
        if path == vol.dir or vol.dir in path.parents:
            return vol
    return None


def font_paths() -> list[Path]:
    """Every volume's bundled fonts, for Typst's `--font-path`."""
    return [vol.fonts for vol in VOLUMES if vol.fonts.is_dir()]


def add_argument(parser: argparse.ArgumentParser, help: str = "only this volume (default: every volume)") -> None:
    parser.add_argument("--volume", "-v", type=int, choices=[v.number for v in VOLUMES], help=help)
