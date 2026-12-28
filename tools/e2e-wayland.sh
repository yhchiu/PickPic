#!/bin/bash
# End-to-end test of captures and recordings under Wayland, with real mouse and
# keyboard events. Runs inside the images of tools/docker/wayland.Dockerfile:
#   tools/e2e-wayland.sh BINARY [SCREENSHOT_DIR]
# In pickpic-sway, a script answers what to share. The parts run side by side, each in
# a desktop of its own: "region" records parts of two monitors as GIF, "whole" a
# monitor and windows as MP4, and "none" does without PipeWire. In pickpic-gnome,
# "gnome" uses the real dialog.
set -u
ulimit -c 0
here=$(realpath "$(dirname "$0")")
if [ -z "${PICKPIC_E2E_PART:-}" ]; then
    logs=$(mktemp -d)
    trap 'rm -rf "$logs"' EXIT
    desktop=sway parts="region whole none"
    [ -x "$(command -v sway)" ] || desktop=gnome parts=gnome
    status=0 jobs=()
    for part in $parts; do
        monitors=2 && [ "$part" = region ] || monitors=1
        PICKPIC_E2E_PART=$part MONITORS=$monitors "$here/limit.sh" "${PART_SECONDS:-300}" "$here/with-$desktop.sh" "$here/e2e-wayland.sh" "$@" > "$logs/$part" 2>&1 &
        jobs+=($!)
    done
    for job in "${jobs[@]}"; do wait "$job" || status=1; done
    for part in $parts; do
        echo "--- $part"
        # The rest is what the desktop has to say.
        grep -E '^(ok|FAIL|      |passed|[0-9]+ failed)' "$logs/$part"
        grep -qE '^passed' "$logs/$part" || { status=1 && tail -n 30 "$logs/$part"; }
    done
    exit $status
fi
part=$PICKPIC_E2E_PART
bin=$(realpath "$1")
shots=${2:+$2/$part}
work=$(mktemp -d)
log=$work/pickpic.log
pictures=$HOME/Pictures/PickPic
token=$HOME/.local/share/pickpic/shared-screen
export PICKPIC_LOG=debug
pids=()
failures=0
trap 'kill "${pids[@]}" 2>/dev/null; rm -rf "$work"' EXIT

check() { # check DESCRIPTION COMMAND...
    local name=$1
    shift
    if "$@" > /dev/null 2>&1; then
        echo "ok    $name"
    else
        echo "FAIL  $name"
        failures=$((failures + 1))
        look "failure-$failures"
        [ -z "$shots" ] || cp "$log" "$shots/pickpic.log"
    fi
}
until_true() { # retries for up to 8 seconds
    for _ in $(seq 80); do
        "$@" > /dev/null 2>&1 && return 0
        sleep 0.1
    done
    return 1
}
configure() { # configure FORMAT [MORE_SETTINGS]
    mkdir -p "$HOME/.config/pickpic" "$HOME/Pictures"
    printf '[output]\nsubfolder = ""\nfile_name = "shot-%%i"\n[record]\nformat = "%s"\nfps = 10\n' "$1" \
        > "$HOME/.config/pickpic/settings.toml"
    printf '%s\n' "${2:-}" >> "$HOME/.config/pickpic/settings.toml"
}
launch() { # launch [OPTION_OF_ENV...]
    env "$@" "$bin" --hidden >> "$log" 2>&1 & app=$! && pids+=($!)
    until_true sh -c "ls '$XDG_RUNTIME_DIR' /tmp | grep -q pickpic" && sleep 0.5
}
send() { timeout 5 "$bin" "$@" || echo "      no running instance took: $*"; }
mouse() { printf '%s\n' "$@" >&7; }
drag() { # drag X1 Y1 X2 Y2
    mouse "move $1 $2" down "wait 0.1" "move $1 $(($2 + 8))" "wait 0.1"
    mouse "move $((($1 + $3) / 2)) $((($2 + $4) / 2))" "wait 0.1" "move $3 $4" "wait 0.1" up
}
recordings() { grep -c 'recording ready' "$log"; }
recordings_are() { [ "$(recordings)" = "$1" ]; }
newest() { ls -t "$pictures"/* 2> /dev/null | head -1; }
size_is() { [ "$(ffprobe -v error -select_streams v -show_entries stream=width,height -of csv=p=0:s=x "$1" | head -1)" = "$2" ]; }
length() { ffprobe -v error -show_entries format=duration -of csv=p=0 "$1" | awk '{ printf "%d", $1 * 1000 }'; }
frames() { ffprobe -v error -count_frames -select_streams v -show_entries stream=nb_read_frames -of csv=p=0 "$1"; }
frame() { ffmpeg -v error -y -sseof "$2" -i "$1" -frames:v 1 "$3" || ffmpeg -v error -y -i "$1" -frames:v 1 "$3"; }
near() { # near PICTURE X Y RRGGBB, give or take what videos lose
    local r g b
    read -r r g b <<< "$(convert "$1" -crop "1x1+$2+$3" -depth 8 rgb:- | od -An -tu1)"
    [ -n "$b" ] && close "$r" "${4:0:2}" && close "$g" "${4:2:2}" && close "$b" "${4:4:2}"
}
close() { [ $(($1 - 0x$2)) -lt 14 ] && [ $((0x$2 - $1)) -lt 14 ]; }

if [ "$part" = gnome ]; then
    mkfifo "$work/input"
    python3 "$here/gnome-input.py" < "$work/input" & pids+=($!)
    look() {
        [ -z "$shots" ] || mkdir -p "$shots"
        gdbus call --session -d org.gnome.Shell.Screenshot -o /org/gnome/Shell/Screenshot \
            -m org.gnome.Shell.Screenshot.Screenshot true false "$(realpath "${shots:-$work}")/$1.png" > /dev/null
    }
    press() { mouse "key $1"; }
    chord() { mouse "key Control_L+$1" "wait 0.3"; }
    copy() { printf %s "$1" | xclip -selection clipboard -i > /dev/null 2>&1; }
    copied() { xclip -selection clipboard -o; }
    # The area of a window, unless it is minimised or not there yet.
    area() {
        gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "
            global.get_window_actors().map(a => a.meta_window).filter(w => [w.title, w.get_wm_class()].includes('$1') && !w.minimized)
                .map(w => w.get_frame_rect()).filter(r => r.width).map(r => [r.x, r.y, r.width, r.height].join(' ')).join(' ')" |
            sed -n "s/^(true, '\"\(.*\)\"')\$/\1/p"
    }
else
    mkfifo "$work/input"
    DESKTOP=$([ "$MONITORS" = 2 ] && echo 2280x800 || echo 1280x800) \
        python3 "$here/sway-input.py" < "$work/input" & pids+=($!)
    look() { [ -z "$shots" ] || { mkdir -p "$shots" && grim "$shots/$1.png"; }; }
    press() { wtype -s 150 -k "$1" -s 150; }
    chord() { wtype -s 150 -M ctrl -k "$1" -m ctrl -s 150; }
    copy() { wl-copy "$1"; }
    copied() { wl-paste -n; }
    area() {
        swaymsg -r -t get_tree | python3 -c '
import json, sys
def walk(node):
    if node.get("name") == sys.argv[1] and node.get("pid"):
        r = node["rect"]
        print(r["x"], r["y"], r["width"], r["height"])
    for child in node["nodes"] + node["floating_nodes"]:
        walk(child)
walk(json.load(sys.stdin))' "$1"
    }
    share() { printf '#!/bin/sh\necho asked >> %s/asked\n%s\n' "$work" "${1:+echo \"$1\"}" > "$HOME/choose"; }
fi
exec 7> "$work/input"
opens() { until_true sh -c '[ -n "$1" ]' - "$(until_true shown "$1"; area "$1")"; }
shown() { [ -n "$(area "$1")" ]; }
hidden() { [ -z "$(area "$1")" ]; }
is_at() { [ "$(area "$1")" = "$2" ]; }
overlay="PickPic selection" bar="PickPic recorder"
on_bar() { # on_bar X, the place of a button of the controls
    read -r x y _ <<< "$(area "$bar")"
    echo "$((x + $1)) $((y + 22))"
}
below() { [ "$(area "$bar" | cut -d' ' -f2)" -ge "$1" ]; }
start=268 discard=330
# In the field for searching the history, with the main window at this place.
copies_and_pastes() { # copies_and_pastes X Y
    mouse "move $(($1 + 60)) $(($2 + 116))" "wait 0.2" click "wait 0.5"
    mouse "move $(($1 + 330)) $(($2 + 76))" "wait 0.2" click "wait 0.3"
    copy "pasted"
    sleep 1.5
    chord v
    press d
    sleep 0.6
    look search
    chord a
    chord c
    check "text can be pasted and copied" until_true pasted
}
pasted() { [ "$(copied)" = pastedd ]; }
region() { # region LEFT TOP RIGHT BOTTOM, selects it once it can be selected
    until_true shown "$overlay" && sleep 0.4
    drag "$@" && mouse "wait 0.3" && sleep 1.1
    look "region-$(recordings)"
    press Return
    until_true shown "$bar" && sleep 0.3
}

if [ "$part" = region ]; then
    configure gif $'[after_capture]\ncopy_file = true'
    share "Monitor: HEADLESS-1"
    launch
    echo "Record a region"
    send record
    check "the shared monitor can be selected from" opens "$overlay"
    check "only that monitor is covered" is_at "$overlay" "0 0 1280 800"
    region 400 300 799 499
    check "the controls appear" shown "$bar"
    read -r _ top _ <<< "$(area "$bar")"
    check "they are in the way at first" test "$top" -gt 300 -a "$top" -lt 500
    look waiting
    sleep 1
    check "nothing is recorded before the user starts it" sh -c '! ls "$0"/*.gif || [ ! -s "$(ls "$0"/*.gif)" ]' "$pictures"
    read -r x y <<< "$(on_bar 60)"
    drag "$x" "$y" "$x" 580
    check "they can be moved out of the way" until_true below 500
    sleep 0.6
    began=$(date +%s%3N)
    mouse "move $(on_bar $start)" click "wait 0.9"
    for x in 420 460 500 540 580 620 660 700 740 780; do mouse "move $x 400" "wait 0.1"; done
    sleep 2.3
    look recording
    send pause
    check "it can be paused" until_true grep -q "recording paused" "$log"
    sleep 1
    send pause
    sleep 0.5
    mouse "move $(on_bar $start)" click
    check "the recording is saved" until_true recordings_are 1
    ended=$(date +%s%3N)
    check "the controls close" until_true hidden "$bar"
    clip=$(newest) && [ -z "$shots" ] || cp "$clip" "$shots"
    echo "      $(length "$clip") ms and $(frames "$clip") pictures, recorded in $((ended - began)) ms"
    check "it has the size of the region" size_is "$clip" 400x200
    check "it shows the pointer moving" test "$(frames "$clip")" -ge 6
    check "it lasts without the pause" test "$(length "$clip")" -ge 1500 -a "$(length "$clip")" -le $((ended - began - 1000))
    convert "$clip[0]" "$work/first.png"
    check "the controls are not in it" near "$work/first.png" 200 100 2040c0
    file_copied() { [ "$(wl-paste -t text/uri-list | tr -d '\r')" = "file://$clip" ]; }
    check "other programs can paste the file" until_true file_copied

    echo "Decline"
    share ""
    send record
    check "the desktop is asked again" until_true sh -c '[ $(wc -l < "$0/asked") = 2 ]' "$work"
    sleep 1.5
    check "nothing opens" hidden "$overlay"
    check "that is no error" sh -c '! grep -q "ERROR pickpic" "$0"' "$log"

    echo "Record on the other monitor"
    share "Monitor: HEADLESS-2"
    send record
    check "the selection opens there" until_true is_at "$overlay" "1280 0 1000 700"
    region 1380 100 1679 299
    check "the controls wait here, too" shown "$bar"
    # The same command goes on.
    send record
    sleep 1.5
    send record
    check "the same command starts and stops it" until_true recordings_are 2
    check "it has every pixel of a monitor that shows things larger" size_is "$(newest)" 599x399
    convert "$(newest)[0]" "$work/first.png"
    check "it shows the other monitor" near "$work/first.png" 20 20 20a040

    echo "Discard"
    send record
    region 1380 100 1679 299
    before=$(ls "$pictures" | wc -l)
    mouse "move $(on_bar $discard)" click
    check "the controls close" until_true hidden "$bar"
    check "nothing is kept" until_true sh -c '[ $(ls "$0" | wc -l) -lt '"$before ]" "$pictures"
    send record
    region 1380 100 1679 299
    send record
    sleep 1
    swaymsg "[title=\"$bar\"] kill" > /dev/null
    check "closing the controls ends the recording" until_true recordings_are 3

    echo "Pictures"
    send fullscreen
    check "the whole desktop is captured" until_true sh -c 'ls "$0"/*.png' "$pictures"
    # In the pixels of the second monitor, which has more of them.
    check "it has both monitors" until_true size_is "$(newest)" 4560x1600
    check "their colours are right" near "$(newest)" 4000 500 20a040
    before=$(newest)
    send region
    check "all monitors are covered" until_true is_at "$overlay" "$(printf '1280 0 1000 700\n0 0 1280 800')"
    sleep 0.4
    drag 1380 100 1679 299
    check "a region of the second monitor is captured" until_true sh -c '[ "$(ls -t "$0"/* | head -1)" != "$1" ]' "$pictures" "$before"
    check "it has the right size" until_true size_is "$(newest)" 599x399
    check "it is the right place" near "$(newest)" 300 200 20a040

    # Nobody tells where windows are, but what is in them can be seen.
    convert -size 300x150 xc:'#c02080' "$work/part.png"
    send open "$work/part.png"
    sleep 1.5
    send fullscreen
    in_picture() { convert "$(newest)" txt:- | grep -m1 -i '#c02080'; }
    until_true in_picture
    IFS=, read -r x y < <(in_picture | cut -d: -f1)
    echo "      the picture is at $x, $y of $(identify -format %wx%h "$(newest)")"
    send region
    until_true shown "$overlay" && sleep 1
    # The picture of both monitors has two pixels for each of the mouse. The first move
    # may still refer to a smaller window, as Sway enlarges it after it has appeared.
    mouse "move $((x / 2 + 40)) $((y / 2 + 40))" "wait 0.5" "move $((x / 2 + 20)) $((y / 2 + 20))" "wait 0.2"
    sleep 1
    look part
    before=$(newest)
    mouse down "wait 0.1" up
    part_is_taken() { [ "$(newest)" != "$before" ] && size_is "$(newest)" 300x150; }
    check "a click takes a part of a window" until_true part_is_taken
elif [ "$part" = whole ]; then
    configure mp4
    share "Monitor: HEADLESS-1"
    launch
    echo "Record the whole monitor"
    send record
    until_true shown "$overlay" && sleep 0.4
    mouse "move 900 600" click "wait 0.3"
    press Return
    until_true shown "$bar" && sleep 0.3
    look waiting
    mouse "move $(on_bar $start)" click
    check "the recording starts" until_true grep -q "video recording started" "$log"
    sleep 2
    send record
    check "it is saved" until_true recordings_are 1
    clip=$(newest)
    echo "      $(length "$clip") ms and $(frames "$clip") pictures"
    check "it has the size of the monitor" size_is "$clip" 1280x800
    check "it lasts as long" test "$(length "$clip")" -ge 1400 -a "$(length "$clip")" -le 3000
    frame "$clip" -0.3 "$work/last.png"
    check "it shows the monitor" near "$work/last.png" 60 60 2040c0

    echo "Record a window"
    foot -o resize-by-cells=no -o colors-dark.background=c03020 --title subject \
        sh -c 'while :; do printf "%s\r" $(date +%N); sleep 0.1; done' 2> "$work/foot.log" & pids+=($!)
    until_true shown subject
    swaymsg '[title="^subject$"] floating enable, resize set 400 300, move position 100 100' > /dev/null
    check "there is a window" until_true is_at subject "100 100 400 300"
    id=$(swaymsg -r -t get_tree | grep -B200 '"name": "subject"' | cat - <(swaymsg -r -t get_tree | grep -A200 '"name": "subject"') |
        sed -n 's/.*"foreign_toplevel_identifier": "\(.*\)".*/\1/p' | tail -1)
    share "Window: $id"
    send record
    check "it starts without a selection" until_true sh -c '[ $(grep -c "video recording started" "$0") = 2 ]' "$log"
    check "the controls appear" shown "$bar"
    look window
    sleep 1.2
    swaymsg '[title="^subject$"] resize set 800 300' > /dev/null
    sleep 1.5
    send record
    check "it is saved" until_true recordings_are 2
    clip=$(newest) && [ -z "$shots" ] || cp "$clip" "$shots"
    echo "      $(length "$clip") ms and $(frames "$clip") pictures"
    check "it has the size the window had" size_is "$clip" 400x300
    ffmpeg -v error -y -i "$clip" -frames:v 1 "$work/first.png"
    frame "$clip" -0.3 "$work/last.png"
    check "it shows the window" near "$work/first.png" 200 250 c03020
    check "a larger window is made to fit" near "$work/last.png" 200 200 c03020
    check "without being distorted" near "$work/last.png" 200 20 000000

    echo "The window closes"
    swaymsg '[title="^subject$"] resize set 400 300' > /dev/null
    send record
    until_true sh -c '[ $(grep -c "video recording started" "$0") = 3 ]' "$log"
    sleep 1.2
    swaymsg '[title="^subject$"] kill' > /dev/null
    check "the recording is saved" until_true recordings_are 3
    check "it has what was there before" test "$(length "$(newest)")" -ge 900
    check "the controls close" until_true hidden "$bar"

    echo "Forget the choice"
    printf 'what a desktop that remembers it returned' > "$token"
    swaymsg "output HEADLESS-1 mode --custom 1280x1200@60Hz" > /dev/null
    send show
    check "the main window opens" opens PickPic
    sleep 1
    look main
    # At 545, 868: the mouse still measures by the former height.
    mouse "move 545 579" "wait 0.3" click
    check "it is forgotten on request" until_true test ! -e "$token"
    swaymsg "output HEADLESS-1 mode --custom 1280x800@60Hz" > /dev/null
    sleep 0.5
    copies_and_pastes 0 0
elif [ "$part" = gnome ]; then
    dialog=xdg-desktop-portal-gnome
    answer() { # answer cancel|share, with the buttons at the top of the dialog
        until_true shown "$dialog" && sleep 1
        read -r x y w _ <<< "$(area "$dialog")"
        # Before GNOME 45, the only monitor has to be chosen from a list, too.
        [ "$1" = cancel ] || mouse "move $((x + w / 2 + 60)) $((y + 175))" "wait 0.2" click "wait 0.3"
        [ "$1" = cancel ] && x=$((x + 50)) || x=$((x + w - 48))
        mouse "move $x $((y + 23))" "wait 0.2" click
    }
    evaluate() { gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "$1" > /dev/null; }
    configure mp4 $'[[workflows]]\nname = "File"\naction = "region"\n[workflows.after_capture]\ncopy_file = true'
    launch
    echo "Decline"
    send record
    check "the desktop asks what to share" opens "$dialog"
    answer cancel
    check "the question goes away" until_true hidden "$dialog"
    sleep 1
    check "nothing opens" hidden "$overlay"
    check "that is no error" sh -c '! grep -q "ERROR pickpic" "$0"' "$log"

    echo "Capture a region"
    send region
    # Some versions ask once whether PickPic may do that.
    until_true sh -c '[ -n "$1$2" ]' - "$(until_true shown "$overlay"; area "$overlay")" ""
    check "the monitor is covered" until_true is_at "$overlay" "0 0 1280 800"
    look capture
    drag 400 300 799 499
    check "the picture is saved" until_true sh -c 'ls "$0"/*.png' "$pictures"
    check "it has the size of the region" until_true size_is "$(newest)" 400x200
    check "the clipboard has it" until_true sh -c 'xclip -selection clipboard -o -t TARGETS | grep -qx image/png'

    if command -v nautilus > /dev/null; then
        echo "Copy a file"
        mkdir "$HOME/folder"
        send workflow File
        until_true shown "$overlay" && sleep 0.5
        drag 500 300 699 399
        check "the file is copied" until_true sh -c 'xclip -selection clipboard -o -t TARGETS | grep -qx text/uri-list'
        nautilus --new-window "$HOME/folder" > "$HOME/nautilus.log" 2>&1 & pids+=($!)
        check "the file manager opens" opens org.gnome.Nautilus
        sleep 2.5
        read -r x y w h <<< "$(area org.gnome.Nautilus)"
        mouse "move $((x + w * 2 / 3)) $((y + h * 2 / 3))" "wait 0.2" click "wait 0.5"
        chord v
        pasted_file() { cmp "$(newest)" "$HOME/folder/$(basename "$(newest)")"; }
        check "it can be pasted into a folder" until_true pasted_file
        sleep 0.5
        look pasted-file
        chord w
        check "the file manager closes" until_true hidden org.gnome.Nautilus
    fi

    echo "Record a region"
    send record
    until_true shown "$dialog" && sleep 1
    look dialog
    answer share
    check "the monitor can be selected from" opens "$overlay"
    check "it is covered" until_true is_at "$overlay" "0 0 1280 800"
    region 400 300 799 499
    check "the controls appear" shown "$bar"
    look waiting
    read -r x y <<< "$(on_bar 60)"
    drag "$x" "$y" "$x" 580
    check "they can be moved out of the way" until_true below 500
    sleep 0.6
    mouse "move $(on_bar $start)" click
    check "the recording starts" until_true grep -q "video recording started" "$log"
    for x in 420 480 540 600 660 720 780; do mouse "move $x 400" "wait 0.1"; done
    sleep 1.5
    look recording
    send record
    check "it is saved" until_true recordings_are 1
    clip=$(newest) && [ -z "$shots" ] || cp "$clip" "$shots"
    echo "      $(length "$clip") ms and $(frames "$clip") pictures"
    check "it has the size of the region" size_is "$clip" 400x200
    check "it is as long as it took" test "$(length "$clip")" -ge 1500
    check "the controls close" until_true hidden "$bar"

    echo "Record everything"
    check "the choice is remembered" test -s "$token"
    check "only the user can read that" test "$(stat -c %a "$token")" = 600
    send record
    check "the desktop does not ask again" opens "$overlay"
    check "it is still remembered" test -s "$token"
    mouse "move 900 600" click "wait 0.4"
    press Return
    until_true shown "$bar" && sleep 0.5
    look everything
    read -r x y _ <<< "$(area "$bar")"
    mouse "move $(on_bar $start)" click
    check "the controls get out of the way" until_true hidden "$bar"
    until_true sh -c '[ $(grep -c "video recording started" "$0") = 2 ]' "$log"
    sleep 1.5
    send record
    check "it is saved" until_true recordings_are 2
    clip=$(newest) && [ -z "$shots" ] || cp "$clip" "$shots"
    check "it has the size of the monitor" size_is "$clip" 1280x800
    ffmpeg -v error -y -i "$clip" -frames:v 1 "$work/first.png"
    check "the controls are not in it" sh -c '! "$@"' - test "$(convert "$work/first.png" -crop "1x1+$((x + 8))+$((y + 8))" -format '%[fx:maxima<0.2]' info:)" = 1

    echo "Stop sharing"
    send record
    region 400 300 799 499
    send record
    until_true sh -c '[ $(grep -c "video recording started" "$0") = 3 ]' "$log"
    sleep 1.2
    # The sign at the top that the screen is shared. Our mouse counts, too.
    mouse "move 1184 16" "wait 0.2" click
    check "stopping it in the desktop saves the recording" until_true recordings_are 3
    check "it has what was there before" test "$(length "$(newest)")" -ge 900
    check "the controls close" until_true hidden "$bar"
    send show
    check "the main window opens" opens PickPic
    evaluate "global.get_window_actors().map(a => a.meta_window).filter(w => w.title == 'PickPic').forEach(w => w.maximize(3))"
    sleep 1
    look main
    # Our mouse was stopped, too.
    exec 7>&-
    python3 "$here/gnome-input.py" < "$work/input" & pids+=($!)
    exec 7> "$work/input"
    sleep 1
    read -r x y _ <<< "$(area PickPic)"
    # Below its title bar.
    copies_and_pastes "$x" $((y + 36))
elif [ "$part" = none ]; then
    # Debian 10 has only an earlier version of the library.
    mkdir "$work/lib" && touch "$work/lib/libpipewire-0.3.so.0"
    configure mp4
    share "Monitor: HEADLESS-1"
    # Nor is there XWayland, which knows how the monitors are arranged.
    launch -u DISPLAY LD_LIBRARY_PATH="$work/lib"
    send record
    check "it is explained what is missing" until_true grep -q "ERROR pickpic.*needs PipeWire 0.3" "$log"
    check "the desktop is not asked" test ! -e "$work/asked"
    send region
    check "single pictures work" opens "$overlay"
    region 100 100 299 199
    check "they are saved" until_true sh -c 'ls "$0"/*.png' "$pictures"
    check "they have the right size" size_is "$(newest)" 200x100
    send show
    check "the main window opens" opens PickPic
    sleep 0.5
    look main
    sed -i '/ERROR pickpic.*needs PipeWire/d' "$log"
fi

echo "The end"
# Not every desktop here can do that.
sed -i '/cannot show a notification/d' "$log"
send quit
check "the program ends" until_true sh -c "! kill -0 $app"
wait "$app"
check "it does not crash at the end" test $? = 0
check "nothing went wrong" sh -c '! grep -E "(ERROR|WARN ) pickpic|panicked" "$0"' "$log"
if [ "$failures" -gt 0 ]; then
    grep -vE 'registered hotkey|the stream' "$log" | tail -n 40 | sed 's/^/      /'
    echo "$failures failed"
    exit 1
fi
echo "passed"
