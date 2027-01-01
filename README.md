<h1 align="center">
  <img src="https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/oximd.gif" alt="OxiMD" width="640">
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

- Code keeps its lines and its indentation, tables come out as tables and formulas as LaTeX.
- It is one program of under 40 MB that works offline, without Python, Java or a GPU. The 802 pages of
  the Spring manual take it 5 seconds.
- Scans and photos are read by models made for it, which come inside the program.
- `--compare` puts the original beside the Markdown, the doubtful pages first.
- An AI can search your whole library with it and check a quote against the book.

For old scans and handwriting, Marker on a GPU reads more. Scans in other alphabets, such as Arabic,
Chinese or Russian, need Tesseract.

![Page 2882 of the PostgreSQL manual, and the Markdown OxiMD writes for it](https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/page.png)

## Install

```bash
pip install oximd
npm install -g oximd
cargo install --locked oximd
```

Any of the three will do. The [releases page](https://github.com/augustocesarperin/oximd/releases) has
the program for Windows, macOS and Linux.

## Use

```bash
oximd book.pdf                     # writes book.md
oximd report.docx                  # also .xlsx, .pptx, .epub, .html, .doc, .xls and .ppt
oximd page.jpg                     # a photo, a screenshot or a scanned page
oximd books/ --batch               # every document in the folder
oximd book.pdf --compare           # also a page to check the result by eye
oximd book.pdf --export-images     # also the figures, in book_assets/
oximd paper.pdf --ai-rag           # also JSON, chunks to embed and an audit
```

```python
from oximd import convert

markdown = convert("book.pdf")
```

The [guide](docs/GUIDE.md) has the other options. `--compare` opens with the pages that OxiMD doubts. On
this one the doubt is right: what it took for a table is a drawing.

![Page 113 of the PostgreSQL manual beside its Markdown, under a red line that says what to look at](https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/compare.png)

## Use it from an AI

Convert your books once, then give the folder to your AI as a [skill](https://agentskills.io):

```bash
oximd library/ --batch --export-images --mark-pages
oximd library/ --skill ~/.claude/skills/library
```

Or as an [MCP server](docs/GUIDE.md#mcp-server):

```json
{
  "mcpServers": {
    "oximd": { "command": "oximd", "args": ["--mcp", "/path/to/library"] }
  }
}
```

## Compared with other tools

PostgreSQL and Spring publish the source of their manuals, so every listing and paragraph can be checked
against what the authors wrote:

| | PostgreSQL listings | PostgreSQL paragraphs | Spring listings | Spring paragraphs |
|---|---|---|---|---|
| **OxiMD 2.0** | **97.4%** | **94.4%** | **97.2%** | **97.0%** |
| PyMuPDF4LLM 2.3 | 62.5% | 61.9% | 94.3% | 62.5% |
| PDF Oxide 0.3 | 55.6% | 86.5% | 45.6% | 93.4% |
| pdf-inspector 1.27 | 45.9% | 76.9% | 14.4% | 81.5% |
| LiteParse 2.26 | 42.1% | 34.0% | 5.8% | 35.2% |
| anymd 8.5 | 0.0% | 91.7% | 0.0% | 92.1% |
| MarkItDown 0.1 | refused | refused | 0.0% | 6.9% |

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

[olmOCR-Bench](https://github.com/allenai/olmocr/tree/main/olmocr/bench) has many scans and formulas.
Without a GPU, OxiMD gets 71.7, Marker 66.6 and Pleias-OCR 74.2; on a GPU, Marker gets 83.7.

[BENCHMARKS.md](BENCHMARKS.md) has every table and the commands to repeat each test.

## Coming from ThinkPDF

OxiMD is ThinkPDF, written again in Rust. The options of 1.x still work, and in Python `thinkpdf` is now
`oximd`. The [change log](CHANGELOG.md) has the rest.

## Build

```bash
cargo build --release --locked -p oximd
cargo test --workspace
```

Rust 1.94 or newer. See [CONTRIBUTING.md](CONTRIBUTING.md) and [ARCHITECTURE.md](docs/ARCHITECTURE.md).

## License

[AGPL-3.0-or-later](LICENSES/AGPL-3.0-or-later.txt). [LICENSES](LICENSES/README.md) names what comes from
others.
