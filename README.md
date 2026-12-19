# Seek

Seek (the `soulseek-rs` repo) is a client for the [Soulseek](https://www.slsknet.org/) file-sharing network, written in Rust. It has a terminal app and a desktop app, and both run on the same engine. You can log in, search, download, share folders, browse other peers' shares, and chat in rooms and in private.

Seek connects and logs in to the real Soulseek network. Transfers, resuming them after a restart, folder downloads, upload slots and speed limits pass automated tests against a fake server and fake peers, and are still being tried against real peers. Seek is used day to day on macOS; the Windows and Linux builds from CI haven't been tried by hand.

With Rust installed, try the terminal app or the desktop app from a clone of this repo:

```sh
cargo run --release -p slsk-tui
cargo run --release -p slsk-gui
```

[Getting started](docs/getting-started.md) covers installing Rust, logging in, opening your port and sharing a folder. The rest of the documentation, including how the code is put together, is in [`docs/`](docs/README.md).
