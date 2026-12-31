<h1 align="center">
  <img src="https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/oximd.gif" alt="OxiMD: PDF, Word and EPUB to Markdown for LLMs" width="640">
</h1>

<p align="center">
  <a href="https://github.com/augustocesarperin/oximd/actions/workflows/ci.yml"><img src="https://github.com/augustocesarperin/oximd/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://crates.io/crates/oximd"><img src="https://img.shields.io/crates/v/oximd?label=cargo" alt="cargo"></a>
  <a href="https://pypi.org/project/oximd/"><img src="https://img.shields.io/pypi/v/oximd?label=pip" alt="pip"></a>
  <a href="https://www.npmjs.com/package/oximd"><img src="https://img.shields.io/npm/v/oximd?label=npm" alt="npm"></a>
</p>

OxiMD turns PDF, Word, Excel, PowerPoint, EPUB, HTML and photos into Markdown. It was made for
programming books, where the code has to come out right: of the 3,535 listings in the PostgreSQL manual,
97% come out line for line, and the next best tool we tried gets 63%.

<p align="center">
  <img src="https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/listings.png" alt="Code listings of the PostgreSQL manual that come out line for line: OxiMD 97.4%, PyMuPDF4LLM 62.5%, PDF Oxide 55.6%, pdf-inspector 45.9%, LiteParse 42.1%, anymd 0.0%, anydoc and MarkItDown refuse the file" width="668">
</p>

<p align="center"><a href="https://github.com/augustocesarperin/oximd/blob/main/BENCHMARKS.md">How this was measured, and how to repeat it</a></p>

## Why OxiMD

- Code keeps its lines and its indentation, tables come out as tables and formulas as LaTeX. A sentence
  goes on over the page break, and running titles and page numbers are left out.
- It is one program of under 40 MB that works offline, without Python, Java or a GPU. The 802 pages of
  the Spring manual take it 5 seconds.
- It reads Word, Excel and PowerPoint, also the old .doc, .xls and .ppt. Scans and photos are read by
  models made for it, which come inside the program.
- It shows its doubts: `--compare` puts the original beside the Markdown, the doubtful pages first, and
  lists every line that was left out.
- An AI can search your whole library with it, open the section it needs and check a quote against the
  book.

For old scans and handwriting, Marker on a GPU reads more. Scans in other alphabets, such as Arabic,
Chinese or Russian, need Tesseract.

![Page 2882 of the PostgreSQL manual, and the Markdown OxiMD writes for it](https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/page.png)

## Install

```bash
pip install oximd
npm install -g oximd
cargo install --locked oximd
```

Any of the three will do. pip and npm bring it ready to run, for Windows, macOS and Linux, and so does
the [releases page](https://github.com/augustocesarperin/oximd/releases).

## Use

```bash
oximd book.pdf                     # writes book.md
oximd report.docx                  # also .xlsx, .pptx, .epub, .html, .doc, .xls and .ppt
oximd page.jpg                     # a photo, a screenshot or a scanned page
oximd books/ --batch               # every document in the folder
oximd book.pdf --compare           # also a page to check the result by eye
oximd book.pdf --export-images     # also the figures, in book_assets/
oximd paper.pdf --ai-rag           # also JSON, chunks to embed and an audit
oximd book.pdf -o -                # prints the Markdown
```

A scanned PDF is read like any other. `--ocr pictures` also reads the text in the pictures of a
document, such as charts and screenshots.

```python
from oximd import convert

markdown = convert("book.pdf")
markdown = convert("slides.pdf", ocr="pictures")    # any option of the program
```

`--compare` opens with the pages that OxiMD doubts, 120 of the 3,067 in the PostgreSQL manual. On this
one the doubt is right: what it took for a table is a drawing.

![Page 113 of the PostgreSQL manual beside its Markdown, under a red line that says what to look at](https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/compare.png)

The lines that were left out stand at the end of each page, also text that the page hides from the
reader, such as white letters on white paper.

The [guide](docs/GUIDE.md) explains the options, the files and the OCR.

## Use it from an AI

Convert your books once, with their figures and page numbers:

```bash
oximd library/ --batch --export-images --mark-pages
```

An AI can then search all of them at once, read the section it needs with its figures, and check a quote
against the book. Give it the folder as a skill, for Claude Code, Codex and the other programs that read
[Agent Skills](https://agentskills.io):

```bash
oximd library/ --skill ~/.claude/skills/library
```

Or as an MCP server, for Claude, Cursor or any other client:

```json
{
  "mcpServers": {
    "oximd": { "command": "oximd", "args": ["--mcp", "/path/to/library"] }
  }
}
```

The [guide](docs/GUIDE.md#mcp-server) lists the tools and the same commands for the terminal.

## Compared with other tools

PostgreSQL and Spring publish the source of their manuals, so every listing and paragraph can be checked
against what the authors wrote. The first has 3,067 pages, with SQL, C and shell; the second 802, with
Java and XML:

| | PostgreSQL listings | PostgreSQL paragraphs | Spring listings | Spring paragraphs |
|---|---|---|---|---|
| **OxiMD 2.0** | **97.4%** | **94.4%** | **97.2%** | **97.0%** |
| PyMuPDF4LLM 2.3 | 62.5% | 61.9% | 94.3% | 62.5% |
| PDF Oxide 0.3 | 55.6% | 86.5% | 45.6% | 93.4% |
| pdf-inspector 1.27 | 45.9% | 76.9% | 14.4% | 81.5% |
| LiteParse 2.26 | 42.1% | 34.0% | 5.8% | 35.2% |
| anymd 8.5 | 0.0% | 91.7% | 0.0% | 92.1% |
| MarkItDown 0.1 | refused | refused | 0.0% | 6.9% |

A listing counts when it comes out line for line, with its indentation, and a paragraph when it comes out
in one piece. anymd and MarkItDown write code as plain text. The PostgreSQL manual is over MarkItDown's
limit of characters, and anydoc 0.2 refuses both files, because it takes a few of their pages for scans.
The Spring manual takes OxiMD 5 seconds and PyMuPDF4LLM 11 minutes.

[opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench) scores 200 PDFs
of all kinds, which OxiMD was also developed on:

| | Overall | Text and order | Tables | Headings | Needs |
|---|---|---|---|---|---|
| **OxiMD 2.0, `--ocr pictures`** | **0.916** | 0.938 | 0.915 | 0.845 | one program |
| opendataloader hybrid | 0.907 | 0.934 | 0.928 | 0.821 | Java, a model server |
| LiteParse 2.26, Tesseract | 0.900 | 0.930 | 0.806 | 0.842 | one program |
| **OxiMD 2.0** | **0.893** | 0.916 | 0.874 | 0.829 | one program |
| LiteParse 2.26 | 0.887 | 0.916 | 0.780 | 0.838 | one program |
| Docling | 0.882 | 0.898 | 0.887 | 0.824 | Python, models |
| anydoc 0.2 | 0.867 | 0.906 | 0.814 | 0.772 | one library |
| PyMuPDF4LLM 2.3 | 0.864 | 0.905 | 0.773 | 0.777 | Python |
| Marker | 0.861 | 0.890 | 0.808 | 0.796 | Python, models |
| PDF Oxide 0.3 | 0.773 | 0.917 | 0.534 | 0.461 | one library |
| anymd 8.5 | 0.763 | 0.863 | 0.588 | 0.565 | one program |
| MarkItDown 0.1 | 0.589 | 0.844 | 0.273 | 0.000 | Python |

[olmOCR-Bench](https://github.com/allenai/olmocr/tree/main/olmocr/bench) checks 7,018 facts on 1,403
pages, many of them scans and formulas. Without a GPU, OxiMD scores 71.7, Marker 66.6 and Pleias-OCR
74.2; on a GPU, Marker gets 83.7. [BENCHMARKS.md](BENCHMARKS.md) has the scores by category, the
versions, and the commands to repeat each test.

## Coming from ThinkPDF

OxiMD began in 2024 as ThinkPDF, a Python package, and was written again in Rust in 2026. The options
of ThinkPDF 1.x and `oximd setup` still work, and `from thinkpdf import convert` is now
`from oximd import convert`. `PDFExtractor`, `PDFConverter` and Docling are gone, and OCR is built in.
On the 200 PDFs above 1.x scores 0.695. The rest is in the [change log](CHANGELOG.md).

## Build

```bash
cargo build --release --locked -p oximd
cargo test --workspace
```

It needs Rust 1.94 or newer. [CONTRIBUTING.md](CONTRIBUTING.md) says how a change is made, and
[docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) follows a PDF through the program.

## License

[AGPL-3.0-or-later](LICENSES/AGPL-3.0-or-later.txt), copyright (C) 2024-2026 Augusto Cesar Perin.

The models that read [scans](crates/oximd-ocr/models/README.md) and
[tables](crates/oximd-tables/models/README.md) were made for OxiMD and trained from nothing on free
material, which their pages name. The Adobe Glyph List (Adobe, BSD-style terms) and the TeX glyph list
of lcdf-typetools (Eddie Kohler, GPL-2.0-or-later) come with the program, each with its notice. The
pages in the pictures are from the PostgreSQL documentation, copyright (C) 1996-2026 PostgreSQL Global
Development Group, under the [PostgreSQL License](https://www.postgresql.org/about/licence/).
