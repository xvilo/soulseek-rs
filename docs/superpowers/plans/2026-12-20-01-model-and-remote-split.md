# Model and remote split Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Move the front-end model (data types, `Settings`, `Command`/`Event`, `AppState`, the seekd protocol messages and the `Client` handle) into a new `slsk-model` crate, and the WebSocket client into a new `slsk-remote` crate. Neither crate may link Soulseek protocol or engine code. No behaviour changes.

**Architecture:** Leaf-first moves. Each moved item is re-exported from its old path (`slsk_proto::types`, `slsk_config::settings`, `slsk_config::theme`, `slsk_core::{api, state, throughput, remote, Client, …}`), so most front-end code compiles unchanged. Code that can't stay inherent on a foreign type becomes:
- a trait in its old crate: `slsk_proto::Wire` and `slsk_config::settings::SettingsFiles`, or
- a free function: `slsk_core::start_engine` and `slsk_remote::connect`.

**Tech Stack:** Rust 2024 workspace, serde, tokio (`sync` only in `slsk-model`), tokio-tungstenite and rustls (in `slsk-remote`), ts-rs.

**Spec:** `docs/superpowers/specs/2026-12-20-native-remotes-design.md` (Phase 1)

## Global Constraints

- **`slsk-model` normal dependencies:** `serde`, `tokio` (features `["sync"]`), and optional `ts-rs`. Nothing else from the workspace.
- **`slsk-remote` normal dependencies:** `slsk-model`, `tokio`, `tokio-tungstenite`, `rustls`, `futures-util`, `serde_json`, `thiserror`. It must not depend on `slsk-proto`, `slsk-config`, `slsk-shares` or `slsk-core`.
- **`slsk-daemon`'s dependency tree must not gain `tokio-tungstenite` or its rustls client.** Run `cargo tree -p slsk-daemon -e normal` before and after, and diff the output.
- **Wire formats stay unchanged.** That covers the JSON on `/api/ws`, `settings.toml`, `transfers.json` and the Soulseek wire format.
- **Generated web types stay identical.** `git diff --exit-code web/src/api/generated web/src/api/fixtures/golden.json` must pass after regenerating them.
- **Comments:** keep existing doc comments when moving code. Don't add new comments unless they explain a why.
- **Workspace lints apply to the new crates.** Add `[lints] workspace = true`, plus `edition.workspace`, `license.workspace` and `rust-version.workspace`.
- **Before every commit:** `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`.

## Review Focus

1. **Old `settings.toml` files must still load.** `#[serde(default)]` and the defaults must come over intact. The existing `slsk-config` settings tests stay in `slsk-config` and keep passing (they exercise `SettingsFiles::load`).
2. **Shutdown must still wait for the engine.** An app quitting still waits for the engine to save `transfers.json` (`Client::shutdown` with `set_stopped`). This is covered by `crates/slsk-core/tests/shutdown.rs`, which must pass unchanged apart from the `start_engine` rename.
3. **Attached apps must not reuse search ids.** Each attached app still gets ids from its own range after the `Client` moves. This is covered by `crates/slsk-daemon/tests/attach.rs`.
4. **`Color` must still serialize as `"#rrggbb"`.** Add a JSON round-trip test in Task 2.
5. **A future edit must not pull `slsk-proto` or `slsk-config` into the mobile-bound crates.** Task 5's guard script catches this in CI.

---

### Task 0: Baseline

- [ ] Run `cargo test --workspace` and `cd web && npm test`. Record any test that already fails, so failures can't be blamed on the move.
- [ ] Save `cargo tree -p slsk-daemon -e normal --prefix none | sort -u > /tmp/daemon-tree-before.txt` (any scratch location).

### Task 1: `slsk-model` crate with the shared data types, and `slsk_proto::Wire`

**Files:**
- Create: `crates/slsk-model/Cargo.toml` and `crates/slsk-model/src/lib.rs`.
- Create: `crates/slsk-model/src/types.rs`, which receives `UserStatus`, `FileAttributes`, `FileEntry`, `SharedFolder` and `UserStats` (data and derives only) from `crates/slsk-proto/src/types.rs`.
- Modify `crates/slsk-proto/src/types.rs`:
  - Keep the `ATTR_*` constants, `TransferDirection` and every encode/decode body.
  - Implement them as `impl Wire for X`.
  - Re-export the moved types with `pub use slsk_model::types::{…}`.
- Modify: `crates/slsk-proto/src/wire.rs` or `lib.rs`, which gets the `Wire` trait, re-exported as `slsk_proto::Wire`.
- Modify: the proto modules and `crates/slsk-proto/tests/peer_roundtrip.rs` that call `.encode`/`::decode` on these types. Each adds `use crate::Wire;` (or `slsk_proto::Wire`).
- Modify: `crates/slsk-proto/Cargo.toml`. Add the `slsk-model` dependency, and change the `ts` feature to `["slsk-model/ts"]`.

**Interfaces:**
- Produces: `slsk_model::types::{UserStatus, FileAttributes, FileEntry, SharedFolder, UserStats}`.
- Produces:
  ```rust
  pub trait Wire: Sized {
      fn encode(&self, w: &mut Writer);
      fn decode(r: &mut Reader) -> Result<Self, DecodeError>;
  }
  ```
- Produces: `slsk_proto::types::user_status_from_u32(u32) -> Result<UserStatus, DecodeError>`, which replaces `UserStatus::from_u32`. Update its callers.

**Steps:**
- [ ] Create the crate. Its `ts` feature is `["dep:ts-rs"]`. The workspace already picks it up through `crates/*`.
- [ ] Move the types.
  - `FileAttributes::pairs` uses the `ATTR_*` codes, so it moves into the proto `Wire` impl as a private function.
  - Add the `Wire` impls and fix the imports.
- [ ] Check: `cargo check --workspace --all-targets` passes.
- [ ] Test: `cargo test -p slsk-proto -p slsk-shares` passes, including the golden-byte and proptest round-trips.
- [ ] Commit: `Move the shared data types into slsk-model`.

### Task 2: `Settings` and `Color` move into `slsk-model`

**Files:**
- Create: `crates/slsk-model/src/settings.rs`.
  - It receives every struct and enum from `crates/slsk-config/src/settings.rs`, with their `Default` impls, `DEFAULT_LISTEN_PORT` and `Settings::validate`.
  - `Network::default()` keeps `server.slsknet.org:2242` for now. The spec lists this as an open question.
- Create: `crates/slsk-model/src/color.rs`.
  - It receives `Color` (`theme.rs:22-183`): `parse`, `to_hex`, the ANSI helpers `nearest_cube_color`, `nearest_grey` and `distance_squared`, and the `Display` and serde impls.
  - `parse` returns `Result<Color, ColorError>`, where `#[derive(Debug, Error-like Display)] pub struct ColorError(pub String)` implements `std::error::Error` by hand. That avoids pulling `thiserror` into the model.
- Modify: `crates/slsk-config/src/theme.rs`.
  - Add `pub use slsk_model::color::Color;`.
  - `ThemeError::BadColor` stays and gets `impl From<ColorError> for ThemeError`. Theme-loading code maps with `?`.
- Modify: `crates/slsk-config/src/settings.rs`.
  - Add `pub use slsk_model::settings::*;`.
  - Add the trait and `LoadOutcome`, `write_synced`, `sync_folder_of` and the existing tests:
    ```rust
    pub trait SettingsFiles: Sized {
        fn default_for(paths: &Paths) -> Self;
        fn load(paths: &Paths) -> LoadOutcome;
        fn save(&self, paths: &Paths) -> io::Result<()>;
        fn fill_path_defaults(&mut self, paths: &Paths);
    }
    impl SettingsFiles for Settings { … }
    ```
- Modify: the 12 files that call `Settings::default_for`, `::load`, `.save(&paths)` or `fill_path_defaults`. Each adds `use slsk_config::settings::SettingsFiles;`. Find them with `grep -rln 'Settings::\(default_for\|load\)\|fill_path_defaults' crates`.
- Modify: `crates/slsk-config/Cargo.toml`. Add `slsk-model`, and change `ts` to `["slsk-model/ts"]`.
- Test: `crates/slsk-model/src/color.rs`, in its `#[cfg(test)]` module.

**Interfaces:**
- Produces: `slsk_model::settings::Settings` (and its sub-structs), `slsk_model::color::{Color, ColorError}`, and `slsk_config::settings::SettingsFiles`.

**Steps:**
- [ ] Write the failing test `color_serializes_as_hex`:
  ```rust
  let c = Color { r: 0xe8, g: 0x59, b: 0x0c };
  assert_eq!(serde_json::to_string(&c).unwrap(), "\"#e8590c\"");
  assert_eq!(serde_json::from_str::<Color>("\"#e8590c\"").unwrap(), c);
  assert!(Color::parse("e8590c").is_err());
  ```
  `serde_json` is a dev-dependency only.
- [ ] Run `cargo test -p slsk-model color`. Expected: it fails to compile, because there's no `color` module yet.
- [ ] Do the move described under Files.
- [ ] Run `cargo test -p slsk-model -p slsk-config`. Expected: pass, including every old settings test (TOML round-trip, missing fields, the `.bad` backup, the atomic save).
- [ ] Run `cargo check --workspace --all-targets`. Expected: pass.
- [ ] Commit: `Move Settings and Color into slsk-model`.

### Task 3: `api`, `state`, `throughput`, the protocol messages and `Client` move into `slsk-model`

**Files:**
- Move `crates/slsk-core/src/{api,state,throughput,serde_time}.rs` to `crates/slsk-model/src/`. The `slsk_proto::types` and `slsk_config::settings` imports become `crate::types` and `crate::settings`.
- Create: `crates/slsk-model/src/remote.rs`.
  - It receives these from `crates/slsk-core/src/remote/mod.rs`: `PROTOCOL_VERSION`, `WEBSOCKET_PATH`, `SEARCH_IDS_PER_RANGE`, `MAX_RANGES`, `search_range`, `ClientMessage` and `ServerMessage`, plus the `messages_survive_json` and `search_ranges_split_ids` tests.
  - `LocalDaemon` and `write_private` stay in `slsk-core`, since they need `Paths` and file I/O.
- Create: `crates/slsk-model/src/client.rs`.
  - It receives `Client`, `DetachedClient` and `EventReceiver` from `crates/slsk-core/src/client.rs`, without `start` and `start_with`.
  - `with_search_ids` and `set_stopped` become `#[doc(hidden)] pub`. Add `#[doc(hidden)] pub fn from_sender(commands: UnboundedSender<Command>) -> Client`, which replaces the private `new`.
  - The `search_ids_are_unique_and_commands_arrive` test moves along.
- Modify `crates/slsk-core/src/client.rs`, which keeps only:
  ```rust
  pub fn start_engine(paths: Paths) -> (Client, EventReceiver)
  #[doc(hidden)] pub fn start_engine_with(paths: Paths, config: EngineConfig) -> (Client, EventReceiver)
  ```
  The `started_engine_reports_settings_first` test stays with it.
- Modify `crates/slsk-core/src/lib.rs`:
  - `pub use slsk_model::{api, state, throughput};`
  - `pub use slsk_model::client::{Client, DetachedClient, EventReceiver};`
  - `pub use client::{start_engine, start_engine_with};`
  - `remote/mod.rs` re-exports the moved protocol items: `pub use slsk_model::remote::*;`.
- Rename the call sites mechanically: `Client::start_with(` becomes `slsk_core::start_engine_with(` and `Client::start(` becomes `slsk_core::start_engine(`. Inside `slsk-core/src` they become `crate::start_engine…`. Covers about 25 files across `slsk-core/tests`, `slsk-daemon`, `slsk-gui`, `slsk-tui` and `slsk-core/src/remote/attach.rs`.
- Move `crates/slsk-core/tests/web_fixture.rs` to `crates/slsk-model/tests/web_fixture.rs`. It only needs `AppState` and `Event`. Keep its output path pointing at `web/src/api/fixtures/golden.json`.
- Modify: `crates/slsk-core/Cargo.toml`. `ts` becomes `["slsk-model/ts"]`, and it gains the `slsk-model` dependency.

**Interfaces:**
- Consumes: Task 1 types and Task 2 `Settings`.
- Produces:
  - `slsk_model::{api, state, throughput, remote, client}`.
  - `slsk_core::start_engine(Paths) -> (Client, EventReceiver)`.
  - `slsk_core::start_engine_with(Paths, EngineConfig) -> (Client, EventReceiver)`.
  - `Client::with_search_ids(UnboundedSender<Command>, Arc<AtomicU32>) -> Client`.
  - `Client::set_stopped(&self, std::sync::mpsc::Receiver<()>)`.

**Steps:**
- [ ] Do the move and the renames.
- [ ] Run `cargo check --workspace --all-targets`. Expected: pass.
- [ ] Regenerate the web types: `cargo test -p slsk-model --features ts --lib export_bindings`, then `cargo test -p slsk-model --test web_fixture`.
- [ ] Run `git diff --exit-code web/src/api/generated web/src/api/fixtures/golden.json`. Expected: exit 0.
  - If a file name changed, for example because `export_to` differed, fix the derive attributes, not the web imports.
  - Delete generated files only if no Rust type writes them any more.
- [ ] Run `cargo test --workspace`. Expected: same results as Task 0.
- [ ] Commit: `Move the front-end model and the Client handle into slsk-model`.

### Task 4: `slsk-remote` crate

**Files:**
- Create: `crates/slsk-remote/Cargo.toml` and `src/lib.rs`.
- Move: `crates/slsk-core/src/remote/client.rs` to `crates/slsk-remote/src/client.rs`.
  - Replace `impl Client { pub fn connect_remote(…) }` with `pub fn connect(url: &str, token: Option<&str>) -> Result<(Client, EventReceiver), RemoteError>`.
  - Re-export it from `slsk-remote` along with `RemoteError`.
  - Its tests move along.
- Modify `crates/slsk-core/Cargo.toml`:
  - `remote = ["dep:slsk-remote"]`.
  - Drop the optional `tokio-tungstenite`, `futures-util` and `rustls` dependencies unless something else in `slsk-core` still uses them. The dev-dependencies stay for tests.
- Modify `crates/slsk-core/src/remote/mod.rs` and `attach.rs`:
  - `#[cfg(feature = "remote")] pub use slsk_remote::RemoteError;`
  - `attach()` calls `slsk_remote::connect`.
- Modify: the remaining `Client::connect_remote` call sites. Find them with `grep -rn connect_remote crates`.
- Modify: `docs/architecture.md`.
  - Update the crate diagram and table, which now list ten crates, `slsk-model` and `slsk-remote` included.
  - Change the `Client::connect_remote` and `Client::start` mentions to `slsk_remote::connect` and `slsk_core::start_engine`.
  - Change the export command to `cargo test -p slsk-model --features ts --lib export_bindings`.
- Modify: `docs/contributing.md:16` and `.github/workflows/ci.yml:43,48`, which get the same export command.

**Interfaces:**
- Consumes: `Client::with_search_ids` and `Client::set_stopped` (Task 3).
- Produces: `slsk_remote::{connect, RemoteError}`.

**Steps:**
- [ ] Do the move.
- [ ] Run `cargo test -p slsk-remote`. Expected: `only_websocket_urls_are_accepted` and the other moved tests pass.
- [ ] Run `cargo test -p slsk-daemon --test attach`. Expected: `two_front_ends_share_one_session`, `a_wrong_token_is_refused` and `front_ends_cannot_stop_the_daemon_or_borrow_search_ids` pass.
- [ ] Compare the dependency trees with `cargo tree -p slsk-daemon -e normal --prefix none | sort -u | diff /tmp/daemon-tree-before.txt -`. Expected: only `slsk-model` added, and no `tokio-tungstenite`.
- [ ] Commit: `Move the seekd WebSocket client into slsk-remote`.

### Task 5: Dependency guard

**Files:**
- Create: `scripts/check-remote-deps.sh`.
  - For `slsk-model` and `slsk-remote`, it runs `cargo tree -p <crate> -e normal --prefix none --format '{p}'`.
  - It exits 1 and names the offending crate if any line starts with `slsk-proto `, `slsk-config `, `slsk-shares ` or `slsk-core `.
- Modify: `.github/workflows/ci.yml`, which runs the script in the Rust job after clippy.

**Steps:**
- [ ] Run `scripts/check-remote-deps.sh`. Expected: exit 0.
- [ ] Temporarily add `slsk-proto` as a dependency of `slsk-remote` and run the script again. Expected: exit 1, naming `slsk-proto`. Then revert the dependency.
- [ ] Run the full check: `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and `cd web && npm run typecheck && npm test`. Expected: all pass, and Rust tests match Task 0.
- [ ] Commit: `Check that the model and remote crates stay free of protocol code`.
