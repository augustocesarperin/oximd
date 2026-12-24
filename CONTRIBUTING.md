# Contributing

## Build and test

OxiMD needs Rust 1.94 or later.

```bash
cargo build --release -p oximd
cargo test --workspace
cargo run -p oximd-bench -- --output-dir target/bench    # converts crates/oximd-bench/corpus.toml
```

Before you push, run what the lint job runs:

```bash
cargo fmt --all --check
CARGO_BUILD_WARNINGS=deny cargo clippy --workspace --all-targets --locked
git diff --check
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

- **Test first.** Write the test that shows the defect, watch it fail for the right reason, then
  fix it. Tests build their PDF in code or use the files in `fixtures/`; never put text from a real
  book in a test.
- **Fix the class, not the document.** A defect is fixed where it starts (fonts, spacing,
  geometry, typography), not with word lists or patches for one file.
- **Show the effect.** A change that alters output is checked on a set of real documents: what
  changed, and that nothing got worse. A refactor leaves every output byte for byte the same.
  The `characterization` test holds what the PDFs in `fixtures/` convert to today, in
  `fixtures/expected/`; when a change to that output is intended, run it with `OXIMD_BLESS=1`
  and commit the diff of `fixtures/expected/` with the change.
- **Inputs come from strangers.** No panics on malformed files, no slicing a `str` at a byte
  offset that may not be a character boundary, and an optional step such as table detection never
  costs a page its text.
- **One change per commit**, with a subject line that says what the program now does, in the
  imperative: `Keep titles numbered one after another instead of taking them for running heads`.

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
   programs to pip and npm, and the crates to crates.io. A version sent there cannot be replaced.

## License

OxiMD is released under the GNU Affero General Public License, version 3 or later. By
contributing you agree that your contribution is released under the same license.
