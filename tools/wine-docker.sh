#!/bin/bash
# Runs a command in the pickpic-windows image with a seccomp profile Wine can use.
# Wine's 32-bit libraries open sockets through socketcall(2). Docker 29.4.2, still
# shipped on GitHub's ubuntu-26.04 runners, blocks that call in the default
# profile, and Wine then exits with "socket: Function not implemented".
# Usage: wine-docker.sh COMMAND [ARG...]
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
exec docker run --rm --init \
    --security-opt "seccomp=$root/tools/docker/wine-seccomp.json" \
    -v "$root:/work" -w /work \
    pickpic-windows "$@"
