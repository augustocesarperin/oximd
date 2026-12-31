# oximd-bench

Two programs that check what OxiMD writes. They are not published.

`oximd-bench` converts the files that `corpus.toml` lists and looks for what each must hold:

```bash
cargo run -p oximd-bench -- --output-dir target/bench
```

`docbook` compares Markdown with the DocBook files that a manual was printed from, as in
[BENCHMARKS.md](../../BENCHMARKS.md):

```bash
cargo run --release -p oximd-bench --bin docbook -- <folder of the DocBook files> manual.md
```
