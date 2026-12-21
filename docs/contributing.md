# Contributing

Run these three commands before every commit. CI runs the same ones.

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

The Rust version is pinned in `rust-toolchain.toml`. `rustup` installs it on the first `cargo` command in the repo.

Changing a type the engine sends to the apps (anything in `crates/slsk-model`) also changes the web UI's TypeScript types. Give a new type the same `#[cfg_attr(feature = "ts", ...)]` line as its neighbours, then write the types and the reducer fixture again, and run the web UI's checks:

```sh
cargo test -p slsk-model --features ts --lib export_bindings
UPDATE_WEB_FIXTURE=1 cargo test -p slsk-model --test web_fixture
cd web && npm ci && npm run typecheck && npm run lint && npm test
```

The tests of `seekd`'s Postgres store (`crates/slsk-daemon/tests/store.rs`) return early unless `SEEK_TEST_DATABASE_URL` names a server they may create databases on. The `postgres` service in `compose.yaml` works:

```sh
docker compose --profile postgres up -d postgres
SEEK_TEST_DATABASE_URL=postgres://seek:seek@127.0.0.1:5432/seek cargo test -p slsk-daemon --test store
```

## Commits

- Commit to `main`. Keep each commit to one change that builds and passes the checks on its own.
- Sign your commits.
- Write the subject line in the imperative: "Add peer message codec", not "Added" or "Adds".

## Releases

CI builds both apps for macOS, Windows and Linux on every push to `main`, and replaces the [Latest build](https://github.com/xvilo/soulseek-rs/releases/tag/latest) release with them. The workflow is `.github/workflows/release.yml`.

To publish a version, tag a commit on `main` with `v` and the version, and push the tag:

```sh
git tag v0.1.0-rc.1
git push origin v0.1.0-rc.1
```

The same workflow builds the tag and creates a GitHub release for it with every build and a `SHA256SUMS` file. A version with a hyphen, like `0.1.0-rc.1`, becomes a prerelease.

## Code comments

Write a comment only when it explains *why* the code does something that the code itself can't say: a protocol quirk, a workaround, a limit chosen on purpose. Don't describe what the code does. If the code needs that, rename things or split the function until it doesn't.

## Tests

Write the test before the code it covers, and watch it fail first. Protocol messages get a golden-bytes test for at least one example plus a round-trip test.

## Docs

Pages in `docs/` follow [STYLE.md](STYLE.md).
