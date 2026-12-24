#!/bin/bash
# Installs the packages on a pristine Debian and runs the program, which shows
# whether the declared dependencies are complete. First without the models that
# read text, then with them. With an older package of the program, the upgrade
# from that one is tested as well.
# Usage: test-deb.sh DEB MODELS_DEB [IMAGE [OLD_DEB]]
set -eu
deb=$(realpath "$1")
models=$(realpath "$2")
image=${3:-debian:buster-slim}
old=${4:+$(realpath "$4")}
words=$(mktemp -d)
trap 'rm -rf "$words"' EXIT
docker run --rm -v "$words:/words" pickpic-linux convert -background white -fill black -font DejaVu-Sans \
    -pointsize 20 label:"Page not found" -bordercolor white -border 20 /words/words.png
docker run --rm --init -v "$deb:/pickpic.deb:ro" -v "$models:/models.deb:ro" ${old:+-v "$old:/old.deb:ro"} \
    -v "$words:/words:ro" "$image" bash -euc '
    if grep -q "VERSION_ID=\"10\"" /etc/os-release; then
        echo "deb http://archive.debian.org/debian buster main" > /etc/apt/sources.list
        echo "Acquire::Check-Valid-Until \"false\";" > /etc/apt/apt.conf.d/99archive
    fi
    export DEBIAN_FRONTEND=noninteractive HOME=/tmp/home XDG_RUNTIME_DIR=/tmp/run DISPLAY=:9 LANG=C.UTF-8
    mkdir -pm700 "$HOME" "$XDG_RUNTIME_DIR"
    # Safe here, and many times faster on slow disks.
    echo force-unsafe-io > /etc/dpkg/dpkg.cfg.d/unsafe-io
    apt-get update -qq
    install() { apt-get install -y -qq --no-install-recommends "$@" > /tmp/apt 2>&1 || { cat /tmp/apt; exit 1; }; }
    reads() { test "$(pickpic read-text /words/words.png)" = "Page not found"; }
    # The explanation names the very file that is installed next.
    explains() {
        ! pickpic read-text /words/words.png > /tmp/out 2>&1
        grep -q "install ./pickpic-ocr-models_$(dpkg-query -f "\${Version}" -W pickpic)_all.deb" /tmp/out
    }

    # The package goes first and alone, or the test tools would supply libraries.
    install /pickpic.deb
    dpkg -s pickpic | grep -E "^(Status|Version)"
    dpkg --get-selections | cut -f1 | sort > /tmp/before
    install xvfb x11-utils
    echo "added for the test: $(dpkg --get-selections | cut -f1 | sort | comm -13 /tmp/before - | grep -E "^lib(x|wayland)" | tr "\n" " ")"
    Xvfb :9 -screen 0 1024x768x24 2>/dev/null &
    sleep 1
    pickpic capture -o /tmp/a.png
    test -s /tmp/a.png
    echo "ok    headless capture"
    explains
    echo "ok    explains how to get the models"
    install /models.deb
    reads
    echo "ok    reads text once the models are installed"
    pickpic > /tmp/log 2>&1 & app=$!
    for _ in $(seq 100); do
        xwininfo -name PickPic > /dev/null 2>&1 && break
        sleep 0.1
    done
    xwininfo -name PickPic | grep -E "Width|Height"
    echo "ok    main window"
    pickpic quit
    wait $app
    echo "ok    quits"
    ! grep -E "ERROR.*pickpic|panicked" /tmp/log || exit 1

    apt-get remove -y -qq pickpic-ocr-models > /dev/null 2>&1
    explains
    echo "ok    works without the models after they are removed"
    if [ -e /old.deb ]; then
        apt-get remove -y -qq pickpic > /dev/null 2>&1
        install /old.deb
        echo "old version: $(dpkg-query -f "\${Version}" -W pickpic)"
        install /pickpic.deb /models.deb
        reads
        echo "ok    still reads text after an upgrade of both"
        apt-get remove -y -qq pickpic pickpic-ocr-models > /dev/null 2>&1
        install /old.deb
        install /pickpic.deb
        explains
        echo "ok    explains how to get the models after an upgrade of the program alone"
        install /models.deb
        reads
        echo "ok    reads text once they are installed"
    fi
    echo "all checks passed"
'
