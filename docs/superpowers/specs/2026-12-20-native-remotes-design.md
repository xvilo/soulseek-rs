# Native remotes and Seek Remote — design

Status: approved 2026-12-20.


## Context

Seek has three front-ends: the TUI (`slsk-tui`), the desktop app (`slsk-gui`), and the web UI served by `seekd` (`slsk-daemon`). Half of what's wanted already exists (PR #1, hosted-daemon). `seekd` serves the engine over `/api/ws`, and both apps attach to it with `--remote` or through `daemon.json` (`slsk_core::remote::start_or_attach`). What's still missing:

1. **Side by side only works if `seekd` started first.** An app that starts first runs its engine in-process and holds the data-folder lock, so nothing else can attach to it. The hosted-daemon spec put off auto-spawning `seekd` to "a follow-up".
2. **Remote use is CLI-only.** It needs `--remote` plus `SEEK_TOKEN`. There are no saved servers and no pairing, and `seekd` always serves the web UI.
3. **No mobile app.** The user wants "Seek Remote" for iOS and Android, built as native UIs over a Rust core through UniFFI. It must ship **no Soulseek connection code**, so it can go on the App Store and Play Store. Today every client links `slsk-core`, which always compiles in the engine and `slsk-proto`'s codec.

Goal: reuse as much as possible, by moving the pure model (Command, Event, AppState, the remote protocol, and the data types) into a crate with no network code that every client shares.

User decisions:
- Mobile: Rust core via UniFFI, with SwiftUI and Jetpack Compose UIs.
- Local mode: an app auto-spawns `seekd`, which shows a **menu bar or tray icon** with an easy way to stop it.
- Remote UX: saved servers in the GUI and TUI, `seekd --no-web`, and pairing through a QR code or link.

## Target crate layout

```
 slsk-tui  slsk-gui   slsk-daemon        seek-remote-ffi ─► iOS (SwiftUI) / Android (Compose)
     \       |   \        |                    |
      \      |    \       v                    |
       \     |     ► slsk-core (engine) ◄──────┼── NOT linked by mobile
        \    |        |       \                |
         v   v        v        v               v
          slsk-remote (ws client, servers, pairing)
                  |
                  v
          slsk-model (Command/Event/AppState/remote msgs/data types; serde only, no I/O)
```

- **`slsk-model` (new):** moved in from other crates:
  - `api.rs`, `state.rs`, `throughput.rs` and `serde_time.rs` from `slsk-core`.
  - The message types in `remote/mod.rs` (`ClientMessage`, `ServerMessage`, `PROTOCOL_VERSION`, `SEARCH_IDS_PER_RANGE`).
  - The shared data structs from `slsk-proto/src/types.rs` (`UserStatus`, `FileAttributes`, `FileEntry`, `SharedFolder`, `UserStats`).
  - The data part of `slsk-config/src/settings.rs` (`Settings` and its sub-structs) and the theme data from `theme.rs` (`Color`).

  Dependencies: serde, plus `ts-rs` behind a `ts` feature.
  - Wire encode/decode stays in `slsk-proto`, as a `Wire` trait implemented for the moved types, because the orphan rule forbids inherent methods on another crate's types. `slsk-proto` re-exports the types, so its users don't change.
  - Loading, saving and defaults stay in `slsk-config` (`Settings::default_for(&Paths)` becomes a free function or extension trait). `slsk-config` re-exports `Settings`.
  - `slsk-core` re-exports `api` and `state` under the same paths, so GUI, TUI and daemon code mostly compiles unchanged.
- **`slsk-remote` (new):** `remote/client.rs` (`connect_remote`, reconnect) moves here from `slsk-core`, plus the new `servers` and `pairing` modules. It depends on `slsk-model`, tokio, tungstenite and rustls only.
  - The `Client` handle splits: `slsk-model` (or `slsk-remote`) gets a `ClientHandle` that sends `Command`s over an mpsc channel. `Client::start` (engine) and `connect_remote` both return it.
  - `start_or_attach` stays in `slsk-core`, since it needs the engine and the lock.
- **`seek-remote-ffi` (new):** the UniFFI wrapper over `slsk-remote` and `slsk-model`.
- **Guard:** a CI step runs `cargo tree -p seek-remote-ffi -e normal` and fails if `slsk-proto`, `slsk-core` or `slsk-shares` show up. The same check runs as a test in `xtask` or a script under `scripts/`.

## Phases (one PR each, in order)

### Phase 1: split out `slsk-model` and `slsk-remote` (refactor, no behaviour change)
- Move the files listed above. Keep the old paths working through `pub use` re-exports.
- Point the ts-rs export (`cargo test -p slsk-core --features ts --lib export_bindings`) at `slsk-model`, and update the generated output in `web/src/api/generated`.
- `crates/slsk-core/tests/web_fixture.rs` and the reducer tests keep passing unchanged, which shows the move kept behaviour.
- Update the crate diagram and table in `docs/architecture.md`.

### Phase 2: `seekd --no-web` and pairing
- `slsk-daemon/src/options.rs`: add a `--no-web` flag (`SEEK_WEB=false`). `http::router` (`slsk-daemon/src/http.rs:52`) then mounts only `/api/ws`, `/healthz` and `/readyz`, and no embedded assets.
- Pairing link: `seek://pair?url=<ws url>&token=<token>&name=<label>`, built and parsed in `slsk-remote::pairing`, with round-trip tests.
  - `seekd` gets a `--pair` subcommand that prints the link and a terminal QR code (`qrcode` crate). It also takes an `--public-url` option, because the listen address isn't what phones reach behind an ingress.
  - The web UI settings page gets a "Pair a device" panel that shows the QR code. The token is already in the browser.
- Docs: `docs/hosting.md`.

### Phase 3: saved servers in the GUI and TUI
- `slsk-config::servers`: `servers.toml` (name, url, last used) in the config folder, with tokens in the keychain (reuse `slsk-config/src/credentials.rs`).
- Startup order (extends `start_or_attach`):
  1. `--remote` or `--pair <link>`.
  2. The last-used saved server, if set as the default.
  3. Local (spawn or attach, Phase 4).
- **GUI:** a "Connect" view lists "This Mac (local)" plus the saved servers, with add, edit and delete, and accepts a pasted pairing link.
  - Register the `seek://` URL scheme in the macOS bundle and the Windows and Linux desktop files, so clicking a link opens the app paired.
  - Switch servers from the app menu. Switching tears down the session and re-runs the attach.
- **TUI:** a connect screen with the same list, plus `--pair <link>`.
- Reuse `Session::paths_are_elsewhere` to hide local-folder actions.

### Phase 4: auto-spawn `seekd` with a tray icon
- In `start_or_attach`, when nothing holds the lock, spawn `seekd` instead of `Client::start`, then attach through `daemon.json`. Launch it with:
  - `--no-web`
  - `--listen 127.0.0.1:0`: `seekd` writes the real port to `daemon.json`
  - `--tray`
  - `--spawned-by-app`
  - Detach it: setsid on Unix, `DETACHED_PROCESS` on Windows.
  - Wait for `daemon.json` and `/readyz`, with a timeout.
- Finding the binary: next to the app's executable (`Seek.app/Contents/MacOS/seekd`, or alongside `slsk-tui` and `slsk-gui` in release archives), then `PATH`. If none is found, fall back to today's in-process engine and show a notice. Update the release packaging to bundle `seekd` with both apps.
- Tray (`slsk-daemon`, behind a `tray` cargo feature so the Docker image stays headless):
  - Uses the `tray-icon` and `tao` crates, with the macOS activation policy set to Accessory, so there's no Dock icon.
  - Menu: status (connected as X, N active transfers), "Open Seek", "Open web UI" (only when the web UI is on), "Pair a device…", "Quit Seek".
  - Quit sends a shutdown to the engine. It saves the queue just like SIGTERM does.
- Attached apps already show a notice when the daemon goes away. In this mode they should say "Seek was quit from the tray" and offer "Start again".
- Tests: `slsk-core/tests` (or `slsk-daemon/tests/attach.rs`) for spawn then attach, where a second app attaches to the same spawned daemon. Also a test that a stale `daemon.json` with no daemon behind it leads to a fresh spawn.

### Phase 5: "Seek Remote" for iOS and Android
- **`crates/seek-remote-ffi`** (UniFFI proc-macro, `crate-type = ["cdylib", "staticlib", "lib"]`):
  - A `RemoteSession` object with `connect(url, token)`, `pair(link)`, `send_*` methods for the commands the app uses, and `disconnect()`.
  - Rust keeps the `AppState`. The FFI hands back `uniffi::Record` view types for each screen (`transfers()`, `search(id)`, `rooms()`, `chat(user)`, `connection()`), plus a foreign `StateListener` callback `on_change(areas: Vec<Area>)`, so the UI re-reads only what changed.
  - The FFI types are defined in this crate and converted from `slsk-model`, so the model stays free of UniFFI.
- **iOS app (`mobile/ios/SeekRemote`):**
  - SwiftUI, with an XCFramework built by `cargo-swift` or a script.
  - Screens:
    - Pair: scan a QR code with AVFoundation, or paste a link, or handle a `seek://` deep link.
    - Search and download.
    - Transfers.
    - Rooms and private chat.
    - A small settings screen: account and speed limits.
  - The token is stored in the Keychain.
- **Android app (`mobile/android`):**
  - Compose, built with `cargo-ndk` and a Gradle task.
  - Same screens, with QR scanning through CameraX and ML Kit, and the token stored with EncryptedSharedPreferences or the Keystore.
- **Name:** "Seek Remote". Bundle and app ids are `…seekremote`; the reverse-DNS prefix will be confirmed when the app is set up.
- **Store safety:**
  - The dependency-tree guard above.
  - The app never names or links to Soulseek. Its store description presents it as a remote control for your own Seek server.
  - The app needs a server to do anything, so App Review needs a demo `seekd` to test against.
- **CI:** build the FFI for `aarch64-apple-ios`, `aarch64-apple-ios-sim` and the Android ABIs, and build both apps (unsigned).

## Spec first
Before Phase 1, write `docs/superpowers/specs/2026-12-20-native-remotes-design.md`, which condenses this plan. Then turn each phase into a writing-plans implementation plan under `docs/superpowers/plans/`.

## Verification
- Phase 1: `cargo test --workspace`, `cargo clippy --workspace`, and `npm test` in `web/`. The golden fixture must stay unchanged, and the ts bindings must show no diff beyond import paths.
- Phase 2:
  - Run `seekd --no-web` and check that `/` returns 404 while `/api/ws` still attaches.
  - `seekd --pair` prints a link and QR code, and `slsk-tui --pair <link>` attaches with it.
- Phase 3: save two servers in the GUI and switch between them. Open a `seek://` link from the browser and check that the GUI pairs.
- Phase 4, on macOS:
  - Launch `slsk-gui` with no `seekd` running. A tray icon appears, and `slsk-tui` started afterwards attaches to the same session (same transfers and chat).
  - Quitting the GUI leaves the tray daemon running. "Quit Seek" in the tray stops it, and the TUI shows the notice.
  - Run the `slsk-daemon/tests/attach.rs` tests.
- Phase 5:
  - Run `cargo tree` and confirm no `slsk-proto`, `slsk-core` or `slsk-shares`.
  - Run the iOS app in the simulator and the Android app in the emulator against a local `seekd --pair`, then pair by QR code, search, download and chat.
  - The Rust-side `RemoteSession` gets tests against `seekd` with the fake server (reuse `slsk-daemon/tests` support).

## Open questions
- `Network::default()` hard-codes `server.slsknet.org:2242`. It moves into `slsk-model` with `Settings` in Phase 1, which would put the string in the Seek Remote binary. Must be settled before Phase 5 (e.g. keep server defaults in `slsk-config` and have the model default to an empty host).
