#!/bin/bash
# Tests the Windows NSIS installers under Wine (reporting Windows 7 SP1):
# silent install, file layout (non-portable + OCR models), version/OCR check,
# and clean silent uninstall.
# Usage: test-installer.sh SETUP.exe [SETUP.exe ...]
set -euo pipefail
cd "$(dirname "$0")/.."

if [ "${1:-}" = --inside ]; then
    installer=$(realpath "$2")
    name=$(basename "$installer")
    arch=win64
    [[ $name != *x86* ]] || arch=win32
    work=$(mktemp -d)
    trap 'timeout 20 wineserver -k 2>/dev/null || :; rm -rf "$work"' EXIT
    export HOME=$work WINEDEBUG=-all WINEDLLOVERRIDES="mscoree=;mshtml="
    export WINEARCH=$arch WINEPREFIX=$work/wine

    # Prepare an isolated Wine prefix reporting Windows 7 SP1.
    timeout 200 wineboot -i >/dev/null 2>&1
    timeout 60 wine reg add 'HKCU\Software\Wine' /v Version /d win7 /f >/dev/null 2>&1
    timeout 60 wineserver -w

    failed=0
    check() {
        local desc=$1
        shift
        if "$@" >/dev/null 2>&1; then
            echo "ok    $name: $desc"
        else
            echo "FAIL  $name: $desc"
            failed=1
        fi
    }

    dest_unix="$WINEPREFIX/drive_c/PickPicTest"
    dest_win='C:\PickPicTest'
    convert -background white -fill black -font DejaVu-Sans -pointsize 20 \
        label:"Page not found" -bordercolor white -border 20 "$work/words.png"

    check "silent install completes" timeout 120 wine "$installer" /S "/D=$dest_win"
    timeout 60 wineserver -w
    check "installs pickpic.exe" test -f "$dest_unix/pickpic.exe"
    check "installs README.md and README.zh-TW.md" test -f "$dest_unix/README.md" -a -f "$dest_unix/README.zh-TW.md"
    check "installs licenses" test -f "$dest_unix/LICENSE.txt" -a -f "$dest_unix/THIRD-PARTY-LICENSES.txt"
    check "installs OCR models" test -f "$dest_unix/models/PP-OCRv6_small_det.onnx" -a -f "$dest_unix/models/PP-OCRv6_small_rec.onnx"
    check "does not write portable marker" test ! -e "$dest_unix/portable"
    check "creates uninstaller" test -f "$dest_unix/uninstall.exe"

    version_out=$(timeout 60 wine "$dest_unix/pickpic.exe" --version 2>/dev/null | tr -d '\r' || true)
    check "reports version and copyright" grep -q "Copyright (C) Yu-Hsiung Chiu" <<< "$version_out"

    words_win="Z:$(echo "$work/words.png" | tr / '\\')"
    read_out=$(timeout 60 wine "$dest_unix/pickpic.exe" read-text "$words_win" 2>/dev/null | tr -d '\r' || true)
    check "reads text with installed models" test "$read_out" = "Page not found"

    # _?= runs the uninstaller directly without spawning a copy, so wine waits until it finishes.
    check "silent uninstall completes" timeout 120 wine "$dest_unix/uninstall.exe" /S "_?=$dest_win"
    timeout 60 wineserver -w
    check "removes pickpic.exe" test ! -e "$dest_unix/pickpic.exe"
    check "removes models folder" test ! -d "$dest_unix/models"
    exit "$failed"
fi

[ $# -gt 0 ] || { echo "Usage: $0 SETUP.exe [SETUP.exe ...]" >&2; exit 2; }
status=0
for exe in "$@"; do
    docker run --rm --init -v "$PWD:/work" -w /work pickpic-windows tools/test-installer.sh --inside "$exe" || status=1
done
[ "$status" = 0 ] && echo "all checks passed"
exit "$status"
