#!/bin/sh
# Builds inside the Debian 10 image, so the result needs no newer glibc.
# Usage: build-linux.sh [cargo subcommand and arguments]
set -eu
root=$(cd "$(dirname "$0")/.." && pwd)
[ $# -gt 0 ] || set -- build --locked --release -p pickpic
mkdir -p "$root/target/linux" "${CARGO_HOME:-$HOME/.cargo}/registry"
exec docker run --rm \
    -v "$root:/work" -v "${CARGO_HOME:-$HOME/.cargo}/registry:/opt/cargo/registry" \
    -e CARGO_TARGET_DIR=target/linux \
    pickpic-linux cargo "$@"
