# Changelog

## 2.0.0 (unreleased)

A rewrite in Rust with a new name. It replaces ThinkPDF 1.x, the Python package.

### Added

- EPUB and HTML input. Menus, sidebars and hidden parts of a web page are left out.
- Word, Excel and PowerPoint input. A clause keeps the number that Word gives it, a cell reads as the
  sheet shows it, and slides come in reading order with their notes. The formulas come out as LaTeX,
  also those of MathType and of the equation editor that Office had before 2007. The `.doc`, `.xls` and
  `.ppt` files of that time are read as well.
- Photos, screenshots and scans in PNG, JPEG and WebP.
- Code listings in code blocks, with their indentation and a language label.
- Formulas set in math fonts, written as LaTeX with their fractions, roots, limits and matrices.
- Footnotes linked to their marks.
- Tables without rules or ruled only in part, tables turned sideways and tables that go on over the
  page. Rules read them first, and a small model trained for OxiMD fills in what they leave open.
- Pages with several columns, notes in the margin and Arabic, Hebrew, Chinese and Japanese text, read
  in their order.
- OCR built into the program. A scan is read without being asked, and `--ocr pictures` also reads the
  text in the pictures of other documents. It reads Latin letters, printed or written by hand, formulas
  and listings of code, and turns a page that was scanned on its side or upside down. Other alphabets
  go through Tesseract.
- `--export-images` saves each figure whole, as the page shows it, drawings with their labels
  included.
- `--mark-pages` writes `<!-- page 12 -->` above the first line that starts on page 12.
- `-o -` prints the Markdown, and `-` in the place of the file reads what comes through a pipe.
- `--fast` does not look at the pages of a short PDF for its page numbers and running titles.
- `--export-json`, `--export-chunks` and `--export-audit` write the structure of the document, chunks
  for retrieval and what to check in the conversion; `--ai-rag` writes all three.
- `--compare` writes a page that shows the original beside the Markdown, the doubtful pages first.
- `--audit` tells which pages of a PDF to check, and `--strict-quality` fails the run when the audit
  finds damaged or missing text.
- The MCP server, `oximd --mcp`, searches one document or a folder of them and gives a section, a
  figure or a page with its pictures. An index of the folder answers in a few hundredths of a second,
  also for hundreds of books.
- Text that a page hides from its reader, such as white letters on white paper or letters under a box,
  is left out, and the audit lists it. Some PDFs give orders to an AI that way.
- `check_quote` tells whether a quote stands word for word in a document or a folder, and where.
- `--search`, `--read` and `--quote` give the same answers in the terminal.
- `--skill` writes a skill for Claude Code, Codex and other AI programs from a folder of books, with
  its subjects, books and chapters.
- A cache of conversions, which `OXIMD_CACHE_DIR` puts in another folder.
- One program, ready to run, on GitHub, pip and npm. On Linux it needs glibc 2.17 or later, and on
  Windows no Visual C++ runtime.

### Changed

- ThinkPDF is now OxiMD. The program, the packages and the Python module are called `oximd`.
- The program is a native binary. The 1.x options and `oximd setup` still work, and
  `from oximd import convert` takes the place of `from thinkpdf import convert`. It takes the options of
  the program, as in `convert("slides.pdf", ocr="pictures")`.
- The classes `PDFExtractor` and `PDFConverter` are gone, and so are the window, Docling and the other
  Python libraries.
- `--batch` also takes the folders inside the folder. It converts four files at once, or as many as the
  computer has processors when it has fewer; `--workers 1` takes them one by one.
- Running heads, footers and page numbers are told by where they stand and how they repeat, and left
  out. `--keep-headers-footers` keeps them.
- Headings take their level from the bookmarks of the PDF, their numbers and their print.
- Paragraphs broken by a page, a column, a figure or a note are joined again.
- The MCP server hands out a long document in windows that an AI program shows whole, and does not
  write over a file unless asked.

### Security

- Input is bounded: limits on decompression, on the size of pictures and on nested elements, and time
  limits on Tesseract. An HTML page brings in pictures only from its own folder, and the text of a
  protected PDF is never kept in the cache.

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
