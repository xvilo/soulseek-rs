#!/bin/sh
# Builds the Rust core of Seek Remote for Android into
# android/app/src/main/jniLibs, and writes its Kotlin bindings to
# android/app/src/main/java/uniffi. Needs the Android NDK (ANDROID_NDK_HOME),
# cargo-ndk and the Rust Android targets:
#   rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
#   cargo install cargo-ndk
set -eu
cd "$(dirname "$0")/.."
profile=${PROFILE:-release}
flag=$([ "$profile" = release ] && echo --release || true)
app=mobile/android/app/src/main

rm -rf "$app/jniLibs" "$app/java/uniffi"
cargo ndk -t arm64-v8a -t armeabi-v7a -t x86_64 -o "$app/jniLibs" \
    build -p seek-remote-ffi --lib --locked $flag

# The bindings come from the library's metadata, read from a host build.
cargo build -p seek-remote-ffi --lib --locked $flag
host_lib=$(ls "target/$profile"/libseek_remote.dylib "target/$profile"/libseek_remote.so 2>/dev/null | head -n 1)
cargo run -p seek-remote-ffi --features bindgen --bin uniffi-bindgen --locked $flag -- \
    generate --library "$host_lib" --language kotlin --no-format --out-dir "$app/java"
echo "Built $app/jniLibs and $app/java/uniffi"
