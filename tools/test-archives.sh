#!/bin/bash
# Unpacks the archives in dist/ and reads text with every program in them. The
# complete ones have to do so at once; the lite ones have to say what is missing,
# and work once the archive with the models is unpacked into their folder.
# Usage: test-archives.sh   (after package.sh; smoke-windows.sh prepares Wine)
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
work=target/test-archives

if [ "${1:-}" = --inside ]; then
    folder=$2
    case $folder in
        *x64*) export WINEPREFIX=$PWD/target/cache/wine-win64 WINEARCH=win64 ;;
        *x86) export WINEPREFIX=$PWD/target/cache/wine-win32 WINEARCH=win32 ;;
    esac
    # Without the last one, Wine complains between the lines of the program.
    export WINEDEBUG=-all HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d)
    read_text() { # read_text FOLDER
        case $1 in
            *linux*) "$work/$1/pickpic" read-text "$work/words.png" 2>&1 ;;
            *) timeout 60 wine "$work/$1/pickpic.exe" read-text "$work/words.png" 2>&1 | tr -d '\r' ;;
        esac
    }
    failed=0
    check() { # check NAME COMMAND...
        local name=$1
        shift
        if "$@"; then echo "ok    $folder: $name"; else echo "FAIL  $folder: $name"; failed=1; fi
    }
    reads() { [ "$(read_text "$1")" = "Page not found" ]; }
    explains() { [[ $(read_text "$1") == *"pickpic-$version-models.zip"* ]]; }
    check "reads text" reads "$folder"
    check "without the models, explains how to get them" explains "$folder-lite"
    cp -r "$work/models" "$work/$folder-lite/"
    check "reads text once they are added" reads "$folder-lite"
    [ -z "${WINEPREFIX:-}" ] || timeout 20 wineserver -k || :
    exit $failed
fi

in_container() {
    # Windows programs run under Wine, which needs socketcall on Docker 29.4.2.
    if [ "$1" = pickpic-windows ]; then
        shift
        tools/wine-docker.sh "$@"
    else
        docker run --rm --init -v "$PWD:/work" "$@"
    fi
}
in_container pickpic-windows bash -euc '
    rm -rf "$1" && mkdir -p "$1"
    for archive in dist/pickpic-"$2"-*.zip dist/pickpic-"$2"-*.tar.gz; do
        [ -f "$archive" ] || continue
        python3 -c "import shutil, sys; shutil.unpack_archive(*sys.argv[1:])" "$archive" "$1"
    done
    chmod +x "$1"/*/pickpic*
    convert -background white -fill black -font DejaVu-Sans -pointsize 20 label:"Page not found" \
        -bordercolor white -border 20 "$1/words.png"
' unpack "$work" "$version"

status=0
tests=()
for lite in "$work"/*-lite; do
    folder=$(basename "${lite%-lite}")
    # The same program, and nothing else that differs.
    if [ "$(diff -rq "$lite" "$work/$folder")" = "Only in $work/$folder: models" ] && diff -r "$work/models" "$work/$folder/models"; then
        echo "ok    $folder: differs from lite only by the models"
    else
        echo "FAIL  $folder: differs from lite only by the models"
        status=1
    fi
    image=pickpic-windows
    [[ $folder != *linux* ]] || image=pickpic-linux
    in_container "$image" tools/test-archives.sh --inside "$folder" &
    tests+=($!)
done
[ ${#tests[@]} -gt 0 ] || { echo "no archives of $version in dist/" >&2; exit 1; }
for test in "${tests[@]}"; do wait "$test" || status=1; done
[ $status = 0 ] && echo "all checks passed"
exit $status
