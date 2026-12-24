#!/bin/sh
# Puts seekd in Seek.app and signs both: add-seekd-to-app.sh SEEK_APP SEEKD
#
# seekd gets an app of its own in there. Beside slsk-gui it would count as
# another running Seek, and macOS would give it the seek:// links and the
# clicks on Seek's icon.
set -eu
app=$1
seekd=$2
helper="$app/Contents/Helpers/Seek Helper.app"
mkdir -p "$helper/Contents/MacOS"
cp "$(dirname "$0")/../crates/slsk-gui/macos/SeekHelper-Info.plist" "$helper/Contents/Info.plist"
cp "$seekd" "$helper/Contents/MacOS/seekd"
codesign --force --sign - "$helper"
codesign --force --deep --sign - "$app"
codesign --verify --deep --strict "$app"
