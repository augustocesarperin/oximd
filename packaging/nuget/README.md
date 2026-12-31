# OxiMD

Turns PDF, Word, Excel, PowerPoint, EPUB, HTML and photos into Markdown, with their headings, tables,
formulas and code listings. It works offline.

```bash
dotnet tool install --global oximd
oximd book.pdf
```

The second line writes `book.md`. An AI program can search a folder of books through `oximd --mcp`.

![Page 2882 of the PostgreSQL manual, and the Markdown OxiMD writes for it](https://raw.githubusercontent.com/augustocesarperin/oximd/main/docs/images/page.png)

[Options, benchmarks and source](https://github.com/augustocesarperin/oximd)
