# Connect to a hosted seekd Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Attach the desktop and terminal apps to a hosted `seekd` before any Soulseek login, by address and access token, a QR code on screen (desktop), or an "Open in Seek" link.

**Architecture:** Typed addresses are parsed in `slsk-model`; trying and saving a server is shared in `slsk_core::remote`. The desktop app gets a `ConnectPanel` GPUI entity, used inside the main window and alone in the window a `seek://` argument opens. Screen capture sits behind a `ScreenReader` trait.

**Tech Stack:** Rust 2024, GPUI 0.3, ratatui, `rqrr`, `objc2-core-graphics` (macOS), `xcap` (Windows), `x11rb` and `ashpd` (Linux), React.

**Spec:** `docs/superpowers/specs/2026-12-24-connect-to-server-design.md`

## Global Constraints

- `unsafe_code = "forbid"` across the workspace; clippy pedantic with `-D warnings`; `cargo fmt`.
- `slsk-model`, `slsk-remote` and `seek-remote-ffi` must not depend on engine crates (`scripts/check-remote-deps.sh`).
- `websocket_url` keeps its behaviour. The link format and WebSocket protocol don't change.
- A link or code never connects or saves without a click. Tokens are never shown or logged.
- Captured images are never kept or logged; a file the Wayland portal writes is deleted after reading.
- macOS minimum stays 11.0, so nothing may link ScreenCaptureKit. This rules out `xcap` there (a change from the spec, which Task 7 updates).
- No new library to install on Linux.
- Comments only for a non-obvious why. Commit to `main`, signed; don't push.

## Review Focus

- `example.com:443`, `[::1]:2280`, `HTTPS://Host/settings?x#y`, `user@host`, spaces: a usable address or a clear error, never a panic. (Task 1)
- A `seek://` argument followed by other arguments, as a crafted link could cause: only the first counts, and it asks. (Task 2)
- Closing the view while a connection attempt runs: nothing is saved and Seek doesn't restart. (Task 4)
- The code of the server already in use is on screen: the panel says it's connected instead of offering it. (Task 4)
- A screen full of other QR codes, or a broken one: ignored, and scanning goes on. (Task 3)

---

### Task 1: Typed addresses

**Files:** Modify and test: `crates/slsk-model/src/pairing.rs`; re-export in `crates/slsk-remote/src/lib.rs` and `crates/slsk-core/src/remote/mod.rs` if needed.

**Interfaces — Produces:**
- `PairingLink::from_typed(address: &str, token: &str) -> Result<PairingLink, PairingError>`: a `seek://` address is parsed as a link and `token` ignored.
- `PairingLink::shown_address(&self) -> String`: the URL without `/api/ws`.
- `PairingError::BadAddress`, shown as "that address can't be used; try one like https://seek.example.com".

- [ ] **Step 1: Failing tests** `typed_addresses_get_the_right_scheme` (table) and `typed_addresses_that_cannot_work_are_refused`:

| typed | url |
|---|---|
| `https://seek.example.com/settings?a#b`, `HTTPS://seek.example.com`, `seek.example.com` | `wss://seek.example.com/api/ws` |
| `example.com:443` | `wss://example.com:443/api/ws` |
| `http://seek.example.com` | `ws://seek.example.com/api/ws` |
| `192.168.1.20:8080`, `10.0.0.2`, `127.0.0.1:2280`, `localhost:2280`, `nas.local`, `nas:2280` | `ws://` + typed + `/api/ws` |
| `[::1]:2280`, `[fd00::1]`, `[fe80::1]` | `ws://…` |
| `::1` | `ws://[::1]/api/ws` |
| `[2001:db8::1]`, `8.8.8.8` | `wss://…` |
| `wss://h/custom/ws` | unchanged |

Refused with `BadAddress`: `""`, `"a b"`, `user@host`, `ftp://h`, `https://`, `:8080`. An empty token gives `Missing("token")`.

- [ ] **Step 2:** `cargo test -p slsk-model pairing` fails to compile.
- [ ] **Step 3:** Implement with `std::net` parsing. Private means loopback, RFC 1918, link-local, or IPv6 `fc00::/7` and `fe80::/10`.
- [ ] **Step 4:** Tests pass; `scripts/check-remote-deps.sh` passes.
- [ ] **Step 5:** Commit "Turn typed seekd addresses into WebSocket URLs, over TLS unless they're local".

### Task 2: Links that ask, trying a server, and unreachable servers

**Files:** Modify `crates/slsk-core/src/remote/{mod,launch}.rs`, `crates/slsk-tui/src/main.rs`; create `crates/slsk-core/src/remote/connect.rs`; test in those and `crates/slsk-daemon/tests/attach.rs`.

**Interfaces — Produces:**
- `Launch::Open(PairingLink)` when the first argument starts with `seek://`; all other arguments are then ignored. `launch()` treats it like `Pair`, which the terminal app uses; the desktop app handles it before.
- `Launched.unreachable: Option<SavedServer>`: set on the fallback to this computer.
- `try_server(link: &PairingLink) -> Result<(), RemoteError>`: attaches, then disconnects. Blocks.
- `save_server(files: &ServerFiles, link: &PairingLink) -> (Result<SavedServer, String>, Vec<SavedServer>)`.

- [ ] **Step 1: Failing tests:** `parse(&[link])` is `Open`; `parse(&[link, "--pair", other])` is `Open(link)`; `--pair link` is still `Pair`. The fallback test asserts `unreachable` names "Gone". In `attach.rs`, `a_server_is_tried_before_it_is_saved`: the right token is `Ok`, a wrong one `RemoteError::Unauthorized`, and the daemon still answers after both.
- [ ] **Step 2:** Watch them fail.
- [ ] **Step 3:** Implement.
- [ ] **Step 4:** `cargo test -p slsk-core remote && cargo test -p slsk-daemon --test attach` pass.
- [ ] **Step 5:** Commit "Let the apps try a seekd before saving it, and keep links from the OS apart from --pair".

### Task 3: Reading pairing codes off the screen

**Files:** Create `crates/slsk-gui/src/screen/{mod,macos,windows,linux}.rs`; modify `Cargo.toml`, `crates/slsk-gui/Cargo.toml`, `lib.rs`.

**Interfaces — Produces:**
```rust
pub enum Access { Ready, AsksEachTime, NeedsPermission, Unavailable }
pub trait ScreenReader: Send + Sync {
    fn access(&self) -> Access;
    fn ask_permission(&self);               // macOS prompt; nothing elsewhere
    fn capture(&self) -> Result<Vec<image::GrayImage>, String>;
}
pub fn platform_reader() -> Arc<dyn ScreenReader>;
pub fn pairing_links(images: Vec<GrayImage>) -> Vec<PairingLink>; // no duplicates
```
- macOS: `CGWindowListCreateImage` over every display, access from `CGPreflightScreenCaptureAccess`. Windows: `xcap::Monitor::all()`. X11: root window `GetImage`. Wayland (`WAYLAND_DISPLAY` set): the `ashpd` screenshot portal, `AsksEachTime`, file deleted after reading.

- [ ] **Step 1: Failing tests** with codes rendered by `qrcode` onto a grey 2560×1440 image: `a_pairing_code_is_found` at 3 and 6 pixels per module; `other_codes_are_ignored` (a web address beside a pairing code gives only the pairing link); `two_servers_are_both_found`; `a_damaged_code_finds_nothing`.
- [ ] **Step 2:** Watch them fail.
- [ ] **Step 3:** Implement with `rqrr`.
- [ ] **Step 4:** `cargo test -p slsk-gui screen` passes; `cargo check -p slsk-gui --target x86_64-pc-windows-msvc` if the toolchain allows.
- [ ] **Step 5:** Commit "Find seekd pairing codes on screen".

### Task 4: The Connect panel in the desktop app

**Files:** Create `crates/slsk-gui/src/connect.rs` (state, scanning, events) and `views/connect.rs` (drawing); modify `app.rs`, `inputs.rs`, `views/{mod,login,settings}.rs`, `main.rs`, `ui_tests.rs`.

**Interfaces:**
- Consumes: Tasks 1–3.
- Produces:
```rust
pub struct ConnectServices {
    pub try_server: Arc<dyn Fn(&PairingLink) -> Result<(), String> + Send + Sync>,
    pub screen: Arc<dyn ScreenReader>,
    pub restart: Arc<dyn Fn(Vec<String>) -> std::io::Result<()>>,
}
pub enum ConnectEvent { Closed, Chosen(SavedServer) }
impl ConnectPanel {
    pub fn new(files: ServerFiles, current: Option<String>, services: &ConnectServices,
               offer: Option<PairingLink>, theme: SeekTheme, window, cx) -> Self;
}
```
- `Startup` gains `connect: ConnectServices` and `unreachable: Option<SavedServer>`. `SeekApp::open_connect(offer, window, cx)`; `switch_server` uses `services.restart`. `open_links` offers the first valid link and saves nothing.
- A refused scanned code returns to the form and is ignored until the panel closes; refusing a link closes the panel.
- Selectors: `connect-view`, `connect-address`, `connect-token`, `connect-submit`, `connect-offer`, `connect-offer-refuse`, `connect-find-code`, `connect-saved-0`, `connect-back`, `login-connect`, `login-retry`, `login-use-local`, `settings-add-server`.

- [ ] **Step 1: Failing tests** in `ui_tests.rs`, with a made-up reader and recorded restarts:
  - `connecting_to_a_server_works_before_login`: right details save it and restart with `["--server", url]`.
  - `a_refused_server_shows_why_and_saves_nothing`.
  - `closing_the_view_during_an_attempt_saves_nothing`.
  - `a_code_on_screen_is_offered_and_waits_for_a_click`; refusing it offers the next one.
  - `the_screen_is_read_only_while_the_view_is_open`: captures stop after Back.
  - `the_server_in_use_is_not_offered_again`.
  - `without_permission_nothing_is_captured_until_asked`.
  - `a_link_from_the_os_is_offered_not_saved`.
  - `a_saved_server_can_be_picked_before_login`.
  - `an_unreachable_server_is_named_on_the_login_card_with_a_retry`.
  - Rewrite `a_pasted_pairing_link_saves_a_server_and_forget_removes_it` for the panel.
- [ ] **Step 2:** Watch them fail.
- [ ] **Step 3:** Implement. Attempts run on `cx.background_executor()`; the scan loop is a `Task` the panel owns, so dropping the panel stops it.
- [ ] **Step 4:** `main.rs`: `Launch::Open` opens a 520×420 window with only the panel, no engine. Chosen restarts Seek attached; Closed quits.
- [ ] **Step 5:** `cargo test -p slsk-gui` passes.
- [ ] **Step 6:** Commit "Connect the desktop app to a seekd by address, a code on screen or a link, before login too".

### Task 5: `seek://` links on Windows and Linux

**Files:** Create `crates/slsk-gui/src/link_scheme.rs`; modify `main.rs`, `Cargo.toml`.

**Interfaces — Produces:** `register(exe: &Path) -> io::Result<()>`, called on a thread at start in release builds, except with `--demo` or `Launch::Open`; `desktop_entry(exe: &Path) -> String` and `windows_command(exe: &Path) -> String`, both tested on every platform.

- [ ] **Step 1: Failing tests:** the entry has `Exec="/opt/my seek/slsk-gui" %u`, `MimeType=x-scheme-handler/seek;` and `NoDisplay=true`, and escapes `"`, `` ` ``, `$`, `\` and `%`; the Windows command is `"C:\Seek\slsk-gui.exe" "%1"`.
- [ ] **Step 2–4:** Fail, implement (write only when changed, then `xdg-mime default`), pass.
- [ ] **Step 5:** Commit "Open seek:// links with the desktop app on Windows and Linux".

### Task 6: The terminal app's form

**Files:** Create `crates/slsk-tui/src/screens/connect.rs`, `ui/connect.rs`; modify `app.rs`, `main.rs`, `screens/{mod,login,settings}.rs`, `ui/{mod,login}.rs`; test in `tests/{login,settings}.rs` and new `tests/connect.rs`.

**Interfaces — Produces:**
- `LoginFocus::Server`, after `Connect`; Enter there opens the form.
- `App::take_connect_request() -> Option<PairingLink>`: `main` runs `try_server` on a thread and answers with `App::connect_tried(link, Result<(), String>)`. An answer for a form that was closed is ignored.
- `App::set_unreachable(notice: String)`: stays on the login card.

- [ ] **Step 1: Failing tests:** `a_server_is_reached_from_the_login_screen` (request, then `Ok`, saves and relaunches with `--server url`); `a_refused_server_shows_why_and_saves_nothing`; `leaving_the_form_ignores_a_late_answer`; `a_saved_server_can_be_picked_before_login`; `an_unreachable_server_stays_named_on_the_login_screen`; a snapshot of the form; Settings → "Add a server…" opens it.
- [ ] **Step 2–4:** Fail, implement, pass; review changed snapshots by eye.
- [ ] **Step 5:** Commit "Connect the terminal app to a seekd from its login screen".

### Task 7: Web button, docs and a real run

**Files:** Modify `web/src/screens/SettingsScreen.tsx`, `web/src/styles.css`, `docs/hosting.md`, `docs/architecture.md`, the spec.

- [ ] **Step 1:** "Open in Seek" link next to "Copy link", with "Needs the Seek desktop app on this computer." under it. `npm run build`, lint and tests pass.
- [ ] **Step 2:** Update the docs, and the spec's capture approach and status.
- [ ] **Step 3:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- [ ] **Step 4:** Run a local `seekd` and the desktop app on macOS: address and token, a wrong token, the code in a browser window, and the link.
- [ ] **Step 5:** Commit "Add Open in Seek to the web UI, and document connecting to a server".
