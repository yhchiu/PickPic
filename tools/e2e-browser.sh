#!/bin/bash
# Captures long pages in real browsers and checks that every line is there.
# Runs inside the pickpic-browser image:
#   tools/e2e-browser.sh BINARY [OUTPUT_DIR]
# "window" clicks a browser that fills the screen; "region" drags a rectangle
# over the content of a page with pinned bars, animations and late images.
set -u
# Browsers may crash when they are closed at the end of a test.
ulimit -c 0
here=$(cd "$(dirname "$0")" && pwd)
if [ -z "${PICKPIC_CASE:-}" ]; then
    logs=$(mktemp -d)
    trap 'rm -rf "$logs"' EXIT
    # One browser at a time, two cases each: browsers need memory.
    status=0
    for browser in ${BROWSERS:-chromium firefox}; do
        for how in window region; do
            PICKPIC_CASE="$browser $how" timeout -k 5 "${CASE_SECONDS:-75}" "$here/with-xvfb.sh" \
                dbus-run-session -- "$0" "$1" "${2:-}" > "$logs/$browser-$how" 2>&1 &
        done
        for how in window region; do wait -n || status=1; done
        for how in window region; do
            echo "--- $browser $how"
            grep -E '^(ok|FAIL|  |INFO.*scroll|WARN  pick|ERROR pick|thread)' "$logs/$browser-$how" || tail -5 "$logs/$browser-$how"
        done
    done
    exit $status
fi
. "$here/xdotool.sh"
read -r browser how <<< "$PICKPIC_CASE"
bin=$(realpath "$1")
out=${2:-}
lines=300
work=$(mktemp -d)
export HOME=$work/home XDG_RUNTIME_DIR=$work/run LANG=C.UTF-8
mkdir -p "$HOME/Pictures" "$HOME/.config/pickpic" "$XDG_RUNTIME_DIR" "$work/profile"
chmod 700 "$XDG_RUNTIME_DIR"
export PICKPIC_LOG=debug
# One case starts at the end of the page and has the program go to the top.
from_top=$([ "$browser $how" = "firefox window" ] && echo true || echo false)
printf '[output]\nsubfolder = ""\nfile_name = "shot-%%i"\n[capture]\nscroll_from_top = %s\n' $from_top \
    > "$HOME/.config/pickpic/settings.toml"
pids=()
trap 'kill "${pids[@]}" 2>/dev/null; sleep 0.3; rm -rf "$work" 2>/dev/null' EXIT

until_true() { # SECONDS COMMAND...
    local end=$((SECONDS + $1))
    shift
    until "$@" > /dev/null 2>&1; do [ $SECONDS -lt $end ] || return 1; sleep 0.1; done
}
selecting() { xwininfo -root -tree | grep -q '"PickPic selection"'; }

openbox 2> /dev/null & pids+=($!)
page="file://$here/testdata/long-page.html#lines=$lines"
[ "$how" = window ] || page="$page&busy"
if [ "$browser" = chromium ]; then
    chromium --no-sandbox --no-first-run --disable-gpu --test-type --enable-smooth-scrolling --password-store=basic \
        --user-data-dir="$work/profile" --start-maximized "$page" > /dev/null 2>&1 & pids+=($!)
else
    printf 'user_pref("%s", %s);\n' browser.aboutwelcome.enabled false datareporting.policy.dataSubmissionEnabled false \
        browser.shell.checkDefaultBrowser false general.smoothScroll true > "$work/profile/user.js"
    firefox --no-remote --profile "$work/profile" --width 1280 --height 780 "$page" > /dev/null 2>&1 & pids+=($!)
fi
until_true 25 xdotool search --name 'Long page' || { echo "FAIL  $browser did not start"; exit 1; }
window=$(xdotool search --name 'Long page' | tail -1)
sleep 2
xdotool windowmove "$window" 0 0 windowsize "$window" 1280 800
sleep 1

if $from_top; then xdotool mousemove 640 420 click 1 sleep 0.3 key End sleep 1.5; fi
"$bin" --hidden & pids+=($!)
until_true 10 test -S "$XDG_RUNTIME_DIR/pickpic.sock"
sleep 0.5
"$bin" scrolling
until_true 10 selecting
sleep 0.4
if [ "$how" = window ]; then
    xdotool mousemove 640 420 sleep 0.2 click 1 sleep 0.3 key Return
else
    xdotool mousemove 20 100 sleep 0.2 mousedown 1 sleep 0.1 mousemove 700 500 sleep 0.1 mousemove 1250 760 sleep 0.2 mouseup 1 \
        sleep 0.4 mousemove 600 500 sleep 0.2 click --repeat 2 --delay 90 1
fi
# A hand does not stop dead after a click.
sleep 0.25; xdotool mousemove_relative 9 6; sleep 0.3; xdotool mousemove_relative -- -4 7
shot=$HOME/Pictures/PickPic/shot-1.png
start=$SECONDS
until_true 50 test -s "$shot" || { echo "FAIL  $browser $how: nothing was saved"; exit 1; }
sleep 0.7
grep -E 'scroll' "$HOME/.local/share/pickpic/pickpic.log" | sed 's/^/  /' | tail -"${LOG_LINES:-3}"
if [ -n "$out" ]; then mkdir -p "$out"; cp "$shot" "$out/$browser-$how.png"; fi
if result=$("$here/check_long_page.py" "$shot" $lines); then ok=ok; else ok=FAIL; fi
echo "$ok    $browser $how after $((SECONDS - start)) s: $result"
[ $ok = ok ]
