# Architecture

This page describes the eleven crates in the workspace and the web UI, how the engine talks to the two front-ends, and the path three common actions take through the code. The wire format itself is in [Protocol notes](protocol.md). File paths that start with `engine/` are under `crates/slsk-core/src/`.

## The crates

```
  slsk-tui      slsk-gui      slsk-daemon   front-ends, and seekd, which
       \          |          /              serves the engine to them
        v         v         v
        slsk-core               the engine: every socket, file and timer
        /        \
       v          v
 slsk-shares    slsk-config     shares index; settings files, themes, keychain
       |          |
       v          |
  slsk-proto      |             Soulseek messages and their encoding, no I/O
            \     |
             v    v
           slsk-model  <-- slsk-remote   what front-ends share; the seekd client
```

An arrow means "depends on". Dependencies only point down, and `slsk-remote` sits beside the engine rather than under it. The diagram leaves out a few edges to keep it readable: `slsk-core` also uses `slsk-proto` directly, and both front-ends use `slsk-config` (themes, the keychain, the instance lock) and `slsk-proto` (the types inside events). Both front-ends also use `slsk-update`, which depends on none of the other crates. `slsk-core` uses `slsk-remote` behind its `remote` feature.

`slsk-model`, `slsk-remote` and `slsk-demo` link no Soulseek protocol or engine code, so a front-end that only ever attaches to `seekd` can use them alone. `scripts/check-remote-deps.sh` fails CI if any of them, or `seek-remote-ffi` on top of them, starts depending on `slsk-proto`, `slsk-config`, `slsk-shares` or `slsk-core`.

| Crate | What it owns |
|---|---|
| `slsk-model` | `Command`, `Event`, `AppState`, `Settings`, the data types inside them, the seekd protocol messages, which events notify (`alert_for`), and the `Client` handle |
| `slsk-remote` | Attaching a `Client` to `seekd` over a WebSocket |
| `slsk-demo` | A pretend engine with made-up events behind a `Client`: the desktop app's `--demo` and Seek Remote's Try the demo |
| `seek-remote-ffi` | The core of Seek Remote, the iOS and Android apps (`mobile/`): a `seekd` session and views of its state, exposed to Swift and Kotlin through UniFFI |
| `slsk-proto` | Soulseek message types, encoding and decoding |
| `slsk-config` | Reading and writing `settings.toml`, themes and their reload, the keychain, folder paths, the single-copy lock |
| `slsk-shares` | Scanning shared folders, the search index, browse listings, resolving requested paths, the scan cache |
| `slsk-core` | Server and peer connections, the listening port, port mapping, searches, transfers, the distributed network |
| `slsk-tui` | The terminal app (ratatui, crossterm) |
| `slsk-gui` | The desktop app (GPUI, gpui-component) |
| `slsk-update` | Checking GitHub for a newer release and installing it for the next start |
| `slsk-daemon` | `seekd`: the engine without a window, served over a WebSocket, with the web UI built in, its optional Postgres store, an MCP endpoint with OAuth, the APIs Lidarr uses, and statistics for Prometheus |
| `web/` (not a crate) | The web UI: React and TypeScript, built with Vite |

`slsk-proto` and `slsk-shares` do no networking, and `slsk-shares` is synchronous, so the engine calls it from blocking tasks. The public API of `slsk-core` is `Client`, `Command`, `Event` and `AppState`.

## The engine and the front-ends

A front-end calls `slsk_core::start_engine` (`crates/slsk-core/src/client.rs`). That starts a thread named `slsk-engine` with its own tokio runtime and returns a `Client` handle plus an `EventReceiver`. The front-end sends `Command`s through the handle and reads `Event`s from the receiver. Both types are in `crates/slsk-model/src/api.rs`.

The engine has its own thread so that neither front-end needs an async runtime. The terminal app runs a plain loop that polls the keyboard and the receiver every 50 ms (`crates/slsk-tui/src/main.rs`). The desktop app reads events on GPUI's executor (`SeekApp::pump_events` in `crates/slsk-gui/src/app.rs`). Front-ends never open a socket or write to the downloads folder. Anything they want done is a `Command`, so whatever the engine can do is open to both apps.

Inside the thread, `engine::run` (`crates/slsk-core/src/engine/mod.rs`) is one loop that waits on front-end commands, server messages, news from background tasks, the reconnect timer and a keepalive tick. All engine state lives in the `Engine` struct, so the handlers are plain methods with no locks. Work that would block the loop runs elsewhere and reports back through an inbox channel as a `Background` value (`engine/inbox.rs`). Each socket has a task that reads and writes it (`ServerLink` in `engine/server.rs`, `PeerConnection` in `engine/peer_connection.rs`, file transfers in `engine/transfers/file_stream.rs`), and share scans and index lookups run on tokio's blocking pool (`engine/shares.rs`).

Each piece of news carries the id of the connection or transfer attempt it belongs to, so news from a connection that has since closed, or a transfer that was paused, is ignored.

### AppState

`AppState` (`crates/slsk-model/src/state.rs`) holds what both apps show: the connection, searches and their results, transfers, rooms, private chats, browsed shares, settings and notices. Each front-end keeps one and passes every event to `AppState::apply`. Because the reducer lives in the shared model, both apps draw from the same state built the same way, and the reducer has its own unit tests.

A few changes start in the front-end. `AppState::start_search` opens a search tab, and the front-end calls it when it sends `Command::Search`; `apply` drops results for an id with no tab. `start_browse`, `close_search`, `mark_room_read` and the other methods next to them work the same way. State that only matters to one app, such as which pane has focus, stays in that app: `App` in `crates/slsk-tui/src/app.rs`, `SeekApp` and `UiState` in `crates/slsk-gui/src/app.rs`.

Settings go round the same loop. The engine loads `settings.toml` and sends `Event::SettingsChanged` before anything else. To change a setting, a front-end edits a copy and sends `Command::UpdateSettings`. The engine saves it, applies what changed (a new port, new shared folders, new speed limits) and sends `SettingsChanged` again.

## seekd and attached apps

`seekd` (`crates/slsk-daemon`) runs one engine and lets any number of apps attach to it over a WebSocket at `/api/ws`. [Hosting](hosting.md) covers running it. Each message is a JSON text frame holding a `ClientMessage` or `ServerMessage` (`crates/slsk-model/src/remote.rs`), which wrap the same `Command` and `Event` the apps use in-process.

On the daemon side, `Hub` (`crates/slsk-daemon/src/hub.rs`) reads the engine's events, folds each into its own `AppState`, and passes it to every attached app. When an app attaches, it gets `ServerMessage::Hello` with that state and a search id range, then every event after it; the hub holds one lock for both so none is missed or repeated. An app that falls behind by more than 4096 events gets a new `Hello` instead of the events it missed.

Search tabs, browsed shares and user info belong to the app that asked. The hub leaves them out of the shared state, and `Session` in `crates/slsk-daemon/src/http.rs` sends search results only to the app whose id range the search is in, and browse and user-info answers only to the app that asked for them. Each app gets its own range of 2^20 search ids so two apps never pick the same one; range 0 is for an app running its own engine.

On the app side, `slsk_remote::connect` (`crates/slsk-remote/src/client.rs`) returns the same `Client` and event receiver as `start_engine`, with a thread named `slsk-remote` in place of the engine thread. It turns `Hello` into `Event::StateReplaced`, which `AppState::apply` takes as everything but the app's own tabs and the connection, followed by `SettingsChanged` and `Connection` so the app reacts as it would to a local engine. `launch` (`crates/slsk-core/src/remote/launch.rs`) decides where an app runs: `--remote` or `--pair` names a daemon, `--server` a saved one (`servers.toml`, `slsk-config/src/servers.rs`), `--local` this computer, and otherwise wherever it ran last. For this computer, `start_or_attach_with` (`remote/attach.rs`) attaches to the `seekd` that holds the data folder through `daemon.json`, or starts one in the background (`remote/spawn.rs`) and attaches to that, or, without a `seekd` binary, runs the engine itself.

On macOS that `seekd` has a menu-bar icon, which makes it an app to the system. `scripts/add-seekd-to-app.sh` therefore puts it in an app of its own, `Seek.app/Contents/Helpers/Seek Helper.app`, and the desktop app starts it only once GPUI runs. If `seekd` sat beside `slsk-gui` or registered with macOS first, it would count as Seek: `seek://` links would go to it, and opening Seek after closing the window would only wake it.

Both apps can also attach from a form, open before login: `connect.rs` in `crates/slsk-gui/src` and in `crates/slsk-tui/src/screens`. `PairingLink::from_typed` turns the address and access token into a link, `try_server` (`crates/slsk-core/src/remote/connect.rs`) checks that the daemon answers and takes the token, and only then `save_server` stores it. The app then starts itself again with `--server`. A link from the OS or a code on screen is only offered, because whoever runs the daemon sees the account password at the next login.

The desktop app finds codes on screen with `crates/slsk-gui/src/screen/`, which hands grayscale pictures to `rqrr`. macOS uses CoreGraphics, Windows `xcap`, X11 `x11rb`, and Wayland the screenshot portal through `ashpd`. `xcap` isn't used on macOS and Linux because it links ScreenCaptureKit, which needs macOS 12.3, and PipeWire, without which Seek wouldn't start. macOS learns from the app bundle that Seek opens `seek://` links; on Windows and Linux `link_scheme.rs` registers it for the current user when a release build starts. Those two start a second copy of Seek for a link, which shows only the question whether to connect.

The web UI (`web/`) speaks the same protocol. Its TypeScript types are generated from the Rust ones with `ts-rs` (`cargo test -p slsk-model --features ts --lib export_bindings`), and `web/src/api/reducer.ts` copies `AppState::apply`. `crates/slsk-model/tests/web_fixture.rs` writes a list of events and the state the Rust reducer builds from them to `web/src/api/fixtures/golden.json`, and the web UI's tests replay it, so the two reducers can't drift apart.

Every page and selection in the web UI has a URL, so it can be linked, reloaded or opened in a new tab: `/search?q=QUERY`, `/transfers` and `/transfers/uploads` (with `?filter=active`, `queued`, `done` or `failed`), `/rooms/ROOM`, `/chat/USER`, `/browse/USER?folder=PATH`, `/users/USER` and `/settings/appearance`. `web/src/router.ts` reads and writes them with the History API, and `seekd` answers any path it doesn't serve itself with `index.html`. Opening a link does what reaching the page by hand would: a room link joins the room, a browse link asks for the shares, and a search link starts the search unless a tab already has it. Names go in the path percent-encoded, except names made only of dots, which browsers drop from paths; those use `?room=` or `?user=`. `/api`, `/oauth`, `/mcp`, `/healthz` and `/readyz` are left to `seekd`.

Tests: `two_front_ends_share_one_session`, `a_wrong_token_is_refused`, `front_ends_cannot_stop_the_daemon_or_borrow_search_ids`, `apps_attach_with_and_without_the_web_ui`, `one_app_logs_in_for_all_of_them`, `search_results_reach_only_the_app_that_searched`, `what_one_app_does_shows_in_the_other`, `an_app_finds_a_restarted_seekd_again`, `a_changed_token_ends_the_reconnecting` and `the_terminal_app_runs_on_a_seekd` in `crates/slsk-daemon/tests/attach.rs`, and `a_seekd_of_another_version_is_refused` in `crates/slsk-remote/src/client.rs`.

### The store

A `seekd` given a database (`--database-url`) keeps chat, the rooms it is in, the saved login and when it was online in Postgres; [Hosting](hosting.md#keep-chat-in-a-database) covers running it. The code is in `crates/slsk-daemon/src/store/`, behind the `postgres` feature (on by default). `Store` (`store/postgres.rs`) holds a `sqlx` connection pool with queries checked at run time, applies the migrations in `crates/slsk-daemon/migrations/` at start, and owns one writer task. `Hub::publish` hands each event to a `Recorder` (`store/recorder.rs`), which turns chat, joins, leaves and logins into `Write`s; the hub queues them with `Store::write`, which never waits, so a slow database can't hold up the engine or the hub's lock. Reads, such as `Store::history` and `Store::restore`, query directly.

At start, `slsk_daemon::start` opens the store and reads what to restore before it reads any engine event: the rooms it was in with their last 200 lines, the 50 most recent private chats, the saved login, and the times it was logged in. The hub publishes that as `Event::HistoryRestored`, which `AppState::apply` puts in front of any newer lines. On the first login after start, the hub sends `Command::JoinRoom` for the stored rooms that aren't in `auto_join_rooms`; later the engine rejoins by itself.

Gaps come from the `server_links` table, one row per stretch of time logged in to the server, kept current by a heartbeat every 30 seconds. The time between two stretches is a `Gap` (`gaps_between` in `store/gaps.rs`): `DaemonDown` when `seekd` restarted in between, `ServerDisconnected` when it didn't. When a login ends a gap, the hub publishes `Event::GapRecorded`; `AppState.gaps` keeps the last 100, and the desktop app, the terminal app and the web UI draw them between the lines of a conversation (`with_gaps` in `slsk-model/src/chat_log.rs`, and a copy in `web/src/chat.ts`). Without a database the engine reports the gaps itself: from the last message the server sent to the next login. With one, the hub drops those and uses its own, which also cover restarts.

`Hello` carries `Capabilities { store }`. With it, the web UI sends `ClientMessage::Login { remember }` instead of `Command::Connect`, and `ClientMessage::LoadHistory` for older lines, which `Session` answers with `ServerMessage::History` to that front-end only. A `LoadHistory` page is the lines at or before a time, skipping the ones the front-end already has at that time, since private lines carry the server's clock in whole seconds and several can share one. Changes to the saved login skip the chat write queue, which drops writes when full: the latest change waits in a `watch` channel for a task that retries it until the database takes it, and the hub remembers who the saved login is for, so a logout or a `Command::Connect` as another user that arrives while the engine starts keeps `seekd` from logging in with the old one. The saved login is encrypted with AES-256-GCM (`store/crypto.rs`), with a key derived by HKDF-SHA256 from the secret key; other features can derive keys of their own with `Store::derive_key` and add tables with a migration of their own.

Every new field has a serde default, so the protocol version stays 1: older apps ignore the new messages and fields, and a newer app reads an older `seekd`'s `Hello` as having no store.

Tests: `seekd_comes_back_with_its_chat_rooms_and_login_after_a_restart`, `older_chat_pages_back_without_repeating_lines_that_share_a_time` and the others in `crates/slsk-daemon/tests/store.rs`. They need `SEEK_TEST_DATABASE_URL` pointing at a Postgres server they may create databases on, such as the `postgres` service in `compose.yaml`; without it they return early.

### MCP and OAuth

With `--mcp`, a database and `--public-url`, `seekd` serves MCP at `/mcp` for AI agents; [Hosting](hosting.md#connect-ai-agents) covers using it. `http::router` merges two routers: `oauth::routes` (`crates/slsk-daemon/src/oauth/`) and `mcp::routes` (`crates/slsk-daemon/src/mcp.rs`). Without `--mcp`, `/mcp`, `/oauth/*` and `/.well-known/*` answer 404 rather than the web UI.

`oauth` is an OAuth 2.1 authorization server whose issuer is the public URL. Apps register at `/oauth/register` (RFC 7591) as public clients without a secret; redirect URIs must be `https` or loopback `http` (`rules::check_redirect_uri`), and a loopback one may differ in its port at `/oauth/authorize` (RFC 8252). `/oauth/authorize` checks the client and redirect URI before anything else and only then sends errors back to the app, and only to an app someone approved once (anyone can register any redirect URI, so an unapproved one sees the error on `seekd`'s page); it requires PKCE S256, stores the request for ten minutes (at most 10 per app and 1000 in all, the oldest going first; unapproved apps are capped at 100 the same way) and redirects to the web UI's `/oauth/consent?request=ID`. The consent screen (`web/src/screens/ConsentScreen.tsx`) reads and answers it through `/api/oauth/requests/ID`, which needs the seekd access token like the other `/api` endpoints, and navigates to the redirect it gets back. Approving stores a code for 60 seconds; `/oauth/token` deletes it as it reads it, checks the client, redirect URI and verifier, and only then creates the grant with an access token (an hour) and a refresh token (30 days). Codes and tokens are random 32-byte values stored as SHA-256 hashes; refreshing marks the old refresh token used, and presenting a used one deletes the grant. The tables are in `migrations/20261221130000_oauth.sql`.

`mcp` uses `rmcp`'s streamable HTTP service in stateless mode with JSON answers. A middleware in front of it looks up the bearer token on every request, answers 401 with `WWW-Authenticate: Bearer resource_metadata=…` when there is none, and puts the grant's scopes in the request's extensions, where `list_tools` and `call_tool` read them; revoking a grant therefore takes effect on the next request. Each tool call stands alone, like a front-end that attaches for one question: `search` takes a search id range from `Hub::take_range`, collects `SearchResults` for its id from `Hub::events`, and a guard cancels the search and gives the range back however the call ends, also when the agent drops the request; `browse_user` and `user_info` send their command and wait for the answer on the same events. History reads go to `Store::history`, with the gaps from `AppState.gaps` between the line older than the page (or the start) and the line newer than it (or now), so a gap between pages shows on one of them. `Room.joined` is true only once the server confirmed a join and until the connection drops, so `join_room` and `send_room_message` treat a room restored from the database as not joined yet. `Hello` carries `Capabilities { mcp }`, which shows Connected apps in the web UI's settings.

Tests: `an_approved_app_uses_the_tools_its_scopes_allow_until_it_is_revoked` and `authorize_refuses_unknown_apps_without_redirecting_and_errors_go_back_to_known_ones` in `crates/slsk-daemon/tests/mcp.rs`, which need `SEEK_TEST_DATABASE_URL` like the store tests, and the unit tests in `oauth/rules.rs` for PKCE, redirect URIs and scopes.

### Lidarr

With `--lidarr-api-key`, `seekd` serves the parts of two APIs that Lidarr uses, at `/lidarr/newznab/api` and `/lidarr/sabnzbd/api` (`crates/slsk-daemon/src/lidarr/`); without it both answer 404. [Hosting](hosting.md#connect-lidarr) covers setting it up.

`newznab` turns an album search into one Soulseek search through `search::collect`, which MCP uses too. `matching::releases` groups the results by user and folder, with disc folders under the album's, and keeps the folders that are clearly the album: Lidarr can't check that, since every title carries the names it asked for. `quality` writes the quality in the words Lidarr's parser reads. A release's id and publish date come from a hash of its user, folder and title, because Lidarr's blocklist goes by title and exact date. `Hub` counts every search anyone starts (`search::Pace`); only Lidarr's wait for room.

The `.nzb` Lidarr fetches holds the user and the files as encoded JSON, and Lidarr hands it unchanged to `sabnzbd`, which makes it a job (`jobs.rs`). A job sends `Command::DownloadInto` for each file, into a folder named after the job's id, so no other download writes there and Lidarr can delete it as a whole. `Jobs::run` follows the engine's events and matches transfers to jobs by that folder, not by transfer id. Jobs are kept in `lidarr.json` in the data folder; once logged in after a restart, a job asks again for files no transfer is left for.

Tests: `crates/slsk-daemon/tests/lidarr.rs` sends the requests Lidarr sends to a `seekd` with a fake server and peer; the unit tests in `matching.rs`, `quality.rs` and `jobs.rs` cover the rules.

## Connection kinds

Seek keeps one connection to the server and opens three kinds of direct connection to peers. Every direct connection starts with a `PeerInit` or `PierceFirewall` message saying who is connecting and what for (`crates/slsk-proto/src/peer_init.rs`).

- The server connection carries `ToServer` and `FromServer` messages: login, chat, searches, and requests to reach peers.
- A `P` connection carries `PeerMessage`s: search results, browsing, user info and transfer negotiation. The engine keeps one per peer to send on.
- An `F` connection carries one file. It has no message framing: a token, an offset, then raw bytes.
- A `D` connection links us to our parent in the distributed network, which passes searches from other peers down to us.

Seek reaches a peer two ways at once (`engine/connect.rs`). It connects to the address the server gives for the peer and sends `PeerInit`. At the same time it sends `ToServer::ConnectToPeer`, and the server asks the peer to connect to us; the peer then opens with `PierceFirewall` and our token. The first connection to arrive wins. The other direction works the same: when a peer can't reach us, the server sends `FromServer::ConnectToPeerRequest` and `Engine::connect_back` connects to the peer with `PierceFirewall` and the peer's token. The protocol document describes this in [Modern Peer Connection Message Order](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#modern-peer-connection-message-order).

Whether the listening port can be reached is known in two ways. `Event::Port` is what the router said (`engine/port_mapping.rs`). `Event::PortCheck` is what Soulseek's website found when it connected back (`engine/port_check.rs`), and the front-ends show it first. The engine checks after a login, once the router has answered, and when the port or the mapping changes. If one of those finds the port closed, it asks once more after `port_recheck_delay`: in Kubernetes, traffic reaches a new pod only a moment after `seekd` has logged in. `Command::CheckPort` asks once. The two are separate because front-ends from before 1.3.2 can't read a `PortStatus` they don't know. A `seekd` from before 1.3.2 never sends a check, so the front-ends offer the button only once there has been one.

Connections other peers open come in on the listening port. `engine/listener.rs` reads the first message, and `Engine::incoming_connection` in `engine/peers.rs` hands the connection on by kind.

## A search

1. You type a query. The terminal app (`crates/slsk-tui/src/screens/search/mod.rs`) and the desktop app (`SeekApp::start_search`) both call `Client::search`, which picks a new `SearchId` and sends `Command::Search`, then call `AppState::start_search` with the same id.
2. `Engine::handle_command` passes it to `Engine::start_search` in `engine/search.rs`. That takes a fresh token, remembers which `SearchId` it belongs to, and sends [`ToServer::FileSearch`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#filesearch) with the token and query.
3. The server passes the query to other peers. Each peer with matches has to reach us. Either it connects to our listening port with `PeerInit`, or it can't, and the server sends us a `ConnectToPeerRequest` so that we connect to it with `PierceFirewall`.
4. The peer sends [`PeerMessage::SearchResponse`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#filesearchresponse) with our token. The `PeerConnection` task decodes it and sends it to the engine, where `Engine::handle_peer_event` and `Engine::peer_message` (`engine/peers.rs`) route it to `Engine::search_response_received`.
5. `search_response_received` drops results from peers you banned or ignored, caps the number of results per search, and sends `Event::SearchResults` with the `SearchId`.
6. Each front-end applies the event, and `AppState::apply` adds the results to the tab with that id.

Tests: `results_arrive_from_a_peer_that_connects_to_us` and `results_arrive_when_we_connect_back_through_the_server` in `crates/slsk-core/tests/search.rs`.

## A download

1. `Command::Download` names a peer and a `RemoteFile`. `Engine::download` (`engine/transfers/downloads.rs`) works out where the file will go (`download_destination` in `engine/transfers/local_path.rs`) and where the partial file lives (`incomplete_path`). It sends `Event::TransferUpdated` with the transfer queued, and asks the peer to queue the file with [`PeerMessage::QueueUpload`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#queueupload).
2. `Engine::send_to_peer` (`engine/peers.rs`) sends on the open `P` connection to that peer, or holds the message and opens one as described under [Connection kinds](#connection-kinds).
3. When an upload slot frees up, the peer offers the file with [`PeerMessage::TransferRequest`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#transferrequest). `Engine::transfer_message` (`engine/files.rs`) passes it to `Engine::download_offered`, which accepts with `PeerMessage::TransferResponse` and marks the transfer as connecting.
4. An `F` connection opens between us. Usually the peer connects to our listening port with `PeerInit`. If it can't reach us, the server passes its request on and `Engine::connect_back` opens the connection to the peer with `PierceFirewall`. Either way, the uploader sends its transfer token first. `Engine::incoming_file_connection` reads the 4-byte transfer token from it on a separate task, then `Engine::download_connection_ready` matches the token to the transfer and starts `receive_file` (`engine/transfers/file_stream.rs`).
5. `receive_file` opens the partial file in the incomplete folder and sends its length as the [file offset](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#fileoffset), so a download that stopped halfway continues from there. The peer sends the rest of the bytes. Progress goes back to the engine as `TransferNews`, which `Engine::handle_transfer_news` turns into `TransferUpdated` events.
6. After the last byte, `move_into_place` renames the partial file into the downloads folder. If the folders are on different disks it copies the file and deletes the partial one instead. If the name is taken, `free_name` picks `name (1).ext`.
7. `Engine::download_finished` marks the transfer completed. A failure puts the download back in the queue and asks the peer again after a pause, up to a retry limit. A download whose uploader can't be reached stays queued: Seek watches the peer and asks again when the server reports them online.

The download queue is written to `transfers.json` in the data folder (`engine/transfers/saving.rs`, `engine/transfers/persist.rs`), so downloads that were running come back queued after a restart.

Tests: `a_download_lands_in_the_users_folder`, `a_dropped_upload_is_queued_again_and_resumes`, `a_download_arrives_when_we_connect_to_the_uploader`, `an_unreachable_uploader_stays_queued_until_they_come_online` and `unfinished_downloads_resume_after_a_restart` in `crates/slsk-core/tests/downloads.rs`.

## Answering a search from another peer

1. Searches from other peers reach us three ways: from the server as `FromServer::SearchRequest`, from our distributed parent as a [`DistributedMessage::Search`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#distribsearch) on the `D` connection (`engine/distributed.rs`), or wrapped by the server in an [embedded message](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#embeddedmessage). All three end in `Engine::answer_search` (`engine/search.rs`).
2. `answer_search` ignores the search if we're offline, the searcher is us or is banned, the query is shorter than three characters, or we share nothing.
3. `Engine::with_index` (`engine/shares.rs`) runs `ShareIndex::search` (`crates/slsk-shares/src/index/search.rs`) on the blocking pool. It returns at most `DEFAULT_MAX_RESULTS` files, and nothing for a query that contains one of the phrases the server sent in `ExcludedSearchPhrases`.
4. If anything matched, the task returns `Background::SendToPeer` with a `PeerMessage::SearchResponse`, and the engine sends it with `send_to_peer`, connecting to the searcher the same way as for a download.

The index comes from `slsk-shares`. At start, `Engine::load_shares` builds a `ShareIndex` from the scan cache (`load_cache`), so searches get answers right away, then `Scanner::scan_with_cache` scans the folders again and the engine swaps in the new index. Peers see each shared folder under its own name, with a number added when two have the same name (`crates/slsk-shares/src/virtual_root.rs`). When a peer later asks for a file, `ShareIndex::resolve` maps the path back to the file on disk, and accepts only paths of files in the index.

Seek joins the distributed network as a leaf: it connects to one parent from the server's `PossibleParents` list and never accepts children of its own.

Tests: `searches_from_the_server_are_answered_with_our_files` in `crates/slsk-core/tests/shares.rs`, and `we_join_the_first_reachable_parent_and_answer_its_searches`, `searches_embedded_by_the_server_are_answered` and `we_take_no_children` in `crates/slsk-core/tests/distributed.rs`.

## Browsing and notifications

### Browsing a peer

1. `Command::BrowseUser` reaches `Engine::browse_user` (`engine/browse.rs`). Logged out, it answers `Event::BrowseFailed` with "Not logged in to the server" at once. A browse of a user already being browsed joins that one, so an app asking again doesn't start over. Otherwise it starts the request timer (`peer_request_timeout`, two minutes) and calls `Engine::send_request` (`engine/peers.rs`), which sends [`GetSharedFileList`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#peer-code-4) on the open `P` connection, or opens one as described under [Connection kinds](#connection-kinds). `PendingRequests` (`engine/requests.rs`) remembers which connection the request went out on.
2. Reaching the peer can fail both ways. When neither the direct connection nor the peer's connection back works, the reason is "Neither of you could reach the other: check that your listening port is reachable", with the reason the port failed when Seek couldn't listen at all. A direct connection whose address turns out to be our own listener (a `PeerInit` with our own name arrives from the same address) fails with "Their address leads back to this Seek", instead of showing our own shares as theirs.
3. The peer answers with [`SharedFileList`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#peer-code-5). `PeerConnection` reads it only when we asked that user (`ExpectedLists`), and lets it be up to `max_file_list_len` (256 MiB) on the wire where other messages stop at 64 MiB. `slsk-proto` inflates it up to `MAX_FILE_LIST_INFLATED_LEN` (512 MiB), with at most a million folders and five million files. Nicotine+ reads share lists of up to 448 MiB compressed.
4. If the connection closes first, the browse fails at once with the reason: "The connection closed before the list arrived: …", or "Their share list is too large for Seek to read" for a list over the limits. A request sent on a connection that was already open is sent again once on a new connection when that connection closes before anything came back, or when it had been quiet for `stale_request_timeout` (20 seconds) and stays silent that long after the request. Bytes count as an answer, so a large list still arriving isn't cut off.

`seekd` sends a browse's outcome only to the app that asked, over the connection it asked on. An app that reconnects asks again for the browses it still shows as loading, once: `PendingBrowses` in `crates/slsk-model/src/pending_browses.rs` does this for the apps through `slsk-remote`, and `web/src/api/browses.ts` for the web UI. Both give up on a browse with no outcome after 130 seconds, a little over the engine's own timeout, or when the connection drops a second time. `slsk-remote` accepts messages of up to `MAX_SERVER_MESSAGE_LEN` (1 GiB) from seekd, which sends each message as one frame. The apps don't learn when a browse tab is closed, so a closed tab that never got an answer can come back with the outcome after a reconnect.

Tests: `browsing_connects_directly_when_the_peer_is_reachable`, `a_connection_closing_under_a_browse_fails_it_with_the_reason`, `a_browse_on_a_quiet_connection_that_died_is_sent_again_on_a_new_one`, `browsing_an_address_that_leads_back_to_us_fails_with_that_reason` and `a_peer_neither_side_can_reach_is_blamed_on_our_listening_port` in `crates/slsk-core/tests/browse.rs`; `a_browse_under_way_is_asked_for_again_after_a_reconnect` in `crates/slsk-remote/src/client.rs`; `web/src/api/socket.test.ts`.

### Being browsed

When a peer asks for our share list (`PeerMessage::GetSharedFileList`) or one folder (`FolderContentsRequest`), `share_list_requested` and `folder_contents_requested` in `engine/browse.rs` first check `may_browse`: banned peers never may, and `shares.browsable_by` in the settings lets everyone, only buddies (`users.buddies`) or nobody. A peer who may not gets an empty share list, and their folder requests go unanswered, as for banned peers. Either way the engine sends `Event::SharesBrowsed { username, allowed, folder }`, at most once per peer per `EngineConfig::browse_report_interval` (a minute), so one browse session of many folder requests is one event.

The share list is built on the blocking pool, one build at a time, and kept until the index changes. A request that arrives before the shares have loaded for the first time waits for them, up to `first_share_load_wait` (a minute), rather than getting an empty list. If a build fails, the peers waiting get an empty list, since a connection owed a list ignores further requests for one. The engine logs a warning when its own list is larger than Seek reads.

### Chat messages with a meaning of their own

Seek stores and passes on every chat line as the text it came as. `ChatContent::read` (`crates/slsk-model/src/chat_content.rs`) works out what a line says when it is shown, so old lines read well too: `/me` actions, and the messages SoulSync packs as `!SS1!` followed by base64 of zlib-compressed JSON. Anyone in a room can send those, so it limits the packed and unpacked size and each field, and calls whatever it can't read `Unsupported`. SoulSync also runs its games, polls and jukebox through these messages. What a person did there, such as starting a game, is an `Activity`; what only the apps need, such as greetings and moves, is `Hidden`, which leaves them out of the log, the unread count and notifications. `ChatLine` adds the result to its JSON as `content`, so the web UI has no decoder of its own.

Emoji come from `crates/slsk-model/src/emoji.rs`, behind the `emoji` feature so the phone apps don't carry them: the nine Unicode groups up to version 15.1, their GitHub names (`:smile:`) and the search. The front-ends put the character itself in the message and turn any `:name:` left into its emoji before they send it (`replace_codes`), so the engine and other clients never see a name. The web UI has its own list, `web/src/emoji.json`, and a copy of the search in `web/src/emoji.ts`. `crates/slsk-model/tests/web_emoji.rs` fails when the list or what searches find differs; after a change, run it with `UPDATE_WEB_FIXTURE=1 cargo test -p slsk-model --features emoji --test web_emoji`. The desktop app keeps the recently used ones in `emoji.toml` in the config folder, the web UI in the browser's storage.

### User info

`Command::GetUserInfo` ends in `Event::UserInfo` or `Event::UserInfoFailed`. A failure goes in `AppState::user_info_failures` for the user card and isn't a notice, since many users never answer. Status and stats show before that: `AppState::known_user` takes them from the server's answer to `Command::WatchUser`, or from the member list of a room both are in. The desktop app decodes profile pictures off the main thread with limits on their size (`crates/slsk-gui/src/model/picture.rs`). The web UI gives the browser only files that start like a PNG, JPEG, GIF, BMP or WebP.

### Notifications

Which events notify is decided in one place, `alert_for` in `crates/slsk-model/src/alert.rs`. It takes the state before the event, because a finished download is a change from an unfinished one, and returns an `Alert` with a title, a body and an `AlertTarget`: a private chat, a room, the transfers or a browse. It honours the `notifications` settings and never notifies for snapshots, restored history or our own lines. Downloads notify once per folder when the last file from that peer finishes, uploads once per peer until their uploads finish, so neither floods. The web UI keeps a copy in `web/src/notifications.ts`, and the golden fixture holds the alert each step calls for, so the copies agree.

Whether an alert is shown depends on what is on screen, which only a front-end knows:

- The desktop app (`SeekApp::alert` in `crates/slsk-gui/src/app.rs`) shows it unless its window is active and showing the target, through `crates/slsk-gui/src/notifier.rs` and `notify-rust`. On macOS and Linux a thread waits for a click, which opens the target; at most eight wait at a time.
- The terminal app (`App::alert` in `crates/slsk-tui/src/app.rs`) puts it in the notice line unless the target is on screen in a focused terminal (crossterm reports focus changes), and queues the bell or an OSC 9 or 777 sequence (`crates/slsk-tui/src/alerts.rs`), which the main loop writes after the next frame. Control characters in the text become spaces, since usernames and chat lines come from other peers.
- The web UI (`web/src/push.ts`) shows it through the service worker's `showNotification` unless the page is visible on the target's URL.
- `seekd`'s hub computes the alert in `Hub::publish` and passes it on a channel to `Push::run` (`crates/slsk-daemon/src/push.rs`), which sends it as web push to every subscribed browser, but only while no web UI tab is attached: a WebSocket whose token came as a subprotocol, which only browsers send, counts as one (`Hub::attach_web`). `web-push-native` encrypts the payload (RFC 8291), `seekd` signs the VAPID JWT (RFC 8292) with `p256`, and `ureq` posts it from a blocking task. `web/public/sw.js` shows each push and focuses or opens the web UI at the payload's URL, which `AlertTarget::web_path` writes the way the router does.

Tests: `a_browse_session_is_reported_once_until_the_interval_passes`, `only_buddies_see_our_files_when_shares_are_for_buddies` and `nobody_sees_our_files_when_browsing_is_off_until_it_is_on_again` in `crates/slsk-core/tests/browse.rs`; the unit tests in `alert.rs`, `push.rs`, `crates/slsk-tui/src/alerts.rs` and `hub.rs`; `web/src/notifications.test.ts`.

## Tests

Unit tests sit next to the code they test, in `#[cfg(test)]` modules. Tests that need more than one module:

| Crate | Where | What |
|---|---|---|
| `slsk-proto` | `tests/server_roundtrip.rs`, `tests/peer_roundtrip.rs` | Messages encode and decode back to themselves (`proptest`), and golden-byte checks for chosen messages. |
| `slsk-shares` | `tests/cached_scan.rs` | Scanning folders on disk and reusing the cache. |
| `slsk-core` | `tests/*.rs`, one file per feature | A real engine on loopback against a fake server and fake peers. |
| `slsk-tui` | `tests/*.rs`, `tests/snapshots/` | Screens drawn on ratatui's `TestBackend` and compared with `insta` snapshots. |
| `slsk-gui` | `src/ui_tests.rs` | The root view driven through GPUI's `TestAppContext`. |
| `slsk-daemon` | `tests/attach.rs` | A real `seekd` against the fake server, with apps attached over the WebSocket. |
| `slsk-daemon` | `tests/metrics.rs` | What `/metrics` counts while a real `seekd` chats, downloads and is searched. |
| `slsk-daemon` | `tests/store.rs` | The Postgres store, and a `seekd` restarting with it. Runs only with `SEEK_TEST_DATABASE_URL` set. |
| `web/` | `src/api/reducer.test.ts` | The TypeScript reducer replays the golden fixture (`npm test`). |
| `web/` | `src/emoji.test.ts` | The TypeScript emoji search finds what the Rust one does, and `:name:` is recognised in the same places. |
| `web/` | `src/notifications.test.ts` | The TypeScript `alertFor` calls for the golden fixture's alerts, and mentions match whole names only. |
| `web/` | `src/router.test.ts` | Every URL the web UI writes reads back as the same page, including names with `/`, `#`, `%`, spaces and dots. |

The `slsk-core` tests share `crates/slsk-core/tests/support/`. `FakeServer` (`fake_server.rs`) accepts the engine's server connection on a loopback port and lets a test read what the engine sends and script the replies. `FakePeer` (`fake_peer.rs`) connects to the engine's listening port or accepts the engine's connections. `TestClient` (`mod.rs`) starts a real engine in a temporary folder with short timeouts and port mapping off. The fakes use the `slsk-proto` types, so they speak exactly the messages the engine does.

The front-end tests use `Client::detached`, a `Client` with no engine behind it. A test reads the commands the UI sends and feeds it events by hand.

To run one crate's tests, or one test file:

```sh
cargo test -p slsk-tui
cargo test -p slsk-core --test search
```

```
test failing_to_connect_back_is_reported_to_the_server ... ok
test results_per_search_are_capped ... ok
test banned_and_ignored_users_results_are_dropped ... ok
test late_results_for_a_cancelled_search_are_dropped ... ok
test searching_offline_warns_instead ... ok
test results_arrive_from_a_peer_that_connects_to_us ... ok
test results_arrive_when_we_connect_back_through_the_server ... ok

test result: ok. 7 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.03s
```

The checks to run before a commit are in [Contributing](contributing.md).
