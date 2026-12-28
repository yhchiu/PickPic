#!/bin/bash
# Runs the tests that need a keyring or servers, which it starts in the image for
# Linux. Usage: test-servers.sh [names of tests]
set -euo pipefail
cd "$(dirname "$0")/.."
if [ "${1:-}" != --inside ]; then
    mkdir -p target/linux "${CARGO_HOME:-$HOME/.cargo}/registry"
    exec docker run --rm --init -v "$PWD:/work" -v "${CARGO_HOME:-$HOME/.cargo}/registry:/opt/cargo/registry" \
        -e CARGO_TARGET_DIR=target/linux \
        --add-host s3.test:127.0.0.1 --add-host shots.s3.test:127.0.0.1 pickpic-linux \
        tools/limit.sh 900 dbus-run-session -- tools/test-servers.sh --inside "$@"
fi
shift
export HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)

# Its password is given here, so nobody has to be asked.
mkdir -p "$HOME/.local/share/keyrings"
printf 'secret' | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1

. tools/servers.sh
eval "$(ssh-agent)" > /dev/null
ssh-add -q /srv/key-unknown /srv/key-open

cargo test --locked -p pickpic-core -p pickpic-platform "$@" -- --ignored
