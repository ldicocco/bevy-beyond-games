# Chapter sketches

While a volume is planned, each of its chapters has a sketch: a short plan of the
chapter, with draft prose where the content can already be defined. No volume is in
that stage today: Volumes 2 and 3 have moved their sketches into their books (below),
and the builder stays for the next volume that is planned this way.

They follow the plan in [`../planning/volumes-2-3-plan.md`](../planning/volumes-2-3-plan.md),
which covers Volumes 2 and 3 and holds the decisions, the crate survey and the readiness
data; when a sketch and the plan disagree, the plan wins.

When a chapter is written, its source goes to the volume's `book/src/` under the same
file name. Once a volume's first edition is being produced, the sketches of the
chapters not yet written move to `book/src/` too, as placeholder chapters, so the
volume's PDF has every chapter; each says on its first lines that it is a sketch. The
volume's `sketches/` folder is then removed. Volume 2 went this way on 16 October 2026:
Chapters 1–6 and 13–17 were written, and Part II (Chapters 7–12) and Chapters 18–20
kept their sketches in `volume-2/book/src/`. Volume 3 followed the same day, with
Chapter 3 written and the other 14 chapters as sketches in `volume-3/book/src/`
(Chapters 2, 4 and 5 were written later that day); its front matter (`00-about.md`)
became the book's preface.

## Layout

Inside a volume's directory (`volume-N/`):

| Path | Content |
|---|---|
| `book/src/SUMMARY.md` | the volume's parts and chapters, with their file names (also used for the sketches) |
| `sketches/src/00-about.md` | front matter: the volume, its decisions, how to read a sketch |
| `sketches/src/part-N.md` | the introductions of the volume's parts |
| `sketches/src/NN-slug.md` | one sketch per chapter |
| `sketches/Volume-N-Sketches.pdf` | all of a volume's sketches in one PDF (generated) |

The builder is `tools/build_sketches.py`, and `tools/typst/sketch.typ` wraps the
book's template (title page, running header).

## Building

```sh
python3 tools/build_sketches.py                          # every volume with sketches
python3 tools/build_sketches.py --volume 3               # one volume
python3 tools/build_sketches.py --volume 3 --only 6      # preview one chapter (not kept)
```

The build needs `pandoc` and `typst`, and uses the book's template
(`tools/typst/book.typ`) and pandoc filter (`tools/pandoc/filters.lua`), so the
sketches look like the book. Intermediate files and chapter previews go to
`sketches/.build/` (ignored by git).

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
