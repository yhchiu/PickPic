#!/bin/sh
# Runs a command on a private virtual X display: with-xvfb.sh COMMAND [ARG...]
# Unlike xvfb-run this needs no xauth. SCREEN overrides the screen size.
set -eu
numbers=$(mktemp)
Xvfb -displayfd 3 -screen 0 "${SCREEN:-1280x800x24}" -nolisten tcp 3>"$numbers" 2>/dev/null &
server=$!
trap 'kill "$server" 2>/dev/null || :; rm -f "$numbers"' EXIT INT TERM
tries=0
until [ -s "$numbers" ]; do
    tries=$((tries + 1))
    if [ "$tries" -gt 100 ] || ! kill -0 "$server" 2>/dev/null; then
        echo "Xvfb did not start" >&2
        exit 1
    fi
    sleep 0.1
done
unset WAYLAND_DISPLAY
DISPLAY=":$(cat "$numbers")" "$@"
