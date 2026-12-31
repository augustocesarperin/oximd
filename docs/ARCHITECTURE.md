# Architecture

OxiMD turns a PDF, Word, Excel, PowerPoint, EPUB or HTML file into Markdown, and on request into
structured JSON, retrieval chunks and a quality audit. A PDF goes through three stages: extraction
reads what the page draws, preparation repairs it into blocks of text in reading order, and
compilation decides what each block is and writes the outputs. The other formats skip extraction and
preparation: readers of their own turn them into blocks, which join the shared rendering and audit.

## Crates

```
oximd                 oximd-bench                         programs
   |                       |
oximd-search               |                              search and reading
            \              |
              oximd-convert                               the pipeline
      /             |              \
oximd-pdf    oximd-markdown    oximd-ocr
    |
oximd-tables
          every crate depends on oximd-core
```

| Crate | Role |
|---|---|
| `oximd` | The program: its options, the conversion of folders, the MCP server |
| `oximd-search` | Answers from Markdown: searches a document or a folder, gives a section, checks a quote, writes a skill |
| `oximd-convert` | The pipeline from a file to Markdown, JSON, chunks and the audit; the readers of EPUB, HTML and Office; the cache |
| `oximd-pdf` | Reads PDF, on `lopdf`: content streams, fonts and encodings, lines and blocks, columns, tables, formulas, tagged structure, bookmarks, pictures and drawn pages |
| `oximd-tables` | A small model that tells from the places of the texts and drawn lines which stand in one table, row, column and cell |
| `oximd-ocr` | Reads page images: finds the lines, reads their letters and the signs of formulas, tells code, finds drawn rules, running titles and page numbers |
| `oximd-markdown` | Writes Markdown: headings, lists, code fences and their language, tables, inline math |
| `oximd-core` | Records shared by every stage, options, typography rules, the audit types |
| `oximd-bench` | Checks the conversion of a few files, and Markdown against the DocBook files of a manual |

The programs call `oximd-convert` and `oximd-search`, never the reader of PDF. The pipeline is in
`oximd-convert/src`:

| Folder | Holds |
|---|---|
| `formats/` | the readers of EPUB, HTML, Word, Excel and PowerPoint |
| `ocr/` | the way of a page image to `oximd-ocr`, or to Tesseract, and back to blocks |
| `layout/` | XY-cut reading order, and where a line goes on with the text of the one above (`line_flow.rs`) |
| `pipeline/prepare/` | preparation: blocks of text in reading order |
| `pipeline/compile/` | compilation: what each block is, and the outputs |
| `pipeline/figures/` | the drawings of a page and their captions |
| `pipeline/scans/` | the pages and pictures that are read as images |
| `pipeline/audit/` | what the conversion lost or doubts, and the page that compares it with the original |

## Records

The stages hand on a `StructuredPageRecord` for each page, a list of `StructuredBlockRecord`s
(`oximd-core/src/records.rs`). A block holds its `text`, its `raw_lines` and its `lines`, whose spans
know their font, their style and their LaTeX. The three always say the same: a change to one of them
changes the others, and debug builds check it after each stage (`lines_in_step`). Only a table
differs, whose text is the rows of its grid.

## Extraction

`oximd-pdf/src/extract.rs` reads a page in this order:

1. `interpreter.rs` runs the content stream and `unicode/` turns its glyphs into text. What the page
   does not show is taken out (`hidden_text.rs`).
2. `formulas/` puts raised, lowered and stacked signs together by the rules TeX prints with, and
   writes them as LaTeX.
3. `gutters/` finds the columns, and `rows.rs` and `blocks.rs` build lines and blocks inside them.
4. `ruled_tables/` finds tables by their drawn lines and by how the text is aligned. The model of
   `oximd-tables` is asked only about what these rules leave open.

## Preparation

`pipeline/prepare.rs` calls its steps one after the other: reading order, running titles and page
numbers, list items, tables, formulas, paragraphs, and words cut at the end of a line. Whether a line
goes on with the one above is told by where the lines of the whole document break, and by the words
only where that leaves it open. The audit lists every line that is left out.

## Compilation

`pipeline/compile.rs` ranks the headings by the bookmarks of the file, and those without one by their
numbering and type. Each block gets its role and `oximd-markdown` writes it. The JSON and the chunks
are built from the same blocks, and the audit compares the text with what was extracted.

## EPUB, HTML and Office

`formats/html.rs` and `formats/epub.rs` read a DOM with its styles, and `formats/office/` has a folder
for each program. Files from before 2007 are first brought to the form of the present ones
(`records.rs`), so that each rule about titles, lists or reading order is written once.

## OCR

`oximd-pdf/src/page_images.rs` draws the page, `oximd-ocr` reads the image, and
`oximd-convert/src/ocr/` turns what it read into placed words. From there a scan goes through the same
columns, tables, listings and formulas as any other page.

In `oximd-ocr`, `find.rs` finds the lines, the formulas and the running titles. `read.rs` reads the
letters, and `letters.rs` settles the doubtful ones by the rest of the word. `formula_signs.rs` reads
formulas and `code.rs` listings. Tesseract takes its place when `--ocr-lang` names a language it has no
letters for.

## Search

`oximd-search` works on Markdown. `index.rs` keeps which words stand where in the texts of a folder,
`search.rs` ranks their sections with BM25, and `sketch.rs` tells when two files hold the same work.
`places.rs` and `reading.rs` return the section, figure or page that was asked for, and `quotes.rs`
looks for a quote. A change to what the index holds needs a new `FORMAT`.

## Where to fix what

| Symptom | Look in |
|---|---|
| Wrong or missing characters | `oximd-pdf/src/unicode/` (`cmap.rs`, `encodings.rs`, `metrics.rs`, `relatives.rs`), `symbol_fonts.rs`, `standard_fonts.rs` |
| Words run together or split | `oximd-pdf/src/extract/interpreter.rs` (glyph spacing), `blocks.rs` (gaps between words) |
| Lines, columns and blocks of a page | `oximd-pdf/src/extract/` (`rows.rs`, `gutters.rs`, `blocks.rs`, `flow.rs`, `turned.rs`) |
| Lines or columns in the wrong order | `oximd-pdf/src/extract/gutters/`, `oximd-convert/src/pipeline/prepare/reading_order.rs`, `oximd-convert/src/layout/` |
| Paragraphs, entries and items cut or run together | `oximd-convert/src/layout/line_flow.rs`, `oximd-convert/src/pipeline/prepare/` (`paragraphs.rs`, `list_items.rs`, `line_shapes.rs`) |
| Running heads in the text, or text taken for one | `oximd-convert/src/pipeline/prepare/page_furniture.rs` |
| Word, Excel and PowerPoint files | `oximd-convert/src/formats/office/` |
| EPUB and HTML files | `oximd-convert/src/formats/` (`epub.rs`, `html.rs`, `css.rs`) |
| Tables | `oximd-pdf/src/ruled_tables/` (`grids.rs`, `learned.rs`, `unruled_rows.rs`, `bands.rs`, `aligned.rs`), `oximd-tables/src/grid.rs`, `oximd-convert/src/pipeline/prepare/tables/` |
| Formulas | `oximd-pdf/src/extract/formulas/`, `oximd-convert/src/pipeline/prepare/math.rs` |
| Headings and their levels | `oximd-convert/src/pipeline/compile/` (`block_semantics/headings.rs`, `outline_hierarchy.rs`) |
| Code blocks and their language | `oximd-convert/src/pipeline/compile/` (`listings.rs`, `block_semantics/code.rs`), `oximd-markdown/src/` (`code_fences.rs`, `code_language.rs`) |
| Markdown details (emphasis, lists, escapes) | `oximd-markdown/src/` (`text_repair.rs`, `block_rendering.rs`, `finalize.rs`) |
| Figures missing, cut short or cut too wide | `oximd-convert/src/pipeline/figures/`, `oximd-pdf/src/pictures/page_cutter.rs` |
| Scanned pages | `oximd-ocr/src/` (`find.rs`, `read.rs`, `letters.rs`, `code.rs`), `oximd-convert/src/ocr/read_page.rs` |
| Chunks | `oximd-convert/src/pipeline/compile/chunks.rs` |
| Places, sections, figures and quotes given to an AI | `oximd-search/src/` (`search.rs`, `index.rs`, `places.rs`, `reading.rs`, `quotes.rs`, `skill.rs`) |
| Audit warnings | `oximd-convert/src/pipeline/audit.rs`, `oximd-convert/src/pipeline/audit/text_coverage.rs` |
