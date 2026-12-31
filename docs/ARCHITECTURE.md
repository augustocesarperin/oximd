# Architecture

OxiMD turns a PDF, Word, Excel, PowerPoint, EPUB or HTML file into Markdown, and on request into
structured JSON, retrieval chunks and a quality audit. A PDF goes through three stages: extraction
reads what the page draws, preparation repairs it into blocks of text in reading order, and
compilation decides what each block is and writes the outputs. The other formats skip extraction and
preparation: readers of their own turn them into blocks, which join the shared rendering and audit.

## Crates

```
oximd              oximd-bench                        programs
    |                     /
oximd-search             /                                search and reading, for the CLI
            \           /
             oximd-convert                                the pipeline
      /           |           \            \
oximd-document   oximd-markdown   oximd-layout   oximd-ocr
    |
oximd-pdf
    |
oximd-tables
          every crate depends on oximd-core
```

| Crate | Role |
|---|---|
| `oximd-core` | Records shared by every stage, options, typography rules, the audit types |
| `oximd-pdf` | PDF engine on `lopdf`: content streams, fonts and encodings, glyph spacing, lines and blocks, ruled tables, tagged structure, bookmarks |
| `oximd-tables` | A small model that tells from the places of the texts and drawn lines which stand in one table, row, column and cell |
| `oximd-document` | Metadata, page images and OCR input around the native engine |
| `oximd-ocr` | Reads page images: finds the lines, reads their letters and the signs of formulas, tells code, finds drawn rules, running titles and page numbers |
| `oximd-layout` | XY-cut reading order; where a line goes on with the text of the one above (`line_flow.rs`) |
| `oximd-convert` | The pipeline, the audit, OCR routing, EPUB, HTML and Office, JSON and chunks, the cache |
| `oximd-markdown` | Markdown: headings, lists, code fences and their language, tables, inline math |
| `oximd-search` | Answers from Markdown: searches a document or a folder, gives a section, checks a quote, writes a skill |

Programs call `oximd-convert` and `oximd-search` only; they never reach into the native engine.

## Records

Pages travel between stages as `StructuredPageRecord`, a list of `StructuredBlockRecord`
(`oximd-core`). A block holds its `text`, its `raw_lines`, one `StructuredLineRecord` per line
with styled `StructuredSpanRecord`s (font size, bold, italic, monospace, math, box, the LaTeX of a
formula), its box, an optional table grid and, once a stage knows it, a `BlockRole` (heading, code,
caption and so on).
No line holds a line break, and when the lines and raw lines are aligned,
`text == raw_lines.join("\n")` and each raw line equals its line's text without the spaces around
it, which a line keeps for indentation. Every repair that edits text keeps these three views in
step (`StructuredBlockRecord::lines_in_step`), and debug builds check it after each stage of the
pipeline. A table is the exception: its text and raw lines hold the rows of its grid.

## 1. Extraction (`oximd-pdf`)

The interpreter runs each page's content stream and decodes glyphs through ToUnicode maps, the Adobe
Glyph List, the TeX glyph list of lcdf-typetools, the built-in encoding of Type 1 programs, the
standard 14 metrics and the tables of the Symbol, Wingdings, Webdings, Zapf Dingbats, MathTime,
mathabx and esint fonts and of fonts that draw a sign at the key of a letter (`data/`). In a math
font the name of a glyph also corrects a map that gives another sign. A composite font that lost its
map is read by the other fonts of its name in the file (`unicode/relatives.rs`). Glyphs become
spans, spans become lines by baseline, lines become blocks by leading and indentation. A line of
which the clip shows nothing, as the page behind a cropped figure, is left out; one it cuts through
is read whole. Print turned by a quarter never enters those lines: it is read apart, as blocks of
figure text or as print of the margin (`extract/turned.rs`).

Text that the page does not show is taken out before the lines are built, and the audit lists it
(`extract/hidden_text.rs`): letters in the color of what lies under them, letters under a box painted
later, in a layer that is switched off, wholly transparent, or smaller than 1.5 points. Invisible
letters stay where a picture or an outline can show them, because a scan keeps its words that way. A
page with more drawings than the rule follows keeps all its text.

The lines are built inside the columns of the page (`extract/gutters.rs`). A gutter is a clear
stretch between words, followed from row to row (`gutters/follow.rs`) until a line of text or a
drawn line runs across it (`across.rs`, `drawn_lines.rs`). It parts columns when the two sides are
texts of their own (`evidence.rs`): their lines stand on baselines of their own, both break their
lines where the next word does not fit, both are halves of an index, one holds notes in small print,
or drawn lines stop at the gutter. A few lines are columns where each is part of a sentence. A label
beside the first line of its entry makes a row with it, although its type stands a little higher.
Where both sides are set in a type whose letters are all as wide, as the remarks beside a listing
are, only baselines of their own or drawn lines part them. Gutters that stand at one place of the
page are weighed together, and one that parts the text goes on through the small print below it. The
longest one is taken first, and the same is done again above it, on each side and below it, with the
rows built anew, so lines of two columns never share one.

Tables are read first from what is drawn and from how the text is aligned. The model in
`oximd-tables` (`ruled_tables/learned.rs`) fills in what these rules leave open: it is asked only
where three or more lines have text on both sides of one blank strip and a table of ours does not
hold them all. It sees where each text and each drawn line stands and no picture of the page,
and `grid.rs` lays out in rows and columns the texts that it puts together. A table that it is not
sure of is left out, and so is one that lies over two columns of text. A table found by the rules
gives way only to one that keeps more lines apart, and a well drawn grid never does. Tagged PDFs lend
their structure, and bookmarks become the outline.

A page with math fonts has its formulas read before its lines are cut (`extract/formulas.rs`). Each
glyph is kept with its place, its size and the reach of its ink. What stands over, under or beside
another is folded into it: the pieces of a tall bracket, accents, fractions and roots by their bar,
labels over and under a sign, the cells of a matrix (`formulas/structures.rs`). What is left stands on
baselines, which `formulas/runs.rs` cuts into formulas and words, and `formulas/compose.rs` writes
with their raised and lowered print. A formula becomes one span: `tex` holds its LaTeX, `text` its
plain reading. The rules measure what TeX prints, and none looks for a formula it knows. A tall sign
has its shape from its glyph name (`unicode/tall_glyphs.rs`).

The service then reorders each page for reading and marks page furniture: running heads and
footers that repeat at the same height, and page numbers that follow the pages. A line that repeats
is part of the text, and stays, when it has text above and below it, is set in bold right above the
text it opens, or stands where the text of other pages does without heading page after page
(`pipeline/page_furniture/page_text.rs`). A line with words that carries the number of its page is a
title, and stays, where it is set large, where the page has its number elsewhere, or where other
pages have no number at its height. A series of titles numbered one after another is not furniture
either. A line alone in the top or bottom margin is taken for a running title or page number, unless
it reads as a sentence, a caption or a heading. In short documents, where nothing repeats, the line
finder of the OCR also looks at the drawn page (`pipeline/seen_edges.rs`) and tells which lines are
running titles or page numbers. `--keep-headers-footers` keeps all of it.

## 2. Preparation (`prepare_document_records`)

In order:

1. Reading order per page: single column by position, two-column plans, XY-cut for the rest.
2. List items drawn in pieces (a sign, a number, a bold name and its definition on separate lines)
   are joined; chapters named one after another in body type become a list.
3. Borderless and positioned tables are detected.
4. A formula broken over lines is joined, a line that is all formula becomes a displayed one, and
   rows under each other are aligned (`pipeline/math.rs`). Page fragments that belong together are
   merged, and code lines get a first role. Where the lines stand tells the code a sentence runs onto
   from a listing set under it (`code_in_sentences.rs`).
5. Private-use glyphs are read, and diagram labels mistaken for tables are demoted. Numbers alone
   at the top or the foot of a page are marked as its number. Small numbers that stand apart from
   their line (exponents, note marks, labels on an axis) are left out, and the audit lists them and
   counts them as lost text. Any other number is text: only this stage, which knows where a line
   stands and how large it is set, takes a number out.
6. The blocks are put in reading order for the last time. Then every block of running text becomes
   one paragraph, one entry or one item (`paragraphs.rs`). Where the lines of the whole document
   break tells whether the next one goes on with the text; only where that leaves it open do the
   words of the sentence have a say (`sentence_breaks.rs`). An entry of an index ends with the
   number of its page. What opens with a number, a dash, a star or another sign that is no bullet is
   an item where the text beside it opens the same way (`list_items.rs`).
7. Text repairs on the whole document: words broken at a hyphen or a slash at the end of a line,
   written the way the document mostly writes them (`dehyphenation.rs`), identifiers split across
   lines, words whose letters are spaced apart. The body text size of each page is estimated.

## 3. Compilation (`compile_prepared_document_outputs`)

1. With `--ai-rag`, contents and index pages are left out. Nothing else is dropped, and the audit
   does not count those pages as lost text.
2. Bookmarks anchor headings: a label printed beside its title is joined to it, a block that opens
   with a bookmarked title is split there, and a title without a bookmark is ranked by its print
   inside the section it stands in.
3. Block semantics decide headings (from bookmarks, numbering and type style), code, lists,
   captions and furniture, then `oximd-markdown` writes the Markdown.
4. The audit measures text coverage against the extraction and names the pages that need review or
   OCR.
5. With `--export-json`, `--export-chunks` or `--ai-rag`, the JSON tree and the chunks are built
   from the same blocks, each chunk carrying its section path. Both hold the formulas as LaTeX.

## Figures

`pipeline/drawn_figures.rs` finds the drawing each figure caption names, above it, below it or at its
side: the lines, boxes, pictures and labels up to the next text. No label in it is taken for a title,
and a sentence that starts above the drawing goes on past its labels and its caption.

With `--export-images`, the drawings without a caption are found too: they show themselves by their
arrows and curves, or by small pictures among their labels (`drawn_figures/without_caption.rs`). A
picture that three pages or more show about once each decorates them and is no part of a drawing; one
that a page shows again and again is. `oximd-document/src/page_cutter.rs` cuts all these figures out of
the drawn page, and so the pictures that the page shows otherwise than the file holds them: turned,
with clear parts or in the inks of a printer. The others come from the file: a JPEG as it is, the
rest no larger than a screen shows them (`saved_picture.rs`). Two kinds are left out: a small picture
on three pages or more, which decorates them, and one with less ink than a letter, which is the dust
of a scanner or an empty box.

## EPUB and HTML

`oximd-convert/src/extraction` parses the document into a DOM (`html.rs` and `html/`,
`dom.rs`, `css.rs`, `epub.rs`), reads headings from the book's contents or from section nesting,
and hands blocks to the same rendering, chunks and audit. The font of a style tells code. Where a book
names a style code but gives it no font, the lines that the style sets in the whole book have to look
like code (`html/code_styles.rs`).

## Word, Excel and PowerPoint

`oximd-convert/src/extraction/office` opens the package (`package.rs`), whose parts are read as a tree
(`xml.rs`) or, for the cells of a sheet, as a stream (`stream.rs`). What the three programs share stands
beside them: texts with their looks (`text.rs`), paragraphs and lists on their way to blocks
(`flow.rs`), code (`listing.rs`), titles set by hand (`titles.rs`), drawings, charts, diagrams, pictures
and formulas.

- `word.rs`: styles, numbering and fields are worked out as Word does it, and `counting.rs` writes the
  numbers of the clauses.
- `excel.rs`: `formats.rs` writes a value as its number format shows it, and `excel/layout.rs` parts the
  tables, titles and notes of a sheet.
- `powerpoint.rs`: a shape takes its place and style from the layout and the master
  (`powerpoint/places.rs`), and `powerpoint/order.rs` cuts the slide at its widest gaps to find the
  reading order.
- `equation.rs`: the formulas of MathType and of the old equation editor, records in a binary file
  (`compound.rs`), are written in the markup of the present editor, which `math.rs` turns into LaTeX.
- The files from before 2007 are such records from start to end. `excel/records.rs` fills the workbook that
  `excel.rs` writes. `word/records.rs` and `powerpoint/records.rs` build in memory the parts that the
  present format would hold (`package::Made`), and `word.rs` and `powerpoint.rs` read those, so that a
  rule about titles, lists or reading order stands only once. Drawings are the same in both (`art.rs`).

## OCR

Native text comes first. When the audit calls a document a scan, its pages without usable text are read
as pictures. `--ocr pictures` reads such pages in every document, and the large pictures on the pages
that have text; `--ocr force` reads every page.

`oximd-document/src/page_images.rs` draws the page and `oximd-ocr` reads it with small models
embedded in the program:

- `upright.rs` turns a page that lies on its side. `find.rs` finds the lines of a page, the formulas,
  and the running titles and page numbers. `sideways.rs` puts together a label that runs up the side
  of a chart.
- `read.rs` reads the letters of a line, and `letters.rs` settles them by the rest of the word and of
  the page. Where the reader of print is not sure, the reader of handwriting looks at the line too,
  and the surer of the two counts.
- `formula_signs.rs` finds the signs of a formula: what each is, where it stands, how large.
- `code.rs` tells the lines of a program by letters of one width, as code fonts have them, and by
  signs of code. The finder of signs reads these lines a second time, and `code/two_readings.rs`
  settles them sign by sign. `lone_signs.rs` reads the braces the finder missed between them.

`oximd-convert/src/extraction/read_page.rs` sets the page upright and turns the lines into placed
words. From there `lay_out_read_page` sends them through the same columns, tables, listings and page
edges as the text of any other PDF, and the signs of a formula through the same code that writes the
LaTeX of any other formula (`oximd-pdf/src/extract/read_signs.rs`). Handwriting that cannot be
made out and lines in letters that the readers do not know are left out, with a note. In a picture on
a page only listings and the lines read with certainty count as text, since the strokes of a drawing
look like letters too. Tesseract takes the place of `oximd-ocr` when `--ocr-lang` names a language
its models have no letters for.

## Search and reading (`oximd-search`)

The options `--mcp`, `--search`, `--read`, `--quote` and `--skill` of `oximd` answer from Markdown.
`library.rs` lists the texts of a folder, and turns any other document into a copy with pictures and
page marks that the cache keeps. `document.rs` parts a text into sections by its titles and into
blocks by its blank lines, and knows the line and the page of each.

`index.rs` holds which words stand where in the texts of a folder. The cache keeps it in one file,
about a third as large as the texts. Each search lists the folder, reads only the texts that came or
changed since the last one, and takes out those that are gone; a first search saves as it goes, so
that a stop halfway loses little. 495 books, 316 MB of Markdown, are indexed in four seconds once the
disk has read them, and a question then takes 30 ms. A change of what the index holds needs a new
`FORMAT`, and a test asks for it.

`search.rs` ranks the sections with BM25. A word in the title counts three times, two words of the
question that stand side by side in the text count once more, and a long section is weighed in parts.
The same score of the whole text is added, so that a book about the words comes before one that names
them in passing. Contents and indexes are left out.

A library often holds one work in several files. `sketch.rs` draws 128 numbers from the words of a
text, and the share of them that two texts have in common tells how much of the text they share. Each
further place of a work counts a fifth less, a copy with few titles counts less than one with many,
and a passage is given once.

`quotes.rs` checks a quote. It looks up the rarest words of the quote, finds in each text the stretch
that holds most of them, and compares the letters, numbers and signs of the quote with the best
texts, without the marks of Markdown. A quote that is not there is answered with that stretch.

`skill.rs` writes the skill of a folder from its index alone: how to ask, the folders as subjects,
and for each text its size and chapters. A work that is there in several files is listed once.

`places.rs` turns what the AI names (a title, a number, a label, a page or a line) into a stretch of
the text. The captions of a document keep one side of their figures, so the clear cases show where
to look for the others; the picture between a caption and the next one is never given to the wrong
one. `reading.rs` writes the answer within the size that the AI programs show whole, and
`pictures.rs` sends the pictures in a size that a model reads.

## Where to fix what

| Symptom | Look in |
|---|---|
| Wrong or missing characters | `oximd-pdf/src/unicode/` (`cmap.rs`, `encodings.rs`, `metrics.rs`, `relatives.rs`), `symbol_fonts.rs`, `standard_fonts.rs` |
| Words run together or split | `oximd-pdf/src/extract/interpreter.rs` (glyph spacing), `extract/blocks.rs` (gaps between words) |
| Lines, columns and blocks of a page | `oximd-pdf/src/extract/` (`rows.rs`, `gutters.rs`, `blocks.rs`, `flow.rs`, `turned.rs`) |
| Lines or columns in the wrong order | `oximd-pdf/src/extract/gutters/`, `oximd-convert/src/pipeline/reading_order.rs`, `oximd-layout` |
| Paragraphs, entries and items cut or run together | `oximd-layout/src/line_flow.rs`, `oximd-convert/src/pipeline/paragraphs.rs`, `list_items.rs`, `line_shapes.rs` |
| Running heads in the text, or text taken for one | `oximd-convert/src/pipeline/page_furniture.rs` |
| Word, Excel and PowerPoint files | `oximd-convert/src/extraction/office/` |
| Tables | `oximd-pdf/src/ruled_tables/` (`grids.rs`, `learned.rs`, `unruled_rows.rs`, `bands.rs`, `aligned.rs`), `oximd-tables/src/grid.rs`, `oximd-convert/src/pipeline/table_processing/` |
| Headings and their levels | `oximd-convert/src/pipeline/block_semantics/headings.rs`, `oximd-convert/src/pipeline/outline_hierarchy.rs` |
| Code blocks and their language | `oximd-convert/src/pipeline/block_semantics/code.rs`, `code_in_sentences.rs`, `oximd-markdown/src/code_fences.rs`, `code_language.rs` |
| Markdown details (emphasis, lists, escapes) | `oximd-markdown/src/text_repair.rs`, `block_rendering.rs`, `finalize.rs` |
| Figures missing, cut short or cut too wide | `oximd-convert/src/pipeline/drawn_figures.rs`, `drawn_figures/without_caption.rs`, `oximd-document/src/page_cutter.rs` |
| Chunks | `oximd-convert/src/pipeline/chunks.rs` |
| Places, sections, figures and quotes given to an AI | `oximd-search/src/` (`search.rs`, `index.rs`, `places.rs`, `reading.rs`, `quotes.rs`, `skill.rs`) |
| Audit warnings | `oximd-convert/src/pipeline/audit.rs`, `text_coverage.rs` |
