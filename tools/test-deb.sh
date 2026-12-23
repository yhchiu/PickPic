#!/bin/bash
# Installs the package on a pristine Debian and runs it, which shows whether the
# declared dependencies are complete. Usage: test-deb.sh DEB [IMAGE]
set -eu
deb=$(realpath "$1")
image=${2:-debian:buster-slim}
words=$(mktemp -d)
trap 'rm -rf "$words"' EXIT
docker run --rm -v "$words:/words" pickpic-linux convert -background white -fill black -font DejaVu-Sans \
    -pointsize 20 label:"Page not found" -bordercolor white -border 20 /words/words.png
docker run --rm --init -v "$deb:/pickpic.deb:ro" -v "$words:/words:ro" "$image" bash -euc '
    if grep -q "VERSION_ID=\"10\"" /etc/os-release; then
        echo "deb http://archive.debian.org/debian buster main" > /etc/apt/sources.list
        echo "Acquire::Check-Valid-Until \"false\";" > /etc/apt/apt.conf.d/99archive
    fi
    export DEBIAN_FRONTEND=noninteractive HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run DISPLAY=:9 LANG=C.UTF-8
    mkdir -pm700 "$HOME" "$XDG_RUNTIME_DIR"
    # Safe here, and many times faster on slow disks.
    echo force-unsafe-io > /etc/dpkg/dpkg.cfg.d/unsafe-io
    apt-get update -qq
    # The package goes first and alone, or the test tools would supply libraries.
    apt-get install -y -qq --no-install-recommends /pickpic.deb > /dev/null 2>&1
    dpkg -s pickpic | grep -E "^(Status|Version)"
    dpkg --get-selections | cut -f1 | sort > /tmp/before
    apt-get install -y -qq --no-install-recommends xvfb x11-utils > /dev/null 2>&1
    echo "added for the test: $(dpkg --get-selections | cut -f1 | sort | comm -13 /tmp/before - | grep -E "^lib(x|wayland)" | tr "\n" " ")"
    Xvfb :9 -screen 0 1024x768x24 2>/dev/null &
    sleep 1
    pickpic capture -o /tmp/a.png
    test -s /tmp/a.png && echo "ok    headless capture"
    test "$(pickpic read-text /words/words.png)" = "Page not found" && echo "ok    reads text"
    pickpic > /tmp/log 2>&1 & app=$!
    for _ in $(seq 100); do
        xwininfo -name PickPic > /dev/null 2>&1 && break
        sleep 0.1
    done
    xwininfo -name PickPic | grep -E "Width|Height" && echo "ok    main window"
    pickpic quit
    wait $app && echo "ok    quits"
    ! grep -E "ERROR.*pickpic|panicked" /tmp/log
'
