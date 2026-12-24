# Connect to a hosted seekd from the apps: design

Status: approved and built.

## Intent

The user runs `seekd` on Kubernetes with its web UI, and wants the desktop app to attach to it as easily as a browser does: type the address and access token, or open the web UI's pairing code and have the app find it on screen.

Attaching already works (`slsk_remote::connect`, `Launch`, `servers.toml`, tokens in the keychain). What's missing is a way in:

- The desktop app only takes a pasted `seek://pair` link, under Settings → Servers.
- Settings can't be opened before the first Soulseek login, in either app. A fresh install has to log in on this computer first, which closes the hosted session when it's the same account.
- A `seek://` link that arrives before login is saved, but its notice isn't visible.
- `seek://` links open the app on macOS only. On Windows and Linux nothing registers the scheme, and a link passed as an argument (`Launch::Pair`) switches without asking.

## Goals

- From a fresh install, reach a hosted `seekd` without logging in to Soulseek on this computer.
- Three ways in on the desktop: address and access token, a QR code anywhere on screen, and an "Open in Seek" button in the web UI.
- Wrong address or token shows an error in the form, before anything is saved or restarted.

## Non-goals

- Using two servers at once, or switching without restarting the app.
- Scanning from the terminal app, or with a camera.
- Signing Seek with an Apple developer certificate.
- Changes to the pairing link format, the WebSocket protocol, or Seek Remote on phones.

## Must not happen

- Seek attaches to a server because of a QR code or link alone. A stranger's `seekd` would receive the Soulseek password at the next login, so a person always confirms, with the address in view.
- Seek captures the screen when the Connect screen isn't open, or keeps, logs or sends a captured image.
- An access token goes over unencrypted `ws://` to a public host because the user left out `https://`.
- Seek fails to start on Linux because a capture library is missing.

## Approaches

**What to offer** (the user picked the first):

1. Scan plus an "Open in Seek" button. The button needs no permission; the scan needs one on macOS.
2. Scan only. Less work, but the only quick way in needs a macOS permission.
3. Button only. Smallest, but no detection.

**How to capture the screen** (the builder's call, not the user's):

1. **Chosen: CoreGraphics on macOS, `xcap` on Windows, own code on Linux** (`x11rb` on X11, the screenshot portal through `ashpd` on Wayland; both are in `Cargo.lock` already). One more code path, but no new library to install on Linux.
2. `xcap` everywhere. Least code, but it links PipeWire on Linux, so Seek wouldn't start without it.
3. GPUI's `screen-capture` feature. Same toolkit, but it isn't implemented on Wayland, streams video where stills are enough, and also brings in `scap` on Linux.

QR codes are read with `rqrr` (pure Rust).

## Design

### Connect screen (desktop app)

A "Connect to a server" view, opened from a link on the login card and from an "Add a server" button in Settings → Servers. It works before and after login.

```
┌──────────────────────────────────────────────┐
│            Connect to a server               │
│  Use Seek on a computer or server that runs  │
│  seekd.                                      │
│                                              │
│  Address       [ https://seek.example.com  ] │
│  Access token  [ ••••••••••••••            ] │
│                                  [ Connect ] │
│  ─────────────────── or ───────────────────  │
│  ◉ Looking for a pairing code on screen…     │
│    In the web UI: Settings → Pair a device   │
│                                              │
│  ──────────────── saved ───────────────────  │
│  Home   wss://seek.example.com    [ Switch ] │
│                                              │
│  Back                                        │
└──────────────────────────────────────────────┘
```

When a code is found, or a `seek://` link arrives, the view shows this instead of the form:

```
│  Found Home                                  │
│  wss://seek.example.com                      │
│  Connect only if this is your server. It     │
│  will handle your Soulseek login.            │
│                       [ Not this one ] [ Connect ] │
```

- Connect tries `slsk_remote::connect` off the UI thread, with the button showing "Connecting…". On success it closes that test connection, saves the server and calls the existing `switch_server`, which restarts Seek attached to it. On failure the error shows in the view and nothing is saved.
- "Not this one" goes back to the form, and that link is ignored until the view is closed. For a link the OS opened Seek with, it closes the view.
- Pasting a `seek://pair` link into Address works too, and shows the same confirmation. It replaces the paste field in Settings → Servers.
- A server that's already saved is updated, not duplicated (`Servers::add` does this).
- Saved servers are listed with a Switch button, so going back to one before login needs no token or code. The list is left out when there are none.
- The login card names the server Seek is attached to, when it isn't this computer, with a way to go back to this computer.
- When the saved server can't be reached at start, Seek still falls back to this computer, as today. The login card then shows that notice, which it doesn't now, with a "Try again" button that switches to the server again. Without it, the user could log in here by mistake and close the hosted session. `Launched` gets the server that couldn't be reached.

### Addresses

A new function beside `websocket_url` in `slsk-model/src/pairing.rs` handles typed addresses. `websocket_url` keeps its behaviour, since `seekd` and Seek Remote use it.

- `https://` and `http://` are respected. The path is dropped, so an address copied from the browser (`https://seek.example.com/settings`) works.
- `ws://` and `wss://` URLs are kept as they are.
- Without a scheme: `ws://` for loopback and private IP addresses, `localhost`, `.local` names and names without a dot; `wss://` for everything else.

### Finding the code on screen

- A module in `slsk-gui` captures every display and reads QR codes on a background thread. Only text that `PairingLink::parse` accepts counts; other codes are ignored.
- On macOS, Windows and X11 it looks about once a second while the view is open and no code is showing. It stops when the view closes, a code is found, or Seek quits. Captures never overlap.
- Several different pairing codes on screen: the first one found is offered, and "Not this one" moves on to the next.
- **macOS:** without Screen Recording permission, the view shows a "Find code on screen" button with a line saying macOS will ask. Seek asks only on that click, never by itself. If the permission still isn't there, the view says to allow Seek in System Settings → Privacy & Security and reopen it, with a button that opens that page. Release builds are ad-hoc signed, so macOS probably asks again after an update; the docs say so.
- **Wayland:** the desktop asks before each capture, so there's a "Find code on screen" button that takes one picture, not a loop.
- If capture isn't available or fails, the scan section says so, and the form still works.

### "Open in Seek" in the web UI

- A link button next to "Copy link" under Pair a device, pointing at the pairing link already on the page. Under it: "Needs the Seek desktop app on this computer."
- The page can't tell whether an app opened, so it claims nothing.

### Opening `seek://` links

- **macOS:** the running app shows the confirmation. Unlike today, it saves nothing until the user confirms.
- **Windows and Linux:** the desktop app registers itself for `seek://` at start, for the current user only, and updates the entry when its path changed: `HKCU\Software\Classes\seek` on Windows, a `.desktop` file in `~/.local/share/applications` plus `xdg-mime` on Linux. A failure is logged and otherwise ignored. `--demo` and debug builds don't register.
- There the OS starts a second copy of Seek with the link as an argument. That copy opens just the confirmation, without starting an engine, so it works while another copy runs. Connect starts Seek attached to the server; cancelling quits. The first window stays open.
- `--pair LINK`, typed by a person, keeps switching without asking. Only a bare `seek://` argument gets the confirmation. The terminal app never gets links from the OS, so it treats both as today.
- On Windows and Linux the token is briefly visible in the process list to other users of that computer. The docs already warn about this for `--token`, and will for links.

### Terminal app

- The login screen gets a "Connect to a server" entry that opens an address and access token form with the same checks, and also accepts a pairing link in the address field. Settings → Servers → "Add a server…" opens the same form.
- Saved servers can be picked from the login screen, and it shows the notice about a server that couldn't be reached.
- No scanning.

### Shared code

Checking a server, saving it and choosing it is the same in both apps, so it goes in `slsk_core::remote` beside `launch`. Text for addresses and links stays in `slsk-model`.

## Testing

- Unit tests: typed addresses (public, private, IPv6, pasted page URLs, explicit schemes), and `seek://` arguments against `--pair`.
- QR reading: render a link with the `qrcode` crate into a larger image at 1x and 2x, and read it back; an image with an unrelated code finds nothing. Capture sits behind a trait so views can be tested with a made-up screen.
- Desktop view tests in `ui_tests.rs`: reachable before login; a found code needs a click; a wrong token shows an error and saves nothing; a saved server can be picked before login; an unreachable server shows its notice on the login card; closing the view stops capturing.
- Terminal snapshot and key tests for the new form.
- A test against a real in-process `seekd` for connecting with a right and a wrong token.
- By hand on macOS: permission refused, granted, and the web UI's code found in a browser window on each display. Windows, X11 and Wayland capture can't be tried on the development Mac; CI builds them, and the summary says they're untested on real desktops.

## Docs

Update `docs/hosting.md` (attaching, pairing, the macOS permission) and `docs/architecture.md` (the capture module, link registration).

## Left to the builder

Exact wording, spacing, the scan interval, image downscaling, module names, and whether the view is its own screen or a panel.
