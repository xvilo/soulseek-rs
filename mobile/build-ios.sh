#!/bin/sh
# Builds the Rust core of Seek Remote for iOS devices and simulators into
# ios/SeekRemoteCore.xcframework, and writes its Swift bindings to
# ios/Generated. Needs Xcode and the Rust iOS targets:
#   rustup target add aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios
set -eu
cd "$(dirname "$0")/.."
profile=${PROFILE:-release}
flag=$([ "$profile" = release ] && echo --release || true)

for target in aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios; do
    cargo build -p seek-remote-ffi --lib --locked $flag --target "$target"
done

out=mobile/ios
build=target/seek-remote-ios
rm -rf "$build" "$out/SeekRemoteCore.xcframework" "$out/Generated"
mkdir -p "$build/include" "$build/sim" "$out/Generated"
lipo -create -output "$build/sim/libseek_remote.a" \
    "target/aarch64-apple-ios-sim/$profile/libseek_remote.a" \
    "target/x86_64-apple-ios/$profile/libseek_remote.a"

# The bindings come from the library's metadata, read from a host build.
cargo build -p seek-remote-ffi --lib --locked $flag
host_lib=$(ls "target/$profile"/libseek_remote.dylib "target/$profile"/libseek_remote.so 2>/dev/null | head -n 1)
cargo run -p seek-remote-ffi --features bindgen --bin uniffi-bindgen --locked $flag -- \
    generate --library "$host_lib" --language swift --out-dir "$build/swift"
cp "$build/swift/seek_remote.swift" "$out/Generated/"
cp "$build/swift/seek_remoteFFI.h" "$build/include/"
cp "$build/swift/seek_remoteFFI.modulemap" "$build/include/module.modulemap"

xcodebuild -create-xcframework \
    -library "target/aarch64-apple-ios/$profile/libseek_remote.a" -headers "$build/include" \
    -library "$build/sim/libseek_remote.a" -headers "$build/include" \
    -output "$out/SeekRemoteCore.xcframework"
echo "Built $out/SeekRemoteCore.xcframework and $out/Generated/seek_remote.swift"
