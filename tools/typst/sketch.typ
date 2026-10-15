// Typst wrapper for the chapter sketches of the volumes being planned.
//
// Reuses the book's template (styles, chapter titles, parts, table of contents,
// title page) and only changes what identifies the document: the kicker and notes
// of the title page and the text of the running header. Used by
// tools/build_sketches.py, which passes the volume number and the volume's title.

#import "book.typ": *

#let sketch-title(volume) = book-title + ", " + volume-name(volume)
#let sketch-short(volume) = volume-name(volume) + " · Chapter sketches"

// The book keeps figures on one page. The sketches have long planning tables,
// which would leave half-empty pages, so tables may break across pages here.
#let long-tables(body) = {
  show figure.where(kind: table): set block(breakable: true)
  body
}

// One chapter sketch as a standalone PDF (a preview).
#let sketch-chapter(volume: 2, number: 1, body) = {
  set document(title: sketch-title(volume) + " — Chapter " + str(number) + " (sketch)", author: book-author)
  show: base-style
  show: long-tables
  show: chapter-title-style
  show: page-setup.with(sketch-short(volume))
  set heading(numbering: chapter-numbering, supplement: [Chapter])
  counter(heading).update(number - 1)
  body
}

// All sketches in one PDF. The generated main file adds the parts and chapters.
#let sketch-doc(volume: 2, body) = {
  set document(title: sketch-title(volume) + " — Chapter sketches", author: book-author)
  show: base-style
  show: long-tables
  show: chapter-title-style
  show: page-setup.with(sketch-short(volume))
  body
}

#let sketch-title-page(volume, subtitle, date) = title-page(
  volume,
  subtitle,
  kicker: "Working draft · chapter sketches",
  left: [Targets Bevy 0.20 · Planning material, not for publication],
  right: date,
)
