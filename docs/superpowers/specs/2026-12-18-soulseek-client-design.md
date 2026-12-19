# Soulseek client in Rust: design

## Context

The repo (`~/projects/soulseek-rs`) holds one commit with an empty `README.md`. The goal is a Soulseek client written in Rust that the user can switch to from their current client for daily use. It has two front-ends, a terminal UI (TUI) and a desktop GUI, on one shared core. The GUI uses GPUI, the Zed framework that Discord's "Phoenix" client is built on. The look should be sleek, with Discord-style theme settings. The code must be easy for a person to read and maintain, and it must have tests. The docs live in `docs/` and must not read as AI-written. The first target is macOS. Windows and Linux come later, so the code is written to make those ports easy.

## Decisions so far

- **Purpose:** the user's daily driver. It must reliably log in, search, download, share and chat.
- **Approach (chosen):** our own protocol crate plus a shared async core, with ratatui (TUI) and GPUI (GUI) as thin front-ends. We write the codec from the Nicotine+ spec rather than depend on `soulseek-proto` or `soulseek-rs-lib`.
  - Rejected: building on an existing crate. Those crates are young, and the core of a daily client would rest on someone else's API.
  - Rejected: GUI first, TUI later. That usually leaves the TUI tangled with GUI code.
- **Docs:** a `docs/` folder in this repo, not a separate repo.
- **Process model:** the core runs inside each app. Only one front-end runs at a time, enforced by a lock file in the app data folder, and the second one shows "already running". `Client` stays message-based (`Command`/`Event`), so a background service can be added later without changing the UIs.
- **Switching from SoulseekQt, with no import:** v1 starts fresh. The feature set should feel familiar to SoulseekQt users: a tabbed search, a transfers list grouped by user, and a rooms + private chat layout.

## Goals

**Basics in v1:**
1. Login. The password is kept in the OS keychain.
2. Server status and reconnect.
3. Search with filters (bitrate, size, file type, free slot).
4. Browse a user's shared files.
5. Download queue: pause, resume after a restart, retry, and a per-user folder layout.
6. Upload/share: pick shared folders, index them, answer searches, upload slots and queue.
7. Private chat, chat rooms and user info.
8. Buddy list and ban/ignore list.
9. Settings: account, ports, folders, limits, themes.
10. Distributed network participation, so other users' searches reach your shares.

**Theming like Discord:**
- Built-in Dark, Light, Midnight (true black) and Ocean themes.
- Accent colour.
- UI density (compact, cozy, roomy).
- Font scale.
- Reduce motion.
- User themes in TOML files in the config folder, reloaded live.

One set of theme tokens drives both the GUI and the TUI. The TUI maps the tokens to the closest terminal colours.

## Non-goals (v1)

- Windows and Linux builds. The code is kept portable, but only macOS is built and tested.
- Plugins and scripting.
- Wishlist/auto-search, transfer statistics graphs.
- Signing and notarising the macOS app.

## Anti-goals

- A codebase that only its author understands: clever macros, deep generic stacks.
- Comments that restate the code.
- Docs padded with filler.
- A GUI-only state that the TUI can't reach.

## Constraints

- **Rust toolchain:** the local `rustc` is 1.82 (Oct 2024). GPUI needs current stable, so run `rustup update` first and pin the version in `rust-toolchain.toml`.
- **Protocol:** there's no official spec. The references are the Nicotine+ [SLSKPROTOCOL](https://nicotine-plus.org/doc/SLSKPROTOCOL.html) and the [aioslsk flow docs](https://aioslsk.readthedocs.io/en/stable/SOULSEEK.html). The server is `server.slsknet.org:2242`.
- **GPUI:** young, with an API that still changes and few built-in widgets. We pin an exact version and use `gpui-component` for widgets (inputs, tables, scroll lists). Those widgets are all GPUI-specific code, so it lives in one crate.

## Architecture

A Cargo workspace with six crates. Dependencies only point down the list.

```
crates/
  slsk-proto/   Wire format only: message types, encode/decode, zlib payloads. No I/O, no async.
  slsk-config/  Settings + theme model (serde/TOML), paths (directories crate), keychain (keyring crate).
  slsk-shares/  Shared folders: scanning, the word index, answering searches and browse
                requests, resolving requested paths. Synchronous, no networking.
  slsk-core/    Async engine (tokio): server conn, peer conns (P/F/D), listener, NAT pierce,
                distributed network, search, transfers, shares index, persistence.
                Public API: `Client` handle → send `Command`s, subscribe to `Event`s,
                read `AppState` (a reducer over events, shared by both UIs).
  slsk-tui/     ratatui + crossterm binary. Renders AppState, sends Commands.
  slsk-gui/     GPUI binary. Renders AppState, sends Commands.
docs/           getting-started.md, architecture.md, protocol.md, theming.md,
                contributing.md, STYLE.md (writing rules), superpowers/specs/ (this design)
```

### How the core works

`slsk-core` runs one tokio runtime. It owns all connections and sends typed `Event`s on a broadcast channel. The `AppState` reducer lives in core, so both UIs have identical behaviour and only render.

- **Platform code:** anything OS-specific (paths, keychain, opening files, notifications) sits behind a small `platform` module or a cross-platform crate. That keeps the Windows and Linux ports a matter of adding CI targets.
- **Persistence:** plain JSON/TOML files in the app data folder. Downloads are saved with their resume offsets, and the share index is cached with folder mtimes.

### Names (my call)

- **Workspace:** `soulseek-rs`.
- **Binaries:** `slsk-tui` and `slsk-gui`.
- **macOS app:** "Seek" (a working name), bundled with `cargo-bundle`.

## Testing

| Crate | Tests |
|---|---|
| `slsk-proto` | Round-trip property tests (`proptest`) for every message, plus golden-byte fixtures taken from the spec. |
| `slsk-core` | Integration tests against an in-process fake server (`crates/slsk-core/tests/support/fake_server.rs`), plus two in-process clients doing search → download → resume over loopback. Reducer unit tests. |
| `slsk-config` | Parse/validate settings and every built-in theme, and fall back on bad input. |
| `slsk-tui` | Screen snapshots with ratatui `TestBackend` + `insta`. |
| `slsk-gui` | View-model/theme-application tests through GPUI's test context. Rendering is checked by hand. |

Every commit runs `cargo fmt --check`, `cargo clippy -D warnings` and `cargo test --workspace`. CI is GitHub Actions on `macos-latest` only, with a matrix ready to add Windows and Linux later.

## Docs

The docs are written by hand and follow `docs/STYLE.md`, which is based on the [Dynatrace AI-pattern guide](https://styleguide.dynatrace.com/docs/best-practices/remove-ai-writing-patterns-from-content) and [GitBook's guide](https://www.gitbook.com/blog/fix-ai-generated-documentation).

**Rules:**
- No filler transitions ("Now that we've covered…").
- No "it's not X, it's Y" contrasts.
- No vague summary openers. The first sentence states the fact.
- No unsupported claims, emoji headings or marketing adjectives.
- The same term is used for the same thing throughout.
- Every command shown has been run.

**Content:**
- `getting-started.md`: install Rust, build, first login, share a folder.
- `architecture.md`: the crate diagram, and the path a message takes from bytes to the UI.
- `protocol.md`: our notes and how they differ from the Nicotine+ spec.
- `theming.md`: the token list and an example theme file.

The README is a short what/why/how with links into `docs/`.

## Git workflow

- Commit straight to `main` with no branches, as the user asked.
- Make small commits along the way: at least one per build step, and one per working feature inside a step.
- Signed commits, as usual. Each commit passes fmt, clippy and tests.

## Build order

0. Save this design as `docs/superpowers/specs/2026-12-18-soulseek-client-design.md` and commit it. Write the step-by-step implementation plan (superpowers:writing-plans). Then `rustup update`, workspace skeleton, `rust-toolchain.toml`, CI, empty docs.
1. `slsk-proto`: codec + tests.
2. `slsk-core`: login, server messages, rooms and private chat, user status, reconnect.
3. Peer connections + pierce, search, browse.
4. Shares index, transfers (download/upload, queue, resume), distributed network.
5. `slsk-config`: settings, themes, keychain.
6. `slsk-tui`: every screen.
7. `slsk-gui`: every screen and theme settings, `.app` bundle.
8. Docs pass against `STYLE.md`, README.

## Calls made after review (Claude's, correctable)

- **Distributed network:** v1 joins a parent and receives searches as a leaf. It doesn't accept child connections or act as a branch root. That's enough for others' searches to reach our shares.
- **Large shares:** the shares index is an in-memory word → file index, so incoming searches are answered quickly. It is cached on disk in a compact binary format (`postcard`; the current `bincode` release is a placeholder that does not compile), keyed by folder mtimes. Settings, themes and the download queue stay in readable TOML/JSON. An unplugged volume marks its share offline and doesn't delete it from the index.
- **Port reachability:** automatic UPnP/NAT-PMP port mapping (`igd-next`), on by default and switchable in Settings. The status bar shows whether the port is reachable.
- **Git remote:** none for now; work stays local on `main`. The CI workflow is written, but its checks are run locally until a remote exists.
- **Real-server testing:** the user provides login details when the time comes. Nicotine+ on a second account acts as the remote peer for share tests.

## Changes during the build

- **Share indexing moved into its own crate, `slsk-shares`.** It has no networking, so it's easier to test on its own, and it could be built in parallel with the engine. The engine calls it from a blocking task.
- **Settings and themes (`slsk-config`) were built before the engine,** because the engine reads ports, folders and limits from it.
- **Events go to one front-end over an unbounded `mpsc` channel, not a broadcast channel.** Only one front-end runs at a time, so a broadcast channel would add lag handling for no reader.
- **Transfer tests use a fake server and scripted fake peers** (`crates/slsk-core/tests/support/fake_peer.rs`) instead of two full in-process clients. A fake peer can send exactly the bytes a test needs, including broken ones. The real-network check under Verification covers two real clients.
- **The repo has a GitHub remote** (`github.com/xvilo/soulseek-rs`), and `main` is pushed to it.
- **Real-server testing has started.** Seek logs in to the real server. Transfers with resume, folder downloads, upload slots and queue caps, speed limits, rejoining rooms after a login, and the limits that guard against hostile peers pass tests against the fakes, and are still being tried against real peers.
- **The look moved away from Discord.** Both apps now have a top bar with the section tabs and a search field, full-width content, and a deck along the bottom with live speed traces in place of the status bar. The rail, avatars and `#` room names are gone. The themes were retuned (Deck and Sleeve), the old colours stay as the Classic theme, and appearance gained contrast, corner and font settings, plus colour, border and character settings for the terminal. See [Theming](../../theming.md).
- **Windows and Linux are now built in CI** (x86_64 and arm64 each, next to a universal macOS build), and every push to `main` publishes them as the Latest build release. They were non-goals for v1; testing on them is still manual and hasn't been done yet.
- **Release builds update themselves** (`slsk-update`). At start they ask GitHub for a newer release on their channel (tagged or Latest), verify the download against `SHA256SUMS` and install it for the next start. The release workflow bakes in the channel, version, commit and repository; local builds never check. A `.tar.gz` of `Seek.app` was added next to the disk image for this.

## Left to the builder

- Exact GPUI and `gpui-component` versions.
- Screen layouts within the Discord-like frame: a sidebar of sections (Search, Transfers, Browse, Chat, Rooms, Users, Settings), a main pane and a status bar.
- Which spec fixtures to use as golden tests.

## Verification

- `cargo test --workspace` passes.
- `cargo clippy --workspace -- -D warnings` is clean.
- Run `cargo run -p slsk-tui`, log in to the real server, search for a common term, download a file, stop the app mid-download, restart it, and check that the download resumes.
- From a second account (or Nicotine+), browse and download from our share.
- Run `cargo run -p slsk-gui` and repeat. Switch the theme, accent, density and font scale and check that they apply live and persist after a restart.
- `cargo bundle -p slsk-gui --release` produces a `.app` that launches.
- Follow `docs/getting-started.md` word for word on a clean checkout.
