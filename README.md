# Seek

Seek (the `soulseek-rs` repo) is a client for the [Soulseek](https://www.slsknet.org/) file-sharing network, written in Rust. It has a terminal app and a desktop app, and both run on the same engine. You can log in, search, download, share folders, browse other peers' shares, and chat in rooms and in private. You choose who may browse your shares, and Seek notifies you when someone browses them, sends you a message, says your name in a room, or when your downloads finish.

Seek connects and logs in to the real Soulseek network. Transfers, resuming them after a restart, folder downloads, upload slots and speed limits pass automated tests against a fake server and fake peers, and are still being tried against real peers. Seek is used day to day on macOS; the Windows and Linux builds from CI haven't been tried by hand.

## Downloads

Every push to `main` replaces the [Latest build](https://github.com/xvilo/soulseek-rs/releases/tag/latest) with fresh builds of both apps for macOS (one universal build for Apple silicon and Intel), Windows (x86_64 and arm64) and Linux (x86_64 and arm64). Tagged versions are on the [Releases](https://github.com/xvilo/soulseek-rs/releases) page.

The macOS app is not signed or notarised, so macOS blocks it the first time. Right-click `Seek.app` and choose Open, or clear the quarantine flag in the folder you copied it to:

```sh
xattr -dr com.apple.quarantine Seek.app
```

## Build from source

With Rust installed, try the terminal app or the desktop app from a clone of this repo:

```sh
cargo run --release -p slsk-tui
cargo run --release -p slsk-gui
```

Seek also runs headless as `seekd`, with a web UI, in Docker or on Kubernetes, and the apps can attach to it. See [Hosting](docs/hosting.md).

[Getting started](docs/getting-started.md) covers installing Rust, logging in, opening your port and sharing a folder. The rest of the documentation, including how the code is put together, is in [`docs/`](docs/README.md).
