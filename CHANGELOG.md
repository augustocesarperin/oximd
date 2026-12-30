# Changelog

## 2.0.0 (unreleased)

A rewrite in Rust that replaces the Python 1.x package.

### Added

- EPUB and HTML input. Menus, sidebars and hidden parts of a web page are left out.
- Word, Excel and PowerPoint input. A clause keeps the number that Word gives it, a cell reads as the
  sheet shows it, and slides come in reading order with their notes. The formulas come out as LaTeX,
  also those of MathType and of the equation editor that Office had before 2007. The `.doc`, `.xls` and
  `.ppt` files of that time are read as well.
- Code listings in code blocks, with their indentation and a language label.
- Formulas set in math fonts, written as LaTeX with their fractions, roots, limits and matrices.
- Footnotes linked to their marks.
- Tables without rules or ruled only in part, tables turned sideways and tables that go on over the
  page. Rules read them first, and a small model trained for OxiMD fills in what they leave open.
- Pages with several columns, notes in the margin and Arabic, Hebrew, Chinese and Japanese text, read
  in their order.
- OCR built into the program, for pages without text and for large pictures. It reads Latin
  letters, printed or written by hand, formulas and listings of code, and turns a page that was
  scanned on its side or upside down. Other letters go through Tesseract.
- `--export-images` saves each figure whole, as the page shows it, drawings with their labels
  included.
- `--mark-pages` writes `<!-- page 12 -->` above the first line that starts on page 12.
- `--export-json`, `--export-chunks` and `--export-audit` write the structure of the document, chunks
  for retrieval and what to check in the conversion; `--ai-rag` writes all three.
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
- One program, ready to run, on GitHub, pip and npm. On Linux it needs glibc 2.17 or later, and on
  Windows no Visual C++ runtime.

### Changed

- The program is a native binary. The 1.x options and `oximd setup` still work, and so do
  `from oximd import convert` and `python -m oximd.mcp_server`.
- The classes `PDFExtractor` and `PDFConverter` are gone, and so are Docling and the other Python
  libraries.
- OCR is off unless you ask for it.
- `--batch` converts four files at once, or as many as the computer has processors when it has fewer.
  `--workers 1` takes them one by one.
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
