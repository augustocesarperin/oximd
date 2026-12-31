# oximd-convert

Turns PDF, Word, Excel, PowerPoint, EPUB and HTML files into Markdown. It is the part of
[OxiMD](https://github.com/augustocesarperin/oximd) that the program calls:

```rust
use oximd_convert::{Error, convert_path};
use oximd_core::{Mode, Options};

fn main() -> Result<(), Error> {
    let options = Options::of(Mode::Clean);
    let markdown = convert_path("book.pdf", "book.md", None, options)?;
    println!("{markdown}");
    Ok(())
}
```

The text goes to `book.md` and comes back as well. `None` stands for the password of the file. The
functions may change with every version, so name the exact one in `Cargo.toml`.
