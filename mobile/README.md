# Seek Remote

Seek Remote is the iOS and Android app for controlling a `seekd` you run yourself: search, download, watch transfers, and chat in rooms and in private, from your phone. Everything happens on the `seekd`; the phone only shows it and sends what you tap.

The apps link no Soulseek protocol or engine code. Their Rust core, `crates/seek-remote-ffi`, uses `slsk-model`, `slsk-remote` and `slsk-demo` only, the same crates the desktop and terminal apps use to attach to `seekd` (and the desktop app's `--demo`), and `scripts/check-remote-deps.sh` fails CI if that ever changes. The UI is native: SwiftUI on iOS, Jetpack Compose on Android, over Swift and Kotlin bindings that UniFFI generates.

## Pairing

Open `seekd`'s web UI, go to Settings → Pair a device, and scan the code with the app, or open the `seek://pair?…` link on the phone. `seekd pair` prints the same code in a terminal. The phone has to reach `seekd` at the address in the link, so set `--public-url` when `seekd` sits behind a proxy or ingress ([Hosting](../docs/hosting.md#pair-a-device)). The token is kept in the iOS keychain, or in Android's encrypted preferences.

## Demo

Try the demo, on the pairing screen, starts a session with a pretend server built into the app (`slsk-demo`, the same one behind the desktop app's `--demo`). It logs in by itself and makes up search results, transfers and chats, touches no network, and saves nothing: leaving it, or reopening the app, goes back to pairing.

## Build for iOS

Needs Xcode, [XcodeGen](https://github.com/yonaskolb/XcodeGen) and the Rust iOS targets:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
mobile/build-ios.sh          # SeekRemoteCore.xcframework and the Swift bindings
cd mobile/ios && xcodegen    # SeekRemote.xcodeproj
open SeekRemote.xcodeproj
```

## Build for Android

Needs the Android SDK and NDK, [cargo-ndk](https://github.com/bbqsrc/cargo-ndk), Gradle 8.11 and the Rust Android targets:

```sh
rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
cargo install cargo-ndk
ANDROID_NDK_HOME=… mobile/build-android.sh   # jniLibs and the Kotlin bindings
gradle -p mobile/android assembleDebug
```

The `Seek Remote` workflow builds both, unsigned, on every change to `crates/` or `mobile/`, and keeps the Android APK as an artifact.

## Before publishing

- The bundle id (`app.seekremote.ios`) and application id (`app.seekremote`) are placeholders. Set them to a reverse domain you own, in `mobile/ios/project.yml` and `mobile/android/app/build.gradle.kts`.
- Add app icons: an `AppIcon` set in an asset catalog on iOS, and launcher icons under `res/mipmap-*` on Android.
- The store listings should present the app as a remote control for the user's own Seek server, which matches what it does. App Review can use Try the demo on the first screen, with no server or account; say so in the review notes. Add a `seekd` pairing link there too if they ask to see a real one.
- Signing: a development team in Xcode, and a release keystore for Gradle.
