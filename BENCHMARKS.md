# Benchmarks

Measured between 28 and 31 December 2026 with OxiMD 2.0.0, on a server with four AMD EPYC Milan cores
and no GPU. The other tools ran there too, with their default options, unless the text says otherwise.

## The PostgreSQL manual

The [PDF of the PostgreSQL 19 manual](https://www.postgresql.org/files/documentation/pdf/19/postgresql-19-A4.pdf)
has 3,067 pages of prose, SQL, C, shell sessions and tables. It is printed from DocBook files that
come with the source code of PostgreSQL, so a conversion can be checked against what the authors wrote.

| | Listings identical | Paragraphs in one piece | Titles found |
|---|---|---|---|
| **OxiMD 2.0** | **97.4%** | **94.4%** | **99.8%** |
| PyMuPDF4LLM 2.3 | 62.5% | 61.9% | 98.8% |
| PDF Oxide 0.3.82 | 55.6% | 86.5% | 99.5% |
| pdf-inspector 1.27.2 | 45.9% | 76.9% | 81.2% |
| LiteParse 2.26.0, `--no-ocr` | 42.1% | 34.0% | 94.6% |
| anymd 8.5.19 | 0.0% | 91.7% | 98.6% |

A listing counts when all its lines stand together in a code block, with the spaces they have in the
source; there are 3,535, without those the page is too narrow for. A paragraph counts when it comes out
as one paragraph with the same words; there are 11,836 of eight words or more. A title counts when it
comes out as a heading; the chapters and sections have 2,154. anymd writes code as plain text, without
code blocks. anydoc 0.2.5 refuses the file, because it takes 27 of its pages for scans, and MarkItDown
0.1.10 because it is over its limit of characters.

This struct is on page 1464:

```c
typedef struct SPITupleTable
{
    /* Public members */
    TupleDesc   tupdesc;        /* tuple descriptor */
    HeapTuple  *vals;           /* array of tuples */
    uint64      numvals;        /* number of valid tuples */

    /* Private members, not intended for external callers */
    uint64      alloced;        /* allocated length of vals array */
    MemoryContext tuptabcxt;    /* memory context of result table */
    slist_node  next;           /* link for internal bookkeeping */
    SubTransactionId subid;     /* subxact in which tuptable was created */
} SPITupleTable;
```

OxiMD writes it as above. PyMuPDF4LLM loses the empty line. pdf-inspector writes:

```c
typedef struct SPITupleTable
{
/* Public members */
TupleDesc tupdesc; /* tuple descriptor */
HeapTuple *vals; /* array of tuples */
uint64 numvals; /* number of valid tuples */
/* Private members, not intended for external callers */
uint64 alloced; /* allocated length of vals array */
MemoryContext tuptabcxt; /* memory context of result table */
slist_node next; /* link for internal bookkeeping */
SubTransactionId subid; /* subxact in which tuptable was created */
} SPITupleTable;
```

LiteParse takes the members for two tables:

````markdown
```
typedef struct SPITupleTable
{
/* Public members */
```

| TupleDesc | tupdesc; | /* tuple descriptor */ |
|---|---|---|
| HeapTuple | *vals; | /* array of tuples */ |
| uint64 | numvals; | /* number of valid tuples */ |

/\* Private members, not intended for external callers \*/

| uint64 | alloced; MemoryContext tuptabcxt; | /* allocated length of vals array */ /* memory context of result table */ |
|---|---|---|
| slist_node next; | SubTransactionId subid; | /* link for internal bookkeeping */ /* subxact in which tuptable was created */ |

```
} SPITupleTable;
```
````

To repeat it, from a checkout of this repository:

```bash
curl -LO https://www.postgresql.org/files/documentation/pdf/19/postgresql-19-A4.pdf
curl -L https://ftp.postgresql.org/pub/source/v19.0/postgresql-19.0.tar.bz2 | tar xj postgresql-19.0/doc
oximd postgresql-19-A4.pdf --no-cache -o manual.md
cargo run --release -p oximd-bench --bin docbook -- postgresql-19.0/doc/src/sgml manual.md
```

`docbook` takes the Markdown of any converter, and several files at once.

## The Spring Framework manual

The PostgreSQL manual was also used to improve OxiMD. The
[reference of Spring Framework 3.2.18](https://docs.spring.io/spring-framework/docs/3.2.18.RELEASE/spring-framework-reference/pdf/spring-framework-reference.pdf)
was not: it was only converted to be measured. It has 802 pages, with 1,373 listings, most of
them Java and XML, 3,575 paragraphs and 1,227 titles.

| | Listings identical | Paragraphs in one piece | Titles found | Processor time |
|---|---|---|---|---|
| **OxiMD 2.0** | **97.2%** | **97.0%** | **99.8%** | 5 s |
| PyMuPDF4LLM 2.3 | 94.3% | 62.5% | 97.2% | 673 s |
| PDF Oxide 0.3.82 | 45.6% | 93.4% | 98.8% | 6 s |
| pdf-inspector 1.27.2 | 14.4% | 81.5% | 83.6% | 4 s |
| Docling 2.156.0 | 7.6% | 90.6% | 97.4% | 7,889 s |
| LiteParse 2.26.0, `--no-ocr` | 5.8% | 35.2% | 80.5% | 7 s |
| anymd 8.5.19 | 0.0% | 92.1% | 71.5% | 5 s |
| MarkItDown 0.1.10 | 0.0% | 6.9% | 0.0% | 62 s |

MarkItDown writes code as plain text, and puts no empty line between two paragraphs. anydoc 0.2.5
refuses this file too, because of page 200, which it takes for a scan. Docling was run on this manual
only.

```bash
curl -LO https://docs.spring.io/spring-framework/docs/3.2.18.RELEASE/spring-framework-reference/pdf/spring-framework-reference.pdf
curl -L https://github.com/spring-projects/spring-framework/archive/refs/tags/v3.2.18.RELEASE.tar.gz | tar xz
oximd spring-framework-reference.pdf --no-cache -o spring.md
cargo run --release -p oximd-bench --bin docbook -- --width 104 \
    spring-framework-3.2.18.RELEASE/src/reference/docbook spring.md
```

The pages of this manual are wider: `--width 104` leaves out only the listings with a longer line.

## opendataloader-bench

[opendataloader-bench](https://github.com/opendataloader-project/opendataloader-bench) has 200 PDFs of
all kinds, most of one page, with Markdown checked by hand. They were also used to develop OxiMD.
The scores of opendataloader, Nutrient, Docling and Marker are the ones published with the benchmark.

| | Overall | Text and order | Tables | Headings | Needs |
|---|---|---|---|---|---|
| **OxiMD 2.0, `--ocr pictures`** | **0.916** | 0.938 | 0.915 | 0.845 | one program |
| opendataloader 2.2 hybrid | 0.907 | 0.934 | 0.928 | 0.821 | Java, a model server |
| LiteParse 2.26.0, Tesseract | 0.900 | 0.930 | 0.806 | 0.842 | one program |
| **OxiMD 2.0** | **0.893** | 0.916 | 0.874 | 0.829 | one program |
| LiteParse 2.26.0, `--no-ocr` | 0.887 | 0.916 | 0.780 | 0.838 | one program |
| Nutrient | 0.885 | 0.925 | 0.708 | 0.819 | a commercial SDK |
| Docling 2.84 | 0.882 | 0.898 | 0.887 | 0.824 | Python, models |
| pdf-inspector 1.27.2 | 0.870 | 0.911 | 0.800 | 0.778 | one library |
| anydoc 0.2.5 | 0.867 | 0.906 | 0.814 | 0.772 | one library |
| PyMuPDF4LLM 2.3 | 0.864 | 0.905 | 0.773 | 0.777 | Python |
| Marker 1.10 | 0.861 | 0.890 | 0.808 | 0.796 | Python, models |
| PDF Oxide 0.3.82 | 0.773 | 0.917 | 0.534 | 0.461 | one library |
| anymd 8.5.19 | 0.763 | 0.863 | 0.588 | 0.565 | one program |
| ThinkPDF 1.x, the version before | 0.695 | 0.875 | 0.088 | 0.416 | Python |
| MarkItDown 0.1.10 | 0.589 | 0.844 | 0.273 | 0.000 | Python |

The checked Markdown keeps the running titles and page numbers. OxiMD leaves them out, which costs it
points. With `--fast` it looks for fewer of them, scores 0.896, and takes 2 seconds of processor time
for the 200 files instead of 29.

To repeat it, with [Git LFS](https://git-lfs.com) and [uv](https://docs.astral.sh/uv/) installed:

```bash
git clone https://github.com/opendataloader-project/opendataloader-bench
cd opendataloader-bench
git lfs pull && uv sync
oximd pdfs --batch --no-cache -o prediction/oximd/markdown    # add --ocr pictures for the first row
uv run src/evaluator.py --engine oximd    # writes prediction/oximd/evaluation.json
```

## olmOCR-Bench

[olmOCR-Bench](https://github.com/allenai/olmocr/tree/main/olmocr/bench) checks 7,018 facts on 1,403
pages, many of them scans and formulas. The score is the mean of its eight categories.

| | Score | Runs on |
|---|---|---|
| Marker, `vllm` | 83.7 | GPU |
| Marker, `balanced` | 76.0 | GPU |
| Pleias-OCR 2.0 | 74.2 | CPU |
| MinerU, `pipeline` | 72.7 | GPU |
| **OxiMD 2.0, `--ocr pictures`** | **71.7** | CPU |
| BiNN-OCR | 70.4 | CPU |
| Indra 1.2 | 67.1 | CPU |
| Marker, `fast` | 66.6 | CPU |
| LiteParse with the OCRia-nano-1.5 models | 64.0 | CPU |
| Docling | 50.3 | GPU |
| Marker, `no_ocr` | 43.6 | CPU |
| LiteParse 2.14, PaddleOCR | 42.2 | CPU |
| anymd 8.5.19, Tesseract | 39.9 | CPU |
| PyMuPDF4LLM 2.2 | 39.6 | CPU |
| PDF Oxide 0.3.82, without OCR | 36.4 | CPU |
| pdf-inspector 1.19 | 33.7 | CPU |

OxiMD, anymd, PyMuPDF4LLM and PDF Oxide ran on our server. The scores of Marker, MinerU and Docling
are from the [page of Marker](https://github.com/datalab-to/marker), those of LiteParse and
pdf-inspector from the [page of LiteParse](https://github.com/run-llama/liteparse), those of Pleias-OCR
and Indra from the [page of Pleias-OCR](https://huggingface.co/PleIAs/Pleias-OCR), and that of BiNN-OCR
from [its own page](https://github.com/prateekstark/BiNN-OCR).

By category:

| | OxiMD 2.0 | Marker, `fast`, CPU | Marker, `vllm`, GPU |
|---|---|---|---|
| Formulas in papers from arXiv | 89.0 | 23.4 | 87.0 |
| Tables | 72.8 | 69.0 | 90.9 |
| Several columns | 77.4 | 76.0 | 83.3 |
| Running titles left out | 77.3 | 93.2 | 90.9 |
| Long pages in small print | 81.7 | 68.3 | 94.8 |
| Old scans | 25.3 | 43.2 | 44.3 |
| Formulas in old scans | 51.1 | 59.8 | 78.6 |
| Pages with text and no repeats | 99.4 | 99.9 | 99.9 |

Most of the old scans are letters written by hand, and most facts there count only when a whole phrase
is right.

A fixed half of the pages was never opened while OxiMD was developed:

| Facts found | Pages looked at | Pages never opened |
|---|---|---|
| Formulas in papers from arXiv | 91.8% | 86.0% |
| Formulas in old scans | 50.0% | 51.9% |
| Running titles left out | 76.7% | 78.3% |
| Several columns | 78.4% | 76.2% |
| Tables | 71.0% | 75.1% |
| Old scans | 22.9% | 27.3% |

To repeat it, set up the benchmark and its scorer as their page says, and run this in the folder
`bench_data`:

```bash
find pdfs -name "*.pdf" | while read -r pdf; do
    text="oximd/${pdf#pdfs/}"
    mkdir -p "$(dirname "$text")"
    oximd "$pdf" --no-cache --ocr pictures -o "${text%.pdf}_pg1_repeat1.md"
done
python -m olmocr.bench.benchmark --dir . --candidate oximd
```
