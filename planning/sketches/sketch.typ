// Typst wrapper for the chapter sketches of Volumes 2 and 3.
//
// Reuses Volume 1's template (styles, chapter titles, parts, table of contents)
// and only changes what identifies the document: the title page and the text of
// the running header. Used by planning/sketches/build.py, which passes the volume
// number and the volume's title.

#import "../../tools/typst/book.typ": *

#let sketch-title(volume) = book-title + ", Volume " + str(volume)
#let sketch-short(volume) = "Volume " + str(volume) + " · Chapter sketches"

// Volume 1 keeps figures on one page. The sketches have long planning tables,
// which would leave half-empty pages, so tables may break across pages here.
#let long-tables(body) = {
  show figure.where(kind: table): set block(breakable: true)
  body
}

// One chapter sketch as a standalone PDF.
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

#let sketch-title-page(volume, subtitle, date) = {
  set page(header: none, footer: none, numbering: none)
  set par(justify: false)
  v(3.2cm)
  text(font: sans, size: 13pt, weight: "semibold", fill: accent, tracking: 0.16em, upper("Working draft · chapter sketches"))
  v(0.6em)
  text(font: sans, size: 38pt, weight: "bold", fill: ink, book-title)
  v(0.1em)
  text(font: sans, size: 26pt, weight: "semibold", fill: accent, "Volume " + str(volume))
  v(0.5em)
  block(width: 85%, text(font: sans, size: 16pt, fill: muted, subtitle))
  v(2.4cm)
  text(font: sans, size: 15pt, weight: "semibold", fill: ink, book-author)
  v(1fr)
  line(length: 100%, stroke: 1pt + accent)
  v(0.4em)
  grid(
    columns: (1fr, auto),
    text(font: sans, size: 10pt, fill: muted)[Targets Bevy 0.20 · Planning material, not for publication],
    text(font: sans, size: 10pt, fill: muted)[#date],
  )
  pagebreak()
}
