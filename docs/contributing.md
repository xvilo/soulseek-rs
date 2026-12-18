# Contributing

Run these three commands before every commit. CI runs the same ones.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The Rust version is pinned in `rust-toolchain.toml`. `rustup` installs it on the first `cargo` command in the repo.

## Commits

- Commit to `main`. Keep each commit to one change that builds and passes the checks on its own.
- Sign your commits.
- Write the subject line in the imperative: "Add peer message codec", not "Added" or "Adds".

## Code comments

Write a comment only when it explains *why* the code does something that the code itself can't say: a protocol quirk, a workaround, a limit chosen on purpose. Don't describe what the code does. If the code needs that, rename things or split the function until it doesn't.

## Tests

Write the test before the code it covers, and watch it fail first. Protocol messages get a golden-bytes test for at least one example plus a round-trip test.

## Docs

Pages in `docs/` follow [STYLE.md](STYLE.md).
