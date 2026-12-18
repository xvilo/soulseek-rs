# Foundation and slsk-proto Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Set up the Cargo workspace, toolchain, CI and docs skeleton, then build `slsk-proto`. `slsk-proto` is a pure, fully tested codec for every Soulseek message that v1 needs.

**Architecture:** `slsk-proto` has no I/O and no async code. It has:
- `wire.rs`: the primitive types.
- `frame.rs`: length/code framing.
- One module per connection kind (`server`, `peer_init`, `peer`, `distributed`, `file`).

Each module defines direction-specific enums, so `slsk-core` and the fake server in tests can use the same code. Unknown message codes decode to an `Unknown` variant and never cause an error, because the server sends many messages we don't use.

**Tech Stack:**
- Rust stable (edition 2024).
- `bytes`, `flate2` (zlib) and `md-5`.
- `thiserror`.
- Dev dependencies: `proptest`, `hex-literal`.

**Spec:** `docs/superpowers/specs/2026-12-18-soulseek-client-design.md`

**Protocol reference:** https://nicotine-plus.org/doc/SLSKPROTOCOL.html. Field layouts below are copied from it.

## Roadmap (one plan each, written when the previous one is done)

1. **Foundation + `slsk-proto`** (this plan).
2. **`slsk-config`:** settings, themes, keychain and the single-instance lock. This is moved ahead of core because core reads ports, folders and limits from it.
3. **`slsk-core` A:** server session, login/reconnect, chat, rooms, users, buddies/bans, `AppState` reducer, fake server.
4. **`slsk-core` B:** peer connections, pierce, port mapping, search, browse, user info.
5. **`slsk-core` C:** shares index, transfers with queue and resume, distributed network as a leaf.
6. **`slsk-tui`.**
7. **`slsk-gui` + `.app` bundle.**
8. **Docs pass + README.**

## Global Constraints

- The code is commented only where it explains *why* something is done. There are no comments that restate the code.
- Commit straight to `main` with signed commits (never `--no-gpg-sign`). One commit per task at minimum.
- Every commit passes:
  - `cargo fmt --all --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - `cargo test --workspace`
- macOS is the only CI target for now. Code stays portable (no `cfg(target_os)` in `slsk-proto`).
- All integers are little-endian. A string is a `u32` byte length followed by the bytes. We encode strings as UTF-8. When decoding, we try UTF-8 first and fall back to Latin-1 (old clients send Latin-1).
- The login version is major `177`, minor `1`. The spec reserves 177 for experimental clients. Using it means we don't pretend to be Nicotine+. Ask the Nicotine+ maintainers for our own number before a public release.
- Docs follow `docs/STYLE.md` (Task 1).

## Review Focus

1. **A huge length prefix** (a malicious or broken peer sends a length of `0xFFFF_FFFF`). The decoder must return `FrameError::TooLarge` and not try to allocate. → Task 3 test `rejects_oversized_frame`.
2. **A truncated payload** (the code says a string of 50 bytes follows, but only 10 arrive). The decoder returns `DecodeError::UnexpectedEnd`, never panics. → Task 2 test `truncated_string_is_error`, Task 5 test `truncated_login_response_is_error`.
3. **Non-UTF-8 text** (a filename in Latin-1 from an old Windows client). It must decode to readable text and not fail. → Task 2 test `latin1_string_falls_back`.
4. **Optional trailing fields missing** (older clients leave out the private-file block in search results, or the upload permission in user info). These must decode with defaults. → Task 7 tests `search_response_without_private_block` and `user_info_without_permission`.
5. **Unknown or obsolete message codes from the server.** These must decode as `Unknown { code, payload }` so the session keeps running. → Task 5 test `unknown_server_code_is_preserved`.

---

### Task 1: Workspace, toolchain, CI and docs skeleton

**Files:**
- Create: `Cargo.toml` (workspace), `rust-toolchain.toml`, `.gitignore`, `rustfmt.toml`
- Create: `crates/slsk-proto/Cargo.toml`, `crates/slsk-proto/src/lib.rs`
- Create: `.github/workflows/ci.yml`
- Create: `docs/README.md`, `docs/STYLE.md`, `docs/contributing.md`
- Modify: `README.md`

- [ ] **Step 1: Update Rust.** Run `rustup update stable && rustc --version`. Expected: 1.9x or newer. Pin that exact version in `rust-toolchain.toml` (`channel = "1.xx.y"`, `components = ["rustfmt", "clippy"]`).
- [ ] **Step 2: Write the workspace `Cargo.toml`.**
  - `[workspace] members = ["crates/*"]`, `resolver = "3"`.
  - `[workspace.package]`: `edition = "2024"`, `license = "GPL-3.0-or-later"`, `rust-version` = the pinned version.
  - `[workspace.dependencies]`: `bytes`, `flate2`, `md-5`, `thiserror`, `proptest`, `hex-literal`.
  - `[workspace.lints.rust] unsafe_code = "forbid"`, `[workspace.lints.clippy] pedantic = { level = "warn", priority = -1 }`, with `module_name_repetitions = "allow"`.

  The license is my call: it matches Nicotine+, the project whose protocol docs we follow. Ask the user before the first public release.
- [ ] **Step 3: Create the `slsk-proto` crate.** It contains `lib.rs` with `pub mod` lines added as later tasks create modules, `[lints] workspace = true`, and dependencies taken from the workspace.
- [ ] **Step 4: Write `.gitignore`** (`/target`, `.DS_Store`) and `rustfmt.toml` (`max_width = 100`).
- [ ] **Step 5: Write `.github/workflows/ci.yml`.**
  - One job, `check`, with `strategy.matrix.os: [macos-latest]`.
  - Steps: checkout, `dtolnay/rust-toolchain` reading `rust-toolchain.toml`, `Swatinem/rust-cache`, then the three global checks.
- [ ] **Step 6: Write `docs/STYLE.md`.** These are the writing rules for every doc. State each rule with one bad and one good example:
  - Lead with the fact; the first sentence of a page or section says what it is.
  - No filler transitions ("Now that we've covered…", "Let's dive in").
  - No "not X, but Y" contrasts against claims nobody made.
  - No summary paragraphs that repeat the section.
  - No marketing adjectives (seamless, powerful, robust, blazing).
  - No emoji in headings.
  - One term per concept. Keep a glossary at the bottom: *peer*, *share*, *transfer*, *room*, *token*.
  - Every command shown has been run, and the output shown is the real output.
  - Second person, present tense, short sentences.
  - Cite the Nicotine+ protocol doc for protocol claims.

  Source the rules from the Dynatrace and GitBook guides linked in the spec.
- [ ] **Step 7: Write `docs/README.md`** (an index of the doc pages, marking the ones not written yet as "planned") and `docs/contributing.md` (the three check commands, the commit rules and the comment rule). Update the root `README.md` to two short paragraphs: what this is and where the docs are.
- [ ] **Step 8: Verify.** Run the three global checks. Expected: all pass (the crate is empty).
- [ ] **Step 9: Commit.** `git add -A && git commit -m "Set up workspace, toolchain, CI and docs skeleton"`

---

### Task 2: Wire primitives

**Files:**
- Create: `crates/slsk-proto/src/wire.rs`, `crates/slsk-proto/src/error.rs`

**Interfaces:**
- Produces:
  - `pub struct Writer { buf: Vec<u8> }`
    - `new()`
    - `put_u8`, `put_u16`, `put_u32`, `put_i32`, `put_u64`, `put_bool`
    - `put_str(&str)`, `put_bytes(&[u8])` (length-prefixed), `put_raw(&[u8])`
    - `put_list<T>(&[T], impl Fn(&mut Writer, &T))`
    - `into_bytes() -> Vec<u8>`
  - `pub struct Reader<'a>`
    - `new(&'a [u8])`
    - `get_u8`, `get_u16`, `get_u32`, `get_i32`, `get_u64`, `get_bool`, `get_string`, `get_bytes`, each returning `Result<T, DecodeError>`
    - `get_list<T>(impl FnMut(&mut Reader) -> Result<T, DecodeError>) -> Result<Vec<T>, DecodeError>`
    - `remaining() -> usize`, `is_empty() -> bool`, `rest() -> &'a [u8]`
  - `pub enum DecodeError` (`thiserror`):
    - `UnexpectedEnd { needed: usize, remaining: usize }`
    - `UnknownCode(u32)`
    - `InvalidValue { field: &'static str, value: u32 }`
    - `Decompress(String)`
    - `ListTooLong(u32)`

- [ ] **Step 1: Write the failing tests** in a `#[cfg(test)] mod tests` block in `wire.rs`:
  - `u32_is_little_endian`: `Writer` `put_u32(0x0102_0304)` → bytes `[4,3,2,1]`.
  - `string_is_length_prefixed`: `put_str("bob")` → `[3,0,0,0,b'b',b'o',b'b']`.
  - `roundtrip_all_primitives`: write one of each type, read them back in order, then `reader.is_empty()`.
  - `truncated_string_is_error`: bytes `[50,0,0,0,b'a']` → `get_string()` is `Err(UnexpectedEnd { needed: 50, remaining: 1 })`.
  - `latin1_string_falls_back`: bytes `[1,0,0,0,0xE9]` → `"é"`.
  - `list_count_larger_than_input_is_error`: count `1_000_000` with 4 bytes left → `Err(ListTooLong(1_000_000))`. The check is `count > remaining`, since every element takes at least 1 byte. This avoids huge allocations.
  - `bool_rejects_values_above_one`: `get_bool()` on `[2]` → `InvalidValue { field: "bool", value: 2 }`.
- [ ] **Step 2: Run the tests.** `cargo test -p slsk-proto wire` → fails to compile.
- [ ] **Step 3: Implement `Writer`, `Reader` and `DecodeError`.**
  - Latin-1 fallback: `bytes.iter().map(|&b| char::from(b)).collect()`.
- [ ] **Step 4: Run the tests.** `cargo test -p slsk-proto wire` → all pass.
- [ ] **Step 5: Commit.** "Add wire primitives for the Soulseek encoding"

---

### Task 3: Framing

**Files:**
- Create: `crates/slsk-proto/src/frame.rs`

**Interfaces:**
- Consumes: `Writer`, `Reader` (Task 2).
- Produces:
  - `pub enum CodeWidth { U32, U8 }`
  - `pub struct RawFrame { pub code: u32, pub payload: bytes::Bytes }`
  - `pub fn encode_frame(width: CodeWidth, code: u32, payload: &[u8]) -> Vec<u8>`
  - `pub fn take_frame(buf: &mut bytes::BytesMut, width: CodeWidth) -> Result<Option<RawFrame>, FrameError>`
  - `pub enum FrameError { TooLarge(u32), Empty }`
  - `pub const MAX_FRAME_LEN: u32 = 256 * 1024 * 1024`

  The length field counts the code plus the payload, not itself. `take_frame` returns `Ok(None)` until a full frame is in `buf`, then removes it from `buf`.

- [ ] **Step 1: Write the failing tests:**
  - `encodes_u32_code_frame`: `encode_frame(U32, 7, b"x")` = `[5,0,0,0, 7,0,0,0, b'x']`.
  - `encodes_u8_code_frame`: `encode_frame(U8, 1, b"")` = `[1,0,0,0, 1]`.
  - `waits_for_full_frame`: feed the first 6 bytes of a frame → `Ok(None)`, and `buf` is unchanged. Feed the rest → `Some`, and `buf` is empty.
  - `takes_two_frames_from_one_buffer`.
  - `rejects_oversized_frame`: length `MAX_FRAME_LEN + 1` → `Err(TooLarge(_))`.
  - `rejects_length_shorter_than_code`: a U32 width with length 2 → `Err(Empty)`.
- [ ] **Step 2: Run the tests** → they fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests** → they pass.
- [ ] **Step 5: Commit.** "Add message framing"

---

### Task 4: Shared types

**Files:**
- Create: `crates/slsk-proto/src/types.rs`

**Interfaces:**
- Produces (all `Debug, Clone, PartialEq, Eq`):
  - `pub enum UserStatus { Offline = 0, Away = 1, Online = 2 }`, with `from_u32` returning `InvalidValue` for any other value.
  - `pub struct FileAttributes { bitrate: Option<u32>, duration_secs: Option<u32>, vbr: Option<bool>, sample_rate: Option<u32>, bit_depth: Option<u32> }`. The attribute codes are 0, 1, 2, 4 and 5. Code 3 and unknown codes are skipped when decoding.
  - `pub struct FileEntry { pub name: String, pub size: u64, pub attributes: FileAttributes }`. Wire layout:
    - `u8` 1 (an entry with 0 is rejected with `InvalidValue`)
    - string name
    - `u64` size
    - string extension (written empty, ignored when read)
    - `u32` attribute count, then `(u32 code, u32 value)` pairs
  - `pub struct SharedFolder { pub path: String, pub files: Vec<FileEntry> }`
  - `pub struct UserStats { pub avg_speed: u32, pub upload_num: u32, pub unknown: u32, pub files: u32, pub dirs: u32 }`
  - `pub enum TransferDirection { Download = 0, Upload = 1 }`
  - `pub enum ConnectionType { Peer, File, Distributed }`: the wire strings `"P"`, `"F"` and `"D"`. Unknown strings → `InvalidValue`.
  - Each type has `encode(&self, &mut Writer)` and `decode(&mut Reader) -> Result<Self, DecodeError>`.

- [ ] **Step 1: Write the failing tests:**
  - `file_entry_roundtrip`: with bitrate 320, duration 200 and vbr false.
  - `file_entry_golden_bytes`: name `"a.mp3"`, size 3, no attributes → `[1, 5,0,0,0, b'a',b'.',b'm',b'p',b'3', 3,0,0,0,0,0,0,0, 0,0,0,0, 0,0,0,0]`.
  - `file_entry_skips_unknown_attribute`: attribute code 9 is ignored.
  - `file_entry_rejects_code_zero`.
  - `user_status_rejects_3`.
- [ ] **Step 2: Run the tests** → they fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests** → they pass.
- [ ] **Step 5: Commit.** "Add shared protocol types"

---

### Task 5: Server messages

**Files:**
- Create: `crates/slsk-proto/src/server.rs`, `crates/slsk-proto/src/login.rs`
- Test: `crates/slsk-proto/tests/server_roundtrip.rs`

**Interfaces:**
- Consumes: Tasks 2 to 4.
- Produces:
  - `pub trait Message: Sized`:
    - `const WIDTH: CodeWidth`
    - `fn code(&self) -> u32`
    - `fn encode_payload(&self, w: &mut Writer)`
    - `fn decode(code: u32, payload: &[u8]) -> Result<Self, DecodeError>`
    - a provided `fn to_frame(&self) -> Vec<u8>`

    Put the trait in `lib.rs`. Tasks 6 to 8 implement it too.
  - `pub enum ToServer`: messages we send. It is also what the fake server decodes.
  - `pub enum FromServer`: messages we receive. It is also what the fake server encodes. It includes `Unknown { code: u32, payload: Vec<u8> }`.
  - `login.rs`:
    - `pub fn login_hash(user: &str, password: &str) -> String` (lowercase hex MD5 of `user + password`)
    - `pub const CLIENT_MAJOR_VERSION: u32 = 177`
    - `pub const CLIENT_MINOR_VERSION: u32 = 1`

**Variants.** Each variant's field list in order is in the protocol reference above. Struct-like variants use snake_case field names taken from the reference.

| Code | `ToServer` | `FromServer` |
|---|---|---|
| 1 | `Login { username, password, major, hash, minor }` | `LoginOk { motd, own_ip: Ipv4Addr, password_hash, supporter }`, `LoginFailed { reason, detail: Option<String> }` |
| 2 | `SetWaitPort { port }` | — |
| 3 | `GetPeerAddress { username }` | `PeerAddress { username, ip, port, obfuscation_type, obfuscated_port: u16 }`. The reference really uses `u16` here. |
| 5 | `WatchUser { username }` | `WatchUserReply { username, stats: Option<(UserStatus, UserStats)> }` (country is read and dropped) |
| 6 | `UnwatchUser { username }` | — |
| 7 | `GetUserStatus { username }` | `UserStatusUpdate { username, status, privileged }` |
| 13 | `SayChatroom { room, message }` | `ChatroomMessage { room, username, message }` |
| 14 | `JoinRoom { room, private: bool }` | `RoomJoined { room, users: Vec<RoomUser> }`, where `RoomUser { username, status, stats }` is zipped from the parallel lists. Private owner/operators are read when present and stored as `Option`. |
| 15 | `LeaveRoom { room }` | `RoomLeft { room }` |
| 16 | — | `UserJoinedRoom { room, user: RoomUser }` |
| 17 | — | `UserLeftRoom { room, username }` |
| 18 | `ConnectToPeer { token, username, kind: ConnectionType }` | `ConnectToPeerRequest { username, kind, ip, port, token, privileged, obfuscation_type, obfuscated_port: u32 }` |
| 22 | `MessageUser { username, message }` | `PrivateMessage { id, timestamp, username, message, is_new }` |
| 23 | `MessageAcked { id }` | — |
| 26 | `FileSearch { token, query }` | `SearchRequest { username, token, query }` |
| 28 | `SetStatus { status: UserStatus }` (written as `i32`) | — |
| 35 | `SharedFoldersFiles { folders, files }` | — |
| 36 | `GetUserStats { username }` | `UserStatsReply { username, stats }` |
| 41 | — | `Relogged` |
| 42 | `UserSearch { username, token, query }` | — |
| 64 | `GetRoomList` | `RoomList { public: Vec<(String,u32)>, owned_private, private, operated_private: Vec<String> }` (the last part has no counts) |
| 66 | — | `AdminMessage { message }` |
| 69 | — | `PrivilegedUsers { usernames }` |
| 71 | `HaveNoParent { no_parent: bool }` | — |
| 83 / 84 | — | `ParentMinSpeed { speed }` / `ParentSpeedRatio { ratio }` |
| 92 | `CheckPrivileges` | `PrivilegesLeft { seconds }` |
| 93 | — | `Embedded { code: u8, message: Vec<u8> }`. The message is the rest of the payload, with no length prefix. This is how Nicotine+ parses it, and the reference is unclear here. |
| 100 | `AcceptChildren { accept }` | — |
| 102 | — | `PossibleParents { parents: Vec<(String, Ipv4Addr, u32)> }` |
| 104 | — | `WishlistInterval { seconds }` |
| 120 | `RoomSearch { room, token, query }` | — |
| 121 | `SendUploadSpeed { speed }` | — |
| 126 / 127 | `BranchLevel { level }` / `BranchRoot { username }` | — |
| 130 | — | `ResetDistributed` |
| 160 | — | `ExcludedSearchPhrases { phrases }` |
| 1001 | `CantConnectToPeer { token, username }` | `CantConnectToPeer { token }` |

- **IPs** are a little-endian `u32` whose numeric value is the address. Nicotine+ reverses the 4 bytes before calling `inet_ntoa`. Decode with `Ipv4Addr::from(reader.get_u32()?)` and encode with `u32::from(ip)`. The golden test pins this: the bytes `[1,0,0,127]` read as `0x7F00_0001`, which is `127.0.0.1`.

- [ ] **Step 1: Write the failing tests** in `tests/server_roundtrip.rs`:
  - `login_hash_matches_md5`: `login_hash("user","pass")` = `"63e780c3f321d13109c71bf81805476e"`.
  - `get_user_status_golden`: `ToServer::GetUserStatus{username:"bob"}.to_frame()` = `[11,0,0,0, 7,0,0,0, 3,0,0,0, b'b',b'o',b'b']`.
  - `peer_address_ip_golden`: a payload with IP bytes `[1,0,0,127]` decodes to `127.0.0.1`.
  - `roundtrip_every_to_server_variant` and `roundtrip_every_from_server_variant`: a proptest with a hand-written `prop_oneof!` strategy per enum (no derive macro). Each enum gets one `fn any_to_server() -> impl Strategy<Value = ToServer>`. Strings use `"[a-z]{0,12}"`.
  - `login_failed_with_detail`: `INVALIDUSERNAME` + detail decodes `detail: Some(..)`.
  - `truncated_login_response_is_error`: `[1,0,0,0, 1]` (ok = true, then nothing) → `UnexpectedEnd`.
  - `unknown_server_code_is_preserved`: code 9999 with payload `[1,2]` → `Unknown { code: 9999, payload: vec![1,2] }`, and it encodes back to the same bytes.
- [ ] **Step 2: Run the tests.** `cargo test -p slsk-proto --test server_roundtrip` → they fail.
- [ ] **Step 3: Implement** `login.rs` and `server.rs`. There's one `match` per direction for encoding and one for decoding. Code 1 decodes to `LoginOk` or `LoginFailed` based on the leading bool. Code 1001 is one message in each direction.
- [ ] **Step 4: Run the tests** → they pass.
- [ ] **Step 5: Commit.** "Add server message codec"

---

### Task 6: Peer init and file connection messages

**Files:**
- Create: `crates/slsk-proto/src/peer_init.rs`, `crates/slsk-proto/src/file.rs`

**Interfaces:**
- Produces:
  - `pub enum PeerInit` with `WIDTH = U8`:
    - `PierceFirewall { token }` (code 0)
    - `PeerInit { username, kind: ConnectionType, token }` (code 1, token always written as 0)
    - `Unknown { code, payload }`
  - `file.rs`, which has no frames:
    - `pub fn encode_transfer_init(token: u32) -> [u8; 4]`
    - `pub fn encode_file_offset(offset: u64) -> [u8; 8]`
    - `pub fn decode_transfer_init(&[u8; 4]) -> u32`
    - `pub fn decode_file_offset(&[u8; 8]) -> u64`

- [ ] **Step 1: Write the failing tests:**
  - `peer_init_golden`: `PeerInit{username:"me", kind:Peer, token:0}` → `[16,0,0,0, 1, 2,0,0,0,b'm',b'e', 1,0,0,0,b'P', 0,0,0,0]`.
  - `pierce_roundtrip`.
  - `file_offset_is_le_u64`.
- [ ] **Step 2: Run the tests** → they fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests** → they pass.
- [ ] **Step 5: Commit.** "Add peer init and file connection messages"

---

### Task 7: Peer messages, including zlib payloads

**Files:**
- Create: `crates/slsk-proto/src/peer.rs`, `crates/slsk-proto/src/compress.rs`
- Test: `crates/slsk-proto/tests/peer_roundtrip.rs`

**Interfaces:**
- Produces:
  - `compress.rs`:
    - `pub fn deflate(&[u8]) -> Vec<u8>`
    - `pub fn inflate(&[u8]) -> Result<Vec<u8>, DecodeError>`, capped at 512 MiB of output. Above the cap it returns `Decompress("too large")`, which guards against zip bombs.
  - `pub enum PeerMessage` with `WIDTH = U32`, used symmetrically:

| Code | Variant |
|---|---|
| 4 | `GetSharedFileList` |
| 5 | `SharedFileList { folders: Vec<SharedFolder>, private_folders: Vec<SharedFolder> }` (zlib; when decoding, the unknown `u32` and the private block are optional) |
| 9 | `SearchResponse { username, token, results: Vec<FileEntry>, slot_free, avg_speed, queue_length, private_results: Vec<FileEntry> }` (zlib; trailing unknown and private block optional when decoding) |
| 15 | `UserInfoRequest` |
| 16 | `UserInfoResponse { description, picture: Option<Vec<u8>>, total_uploads, queue_size, slots_free, upload_permission: Option<u32> }` |
| 36 | `FolderContentsRequest { token, folder }` |
| 37 | `FolderContentsResponse { token, folder, folders: Vec<SharedFolder> }` (zlib) |
| 40 | `TransferRequest { direction, token, filename, size: Option<u64> }` (size present iff Upload) |
| 41 | `TransferResponse { token, reply: TransferReply }`, where `enum TransferReply { Allowed { size: Option<u64> }, Denied { reason: String } }`. When decoding `Allowed`, read the size only if 8 bytes remain (the legacy download form). |
| 43 | `QueueUpload { filename }` |
| 44 | `PlaceInQueueResponse { filename, place }` |
| 46 | `UploadFailed { filename }` |
| 50 | `UploadDenied { filename, reason }` |
| 51 | `PlaceInQueueRequest { filename }` |
| other | `Unknown { code, payload }` |

  For zlib messages, the code sits outside the compression and only the payload after it is compressed. This is how Nicotine+ handles it, and the reference doesn't say.

- [ ] **Step 1: Write the failing tests:**
  - `roundtrip_every_peer_variant` (a proptest, same pattern as Task 5).
  - `search_response_payload_is_compressed`: the frame's payload after the code inflates to bytes that start with the username string.
  - `search_response_without_private_block`: build an uncompressed body ending right after `queue_length`, deflate it, and check it decodes with `private_results` empty.
  - `user_info_without_permission` → `upload_permission: None`.
  - `inflate_rejects_bomb`: deflate 600 MiB of zeros generated by streaming, then `inflate` → `Err(Decompress(_))`.
  - `transfer_request_download_has_no_size`.
- [ ] **Step 2: Run the tests.** `cargo test -p slsk-proto --test peer_roundtrip` → they fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests** → they pass.
- [ ] **Step 5: Commit.** "Add peer message codec with zlib payloads"

---

### Task 8: Distributed messages

**Files:**
- Create: `crates/slsk-proto/src/distributed.rs`

**Interfaces:**
- Produces: `pub enum DistributedMessage` with `WIDTH = U8`:
  - `Ping` (0)
  - `Search { unknown: u32, username, token, query }` (3). When decoding, reject `unknown != 49` with `InvalidValue`.
  - `BranchLevel { level: i32 }` (4)
  - `BranchRoot { username }` (5)
  - `Embedded { code: u8, message: Vec<u8> }` (93, the rest of the payload)
  - `Unknown { code, payload }`

  Also `pub fn decode_embedded(code: u8, message: &[u8]) -> Result<DistributedMessage, DecodeError>`, used for server code 93.

- [ ] **Step 1: Write the failing tests:**
  - `roundtrip_every_distributed_variant`.
  - `search_rejects_wrong_identifier`.
  - `embedded_search_decodes`: an `Embedded{code:3, ..}` built from an encoded `Search` payload decodes through `decode_embedded` to the same `Search`.
- [ ] **Step 2: Run the tests** → they fail.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run the tests** → they pass.
- [ ] **Step 5: Commit.** "Add distributed message codec"

---

### Task 9: Protocol notes doc

**Files:**
- Create: `docs/protocol.md`
- Modify: `docs/README.md` (mark the page as written)

- [ ] **Step 1: Write `docs/protocol.md`** following `docs/STYLE.md`:
  - Where the reference lives.
  - The `slsk-proto` module layout (one line per module).
  - The decisions we made where the reference is unclear:
    - string encoding
    - IP byte order
    - zlib covers the payload only
    - the code 93 payload has no length prefix
    - the `u16` obfuscated port in code 3
    - version 177
  - Each decision names the test that pins it.
- [ ] **Step 2: Verify.** Every test named in the doc exists: `cargo test -p slsk-proto -- --list | grep <name>` for each.
- [ ] **Step 3: Run the three global checks.**
- [ ] **Step 4: Commit.** "Document protocol decisions"
