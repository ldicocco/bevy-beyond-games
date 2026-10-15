# Volume 2: chapter sketches

Working sketches of the 34 chapters planned for Volume 2 of *Bevy 0.20 Beyond Games*.
They follow the plan in [`../volume-2-ecosystem.md`](../volume-2-ecosystem.md), which
holds the decisions, the crate survey and the readiness data; when the two disagree,
the plan wins. Status: 15 October 2026.

## Layout

| Path | Content |
|---|---|
| `src/00-about.md` | front matter: what the sketches are and how to read them |
| `src/part-N.md` | the introductions of Parts I to VII |
| `src/NN-slug.md` | one sketch per chapter |
| `pdf/NN-slug.pdf` | one PDF per chapter (generated) |
| `Volume-2-Sketches.pdf` | all sketches in one PDF (generated) |
| `build.py` | builds the PDFs |
| `sketch.typ` | Typst wrapper around Volume 1's template (title page, running header) |

## Building

```sh
python3 planning/volume-2-sketches/build.py            # every chapter PDF and the combined PDF
python3 planning/volume-2-sketches/build.py --only 26  # one chapter PDF
```

The build needs `pandoc` and `typst`, and uses Volume 1's template
(`tools/typst/book.typ`) and pandoc filter (`tools/pandoc/filters.lua`), so the
sketches look like the book. Intermediate files go to `.build/` (ignored by git).

## What a sketch contains

1. **A chapter card** (a NOTE callout): part, the Volume 1 and Volume 2 chapters it
   builds on, crates, Bevy 0.20 status on 15 October, and the plan sections it
   follows.
2. **An opening** of two to four paragraphs of draft prose, in Volume 1's voice.
3. **"In this chapter you will learn:"** followed by a list (it becomes the blue box
   in the PDF).
4. **Sections** (`##`) in the order the chapter would have them. A section is either
   *draft prose* (running paragraphs, meant to survive into the chapter) or *a plan*
   (a bullet list of what the section will say). Only what can already be defined is
   drafted.
5. **The example**: the programs (`chNN_slug`), headless or windowed, and what each
   shows.
6. **The twin, version 2**: the piece of the capstone the chapter builds, if any.
7. **When not to use the crate** (or the technique).
8. **Open questions**, an IMPORTANT callout: what to verify before writing, and the
   risks. This part is planning, not book text.

## Conventions

- Voice as in `tools/AUTHORING.md`: second person, why before how, American
  spelling, no hype, no game examples (production-line or scientific themes only).
- "Volume 1, Chapter N" for Volume 1; "Chapter N" for Volume 2's own chapters.
- No code that claims to compile. Rare, short fragments that show a shape use
  `rust,ignore` and say they are illustrative.
- Third-party API names only when they come from the plan or were checked; anything
  else is described in words or marked "(check)".
- Pipe tables with at most five columns; callouts sparingly; no HTML.
- Length: about 120 to 200 lines of Markdown, two to four PDF pages.
