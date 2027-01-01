# Changelog

## 2.0.0 (2026-12-31)

ThinkPDF is now OxiMD, written again in Rust.

### Added

- EPUB, HTML, Word, Excel and PowerPoint input, also the old `.doc`, `.xls` and `.ppt`.
- Photos, screenshots and scans, read by an OCR that comes in the program. Other alphabets, such as
  Arabic, Chinese or Russian, go through Tesseract.
- Code listings in code blocks, with their indentation and language.
- Formulas as LaTeX.
- Footnotes linked to their marks.
- Tables without rules, sideways or over several pages.
- Pages with several columns or notes in the margin.
- Arabic, Hebrew, Chinese and Japanese text, read in its order.
- `--export-images` for the figures and `--mark-pages` for the page numbers.
- `--export-json`, `--export-chunks` and `--export-audit`, or `--ai-rag` for all three.
- `--compare`, a page with the original beside the Markdown.
- `--audit` and `--strict-quality`, which find damaged or missing text.
- `--search`, `--read` and `--quote` for a folder of books, and `--skill`, which writes a skill for it.
- An MCP server that searches a folder of documents and checks quotes.
- Text that a page hides from its reader, such as white letters on white paper, is left out.
- `-` reads the file from a pipe and `-o -` writes the Markdown to one.
- A cache of conversions.
- Programs for Windows, macOS and Linux (glibc 2.17 or later).

### Changed

- The program, the packages and the Python module are called `oximd`. The options of 1.x still work.
- `--batch` also takes the folders inside the folder and converts four files at once.
- Page numbers and running titles are left out. `--keep-headers-footers` keeps them.
- Headings take their level from the bookmarks of the PDF.
- Paragraphs broken by a page, a column or a figure are joined again.

### Removed

- `PDFExtractor`, `PDFConverter`, the window and Docling.

### Security

- Limits on what a file unpacks to, on the size of pictures and on nested elements.
- An HTML page brings in pictures only from its own folder.

## 1.0.5 (2026-01-20)

The last version of ThinkPDF in Python.

- Packages for npm, Chocolatey and snap.
- `from thinkpdf import convert` and `python -m thinkpdf`.
- The MCP server tells how far a conversion is.
- The fast engine is the default, and Docling is used on request.

## 1.0.0 (2025-12-05)

A Python package with a command, a window and an MCP server. It finds headings, tables and formulas.

## 0.1.0 (2024-06-21)

The first version, in Python. It takes the text out of a PDF and writes it as Markdown.
