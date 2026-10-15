# Chapter sketches: Volumes 2 and 3

Working sketches of the chapters planned after Volume 1 of *Bevy 0.20 Beyond Games*,
in two volumes (decision 28 of the plan):

- **Volume 2, *Simulation, Physics and Devices***: 20 chapters in four parts, written
  first.
- **Volume 3, *Engineering Tools and Visualization***: 15 chapters in three parts,
  built on Volume 2 and on its twin.

They follow the plan in [`../volumes-2-3-plan.md`](../volumes-2-3-plan.md), which
covers both volumes and holds the decisions, the crate survey and the readiness data;
when a sketch and the plan disagree, the plan wins. Status: 15 October 2026.

## Layout

| Path | Content |
|---|---|
| `volume-N/src/00-about.md` | front matter: the volume, its decisions, how to read a sketch |
| `volume-N/src/part-N.md` | the introductions of the volume's parts |
| `volume-N/src/NN-slug.md` | one sketch per chapter |
| `volume-N/pdf/NN-slug.pdf` | one PDF per chapter (generated) |
| `volume-N/Volume-N-Sketches.pdf` | all of a volume's sketches in one PDF (generated) |
| `build.py` | builds the PDFs; the parts of each volume are listed in it |
| `sketch.typ` | Typst wrapper around Volume 1's template (title page, running header) |

## Building

```sh
python3 planning/sketches/build.py                       # both volumes
python3 planning/sketches/build.py --volume 2            # one volume
python3 planning/sketches/build.py --volume 2 --only 6   # one chapter PDF
```

The build needs `pandoc` and `typst`, and uses Volume 1's template
(`tools/typst/book.typ`) and pandoc filter (`tools/pandoc/filters.lua`), so the
sketches look like the book. Intermediate files go to `.build/` (ignored by git).

## What a sketch contains

1. **A chapter card** (a NOTE callout): part, the chapters it builds on (in Volume 1,
   in its own volume and, for Volume 3, in Volume 2), crates, Bevy 0.20 status on 15
   October, and the plan sections it follows.
2. **An opening** of two to four paragraphs of draft prose, in Volume 1's voice.
3. **"In this chapter you will learn:"** followed by a list (it becomes the blue box
   in the PDF).
4. **Sections** (`##`) in the order the chapter would have them. A section is either
   *draft prose* (running paragraphs, meant to survive into the chapter) or *a plan*
   (a bullet list of what the section will say). Only what can already be defined is
   drafted.
5. **The example**: the programs (`chNN_slug`), headless or windowed, and what each
   shows.
6. **The twin**: the piece of the volume's capstone the chapter builds, if any.
7. **When not to use the crate** (or the technique).
8. **Open questions**, an IMPORTANT callout: what to verify before writing, and the
   risks. This part is planning, not book text.

## Conventions

- Voice as in `tools/AUTHORING.md`: second person, why before how, American
  spelling, no hype, no game examples (production-line or scientific themes only).
- "Volume 1, Chapter N" for Volume 1, always explicit; "Chapter N" for the sketch's
  own volume; "Volume 2, Chapter N" in Volume 3. A Volume 2 sketch may point forward
  to Volume 3 but never depends on it.
- No code that claims to compile. Rare, short fragments that show a shape use
  `rust,ignore` and say they are illustrative.
- Third-party API names only when they come from the plan or were checked; anything
  else is described in words or marked "(check)".
- Pipe tables with at most five columns; callouts sparingly; no HTML.
- Length: about 120 to 200 lines of Markdown, two to four PDF pages.
