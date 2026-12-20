#!/bin/sh
# Seek Remote (seek-remote-ffi) ships slsk-model and slsk-remote without the Soulseek engine or
# protocol code, so neither may depend on the crates that hold it.
set -eu
status=0
for crate in slsk-model slsk-remote seek-remote-ffi; do
    found=$(cargo tree -p "$crate" -e normal --prefix none --format '{p}' |
        grep -E '^(slsk-proto|slsk-config|slsk-shares|slsk-core) ' | sort -u || true)
    if [ -n "$found" ]; then
        echo "$crate must not depend on:" >&2
        echo "$found" >&2
        status=1
    fi
done
exit $status
