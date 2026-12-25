# Getting started

This page covers downloading or building Seek on a Mac, logging in, letting other peers reach you, sharing a folder, and the terminal app's keys. macOS is the platform Seek is used on day to day. Seek logs in to the real Soulseek network; transfers are still being tried against real peers.

## Download a build

The [Latest build](https://github.com/xvilo/soulseek-rs/releases/tag/latest) holds both apps, built from the newest commit on `main`. On a Mac, download `seek-gui-latest-macos-universal.dmg` for the desktop app or `seek-tui-latest-macos-universal.tar.gz` for the terminal app. Both run on Apple silicon and Intel.

Seek is not signed or notarised, so macOS blocks it the first time you open it. Open the disk image, drag `Seek.app` to `/Applications`, then right-click it there and choose Open. Or clear the quarantine flag from the folder you copied it to:

```sh
xattr -dr com.apple.quarantine Seek.app
```

For the terminal app, unpack it and clear the flag in the folder you downloaded it to:

```sh
tar -xzf seek-tui-latest-macos-universal.tar.gz
xattr -dr com.apple.quarantine slsk-tui
./slsk-tui
```

The same release has Windows and Linux builds. They come from CI and haven't been tried by hand. To build Seek yourself instead, read on.

## Updates

A downloaded Seek checks GitHub for a newer release each time it starts and installs it in the background. The app you have open keeps running; the new version runs the next time you start Seek, and a notice says so.

- A build from a `v*` tag (such as `seek-tui-0.3.0-…`) moves to the next tagged release with a higher version, never to the Latest build.
- A Latest build moves to the newest Latest build.
- A build you made yourself with `cargo build` never checks.

The release workflow writes the repository it built from into the app, so a fork or a GitHub Enterprise copy checks its own releases.

The check waits at most three seconds. If GitHub or the network is down, Seek starts as usual and says nothing. Each download is checked against the release's `SHA256SUMS` before it replaces anything. On a Mac the whole `Seek.app` is replaced, so Seek needs to be able to write to the folder it's in; if it can't, a notice says so and the old version stays.

To turn the check off, switch off **Check for updates at start** in Settings (Account in the desktop app, Updates in the terminal app), or set `SEEK_NO_UPDATE=1` before starting Seek.

## Install the tools

Seek builds with the Xcode command line tools and Rust. Install the command line tools first. If they're already there, the command says so:

```sh
xcode-select --install
```

```
xcode-select: note: Command line tools are already installed. Use "Software Update" in System Settings or the softwareupdate command line interface to install updates
```

Then install `rustup` with the instructions on [rustup.rs](https://rustup.rs). You don't need to pick a Rust version: the repo pins one in `rust-toolchain.toml`, and `rustup` downloads it the first time you run `cargo` inside the repo. That first run prints something like:

```
info: syncing channel updates for 1.100.1-aarch64-apple-darwin
info: latest update on 2026-11-27 for version 1.100.1 (20ddd0171 2026-11-25)
info: downloading 6 components
```

## Get the code

```sh
git clone https://github.com/xvilo/soulseek-rs.git
cd soulseek-rs
```

## Run the terminal app

```sh
cargo run --release -p slsk-tui
```

The first build compiles every dependency, which takes a while. After that, `cargo run` starts the app in about a second. The app opens on a login form.

## Run the desktop app

```sh
cargo run --release -p slsk-gui
```

To look around without an account or a network connection, start it with `--demo`:

```sh
cargo run --release -p slsk-gui -- --demo
```

The demo answers searches, transfers and chat with made-up data. It writes nothing to disk and stores no password, so it can run next to a real session.

## Build Seek.app

`cargo-bundle` turns the desktop app into a macOS app bundle. Install it once:

```sh
cargo install cargo-bundle
```

Then build the bundle from the repo folder:

```sh
cargo bundle -p slsk-gui --release
```

The app lands in `target/release/bundle/osx/Seek.app`, with a disk image next to it in `target/release/bundle/dmg/Seek.dmg`. Drag `Seek.app` to `/Applications` if you want it there. The app is not signed or notarised.

This app runs the engine itself. The released one also holds `seekd`, which keeps Seek going when the window is closed. To add it, build `seekd` and put it in:

```sh
cargo build --release -p slsk-daemon
sh scripts/add-seekd-to-app.sh target/release/bundle/osx/Seek.app target/release/seekd
```

## Log in

To create an account, log in with the username and password you want. When the server doesn't know the name yet, it creates a user for it ([aioslsk's description of the server's login flow](https://aioslsk.readthedocs.io/en/stable/SOULSEEK.html#login)). If the name belongs to someone else, the login fails with "Wrong password": the protocol document's [Login Rejection Reasons](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#login-rejection-reasons) give `INVALIDPASS` as "Password for existing user is incorrect". Its [Login section](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#server-code-1) also notes that there is no way to reset a forgotten password, so write yours down.

Both apps can keep the password in the macOS keychain, as one entry per username under the service `org.soulseek-rs.Seek`. In the terminal app, tick "Remember password". It starts off unless a password for that name is already saved. In the desktop app, the "Remember password in the keychain" switch starts on. Logging in with the option off deletes any saved password for that name. Seek never writes the password to its settings file.

When Seek reads a saved password, macOS can ask whether the app may use that keychain item. A rebuilt binary counts as a different app to the keychain, so after you rebuild it can ask again.

If the same account logs in from another client, the server closes Seek's session. Seek says so and doesn't reconnect until you log in again.

## Let other peers reach you

Other peers connect to you on the listening port, TCP 2234 unless you change it in Settings. Two things can stop them.

The macOS firewall, if you've turned it on in System Settings, asks whether the app may accept incoming connections the first time it listens. Allow it.

Your router has to forward the port to your Mac. Seek asks the router to do that through UPnP or NAT-PMP when it starts. To turn this off, use "Port mapping (UPnP / NAT-PMP)" in the terminal app's Settings or "Open the port on my router" in the desktop app's.

After it logs in, Seek checks whether the port can be reached from the internet. It asks the [port checker on Soulseek's website](https://www.slsknet.org/porttest.php?port=2234), which connects back to your public address. Seek sends it only the port number. If the port is closed, Seek tries once more after 15 seconds before it says so. It checks again when you change the port or the port mapping. To check at any other time, for example after changing your router, select "Check the port" in the terminal app's Settings, or click "Check again" under Network in the desktop app's and the web UI's. The deck, the strip along the bottom of the apps, shows the result:

| Terminal app | Desktop app and web UI | Meaning |
|---|---|---|
| :2234 | Port: checking | Asking the router or the port checker |
| :2234 open | Port 2234 open | Other peers can reach you |
| :2234 closed | Port 2234 closed | The port checker couldn't connect to you |

When the port checker doesn't answer, the deck shows only what the router said:

| Terminal app | Desktop app and web UI | Meaning |
|---|---|---|
| :2234 open | Port 2234 open | The router forwarded the port |
| :2234 not mapped | Port not confirmed | Port mapping is off |
| :2234 closed | Port closed: REASON | Seek couldn't listen, or the router didn't map the port |

If your router doesn't support either protocol, forward TCP port 2234 to your Mac in the router's settings, turn port mapping off and check the port again.

Without a reachable port you can still search, and download from peers whose port is reachable. Two peers that both can't be reached never connect. A peer [connects directly and at the same time asks the server to have the other side connect back](https://nicotine-plus.org/doc/SLSKPROTOCOL.html#modern-peer-connection-message-order), and between two closed ports both attempts fail.

## Share a folder

Peers can browse your shares and download from them, and Seek answers other peers' searches from them.

In the terminal app, press F7 for Settings, select "Add a folder…" under Shares, press Enter, type the folder's path and press Enter again. `~` works for your home folder. In the desktop app, open Settings and click "Add folders…" under Shared folders to pick one or more folders.

By default everyone may browse your shares. "Who may browse" under Shares (both apps) can limit that to your buddies, or to nobody. Peers left out get an empty list, as banned peers do, but can still find your files by searching and download them one at a time; downloading a whole folder needs its listing, which they don't get.

Seek scans the folders straight away. When the scan finishes, the deck shows how many files you share. The terminal app shows it when the window is at least 120 columns wide. Seek scans again at every start, and keeps the last scan in `~/Library/Caches/org.soulseek-rs.Seek/shares.cache` so it can answer searches while the new scan runs. If a shared folder is on a disk that isn't plugged in, Seek warns you and leaves the folder out until it's back.

## Chat

In the desktop app and the web UI, click a name in a room or private chat to open that user's card. It shows their status, shared files, upload speed and slots, profile text and picture, and the rooms you are both in, with buttons to message them, browse their files, add them as a buddy, ignore them or ban them. The profile, slots and picture come from the user's own client. If it hasn't answered after 20 seconds the card says "Didn't answer", and fills in if the answer still comes.

Start a message with `/me` to write it as an action: `/me waves` shows as *bob waves*. Other clients that don't know `/me` show the text as you typed it.

To add an emoji, click the smiley at the right of the message box and pick one. You can search by name; hold Shift to pick more than one. Or type `:` and at least two letters of its name, such as `:hea`, and choose from the list with the arrow keys and Enter or Tab. Esc closes the list and keeps what you typed. A whole name between colons, such as `:heart:`, turns into the emoji by itself. In the terminal app that happens when you send the message. Others always get the real emoji, not its name.

SoulSync, another Soulseek app, packs some of its chat messages into text that starts with `!SS1!`. Seek shows what they say, including replies and reactions. When someone starts a game or a poll there, you see a line such as "started a game of Connect 4", but you can't join in from Seek. For a message it doesn't know, you see "Seek can't show this message"; in the desktop app and the web UI, click that to copy the original.

Where Seek was offline or lost its connection to the Soulseek server, the conversation says so: "Seek was offline from … to …; messages may be missing." Without a [database](hosting.md#keep-chat-in-a-database), chat is gone after a restart, so you see this only for connections lost since Seek or `seekd` started.

## Notifications

Seek notifies you when:

- someone sends you a private message;
- someone says your username in a room: the name on its own, in any case, so `bob` doesn't match `bobby`;
- someone browses your shares, at most once a minute per peer, also when your setting kept them out;
- one of your downloads finishes or fails, once per folder when its last file from that peer is done;
- someone queues a file to download from you, once until their uploads are done. This one is off by default, since a busy share would notify all day.

Turn each on or off under Settings → Notifications in the desktop app, or under Notifications in the terminal app's settings. Seek doesn't notify about what you're already looking at, such as a message in the conversation that's open in the window in front.

The desktop app shows them in Notification Center (macOS), as toasts (Windows) or through the desktop's notification service (Linux). Clicking one on macOS or Linux opens the conversation, room, browse or transfers it is about. Run from a build folder rather than `Seek.app`, macOS shows them under another app's name.

A terminal can't show a notification window, so the terminal app shows it in the notice line in the top-right corner and, depending on "How to alert", also rings the terminal bell (the default), or asks the terminal for a desktop notification with the OSC 9 escape sequence (OSC 777 when `TERM` starts with `rxvt` or `foot`). iTerm2, WezTerm, kitty, Ghostty, foot and Windows Terminal show those; other terminals ignore them.

## Where downloads go

A downloaded file goes to `~/Downloads/Seek/USER/FOLDER/`, where `USER` is the peer you downloaded from and `FOLDER` is the name of the folder the file was in on their side. Turn off "A folder per user" in Settings to leave out the `USER` level. If a file with the same name is already there, Seek adds a number: `song (1).mp3`.

While a download runs, the partial file sits in the `incomplete` folder inside the app data folder, named after the transfer. Seek moves it into place when the last byte arrives. The download queue is saved too, so unfinished downloads continue after a restart from where they stopped.

## Where Seek keeps its files

On macOS, settings and data share one folder:

```
~/Library/Application Support/org.soulseek-rs.Seek/
```

| File or folder | What it holds |
|---|---|
| `settings.toml` | Settings |
| `themes/` | Your own themes, see [Theming](theming.md) |
| `transfers.json` | The download queue |
| `emoji.toml` | Desktop app only: the emoji you used last |
| `lidarr.json` | `seekd` only: the albums Lidarr is downloading, see [Hosting](hosting.md#connect-lidarr) |
| `push.json` | `seekd` only: its web push key and the browsers that subscribed, see [Hosting](hosting.md#notifications-in-the-browser) |
| `incomplete/` | Unfinished downloads |
| `seek.lock` | The single-copy lock |

Seek writes `settings.toml` the first time you log in or change a setting. The share scan cache is the one file elsewhere, in `~/Library/Caches/org.soulseek-rs.Seek/`.

## One copy at a time

Only one copy of Seek runs at a time, terminal app and desktop app together, because both would use the same files. A second terminal app stops with:

```
Seek is already running. Switch to the open window, or quit it first.
```

A second desktop app says so in a small window with an OK button. The demo doesn't take part in this check.

## Keys in the desktop app

Click a tab in the top bar to switch section, or the gear at its right end for Settings. Press ⌘K, or `/` when you aren't typing in a field, to put the cursor in the search field at the top; it works from every section. Click the transfer named at the right end of the deck to open Transfers.

## Keys in the terminal app

Press `?` in the terminal app to see these keys for the section you're in. The keys that work everywhere once you're logged in:

| Key | Action |
|---|---|
| F1–F7 or Alt+1–7 | Switch section: Search, Transfers, Browse, Chat, Rooms, Users, Settings |
| Tab | Next pane or field |
| Esc | Leave a field, close a dialog |
| ? | Show the keys |
| q | Quit (Ctrl+C works anywhere) |

`?` and `q` work when you aren't typing in a field. If transfers are running when you quit, Seek asks first.

Search:

| Key | Action |
|---|---|
| / | Type a new search |
| Enter | Download the file or folder |
| D | Download the whole folder |
| b | Browse the user's files |
| m | Message the user |
| f | Edit filters (Space toggles free slot) |
| s / S | Change sort / reverse it |
| [ ] | Previous / next search tab |
| x | Close the search tab |

Transfers:

| Key | Action |
|---|---|
| Tab | Switch between downloads and uploads |
| p | Pause or resume |
| r | Retry a failed transfer |
| x | Remove from the list |
| c | Clear finished transfers |
| o | Open the containing folder |
| b / m | Browse / message the user |

Browse:

| Key | Action |
|---|---|
| / | Browse another user |
| → ← | Open / close a folder |
| Tab | Switch between folders and files |
| Enter / d | Download the file or folder |
| D | Download the folder of the selected file |
| m | Message the user |
| [ ] | Previous / next user |
| x | Close the user's tab |

Settings:

| Key | Action |
|---|---|
| ↑ ↓ | Choose a setting |
| Enter | Edit, or run an action |
| Space | Turn a switch on or off |
| ← → | Pick the previous / next choice |
| x | Remove a shared folder |
| Esc | Cancel an edit |

The Chat, Rooms and Users sections list their keys under `?` the same way.
