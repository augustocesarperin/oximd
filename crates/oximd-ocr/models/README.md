# Models

| File | What it does |
|---|---|
| `line-finder.onnx` | finds the lines of a page, tells running titles and page numbers, and marks where formulas stand |
| `line-reader.onnx` | reads the letters of a printed line |
| `hand-reader.onnx` | reads a line written by hand; it is asked where the other reader is not sure |
| `sign-finder.onnx` | tells which signs stand in a formula, where, how large, and whether they are slanted or bold |

`line-reader.txt` holds the signs that both readers know, the last of them for a word in letters they
cannot read, and `sign-finder.txt` the signs of formulas. OxiMD writes the LaTeX from the places of
the signs, as it does for the formulas of a PDF that holds its text.

The models were made for OxiMD, trained from nothing, and come under its license. Their weights are
kept in 8 bits.

## What they learned from

Printed lines and pages:

- lines and pages set by a program, with sentences of [Tatoeba](https://tatoeba.org) (CC BY 2.0) in
  fonts of [Google Fonts](https://github.com/google/fonts), TeX Gyre, Latin Modern, Liberation and
  DejaVu;
- papers of arXiv under CC BY 4.0 or CC0, also for the formulas;
- pages of [DocLayNet](https://huggingface.co/datasets/docling-project/DocLayNet-v1.2), under the
  [CDLA Permissive 1.0](https://cdla.dev/permissive-1-0/);
- old books of [Wikisource](https://wikisource.org);
- lines of old print from [CATMuS Modern](https://huggingface.co/datasets/CATMuS/modern)
  (CC BY 4.0), [NewsEye](https://huggingface.co/datasets/Teklia/NewsEye-Austrian-line) (MIT) and
  [Swedish Fraktur](https://huggingface.co/datasets/Riksarkivet/swedish_fraktur) (Apache 2.0).

Handwriting:

- letters, diaries and notes of the Library of Congress with the text that volunteers of
  [By the People](https://crowd.loc.gov) typed, which is in the public domain;
- [Bentham](https://huggingface.co/datasets/dronefreak/Bentham-HTR),
  [READ](https://huggingface.co/datasets/dronefreak/ICDAR2017-HTR-READ),
  [CATMuS Modern](https://huggingface.co/datasets/CATMuS/modern) and the
  [Dutch East India Company and notarial deeds](https://huggingface.co/datasets/dronefreak/VOC-and-Notarial-Deeds-HTR),
  under CC BY 4.0;
- [NorHand](https://huggingface.co/datasets/Teklia/NorHand-v3-line) and
  [Belfort](https://huggingface.co/datasets/Teklia/Belfort-line), under the MIT License;
- lines set by a program in handwriting fonts of Google Fonts, with sentences of Tatoeba.
