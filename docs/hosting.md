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

Paired servers are saved: their names and addresses in `servers.toml` in the config folder, their tokens in the keychain. Settings → Servers (in both apps) lists them next to "This computer". Pick one to start Seek again attached to it, paste a pairing link to add one, or forget one. The apps open wherever they ran last, and fall back to this computer with a notice when that server can't be reached. `--server NAME` picks a saved server from the command line and `--local` this computer. On macOS, clicking a `seek://` link opens the desktop app, saves the server and shows it under Settings → Servers; it doesn't switch until you pick it, since a link from a stranger would point the app at their `seekd`. A saved server that can't be reached at start leaves the app running on this computer, with a notice.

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
| `RUST_LOG` | | Log filter, such as `info` or `slsk_core=debug` |

The overrides are written to `settings.toml`, so the web UI shows them, but the next start replaces them again.

`/healthz` answers `ok` while the process runs, and `/readyz` answers `ready` once the engine has loaded its settings.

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

Forward port 2234 on your router to the machine, as in [Getting started](getting-started.md). `seekd` doesn't ask the router itself inside a container.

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

### Letting peers reach you

Peers connect to you on `peer.port` (2234). Seek only tells the Soulseek server a port number ([`SetWaitPort`](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#setwaitport)); the server pairs it with the address your connection to the server comes from. Peers can reach you only if connections to that address and port end up at the pod.

- **`peer.service.type: LoadBalancer`** (the default) works when the load balancer's address is also the address the pod's traffic leaves from. That's the usual case at home with one public IP forwarded to the cluster, or with MetalLB on the node's address.
- **`peer.hostPort: true`** opens the port on the node the pod runs on. Use it when the cluster's traffic leaves from the node's address. Pin the pod to one node with `nodeSelector` so the router forward stays right.
- **`hostNetwork: true`** puts the pod on the node's network.

To check, find the address your cluster's traffic leaves from (`curl ifconfig.me` from a pod) and test that address and port with an open-port checker.

## Upgrading and stopping

`seekd` saves the download queue when it's stopped. Docker and Kubernetes send `SIGTERM`, and `seekd` gets 30 seconds before it's killed, which is plenty. Downloads that were running are queued again after the restart, as in the apps.
