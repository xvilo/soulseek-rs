# Hosting Seek

This page covers `seekd`, which runs the Seek engine without a window: on your own machine so the terminal and desktop apps can share one session, in a container, or on Kubernetes with the Helm chart. `seekd` serves a web UI, and the terminal and desktop apps can attach to it with `--remote`.

## How it fits together

`seekd` starts the same engine the apps start, and serves it over a WebSocket at `/api/ws` on its HTTP port. Every attached app, including the web UI in a browser, sees the same connection, transfers, rooms, private chats and settings. Search tabs and browsed shares belong to the app that opened them. Quitting an app leaves `seekd` and its downloads running. The [architecture page](architecture.md#seekd-and-attached-apps) describes the protocol. Appearance is a setting too, so a theme picked in the web UI also changes the attached apps. The web UI offers the built-in themes and those in `seekd`'s own themes folder; an app that doesn't have a custom theme in its own themes folder falls back to the default.

Every page in the web UI has its own URL, such as `/rooms/ROOM`, `/browse/USER` or `/search?q=QUERY`, so you can bookmark or share one; whoever opens it still needs the access token. Opening one before entering the access token or logging in to Soulseek shows that page afterwards. The [architecture page](architecture.md#seekd-and-attached-apps) lists them.

Every app has to send the **access token** `seekd` was started with. Use letters, digits, `-`, `_` and `.` only, since the browser sends it in a header that allows nothing else; `openssl rand -hex 24` makes a good one. Anyone with it can do anything the account can, so treat it like a password, and put `seekd` behind TLS (an ingress, or a reverse proxy) when it's reachable from outside your network.

## Run seekd on your own machine

```sh
cargo run --release -p slsk-daemon
```

```
INFO slsk_daemon: seekd listens on http://127.0.0.1:2280
INFO seekd: no token was set, so seekd made one up and wrote it to /Users/YOU/Library/Application Support/org.soulseek-rs.Seek/daemon.json
```

Open <http://127.0.0.1:2280>, paste the `token` from `daemon.json`, and log in. The token isn't logged, so it doesn't end up wherever your logs go. `seekd` uses the same data folder as the apps, so it finds your settings, shares and download queue.

While `seekd` runs, starting `slsk-tui` or `slsk-gui` attaches them to it instead of refusing to run, using the address and token in `daemon.json`.

You rarely need to start it yourself, though. When an app starts and finds no Seek running, it starts the `seekd` that came with it (next to its executable, inside `Seek.app` on macOS, or on `PATH`) in the background, without the web UI, and attaches to it. The next app attaches to the same one, which is how the terminal and desktop apps run side by side on one connection. Quitting the apps leaves `seekd` and its downloads running; it shows an icon in the menu bar (macOS) or notification area (Windows) that says who is logged in and how many transfers run, with "Open Seek" and "Quit Seek". Quitting it there saves the download queue and quits the apps attached to it. Linux has no icon, so there the apps run the engine themselves unless you start `seekd`; stop one with `seekd stop`. Its log is `seekd.log` in the data folder, and it ignores `SEEK_*` variables meant for a hosted `seekd`. Set `SEEK_IN_PROCESS=1` to have an app run the engine itself as before.

An app that runs its engine itself holds the data folder, and `seekd` then refuses to start:

```
ERROR seekd: another Seek already uses /Users/YOU/Library/Application Support/org.soulseek-rs.Seek
```

`seekd` only makes up a token when it listens on loopback. Listening anywhere else needs one:

```
ERROR seekd: seekd listens on 0.0.0.0:8080, which other machines can reach, so it needs a token: set SEEK_TOKEN or SEEK_TOKEN_FILE
```

## Attach an app to a seekd elsewhere

```sh
export SEEK_TOKEN=YOUR_TOKEN
slsk-tui --remote wss://seek.example.com/api/ws
slsk-gui --remote ws://192.168.1.20:8080/api/ws
```

`--token YOUR_TOKEN` works too, but other users on the machine can see command-line arguments in the process list, so prefer `SEEK_TOKEN`. If `seekd` can't be reached, the app says so and exits:

```
Seek could not start: could not attach to ws://127.0.0.1:2280/api/ws: could not reach seekd: IO error: Connection refused (os error 61)
```

Or pair it with a link instead of typing the address and token (see [Pair a device](#pair-a-device)):

```sh
slsk-tui --pair 'seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=YOUR_TOKEN'
```

Or do it inside the app, before or after logging in: choose "Connect to a server…" on the login screen, or add a server under Settings → Servers. Type the address you open the web UI at and the access token. An address without `ws://`, `wss://`, `http://` or `https://` uses TLS unless it's a local one. Seek saves the server only after it answered and took the token, then starts again attached to it.

The desktop app can also read the address and token from a pairing code on your screen. Open "Connect to a server…" in Seek, and in the web UI open Settings → General → Pair a device and show the code. Seek then asks whether to connect to that server. It looks at the screen about once a second, only while that view is open, and doesn't keep the pictures.

- **macOS** asks for permission to record the screen first. Allow Seek under System Settings → Privacy & Security → Screen & System Audio Recording, then quit Seek and open it again. macOS may ask again after an update.
- **Linux on Wayland** asks before each picture, so press "Find code on screen" while the code is showing.

Or press "Open in Seek" next to the code. That opens the `seek://` link with the desktop app on the same computer, which asks before it connects. On Windows and Linux, a released build of Seek has to have run once for the system to know it opens these links. There the link, with its access token, shows up in the process list for as long as that window is open, where other users on the machine can see it.

Connect only to a `seekd` you trust: it handles your Soulseek login.

Servers are saved with their names and addresses in `servers.toml` in the config folder and their access tokens in the keychain. Settings → Servers (in both apps) lists them next to "This computer", to switch to or forget. The apps open wherever they ran last. When that server can't be reached, they run on this computer and say so on the login screen. `--server NAME` picks a saved server from the command line and `--local` this computer.

To leave a server in the desktop app, press "Disconnect" under Settings → Account. Seek starts again on this computer, and the server keeps running. "Log … out of Soulseek" next to it is something else: it ends the server's own Soulseek session, for everyone who uses it.

If the connection drops later, the app shows a notice, keeps trying every few seconds, and catches up when it's back. Folder paths in an attached app are paths on the machine `seekd` runs on, so "open folder" buttons don't open anything locally.

## Pair a device

A pairing link holds `seekd`'s address and token, so an app can attach without anyone typing either. Seek Remote on a phone scans it as a QR code. Get one in the web UI under Settings → General → Pair a device (`/settings`), or on the machine `seekd` runs on:

```sh
seekd --public-url https://seek.example.com pair --name "Home"
```

```
█▀▀▀▀▀█ ▄▀▄ ▀▄█▀ █▀▀▀▀▀█
...
seek://pair?url=wss%3A%2F%2Fseek.example.com%2Fapi%2Fws&token=…&name=Home
```

`seekd pair` takes the token from `--token`, `SEEK_TOKEN` or `SEEK_TOKEN_FILE`, or else from the `seekd` running with the same data folder. The address is `--public-url` (`SEEK_PUBLIC_URL`): where other devices reach `seekd`, which behind an ingress or a proxy differs from `--listen`. Without it, the web UI's code uses the address the browser reached `seekd` at, and `seekd pair` uses the local address, which works only on that machine. The link carries the token, so share it like a password.

## Settings

Each flag has an environment variable; containers use the variables.

| Variable | Flag | What it does |
|---|---|---|
| `SEEK_HOME` | `--data-dir` | Keeps settings, the download queue and caches under this folder |
| `SEEK_HTTP_LISTEN` | `--listen` | Where the web UI and API listen. Default `127.0.0.1:2280`; the image uses `0.0.0.0:8080` |
| `SEEK_TOKEN`, `SEEK_TOKEN_FILE` | `--token`, `--token-file` | The access token, or a file holding it |
| `SEEK_USERNAME`, `SEEK_PASSWORD`, `SEEK_PASSWORD_FILE` | `--username`, `--password`, `--password-file` | Log in with this account at start. Without them, log in from the web UI |
| `SEEK_DOWNLOADS_DIR`, `SEEK_INCOMPLETE_DIR` | `--downloads-dir`, `--incomplete-dir` | Replace the download folders in the settings at every start |
| `SEEK_SHARES` | `--shares` | Replaces the shared folders at every start, separated by `:` (`;` on Windows) |
| `SEEK_LISTEN_PORT` | `--listen-port` | Replaces the port peers connect to at every start |
| `SEEK_PORT_MAPPING` | `--port-mapping` | `false` stops `seekd` from asking the router to forward the port |
| `SEEK_LOG_FORMAT` | `--log-format` | `text` or `json` |
| `SEEK_WEB` | `--no-web` | `false` (or `--no-web`) serves only the API the apps attach to, without the web UI |
| `SEEK_PUBLIC_URL` | `--public-url` | Where other devices reach `seekd`, such as `https://seek.example.com`, for pairing links |
| `SEEK_DATABASE_URL`, `SEEK_DATABASE_URL_FILE` | `--database-url`, `--database-url-file` | A Postgres database for chat, rooms and the saved login, or a file holding its URL. See [Keep chat in a database](#keep-chat-in-a-database) |
| `SEEK_SECRET_KEY`, `SEEK_SECRET_KEY_FILE` | `--secret-key`, `--secret-key-file` | The key the saved login is encrypted with, at least 16 characters. Needed with a database |
| `SEEK_MCP` | `--mcp` | Experimental. `true` serves an MCP endpoint for AI agents at `/mcp`. Needs a database, `SEEK_PUBLIC_URL` and the web UI. See [Connect AI agents](#connect-ai-agents) |
| `SEEK_LIDARR_API_KEY`, `SEEK_LIDARR_API_KEY_FILE` | `--lidarr-api-key`, `--lidarr-api-key-file` | Lets Lidarr search and download with this key, at least 16 characters, or a file holding it. See [Connect Lidarr](#connect-lidarr) |
| `SEEK_METRICS_LISTEN` | `--metrics-listen` | Serves statistics at `/metrics` on this address, such as `127.0.0.1:9090`, without a token. Off by default. See [Statistics](#statistics) |
| `RUST_LOG` | | Log filter, such as `info` or `slsk_core=debug` |

The overrides are written to `settings.toml`, so the web UI shows them, but the next start replaces them again.

`/healthz` answers `ok` while the process runs, and `/readyz` answers `ready` once the engine has loaded its settings.

## Notifications in the browser

The web UI shows the same notifications as the apps (see [Getting started](getting-started.md#notifications)). Each browser needs them turned on once: Settings → General → Notifications in this browser → "Turn on notifications", which asks the browser for permission. The page never asks by itself.

While a web UI tab is open, the page shows them itself, unless the tab is in front showing what they are about. When no web UI tab is attached to `seekd`, `seekd` sends them as web push instead, so they still arrive with the browser in the background or the tab closed; the browser itself has to be running, and on iOS the web UI has to be added to the home screen first. Clicking one focuses an open tab, or opens one, at the page it is about. While any tab is attached `seekd` sends no push, so a browser doesn't get the same notification twice, but another browser without a tab open doesn't get it either.

Browsers allow notifications only in a secure context: over `https`, or over `http` to `localhost` or `127.0.0.1`. On `http://192.168.1.20:8080` the button says so and stays off; put `seekd` behind a reverse proxy with TLS to use them from other machines.

`seekd` makes a VAPID key (RFC 8292) the first time it starts with the web UI, and keeps it with the browsers' subscriptions in `push.json` in its data folder, readable only by its user. Keep the file with your backups: with a new key, every browser has to turn notifications on again, which the web UI does by itself the next time it is opened. Push services that answer that a subscription is gone (404 or 410) lose it. The key names `SEEK_PUBLIC_URL` as the contact for the push services when it is `https`, and the project's page otherwise. Pushes are encrypted for each browser (RFC 8291), so the push service can't read them. Subscriptions stay in the file with or without a database.

The web UI's endpoints for this are `GET /api/push/key`, `POST /api/push/subscribe` and `POST /api/push/unsubscribe`, which need the access token like the rest of `/api`. A subscription's endpoint must be `https`. A `seekd` without the web UI (`--no-web`) sends no push.

## Keep chat in a database

Without a database, `seekd` keeps chat in memory, like the apps: the last 1000 lines per room or private chat, gone after a restart, and you log in again after each restart unless `SEEK_USERNAME` is set. Give it a Postgres database and it keeps:

- every room and private chat line, so the apps and the web UI show the last 200 lines of each after a restart, and the web UI loads older ones with "Load older messages";
- the rooms it is in, which it joins again after a restart;
- when it ran and when it was logged in to the Soulseek server, so conversations show "Seek was offline from … to …; messages may be missing" where it couldn't hear them;
- the Soulseek login, when you tick "Remember on this server" on the login screen (on by default). It is saved once the login succeeds, encrypted with AES-256-GCM under a key derived from the secret key, and used at the next start. `SEEK_USERNAME` and `SEEK_PASSWORD` still win over it. Logging out, from any app, forgets it, and so does logging in as another user from any app, or from the web UI with the box unticked.

`seekd` creates and updates its tables itself at start. It needs a secret key too, and refuses to start without one rather than store the password unencrypted:

```
ERROR seekd: a database needs a secret key to encrypt the saved login with: set SEEK_SECRET_KEY or SEEK_SECRET_KEY_FILE
```

`openssl rand -hex 32` makes a good key. Keep it with your backups: with a different key `seekd` can't read the saved login back, and you log in again to save it anew. Chat and rooms don't depend on the key.

```sh
seekd --database-url postgres://seek:seek@127.0.0.1:5432/seek --secret-key "$(openssl rand -hex 32)"
```

```
INFO slsk_daemon: keeping chat and rooms in the database
INFO slsk_daemon: seekd listens on http://127.0.0.1:2280
```

If the database can't be reached at start, `seekd` exits with the error, and Docker or Kubernetes start it again. Once running, a database that goes away costs only the lines written meanwhile: `seekd` logs each failed write and carries on. Saving or forgetting the login is tried again until the database is back. When the URL has no user or password, `seekd` takes them from the `PGUSER` and `PGPASSWORD` variables, as `psql` does; the same goes for `PGHOST`, `PGPORT` and `PGDATABASE`.

`compose.yaml` has a `postgres` service for trying this; start it with `docker compose --profile postgres up -d` and add `SEEK_DATABASE_URL=postgres://seek:seek@postgres/seek` and a `SEEK_SECRET_KEY` to `seek.env`.

## Connect AI agents

**Experimental.** The tools, scopes and OAuth flow may still change between releases, and it has only been tried with hand-written requests, not yet with every MCP client.

`seekd --mcp` serves an [MCP](https://modelcontextprotocol.io) endpoint at `/mcp`, so an AI agent such as Claude Code can search, browse, read and send chat, and download through Seek. It is off by default and needs:

- a database (`SEEK_DATABASE_URL`), which keeps the apps you approved and their tokens;
- `SEEK_PUBLIC_URL`, the address apps reach `seekd` at, such as `https://seek.example.com`. It must be `https`, or `http` to `127.0.0.1`, `[::1]` or `localhost` for trying it on your own machine. Apps are sent back to addresses under it, so it must be the address your browser uses too;
- the web UI, which shows the consent screen.

`seekd` refuses to start with `--mcp` when one is missing:

```
ERROR seekd: --mcp needs --public-url, the https:// address apps reach seekd at, to send them back to
```

```sh
SEEK_MCP=true SEEK_PUBLIC_URL=http://127.0.0.1:22801 SEEK_HTTP_LISTEN=127.0.0.1:22801 \
  SEEK_DATABASE_URL=postgres://seek:seek@127.0.0.1:55432/seek SEEK_SECRET_KEY=0123456789abcdef0123456789 \
  SEEK_TOKEN=devtoken seekd
```

Add the endpoint to your agent, for example in Claude Code:

```sh
claude mcp add --transport http seek https://seek.example.com/mcp
```

The agent finds the rest by itself: `/mcp` answers `401` with a pointer to `/.well-known/oauth-protected-resource`, which names `seekd` as its own OAuth authorization server. The agent registers itself at `/oauth/register` without asking anyone, then opens your browser at `/oauth/authorize`, which sends it on to the web UI's consent screen at `/oauth/consent`. Enter the access token there if the browser doesn't have it yet. The screen shows the name the app gave itself, which nobody checks, so only approve an app you just connected, and where your browser goes afterwards.

Pick what the app may do:

| Scope | Tools |
|---|---|
| `read` (always granted) | `search`, `list_transfers`, `browse_user`, `user_info`, `list_rooms`, `list_joined_rooms`, `read_room_history`, `list_private_chats`, `read_private_history` |
| `chat` | `join_room`, `leave_room`, `send_room_message`, `send_private_message` |
| `download` | `download_file`, `download_folder`, `cancel_transfer` |

An app only sees, and can only call, the tools of the scopes you allowed. `chat` and `download` start ticked only when the app asked for them, and an app can't be given a scope it didn't ask for. Answers are kept short: a search waits up to 30 seconds and returns at most 100 results, free upload slots and short queues first; history reads return at most 200 lines, with the times Seek was offline noted. `list_joined_rooms` marks a room `joined: false` while Seek is joining it again after a restart or a lost connection; until then it can be read but not written to, and `join_room` joins it.

Access tokens last an hour and the app renews them with a refresh token, which works once and lasts 30 days. Using a refresh token a second time means someone copied it, and revokes the app. Settings, General, Connected apps lists each approved app with the scopes it has and when it was last used; Revoke ends its access from its next request. An app that registered but was never approved is removed after a day, and when 100 are waiting, the oldest make room for a new one. Each app can have 10 authorization requests waiting on the consent screen, and all apps together 1000; past that the oldest go. Until you approve an app once, an error in its authorization request shows on `seekd`'s own page instead of sending the browser to the app's address.

Redirect addresses must be `https`, or `http` to `127.0.0.1`, `[::1]` or `localhost` with any port, as agents on your own computer use. Custom schemes such as `cursor://` are refused: the consent screen sends the browser there from a page that holds the access token, and a scheme like `javascript:` would run in it.

## Connect Lidarr

[Lidarr](https://lidarr.audio) can search Soulseek for the albums you're missing and download them through `seekd`. Lidarr needs no plugin: `seekd` answers it as a Newznab indexer and a SABnzbd download client. This was tried with Lidarr 3.1.6.

Make a key and start `seekd` with it. Don't reuse the access token, since Lidarr puts this key in web addresses; `seekd` refuses to start if they are the same.

```sh
openssl rand -hex 32
```

In Lidarr, under Settings, Indexers, add a **Newznab** indexer:

| Field | Value |
|---|---|
| URL | `http://SEEKD_HOST:PORT/lidarr/newznab` |
| API Path | `/api` |
| API Key | the key |

Under Settings, Download Clients, add **SABnzbd**:

| Field | Value |
|---|---|
| Host, Port | where `seekd` listens |
| URL Base (advanced) | `/lidarr/sabnzbd` |
| API Key | the key |
| Category | `music` |

Lidarr has to see the downloads folder too. When it's at another path there, as in separate containers, add a Remote Path Mapping under Settings, Download Clients: the same host as above, the folder as `seekd` sees it, and the folder as Lidarr sees it.

Leave Usenet Retention under Settings, Indexers at 0. Soulseek files have no publish date, so `seekd` makes one up, and with a retention set Lidarr rejects them as too old.

What to expect:

- Lidarr finds albums when it searches for them. Soulseek has no list of new files, so its RSS sync finds nothing here.
- A folder is offered only when its name is the album's title, give or take the artist, the year, the format and words such as "Deluxe". A folder of bonus tracks or a range of years isn't the album. Compilations by Various Artists need "VA", "Various" or "Soundtrack" somewhere in the path. Albums in folders with other names aren't found; download those in Seek.
- Users with a free upload slot are offered, and only when there are none, the ten with the shortest queues.
- A search takes 15 seconds. `seekd` starts at most 30 in 220 seconds, everyone's together; above that Lidarr waits, and after a minute it skips the indexer for a while.
- Each album goes to its own folder in `lidarr` in the downloads folder, without covers and logs. Lidarr deletes that folder once it has imported the album.
- A download fails when a file fails, when you remove one in Seek, when you were already downloading one yourself, or when nothing arrives for 2 hours. The 2 hours stop counting while a file is paused or Seek is logged out. Lidarr then blocks that release and tries another.

## Statistics

`seekd` counts transfers, messages, connections and searches, and serves the counts in the Prometheus text format when you give it an address for them:

```sh
seekd --metrics-listen 127.0.0.1:9090
curl http://127.0.0.1:9090/metrics
```

```
# HELP seek_transferred_bytes_total Bytes of files moved, without the part a resumed transfer already had.
# TYPE seek_transferred_bytes_total counter
seek_transferred_bytes_total{direction="download"} 73400320
seek_transferred_bytes_total{direction="upload"} 0
```

Prometheus reads this, and so does an OpenTelemetry collector with the `prometheus` receiver. `seekd` doesn't push anything itself:

```yaml
receivers:
  prometheus/seek:
    config:
      scrape_configs:
        - job_name: seek
          scrape_interval: 30s
          static_configs:
            - targets: ["127.0.0.1:9090"]
```

There's no token on this address, so keep it off the internet. It holds no usernames, file names or messages. It does name the rooms `seekd` is in.

Totals start at 0 whenever `seekd` starts, which `rate()` and `increase()` allow for.

| Metric | Labels | What it is |
|---|---|---|
| `seek_logged_in` | | 1 while logged in to the Soulseek server |
| `seek_logins_total`, `seek_connections_lost_total` | | Logins, and times the connection to the server was lost |
| `seek_port_open` | | 1 when the last port check reached the listening port, 0 when it didn't. Missing until a check finishes |
| `seek_transfers` | `direction`, `state` | Transfers in the list |
| `seek_transfers_finished_total` | `direction`, `result` | Transfers that completed or failed |
| `seek_transferred_bytes_total` | `direction` | Bytes of files moved |
| `seek_transfer_remaining_bytes` | `direction` | What unfinished transfers have left |
| `seek_room_messages_total` | `room`, `direction` | Messages in chat rooms |
| `seek_private_messages_total` | `direction` | Private messages |
| `seek_room_members` | `room` | Users in each room `seekd` is in |
| `seek_searches_total` | `source` | Searches sent, by `app` (the web UI or an app), `mcp` or `lidarr` |
| `seek_search_results_total` | | Files found by those searches |
| `seek_searches_received_total`, `seek_searches_answered_total` | | Other users' searches, and those your shares had matches for |
| `seek_shared_folders`, `seek_shared_files` | | What you share |
| `seek_shares_browsed_total` | `allowed` | Times someone browsed your shares |
| `seek_peer_connections` | `kind` | Open connections: to a `peer`, or to the `parent` that passes on searches |
| `seek_peer_connections_opened_total` | `how` | Connections made: `incoming`, `direct`, or through the server (`indirect`, `connected_back`) |
| `seek_peers_unreachable_total` | | Times neither side could connect to the other |
| `seek_front_ends` | `kind` | `web` UI tabs and `app`s attached |
| `seek_mcp_calls_total` | `tool`, `result` | Tools AI agents used |
| `seek_build_info` | `version` | Always 1 |
| `process_start_time_seconds` | | When `seekd` started |

## Run the image with Docker

The image is `ghcr.io/xvilo/seek`. It runs as user 65532, keeps its data in `/data` and downloads to `/downloads`. To build it from this repo instead:

```sh
docker build -t seek .
```

Run it with a token, a folder for downloads, and a folder to share:

```sh
docker run -d --name seek \
  -p 8080:8080 -p 2234:2234 \
  -e SEEK_TOKEN=YOUR_TOKEN \
  -e SEEK_SHARES=/shares/music \
  -v seek-data:/data \
  -v seek-downloads:/downloads \
  -v "$HOME/Music:/shares/music:ro" \
  ghcr.io/xvilo/seek:latest
```

`seekd` runs as user 65532, so to download into a folder of your own instead of a volume, create the folder and give it to that user first (`sudo chown 65532:65532 downloads`), then mount it with `-v "$PWD/downloads:/downloads"`.

`compose.yaml` in the repo does the same with Docker Compose or Podman; it reads the token and account from `seek.env`.

Forward port 2234 on your router to the machine, as in [Getting started](getting-started.md). `seekd` doesn't ask the router itself inside a container, but it does check the port after it logs in, and again when you click "Check again" under Network in the web UI's Settings.

## Run it on Kubernetes

The chart is `oci://ghcr.io/xvilo/charts/seek`. It runs one pod: a Soulseek account can only be logged in once, so there's never a second replica. Write your values:

```yaml
auth:
  token: YOUR_TOKEN
  username: YOUR_NAME
  password: YOUR_PASSWORD
ingress:
  enabled: true
  className: nginx
  hosts:
    - host: seek.example.com
      paths: [{ path: /, pathType: Prefix }]
  tls:
    - secretName: seek-tls
      hosts: [seek.example.com]
shares:
  - name: music
    existingClaim: music
```

Then install:

```sh
helm install seek oci://ghcr.io/xvilo/charts/seek -n seek --create-namespace -f values.yaml
```

Set `http.publicUrl` if apps reach `seekd` at an address other than the first ingress host, and `http.web: false` to serve only the API.

To keep secrets out of the values file, create a secret with the keys `token`, `username` and `password`, and set `auth.existingSecret` to its name and `auth.existingSecretHasAccount: true`. `values.yaml` in `deploy/helm/seek/` lists every option.

The chart keeps two volumes, `data` (1 GiB) and `downloads` (50 GiB), and leaves them in place when you uninstall. Shares are mounted read-only from an existing claim or a host path.

### A database

`database.enabled: true` points `seekd` at a Postgres database (see [Keep chat in a database](#keep-chat-in-a-database)). The chart doesn't run Postgres itself; it reads the connection from a secret, as a Postgres operator writes it.

With [CloudNativePG](https://cloudnative-pg.io) installed, the chart can ask it for a cluster and use the `seek-db-app` secret the operator makes:

```yaml
database:
  enabled: true
  cnpg:
    enabled: true
    storage:
      size: 5Gi
```

which renders:

```yaml
kind: Cluster
metadata:
  name: seek-db
  annotations:
    helm.sh/resource-policy: keep
spec:
  instances: 1
  storage:
    size: 5Gi
  bootstrap:
    initdb:
      database: seek
      owner: seek
```

`seekd` restarts until the cluster accepts connections, usually a minute or two after the first install. `database.cnpg` also takes `instances`, `imageName`, `storage.storageClass`, `database` and `owner`. Uninstalling the chart leaves the cluster in place, as it does the volumes.

For a database you run another way, name its secret in `database.existingSecret`:

- **A secret with a URI**, as CloudNativePG and Crunchy PGO write them (key `uri`): nothing else to set. `database.uriKey` names another key.
- **Separate keys**, as Zalando's postgres-operator writes them (only `username` and `password`): set `database.keys.user` and `database.keys.password` to those keys, and give `database.host` (the cluster's service) and `database.dbname`. A secret that also has the host, port or database name can supply them through `database.keys.host`, `database.keys.port` and `database.keys.dbname`.

```yaml
database:
  enabled: true
  existingSecret: seek.seek-db.credentials.postgresql.acid.zalan.do
  keys:
    user: username
    password: password
  host: seek-db
  dbname: seek
```

The secret key lives in a secret too. Make one and name it in `appSecret.existingSecret` (with the key in `appSecret.key`, `secret-key` by default):

```sh
kubectl -n seek create secret generic seek-app --from-literal=secret-key="$(openssl rand -hex 32)"
```

Without it the chart makes `seek-app-secret` with a random key and keeps it across upgrades and uninstalls. It finds the existing one with Helm's `lookup`, which `helm template` and Argo CD don't run, so with those set `appSecret.existingSecret`, or every render makes a new key and the saved login is lost.

### MCP

`mcp.enabled: true` sets `SEEK_MCP=true` (see [Connect AI agents](#connect-ai-agents)). It needs `database.enabled`, an `https://` public URL (`http.publicUrl`, or an ingress host with `ingress.tls`, which the chart uses when `http.publicUrl` is empty) and `http.web`; `helm template` fails with the reason when one is missing:

```
Error: execution error at (seek/templates/deployment.yaml:67:16): mcp.enabled needs database.enabled: approved apps and their tokens live in the database
```

### Lidarr

`lidarr.enabled: true` lets Lidarr in (see [Connect Lidarr](#connect-lidarr)), with the key from the secret `lidarr.existingSecret`:

```sh
kubectl -n seek create secret generic seek-lidarr --from-literal=lidarr-api-key="$(openssl rand -hex 32)"
```

```yaml
lidarr:
  enabled: true
  existingSecret: seek-lidarr
```

In the same cluster Lidarr reaches `seekd` at the service, such as `seek.seek.svc.cluster.local` port 8080, so the key stays inside. Mount the same downloads volume in Lidarr and map `/downloads/` to where it is there.

### Statistics

`metrics.enabled: true` serves [statistics](#statistics) on port 9090 (`metrics.port`), with a cluster-only service of its own:

```yaml
metrics:
  enabled: true
```

Point the collector at `seek-metrics.seek.svc.cluster.local:9090`. For a Prometheus that finds services by their annotations, set those in `metrics.service.annotations`.

### Letting peers reach you

Peers connect to you on `peer.port` (2234). Seek only tells the Soulseek server a port number ([`SetWaitPort`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#setwaitport)); the server pairs it with the address your connection to the server comes from. Peers can reach you only if connections to that address and port end up at the pod.

- **`peer.service.type: LoadBalancer`** (the default) works when the load balancer's address is also the address the pod's traffic leaves from. That's the usual case at home with one public IP forwarded to the cluster, or with MetalLB on the node's address.
- **`peer.hostPort: true`** opens the port on the node the pod runs on. Use it when the cluster's traffic leaves from the node's address. Pin the pod to one node with `nodeSelector` so the router forward stays right.
- **`hostNetwork: true`** puts the pod on the node's network.

To check, open Settings in the web UI and click "Check again" under Network. `seekd` asks the port checker on Soulseek's website, which connects back to the address the pod's traffic leaves from. That request has to be allowed out: HTTPS to `www.slsknet.org`.

When neither you nor a peer can reach the other, browsing them fails with "Neither of you could reach the other: check that your listening port is reachable". If `seekd` can't listen on its port at all, it tells the server it has no port, so peers don't wait on it, and the reason says why the port failed.

## Upgrading and stopping

`seekd` saves the download queue when it's stopped. Docker and Kubernetes send `SIGTERM`, and `seekd` gets 30 seconds before it's killed, which is plenty. Downloads that were running are queued again after the restart, as in the apps.
