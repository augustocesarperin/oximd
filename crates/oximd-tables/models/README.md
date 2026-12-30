# Model

`tables.onnx` and `letters.i8` tell which texts of a page stand in one table, row, column and cell.
They see where each text and each drawn line stands and how the text is written, not a picture of
the page.

They were made for OxiMD, trained from nothing, and come under its license. The training pages
come from

- [PubTables-v2](https://huggingface.co/datasets/kensho/pubtables-v2) and
  [FinTabNet.c](https://huggingface.co/datasets/bsmock/FinTabNet.c), both under the
  [CDLA Permissive 2.0](https://cdla.dev/permissive-2-0/);
- pages set by a program the way books and manuals are, with words and tables of PubTables-v2 and
  lines of code from the standard library of Python;
- pages without a table from papers of arXiv under CC BY 4.0 or CC0.

What the model is told about a text (`src/features.rs`) follows the layout code of
[Pleias-OCR](https://huggingface.co/PleIAs/Pleias-OCR) by PleIAs, under the MIT License in
`LICENSE-PLEIAS`.

The weights are kept in 8 bits, and the vectors of groups of letters stand in a file of
their own so that the program looks up only those it needs.
