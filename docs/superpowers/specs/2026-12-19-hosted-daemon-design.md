# Hosted Seek: daemon, container image, Helm chart, web UI, remote TUI/GUI

## Context

Seek today runs the engine in-process inside the TUI or GUI (`Client::start`, `crates/slsk-core/src/client.rs`), guarded by a single-instance lock (`crates/slsk-config/src/instance.rs`). There is no way to run it headless, so it can't live on Kubernetes, and the TUI and GUI can't run at the same time against one session. Goal: a headless daemon (`seekd`) that owns the engine and serves it over a WebSocket API, shipped as an OCI image and Helm chart on GHCR, with a React web UI embedded in it, and the TUI/GUI able to attach to it (remote with `--remote`, or automatically to a local daemon). Main target: the user's own k8s cluster.

Decisions (from the user): React + TS (Vite) web UI; one PR with everything; shared bearer token auth; peer port via LoadBalancer Service by default.

Work happens in a new worktree (`git worktree add ../soulseek-rs-hosted -b hosted-daemon main`) because another agent uses the main checkout. Use `gh` as `xvilo`. PR at the end; self-review loop (`/code-review`-style pass, fix, repeat) until nothing major remains.

## Design

### 1. Wire API in `slsk-core` (serde)
- Add `Serialize/Deserialize` to `Command`, `Event` and every type they carry (`crates/slsk-core/src/api.rs`, `crates/slsk-proto/src/types.rs` types: `FileAttributes`, `FileEntry`, `SharedFolder`, `UserStats`, `UserStatus`), plus `AppState` and its parts (`crates/slsk-core/src/state.rs`). `Settings` already derives serde. `SystemTime` in `ChatLine` → serialize as unix millis via a small serde helper. `serde` is already a workspace dep; add it to `slsk-proto`.
- `Command::Connect` password must never be echoed in events/logs (already true; keep it).
- New module `crates/slsk-core/src/remote/` with the protocol enums:
  - `ClientMsg { Command(Command) }`
  - `ServerMsg { Hello { version, search_id_base: u32, state: Box<AppState> }, Event(Event) }`
- Search ids: `Client` gets `with_search_id_base` so each connected client allocates from its own range (`base = slot << 20`), avoiding collisions between TUI, GUI and web. Slots are reused when a connection closes, so a long-lived daemon never wraps.
- State model: **shared engine state, per-client view state.** Connection, transfers, rooms, private chats, users, room list, settings, notices are shared (daemon mirror, in the snapshot). Search tabs, browse tabs, user-info views and unread counts are per client, as they're started/closed by front-end methods, not events. The daemon strips `searches`/`browses`/`user_infos` from the snapshot and routes `SearchResults` only to the connection whose id range owns the search (others would drop them anyway). `BrowseResult`/`UserInfo` go to all; a client without that tab ignores them (check `AppState::apply` behaviour and make it ignore, not insert). This keeps the mirror bounded without new UI-only commands.
- TS types: `ts-rs` derive behind a `ts` feature; `cargo test -p slsk-core --features ts` exports to `web/src/api/generated/`. Committed; CI checks they're up to date. `u64` fields (`TransferId`, sizes) typed as `number` via `#[ts(type = "number")]` (sizes < 2^53).

### 2. Remote client (`slsk-core`, feature `remote`)
- `Client::connect_remote(url, token) -> Result<(Client, EventReceiver, AppState)>`: spawns a `slsk-remote` thread with its own tokio runtime (same shape as `Client::start_with`), runs a `tokio-tungstenite` WebSocket (with `rustls-tls-webpki-roots` so `wss://` through an ingress works), bridges the `mpsc` command channel → socket and socket → event channel. Returns the snapshot `AppState` for the front-end to seed from.
- On disconnect: emit `Event::Connection(Disconnected { reason: "Lost the connection to seekd" })` + Notice; reconnect with backoff and, on Hello, deliver a fresh snapshot via a new `Event::StateReplaced(Box<AppState>)` that `AppState::apply` handles by replacing itself (keeping local search tabs whose ids are in this client's range).
- `shutdown()` on a remote client closes the socket only; it never stops the daemon.

### 3. Daemon crate `crates/slsk-daemon` (binary `seekd`)
- Deps: `axum` (ws), `tokio`, `tower-http` (trace), `rust-embed` (web assets), `clap`, `tracing-subscriber` (JSON logs option).
- Startup: `Paths` from `--data-dir`/`SEEK_HOME` (`Paths::under`), else `Paths::platform()`. Takes `InstanceLock`. Applies env/flag overrides to settings on start (`SEEK_DOWNLOADS_DIR`, `SEEK_INCOMPLETE_DIR`, `SEEK_SHARES` (colon-separated), `SEEK_LISTEN_PORT`, `SEEK_PORT_MAPPING=false`) by sending `Command::UpdateSettings` after the first `SettingsChanged`.
- Login: if `SEEK_USERNAME` + `SEEK_PASSWORD` (or `SEEK_PASSWORD_FILE` for k8s secret mounts) are set, sends `Command::Connect` at start. Otherwise waits for a client to send `Connect`. Credentials: add `EnvStore`/`FileStore` alongside `KeychainStore` in `crates/slsk-config/src/credentials.rs` only if needed; the keychain is never touched in the daemon.
- Engine: `Client::start_with(paths, EngineConfig { listen_ip: 0.0.0.0, port_mapping: from flag })`.
- Hub task: owns the engine `EventReceiver` and a mirrored `AppState`; applies each event, then broadcasts via `tokio::sync::broadcast`. A lagging client gets a fresh snapshot (Hello) instead of dropped events.
- HTTP (`--listen 0.0.0.0:8080` / `SEEK_HTTP_LISTEN`):
  - `GET /api/ws` — WebSocket, auth via `Authorization: Bearer` or `?token=` (browsers can't set WS headers; web UI uses a `Sec-WebSocket-Protocol` token or query param). Constant-time compare.
  - `GET /healthz` (liveness), `GET /readyz` (engine started; settings received).
  - `GET /*` — embedded web UI (SPA fallback to `index.html`).
  - Rejects `Command::Shutdown` from clients (only SIGTERM stops it).
  - Sends WebSocket pings every 30 s so ingress idle timeouts don't drop clients; drops peers that miss pongs.
- Token: `SEEK_TOKEN`/`--token-file`; if none and binding non-loopback → refuse to start. On loopback with no token, generate one into `data_dir/daemon.json` (mode 0600) with `{ url, token, pid }`.
- SIGTERM/SIGINT → `client.shutdown(10s)` (saves download queue, releases port mapping), then exit. k8s `terminationGracePeriodSeconds: 30`.

### 4. TUI/GUI attach
- `crates/slsk-tui/src/main.rs` and `crates/slsk-gui/src/main.rs`: new `--remote <url>` (+ `SEEK_TOKEN`/`--token`). Shared helper in a small module (e.g. `slsk-core::remote::attach`) to decide: `--remote` given → connect remote; else try `InstanceLock`; if `AlreadyRunning` and `data_dir/daemon.json` exists and its daemon answers → attach to it (this is the "run TUI and GUI at once" mode: start `seekd` locally, both attach); else keep today's "already running" message.
- `App::new` / `Startup` take an initial `AppState` so they seed from the snapshot. Login screen still works remotely (sends `Connect` to the daemon). Keychain: remote mode uses `MemoryStore` so passwords aren't stored per front-end.
- Limitation (documented): a TUI/GUI started first with its in-process engine is not attachable; shared local mode needs `seekd` started first (e.g. a launchd/systemd user unit, documented). Auto-spawning `seekd` from front-ends is a follow-up.
- Features that touch the local filesystem (open downloads folder, picking share folders) are disabled/hidden when remote, since paths are on the daemon's host.

### 5. Web UI (`web/`, React + TS + Vite)
- pnpm, Vite, React 19, TypeScript strict, TanStack Router (or simple tabs), no heavy UI kit; CSS variables mirroring the default theme (`crates/slsk-config` theme). Follow the `frontend-design` skill for styling.
- `src/api/`: generated types (ts-rs), `SeekSocket` (reconnect, token from login screen stored in `localStorage`), and a TS reducer `applyEvent(state, event)` mirroring `AppState::apply`. To keep it honest, a golden test: Rust test writes `fixtures/events.json` + expected `state.json`; a Vitest test replays it through the TS reducer and compares.
- Screens (parity with TUI): Login/connection, Search (tabs, results table, download file/folder), Transfers (downloads/uploads, pause/resume/retry/remove/clear), Rooms, Private chat, Browse user, Settings (non-path settings; paths read-only when remote), notices as toasts.
- Build output `web/dist` embedded into `seekd` via `rust-embed` (feature `web`, default on; build without it when `web/dist` missing so `cargo test --workspace` doesn't need node). Dev: `pnpm dev` proxies `/api` to a local `seekd`.

### 6. Container image
- `Dockerfile` (multi-stage): `node:22-alpine` builds `web/`; `rust:1.100.1-bookworm` builds `slsk-daemon --features web --locked` (cache mounts, `cargo chef` optional); runtime `gcr.io/distroless/cc-debian12:nonroot`. Only builds `slsk-daemon`, so no GPUI system libs needed (verify `slsk-daemon` doesn't pull `gpui` — it doesn't depend on tui/gui).
- `ENV SEEK_HOME=/data`, `VOLUME /data /downloads /shares`, `EXPOSE 8080 2234`, `USER 65532`, `HEALTHCHECK` none (distroless; k8s probes instead).
- `.dockerignore` (target/, web/node_modules, .claude/).
- Keychain: `keyring` on Linux pulls `zbus-secret-service-keyring-store` (pure Rust zbus, no libdbus), so it links fine; still put `KeychainStore` behind a default `keychain` feature in `slsk-config` and build the daemon without it. Verify with `cargo tree -p slsk-daemon` and `ldd` on the built binary in the image stage.
- `compose.yaml` example for non-k8s users (docker/podman).

### 7. Helm chart `deploy/helm/seek/`
- `Chart.yaml` (version from tag), `values.yaml`, templates: Deployment (replicas fixed 1, `strategy: Recreate` — one Soulseek login, lock on PVC), Service `http` (ClusterIP 8080), Service `peer` (LoadBalancer default; `peer.service.type`, `annotations`, `loadBalancerIP`, `externalTrafficPolicy: Local`; NodePort/hostNetwork options documented), Ingress (optional, className, tls), PVCs for `data` and `downloads` (existingClaim support), extra volumes for shares (`shares: [{name, existingClaim|hostPath, mountPath}]`), Secret (username/password/token, or `existingSecret`), securityContext (nonroot, readOnlyRootFilesystem, fsGroup), probes on `/healthz` `/readyz`, resources, nodeSelector/tolerations/affinity, NOTES.txt.
- Container listen port == Service port (default 2234) so the port advertised to the Soulseek server matches; `SEEK_PORT_MAPPING=false`.
- **Caveat (verified):** the client only advertises a port (`ToServer::SetWaitPort`, `crates/slsk-proto/src/server.rs`); the server takes our IP from the source address of the server connection. So peers are sent to the pod's egress IP (usually the node's SNAT address), not the LB IP. LoadBalancer works only when egress and LB IP match (common on single-IP home setups / MetalLB on the node IP, or with an egress gateway). The chart documents this and offers `peer.hostPort` and `hostNetwork: true` as fallbacks. `/readyz` stays independent of it; the web UI shows `PortStatus` and the IP the server reports for us (from `GetPeerAddress` on our own name, if cheap) so the user can check.
- `helm lint` + `helm template` and `kubeconform` in CI.

### 8. CI / publishing
- `.github/workflows/ci.yml`: add `web` job (pnpm install, typecheck, lint, vitest, build, generated-types-up-to-date check), `helm` job (lint, template, kubeconform), `docker` job (build only, no push, on PR).
- New `.github/workflows/container.yml`: on push to main and `v*` tags: `docker/build-push-action` multi-arch (`linux/amd64`, `linux/arm64`, native arm runner or QEMU) → `ghcr.io/xvilo/seek` tags `latest`/`sha-…`/semver; `helm package` + `helm push oci://ghcr.io/xvilo/charts` on tags (main: `0.0.0-<sha>` dev version). `permissions: packages: write`.
- Release workflow builds `seekd` binaries too (linux/macos/windows) alongside existing tui/gui archives.

### 9. Docs
- `docs/hosting.md`: running `seekd` locally, Docker/compose, Helm install (`helm install seek oci://ghcr.io/xvilo/charts/seek -f values.yaml`), exposing the peer port, auth token, attaching TUI/GUI (`--remote`), the local shared-daemon mode. Update `docs/architecture.md` (new crate, remote path) and `README.md`. Docs must not read as AI-written (repo rule) — plain, short.

## Critical files
- Modify: `crates/slsk-core/src/{api.rs,state.rs,client.rs,lib.rs}`, `crates/slsk-proto/src/types.rs` (+Cargo.toml), `crates/slsk-tui/src/{main.rs,app.rs}`, `crates/slsk-gui/src/{main.rs,app.rs}`, `.github/workflows/{ci.yml,release.yml}`, `Cargo.toml` (workspace deps), `docs/architecture.md`, `README.md`.
- New: `crates/slsk-core/src/remote/`, `crates/slsk-daemon/`, `web/`, `Dockerfile`, `.dockerignore`, `compose.yaml`, `deploy/helm/seek/`, `.github/workflows/container.yml`, `docs/hosting.md`.
- Reuse: `Client::start_with` / `EngineConfig` (`engine/config.rs`), `AppState::apply`, `InstanceLock`, `Paths::under`, `PortMappingMode::Disabled`, test support `crates/slsk-core/tests/support/` (`FakeServer`, `TestClient`).

## Test support
`FakeServer`/`FakePeer`/`TestClient` live in `crates/slsk-core/tests/support/` and can't be imported elsewhere. Move them to a dev-only crate `crates/slsk-test-support` (publish = false), used as a dev-dependency by `slsk-core` and `slsk-daemon`; also give it a tiny `fake-server` bin so the Playwright smoke test can run `seekd` against it.

## Execution order
0. Commit this design to `docs/superpowers/specs/2026-12-19-hosted-daemon-design.md` (repo convention).
1. Worktree + branch. 2. serde on API + per-client state split + `StateReplaced` (tests); move test support. 3. remote protocol + remote client. 4. `slsk-daemon` (hub, ws, auth, env overrides, signals). 5. TUI/GUI attach. 6. web UI + ts-rs + golden reducer test. 7. Dockerfile/compose. 8. Helm chart. 9. CI + container workflow. 10. Docs. 11. `git fetch && git rebase origin/main` (the other agent touches `Cargo.toml`, `credentials.rs`, `slsk-gui/src/main.rs`), resolve, rerun checks. 12. Self-review loop (`code-review` at high effort, fix, re-run) until no major findings; rebase once more before pushing. 13. Commit in logical signed commits, push, `gh pr create` (as xvilo).

## Verification
- `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- New tests: serde roundtrip of every `Command`/`Event` variant (proptest where types already have strategies); daemon integration test in `crates/slsk-daemon/tests/` using `FakeServer`: start `seekd` in-process on loopback, connect two remote clients, check Hello snapshot, a search from one with distinct id ranges, events reaching both, wrong token rejected, `Shutdown` from a client refused, lagging client resynced.
- Remote client test: kill/restart daemon → client gets `Disconnected` then `StateReplaced`.
- Web: `pnpm typecheck && pnpm test && pnpm build`; golden reducer test passes; Playwright smoke against a local `seekd` + fake server (login screen → search tab shows results).
- Container: `docker build .` then `docker run -p 8080:8080 -p 2234:2234 -e SEEK_TOKEN=x ghcr…`, curl `/healthz`, open web UI, attach `slsk-tui --remote ws://localhost:8080/api/ws`.
- Helm: `helm lint`, `helm template | kubeconform`, and if a kind/minikube is available, `helm install` and check the pod becomes ready.
- Peer reachability: after login in the cluster, check which IP the server reports for our own username vs the LB IP; if they differ, switch the chart to hostPort/hostNetwork.
- Manual (user): deploy to their cluster with real credentials, confirm peers can download from shares (peer port reachable).
