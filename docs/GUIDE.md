# Guide

`oximd --help` lists every option. This page explains the ones that need more than a line.

## The files it writes

| File | Written with | Holds |
|---|---|---|
| `name.md` | always | the Markdown |
| `name_assets/` | `--export-images` | the figures and pictures, linked from the place they stand |
| `name.structured.json` | `--export-json` | every block with its kind, page and position |
| `name.chunks.json` | `--export-chunks` | pieces to embed, with their titles and pages |
| `name.audit.json` | `--export-audit` | warnings per page, how much of the text was kept, and every line left out with its reason |
| `name.compare.html` | `--compare` | the pages of the original beside their Markdown, for you to check |

`--ai-rag` writes the three JSON files together, and leaves the contents and index pages out of the
Markdown.

`--compare` opens with the pages that the audit doubts, up to 100 of them. When they are fewer than 40,
others spread over the document follow. The arrow keys turn the pages. The file holds the pictures of
the pages, so it can be opened anywhere, without the PDF.

When the text of some pages is missing, or a page hides a sentence from its reader, the Markdown opens
with a line that says so, and the terminal says it too. The other warnings are in the audit.
`--strict-quality` makes the command fail when the audit asks for a review, and `--audit` checks a PDF
without converting it.

`--mark-pages` writes `<!-- page 12 -->` where page 12 starts.

EPUB, HTML and Word files have no pages. Their JSON and chunks come as one page. Slides and sheets
count as pages.

## Pipes

`-o -` prints the Markdown instead of writing it, and `-` in the place of the file takes what comes
in. This reads a paper from the web without saving it:

```bash
curl -sL https://arxiv.org/pdf/1706.03762 | oximd - | less
```

## Speed

A page takes a few milliseconds. In a PDF of up to 20 pages OxiMD also looks at the pages, for the page
numbers and running titles that do not repeat often enough to be told by their place. `--fast` looks at
no page, and so reads no scan: the 200 PDFs of
[opendataloader-bench](../BENCHMARKS.md#opendataloader-bench), most of one page, take it 2 seconds of
processor time instead of 29.

## Word, Excel and PowerPoint

`.docx`, `.xlsx` and `.pptx` are read, also with macros, as templates and as slide shows. So are the
files from before 2007: `.doc` and `.ppt` since Office 97 and `.xls` since Excel 5. Save an `.xlsb` file
as `.xlsx` first, and an RTF file or an older document as `.docx`. A document of Google Docs, Sheets or
Slides can be downloaded as `.docx`, `.xlsx` or `.pptx`.

| | What the Markdown holds |
|---|---|
| Word | headings, also where a document sets them by hand; the numbers of clauses and lists as Word counts them; footnotes, tables, text boxes; charts as tables; formulas as LaTeX, also those of MathType and of the old equation editor. Changes are read as accepted, and comments are left out. |
| Excel | a section for each sheet, a table for each table on it. A cell reads as the sheet shows it, `12%` and not `0.12`. Dates in digits are written year first, because 05/03/26 is another day in another country. |
| PowerPoint | a section for each slide, in the order it is read, with the notes of the speaker below it |

Hidden slides, sheets, rows and columns are left out, and a line at the top says so.

## Hidden text

A document can carry text that nobody sees, such as white letters on white paper, and some of it
is there to give orders to an AI. OxiMD leaves out letters in the color of their background, under a
box, in a layer that is switched off, transparent or too small to read. The audit lists each piece.

Invisible text over a picture stays, because scanned pages keep their words that way.

## Chunks

`name.chunks.json` cuts the document at its sections, in pieces of up to 700 tokens
(`--chunk-max-tokens`). A table or a listing is cut only between its lines, and every piece of a
table opens with its header. Each entry of `chunks` has:

| Field | Holds |
|---|---|
| `heading_path` | the titles above the text, from the outermost; put them before `text` when you embed it |
| `text` | the text, with titles, tables, code and formulas in Markdown |
| `kind` | `section_text`, `list`, `table`, `code`, `caption` or `footnote` |
| `page_start`, `page_end`, `page_bboxes` | the pages, and where on them the text stands |
| `block_ids` | its blocks in the structured JSON |
| `image_paths`, `warnings` | the pictures saved from it and the codes of the audit warnings, when there are any |
| `token_estimate` | its length in tokens, estimated |

## OCR

A document that is a scan is read without being asked, and so is a photo or a screenshot in PNG, JPEG
or WebP, as in `oximd page.jpg`. A page takes a second or two, and the terminal shows how far it is.

`--ocr pictures` also reads the text in the pictures of every other document: charts, screenshots,
tables pasted as images. A table in a picture becomes a Markdown table. `--ocr force` reads every page
as a picture, for a PDF whose own text is no good, and `--ocr off` reads none. `--batch` leaves picture
files alone, because many folders keep them beside their books.

The reader is inside the program and runs on the processor. It knows the letters A to Z with their
accents, printed or written by hand, and formulas, which it writes as LaTeX. For other alphabets, such
as Arabic, Chinese or Russian, install Tesseract and name the language, as in `--ocr-lang ara`. What
it cannot read is left out, and a note at the top names the pages. `oximd --ocr-doctor` tells what is
available.

## MCP server

`oximd --mcp` gives an AI program seven tools:

| Tool | What it does |
|---|---|
| `search_documents` | finds the places of a document, or of a folder of them, that match a few words |
| `read_section` | returns a section, a figure or a page whole, with its figures as images |
| `check_quote` | tells whether a quote stands word for word in a document or a folder of them, and on which page |
| `read_document` | returns a document from start to end, in windows of `max_chars` characters |
| `convert_document` | writes the Markdown to a file |
| `analyze_pdf` | names the pages to compare with the original |
| `get_document_info` | gives the metadata and page count |

`oximd --setup` prints the entry for your client. Put the folder of your library in `args` to have
all of it searched when the question names no document:

```json
{
  "mcpServers": {
    "oximd": { "command": "/path/to/oximd", "args": ["--mcp", "/path/to/library"] }
  }
}
```

A single document is converted when it is first searched. In a folder the server
searches the Markdown files, also in the folders inside it. This writes them:

```bash
oximd library/ --batch --export-images --mark-pages
```

The search matches words, whatever their case, accents or plural. The first one in a folder reads all
of its texts and keeps an index of their words, so that the next ones answer at once and read only
what changed. A book that is there in several files is shown once.

## Search, read and quote from the terminal

The same search works without a server, for you or for an AI that runs commands:

```bash
oximd library/ --search "write skew"              # the best places, with their lines and pages
oximd library/db/ddia.md --read "line 8412"       # that section; also "page 213" or "Figure 5-2"
oximd library/ --quote "Data outlives code."      # word for word, or the nearest passage
```

`--quote` compares letters, numbers and signs such as `<` and `%`, whatever the emphasis, line ends
and quotation marks, and `...` stands for words left out. It exits with 1 when a quote is not there
word for word.

## A skill for your library

```bash
oximd library/ --skill ~/.claude/skills/library
```

This writes a skill, a folder of instructions that Claude Code, Codex and other AI programs open when a
question touches its subjects. `SKILL.md` tells the AI how to search, read and quote with the commands
above. The folders of the library are its subjects, and each has a file that lists its books with their
sizes and chapters. The books stay where they are, and nothing of them is copied but those titles.

Write the skill again after you add books. It replaces the one before, with what you changed in it, and
never a skill that oximd did not write.

## Cache

The Markdown of a conversion and the index of a folder are kept in `~/.oximd/cache`
(`%USERPROFILE%` on Windows), up to 500 MB. Set `OXIMD_CACHE_DIR` to keep them in another folder.
A conversion is used again for the same file, options and build of oximd. `--no-cache` converts
again and `--clear-cache` empties the cache. Conversions with a password or with other files besides the
Markdown are not kept.
