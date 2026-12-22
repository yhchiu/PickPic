#!/bin/sh
# Builds for Windows 7 and later inside the pickpic-windows image.
# Usage: build-windows.sh [x86_64|i686] [extra cargo arguments]
set -eu
arch=${1:-x86_64}
[ $# -gt 0 ] && shift
root=$(cd "$(dirname "$0")/.." && pwd)
target=$arch-win7-windows-gnu
gcc=$arch-w64-mingw32
upper=$(echo "$target" | tr 'a-z-' 'A-Z_')
lower=$(echo "$target" | tr '-' '_')
mkdir -p "$root/target/windows" "${CARGO_HOME:-$HOME/.cargo}/registry"
# std has no prebuilt binaries for the win7 targets. RUSTC_BOOTSTRAP lets the
# pinned stable compiler build it from source instead of requiring a nightly.
exec docker run --rm \
    -v "$root:/work" -v "${CARGO_HOME:-$HOME/.cargo}/registry:/opt/cargo/registry" \
    -e RUSTC_BOOTSTRAP=1 \
    -e "CARGO_TARGET_${upper}_LINKER=$gcc-gcc" \
    -e "CC_$lower=$gcc-gcc" -e "AR_$lower=$gcc-ar" \
    pickpic-windows \
    cargo build --locked --release --target-dir target/windows --target "$target" \
        -Zbuild-std=std,panic_unwind -p pickpic "$@"
