# Contributing

## Build and test

OxiMD needs Rust 1.94 or later.

```bash
cargo build --release -p oximd
cargo test --workspace
cargo run -p oximd-bench -- --output-dir target/bench    # converts what corpus.toml lists
```

Before you push, run what the lint job runs:

```bash
cargo fmt --all --check
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked
```

After a change to what reads a file, or to the library that does it, feed it broken files for a while:

```bash
cargo +nightly fuzz run markup -- -max_total_time=300   # HTML; `convert` and `extract` do PDF
```

Libraries are taken in a week after their release (`.cargo/config.toml`, read by Cargo 1.100 or
later). `deny.toml` holds the licences that are accepted; `cargo deny check` tests them and looks
for known flaws.

`docs/ARCHITECTURE.md` explains the stages and where each kind of defect is fixed.

## How a change is made

- Write the test that shows the defect first, and watch it fail. Tests build their PDF in code or use the
  files in `fixtures/`, never text from a real book.
- Fix a defect where it starts (fonts, spacing, geometry), for every document that has it. No word lists
  and no patches for one file.
- Check a change that alters output on a set of real documents. The `characterization` test compares the
  PDFs in `fixtures/` with `fixtures/expected/`. When the new output is right, run it with
  `OXIMD_BLESS=1` and commit the difference.
- No panics on malformed files, and no slicing a `str` at a byte offset that may not be a character
  boundary. A step that fails, such as table detection, never costs a page its text.
- One change per commit, with a short message: `Fix broken paragraphs`.

## Style

- Idiomatic Rust: names that explain themselves, small functions, no dead code, no `unsafe`.
- A comment gives a reason or a limit that the code cannot show, such as a rule of the PDF
  specification. If code needs a comment to say what it does, rename or split it.
- No Python or other scripting files in the tree, apart from the few lines that pip and npm need to
  start the programs (`packaging/`).

## Release

1. Set the version in `Cargo.toml`, in `[workspace.package]` and in the `=` versions of the crates,
   and the date in `CHANGELOG.md`.
2. Push the tag `v<version>`. The Release workflow tests everything, builds the programs for each
   system and publishes them on GitHub.
3. Try the published programs, then start the Packages workflow with that tag. It sends the same
   programs to pip, npm, NuGet and ghcr.io, and the crates to crates.io. A version sent there cannot
   be replaced. `packaging/README.md` tells how the other package managers get theirs.

## License

OxiMD is released under the GNU Affero General Public License, version 3 or later. By
contributing you agree that your contribution is released under the same license.
