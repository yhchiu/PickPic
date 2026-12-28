#!/bin/bash
# End-to-end test: drives the real program with real mouse and keyboard events
# on a virtual X display and checks the files and clipboard it produces.
# Runs inside the pickpic-linux image:
#   tools/e2e-linux.sh BINARY [SCREENSHOT_DIR]
# The parts run side by side, as many as there are processors, each with its own
# display and home directory: "main" covers the whole program in English, "zh" the
# Chinese interface, the light theme and MP4 recording, "edit" the tools of the editor
# and what can be done while selecting, "flows" external programs and workflows, "sound"
# recordings with sound, "effects" image effects, "tools" the ruler and the page of
# tools, "text" reading text, which needs the models: run tools/fetch-models.sh first,
# "servers" uploads to servers, "uploads" their progress and how they are cancelled,
# "inside" the parts of windows that a click selects, "clipboard" uploading what was
# copied, "combine" joining pictures, "split" cutting them, "adjust" changing the effects
# of one picture, "saving" what files are written, "files" copying them, "asking" the
# question before an upload, "print" what comes out of a printer.
set -u
if [ -z "${PICKPIC_E2E_PART:-}" ]; then
    here=$(dirname "$0")
    logs=$(mktemp -d)
    trap 'rm -rf "$logs"' EXIT
    run() {
        local begun=$SECONDS
        PICKPIC_E2E_PART=$1 "$here/limit.sh" "${PART_SECONDS:-240}" "$here/with-xvfb.sh" dbus-run-session -- "$0" "$2" "${3:-}" > "$logs/$1" 2>&1 ||
            touch "$logs/failed"
        echo "($((SECONDS - begun)) s)" >> "$logs/$1"
    }
    # The long ones first. With more of them at once, programs would not be ready in time.
    parts="tools servers effects edit main uploads inside zh sound text flows print combine split adjust asking clipboard files saving"
    for part in $parts; do
        while [ "$(jobs -rp | wc -l)" -ge "$(nproc)" ]; do wait -n; done
        run "$part" "$@" &
    done
    wait
    for part in $parts; do
        echo "--- $part"
        cat "$logs/$part"
    done
    [ ! -e "$logs/failed" ]
    exit
fi
. "$(dirname "$0")/xdotool.sh"
bin=$(realpath "$1")
shots=${2:-}
[ "$PICKPIC_E2E_PART" = main ] || shots=${shots:+$shots/$PICKPIC_E2E_PART}
work=$(mktemp -d)
export HOME=$work/home XDG_RUNTIME_DIR=$work/run LANG=C.UTF-8 PICKPIC_LOG=debug
unset XDG_CONFIG_HOME XDG_DATA_HOME
export PICKPIC_MODELS=${PICKPIC_MODELS:-$(realpath "$(dirname "$0")/..")/models}
mkdir -p "$HOME/Pictures" "$XDG_RUNTIME_DIR" "$HOME/.config/pickpic"
chmod 700 "$XDG_RUNTIME_DIR"
cat > "$HOME/.config/pickpic/settings.toml" <<'TOML'
[output]
subfolder = ""
file_name = "shot-%i"
[capture]
scroll_delay_ms = 150
TOML
pictures=$HOME/Pictures/PickPic
settings=$HOME/.config/pickpic/settings.toml
pids=()
failures=0

cleanup() {
    kill "${pids[@]}" 2>/dev/null
    rm -rf "$work"
}
trap cleanup EXIT

check() { # check DESCRIPTION COMMAND...
    local name=$1
    shift
    if "$@" >/dev/null 2>&1; then
        echo "ok    $name"
    else
        echo "FAIL  $name"
        failures=$((failures + 1))
        look "failure-$failures"
    fi
}
no_window() { ! xdotool search --name "$1"; }
until_true() { # retries for up to 8 seconds
    for _ in $(seq 80); do
        "$@" >/dev/null 2>&1 && return 0
        sleep 0.1
    done
    return 1
}
choices() { # a stand-in for zenity, which rfd falls back to, chooses the files in "chosen"
    mkdir "$work/bin"
    printf '#!/bin/sh\ncat "%s"\n' "$work/chosen" > "$work/bin/zenity"
    chmod +x "$work/bin/zenity"
    PATH=$work/bin:$PATH
}
look() { [ -z "$shots" ] || { mkdir -p "$shots" && "$bin" capture -o "$shots/$1.png"; }; }
send() { timeout 5 "$bin" "$@" || echo "      no running instance took: $*"; }
newest() { ls -t "$pictures"/*.png 2>/dev/null | head -1; }
cpu_ticks() { awk '{print $14 + $15}' "/proc/$app/stat"; }
idle_is_quiet() { # less than 5 % of one core over two seconds
    local before
    before=$(cpu_ticks) && sleep 2 && [ $(($(cpu_ticks) - before)) -lt 10 ]
}
size_is() { [ "$(identify -format '%wx%h' "$1" 2>/dev/null)" = "$2" ]; }
pixel_is() { [ "$(convert "$1" -format "%[hex:p{$2,$3}]" info: 2>/dev/null | cut -c1-6)" = "$4" ]; }
clipboard_offers() { xclip -selection clipboard -o -t TARGETS | grep -qx "$1"; }
clipboard_is() { [ "$(xclip -selection clipboard -o)" = "$1" ]; }
recorder_windows_are() { [ "$(xwininfo -root -tree | grep -c '"PickPic recorder"')" = "$1" ]; }
# It is visible a moment before it has the keyboard, and does not know until then
# whether Ctrl is held.
overlay_open() { xdotool search --name '^PickPic selection$' | grep -qx "$(xdotool getwindowfocus)" && sleep 0.3; }
overlay_closed() { ! xwininfo -root -tree | grep -q '"PickPic selection"'; }
drag() {
    xdotool mousemove "$1" "$2" sleep 0.15 mousedown 1 sleep 0.1 mousemove "$((($1 + $3) / 2))" "$2" \
        sleep 0.1 mousemove "$3" "$4" sleep 0.15 mouseup 1
}

# Debian's configuration gives PrintScreen to scrot; ours leaves all keys free.
cat > "$work/openbox.xml" <<'XML'
<openbox_config xmlns="http://openbox.org/3.4/rc">
  <keyboard><keybind key="A-F4"><action name="Close"/></keybind></keyboard>
</openbox_config>
XML
start_openbox --config-file "$work/openbox.xml"
# Known pixels: left half green, right half blue.
convert -size 640x800 xc:'#20A040' xc:'#2040C0' +append "$work/root.png"
display -window root "$work/root.png"

finish() {
    errors=$(grep -E '^(ERROR|WARN).*pickpic' "$HOME/.local/share/pickpic/pickpic.log")
    [ -z "$errors" ] || echo "$errors"
    check "no errors were logged" test -z "$errors"
    echo
    if [ "$failures" -gt 0 ]; then
        echo "$failures check(s) failed"
        exit 1
    fi
    echo "all checks passed"
    exit 0
}

# By HTTP. Each becomes a file with its number in "sent". Parts run at the same time, so
# each needs a port of its own.
receive_uploads() { # receive_uploads PORT
    mkdir -p "$work/sent"
    cat > "$work/server.pl" <<'PERL'
use IO::Socket::INET;
my $server = IO::Socket::INET->new(LocalAddr => "127.0.0.1:$ARGV[1]", Listen => 5, ReuseAddr => 1) or die;
my $count = 0;
while (my $client = $server->accept) {
    my ($length, $head) = (0, "");
    while (<$client>) {
        $head .= $_;
        $length = $1 if /^content-length: (\d+)/i;
        last if /^\r?$/;
    }
    read $client, my $body, $length;
    $count++;
    open my $file, ">", "$ARGV[0]/part";
    print $file $head, $body;
    close $file;
    rename "$ARGV[0]/part", "$ARGV[0]/$count";
    my $link = "https://notes.example/$count";
    print $client "HTTP/1.1 200 OK\r\nContent-Length: ", length $link, "\r\nConnection: close\r\n\r\n$link";
    close $client;
}
PERL
    perl "$work/server.pl" "$work/sent" "$1" & pids+=($!)
}
sent_are() { [ "$(ls "$work/sent" | grep -vc part)" = "$1" ]; }
has() { grep -qaF -- "$2" "$work/sent/$1"; }

if [ "$PICKPIC_E2E_PART" = asking ]; then
    mkdir -p "$HOME/.config/pickpic/uploaders"
    for name in Files Other; do
        echo '{"Version": "14.0.0", "Name": "'$name'", "RequestURL": "http://127.0.0.1:8095/'$name'",
            "FileFormName": "file"}' > "$HOME/.config/pickpic/uploaders/$name.sxcu"
    done
    cat >> "$settings" <<'TOML'
[after_capture]
copy_image = false
upload = true
ask_upload = true
[upload]
destination = "Files"
[auto_capture]
interval_seconds = 1
limit = 1
action = "last-region"
[[workflows]]
name = "Not kept"
action = "region"
destination = ""
[workflows.after_capture]
save_file = false
copy_image = false
upload = true
ask_upload = true
[[workflows]]
name = "Clip"
action = "record"
[workflows.record]
limit_seconds = 1
[[workflows]]
name = "Keep"
action = "region"
destination = "Store"
[[servers]]
name = "Store"
protocol = "s3"
host = "http://127.0.0.1:8095"
user = "tester"
bucket = "shots"
TOML
    receive_uploads 8095
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    window() { xdotool search --onlyvisible --name '^PickPic .*Upload$'; }
    closed() { [ -z "$(window)" ]; }
    region() { # region [WORKFLOW]
        if [ $# -gt 0 ]; then send workflow "$1"; else send region; fi
        until_true overlay_open
        drag 540 200 739 299
        until_true window && sleep 0.8
        xdotool windowfocus "$(window | head -1)" sleep 0.2
    }
    entries_are() { [ "$(wc -l < "$HOME/.local/share/pickpic/history.jsonl")" = "$1" ]; }
    linked() { tail -1 "$HOME/.local/share/pickpic/history.jsonl" | grep -q "notes.example/$1"; }

    region
    look capture
    check "a capture is shown first" window
    xdotool key Return sleep 0.5
    check "Enter alone sends nothing" sent_are 0
    xdotool key Escape
    check "Escape closes the window" until_true closed
    sleep 0.5
    look cancelled
    check "and nothing is sent" sent_are 0
    check "the file is kept" size_is "$pictures/shot-1.png" 200x100
    check "and is in the history" entries_are 1

    region
    xdotool key ctrl+Return
    check "it is uploaded if one agrees" until_true sent_are 1
    check "to the usual place" has 1 'POST /Files '
    check "the link is copied" until_true clipboard_is https://notes.example/1
    check "and in the history" linked 1

    region
    at() { xdotool mousemove --window "$(window | head -1)" "$@"; }
    at 160 437 click 1 sleep 0.5
    look places
    at 146 356 sleep 0.2 click 1 sleep 0.4
    look other
    xdotool key ctrl+Return
    check "another place can be chosen" until_true sent_are 2
    check "which gets it" has 2 'POST /Other '
    check "for this time only" grep -q '^destination = "Files"' "$settings"
    until_true clipboard_is https://notes.example/2

    # Without a file and a place to go to.
    region "Not kept"
    look not-kept
    xdotool key ctrl+Return sleep 0.5
    check "it cannot be sent to nowhere" window
    xdotool key Escape
    until_true closed
    check "what is not kept is not in the history" entries_are 3
    check "nor among the files" test ! -e "$pictures/shot-4.png"

    send workflow Clip
    until_true overlay_open
    drag 540 200 739 299
    xdotool key Return
    check "a recording is shown first" until_true window
    sleep 0.8
    look recording
    xdotool windowfocus "$(window | head -1)" key alt+F4
    check "closing the window sends nothing" until_true closed
    check "the recording is kept" test -s "$(ls "$pictures"/*.gif)"
    check "so far there are two" sent_are 2

    send auto-capture
    check "automatic captures are uploaded" until_true sent_are 3
    check "without a question" closed

    "$bin" quit
    wait "$app"

    # The program does not end before everything is answered.
    "$bin" & app=$!
    pids+=("$app")
    until_true xdotool search --onlyvisible --name '^PickPic$'
    sleep 0.5
    region Keep
    xdotool windowfocus "$(xdotool search --onlyvisible --name '^PickPic$' | tail -1)" key alt+F4
    until_true no_window '^PickPic$'
    sleep 0.5
    check "the question stays when the main window closes" window
    xdotool windowfocus "$(window | head -1)" sleep 0.2 key ctrl+Return
    password() { xdotool search --onlyvisible --name '^PickPic .*Store$'; }
    check "next is the password" until_true password
    sleep 0.5
    xdotool windowfocus "$(password | head -1)" sleep 0.3 type secret
    xdotool sleep 0.3 key Return
    check "then it is uploaded" until_true sent_are 4
    gone() { ! kill -0 "$app"; }
    check "and the program ends" until_true gone
    finish
fi

if [ "$PICKPIC_E2E_PART" = print ]; then
    . "$(dirname "$0")/printers.sh"
    start_printers
    # The printers do not make copies, but it should be known that they were asked to.
    mkdir "$work/bin"
    printf '#!/bin/sh\necho "$@" >> %s/asked\nexec /usr/bin/lp "$@"\n' "$work" > "$work/bin/lp"
    chmod +x "$work/bin/lp"
    export PATH=$work/bin:$PATH
    convert -size 800x400 xc:'#C02020' "$work/wide.png"
    convert -size 600x1500 xc:'#C02020' xc:'#20A040' xc:'#2040C0' -append "$work/long.png"
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    window() { xdotool search --onlyvisible --name '^PickPic .*Print$'; }
    show() { # show FILE
        send print "$1"
        until_true window
        print=$(window | head -1)
        xdotool windowmove "$print" 60 40 windowfocus "$print" sleep 1.5
    }
    # 800 pixels are 212 mm, more than is free across an upright page.
    show "$work/wide.png"
    look wide
    xdotool key ctrl+p
    check "a picture is printed" until_true pages_are wide 1
    check "its window closes" until_true no_window '^PickPic .*Print$'
    page_of wide 1 "$work/page.png"
    check "on the default paper" grep -q '^Page size: *595 x 842' <(pdfinfo "$(job wide)")
    # From 52 to 158 mm on the paper, and from 43 to 254 mm.
    check "turned, since it gets larger that way" pixel_like "$work/page.png" 105 50 C02020
    check "in the middle" pixel_like "$work/page.png" 105 247 C02020
    check "in its size" pixel_like "$work/page.png" 47 148 FFFFFF
    # Each color is 397 mm long.
    show "$work/long.png"
    look long
    xdotool mousemove 80 363 click 1 sleep 0.6
    look pages
    xdotool mousemove 590 87 sleep 0.1 mousemove 598 87 click --repeat 5 --delay 150 1 sleep 0.5
    look last-page
    xdotool mousemove 90 630 sleep 0.1 mousemove 97 637 click 1
    check "a long one takes several pages" until_true pages_are long 5
    page_of long 1 "$work/page.png"
    check "as wide as its size asks for" pixel_like "$work/page.png" 30 20 C02020
    page_of long 5 "$work/page.png"
    check "up to the end" pixel_like "$work/page.png" 105 15 2040C0
    check "which leaves the rest empty" pixel_like "$work/page.png" 105 280 FFFFFF
    check "the options are kept" grep -q '^several_pages = true' "$settings"
    # Another printer and paper, from the editor.
    "$bin" open "$work/wide.png"
    until_true xdotool search --onlyvisible --name Editor
    editor=$(xdotool search --onlyvisible --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor" sleep 0.8
    look editor
    xdotool key ctrl+p
    until_true window
    print=$(window | head -1)
    xdotool windowmove "$print" 60 40 windowfocus "$print" sleep 1.5 mousemove 200 111 click 1 sleep 0.5
    look printers
    xdotool mousemove 150 180 click 1 sleep 0.8 mousemove 129 255 click 1 sleep 0.3 key ctrl+a type 2
    xdotool sleep 0.2 key Return sleep 0.3 mousemove 80 330 sleep 0.1 mousemove 80 329 click 1 sleep 0.4
    look copies
    xdotool key ctrl+p
    check "the editor can print" until_true pages_are PickPic 1
    check "two copies" grep -q -- "-d Other -n 2 " "$work/asked"
    check "on another printer" until_true grep -q '^printer = "Other"' "$settings"
    page_of PickPic 1 "$work/page.png"
    check "as large as the page allows" pixel_like "$work/page.png" 14 148 C02020
    xdotool windowfocus "$editor" key alt+F4 sleep 0.5
    "$bin" quit
    wait "$app"

    # As a task after each capture, and without printers.
    rm $printed/*
    sed -i '/^\[after_capture\]/,/^\[/s/^print = false/print = true/' "$settings"
    mkdir "$work/none"
    printf '#!/bin/sh\n' > "$work/none/lpstat"
    chmod +x "$work/none/lpstat"
    PATH=$work/none:$PATH "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send region
    until_true overlay_open
    drag 300 200 499 299
    check "captures can be printed" until_true window
    print=$(window | head -1)
    xdotool windowmove "$print" 60 40 windowfocus "$print" sleep 1
    look no-printer
    xdotool key ctrl+p sleep 0.5
    check "but not without a printer" window
    xdotool key Escape
    check "Escape closes the window" until_true no_window '^PickPic .*Print$'
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = files ]; then
    sed -i 's/^file_name = .*/file_name = "a shot %i"/' "$settings"
    cat >> "$settings" <<'TOML'
[[workflows]]
name = "Clip"
action = "record"
[workflows.record]
limit_seconds = 1
[workflows.after_capture]
copy_file = true
TOML
    "$bin" & app=$!
    pids+=("$app")
    until_true xdotool search --onlyvisible --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 20 10 windowfocus "$main" sleep 1
    look page
    as() { xclip -selection clipboard -o -t "$1"; }
    copied_is() { [ "$(as text/uri-list | tr -d '\r')" = "file://$1" ]; }
    folder=$HOME/Pictures/PickPic
    # It cannot be copied without being saved, so that comes with it.
    xdotool mousemove 231 402 click 1 sleep 0.3 mousemove 231 470 click 1 sleep 0.5
    look chosen
    send region
    until_true overlay_open
    drag 980 200 1179 299
    check "the file itself is copied" until_true copied_is "$folder/a%20shot%201.png"
    look toast
    check "it is the capture" size_is "$folder/a shot 1.png" 200x100
    check "file managers can paste it" test "$(as x-special/gnome-copied-files)" = $'copy\n'"file://$folder/a%20shot%201.png"
    check "text fields get its path" clipboard_is "$folder/a shot 1.png"

    # What is copied next takes its place, and the other way round.
    echo untouched | xclip -selection clipboard
    check "something else can be copied" clipboard_is untouched
    send workflow Clip
    until_true overlay_open
    drag 980 200 1179 299
    xdotool key Return
    check "a recording is copied as well" until_true copied_is "$folder/a%20shot%202.gif"
    echo untouched | xclip -selection clipboard
    # The recording comes first, and cannot be copied as a picture.
    xdotool windowfocus "$main" mousemove 102 149 click 1 sleep 0.8 mousemove 221 293 click 1 sleep 0.5
    look history
    xdotool mousemove 245 360 click 1
    check "the history has it too" until_true copied_is "$folder/a%20shot%202.gif"
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = saving ]; then
    # Noise makes large files.
    head -c 360000 /dev/urandom | convert -size 400x300 -depth 8 rgb:- "$work/noise.png"
    display -title "Noise" -geometry +800+400 "$work/noise.png" & pids+=($!)
    until_true xdotool search --onlyvisible --name '^Noise$'
    sed -i '1a jpeg_if_large = true\nlarge_kb = 40' "$settings"
    "$bin" & app=$!
    pids+=("$app")
    until_true xdotool search --onlyvisible --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 20 10 windowfocus "$main" sleep 1
    region() { # region X1 Y1 X2 Y2
        send region
        until_true overlay_open
        drag "$@"
        until_true overlay_closed
    }
    region 980 450 1179 599
    check "a large file becomes a JPEG" until_true size_is "$pictures/shot-1.jpg" 200x150
    check "and nothing else" test "$(ls "$pictures" | wc -l)" = 1
    region 1000 200 1199 349
    check "a small one stays a PNG" until_true size_is "$pictures/shot-2.png" 200x150
    xdotool windowfocus "$main" mousemove 102 189 click 1 sleep 0.6
    xdotool mousemove 229 519 click 1 sleep 0.6
    look page
    region 980 450 1179 599
    check "the thumbnail has the format of the picture" until_true size_is "$pictures/shot-3-thumbnail.jpg" 200x150
    region 100 200 699 499
    check "it is not larger than allowed" until_true size_is "$pictures/shot-4-thumbnail.png" 200x100
    check "the picture is saved as before" size_is "$pictures/shot-4.png" 600x300
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = adjust ]; then
    cat >> "$settings" <<'TOML'
[[effects]]
name = "Frame"
steps = [{ kind = "border", width = 10, color = [255, 0, 255] }]
[after_capture]
open_editor = true
effects = "Frame"
TOML
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send region
    until_true overlay_open
    drag 540 200 739 299
    until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor" sleep 0.8
    look before
    xdotool mousemove 973 143 click 1 sleep 0.8
    width() { # of the border
        xdotool mousemove 1062 280 sleep 0.1 mousemove 1069 286 click 1 sleep 0.3 key ctrl+a type "$1"
        xdotool sleep 0.2 key Return sleep 0.6
    }
    in_settings() { [ "$(grep -A9 "^name = \"$1\"" "$settings" | grep -m1 '^width' | tr -dc 0-9)" = "$2" ]; }
    width 20
    look changed
    xdotool key ctrl+s
    check "a picture can have other effects" until_true size_is "$pictures/shot-1.png" 240x140
    check "the set stays as it is" in_settings Frame 10
    # The number tool has the widest controls.
    xdotool key n sleep 0.4
    look number-tool
    xdotool mousemove 922 570 sleep 0.1 mousemove 930 577 click 1 sleep 0.6 key ctrl+s
    check "the changes can be undone" until_true size_is "$pictures/shot-2.png" 220x120
    width 30
    xdotool mousemove 1047 540 sleep 0.1 mousemove 1047 543 click 1 sleep 0.6
    check "they can become a new set" until_true in_settings "Frame 1" 30
    check "without changing the old one" in_settings Frame 10
    width 40
    xdotool mousemove 920 540 sleep 0.1 mousemove 920 543 click 1 sleep 0.6
    check "or go into the set" until_true in_settings "Frame 1" 40
    look kept
    xdotool key ctrl+s
    check "the picture has them" until_true size_is "$pictures/shot-3.png" 280x180
    xdotool windowfocus "$editor" key alt+F4
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = combine ]; then
    mkdir "$work/files"
    convert -size 200x100 xc:'#C02020' "$work/files/a red.png"
    convert -size 100x100 xc:'#20A040' "$work/files/b green.png"
    convert -size 50x25 xc:'#2040C0' "$work/files/c blue.png"
    # In that folder, so that shells sort the names.
    combine() { (cd "$work/files" && "$bin" combine "$@"); }
    combine "a red.png" "b green.png" "c blue.png" -o "$work/down.png"
    check "pictures are joined below each other" size_is "$work/down.png" 200x225
    check "in their order" pixel_is "$work/down.png" 5 150 20A040
    check "with nothing beside the smaller ones" sh -c 'convert "$0" -format "%[fx:p{150,150}.a]" info: | grep -qx 0' "$work/down.png"
    three=("a red.png" "b green.png" "c blue.png")
    combine "${three[@]}" --across --gap 10 --align end --background FFFF00 -o "$work/across.png"
    check "or side by side" size_is "$work/across.png" 370x100
    check "with a gap" pixel_is "$work/across.png" 205 50 FFFF00
    check "at the other end" pixel_is "$work/across.png" 340 90 2040C0
    combine "${three[@]}" --same-size --per-line 2 -o "$work/same.png"
    check "in the same size, in several columns" size_is "$work/same.png" 400x300
    combine "a red.png" "b green.png" -o "b green.png" 2> /dev/null
    check "a picture is never replaced" size_is "$work/files/b green.png" 100x100

    choices
    "$bin" & app=$!
    pids+=("$app")
    until_true xdotool search --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 1.2 mousemove 232 464 click 1 sleep 0.6
    printf '%s\n' "$work/files/b green.png" "$work/files/a red.png" > "$work/chosen"
    xdotool mousemove 700 600 click --repeat 12 --delay 60 5 sleep 0.8
    look tools
    xdotool mousemove 420 617 click 1
    window() { xdotool search --onlyvisible --name '^PickPic .*Combine pictures$'; }
    check "a window shows the chosen pictures" until_true window
    combine=$(window | head -1)
    xdotool windowmove "$combine" 60 40 windowfocus "$combine" sleep 1
    look chosen
    # The green one first, and next to each other.
    xdotool mousemove 152 227 click 1 sleep 0.3 mousemove 520 565 click 1 sleep 0.4
    echo "not a picture" > "$work/files/d broken.png"
    printf '%s\n' "$work/files/c blue.png" "$work/files/d broken.png" > "$work/chosen"
    xdotool mousemove 130 87 click 1 sleep 1.2
    # In the middle, with 20 pixels of white in between.
    xdotool mousemove 672 565 click 1 sleep 0.3 mousemove 445 599 click 1 sleep 0.3
    xdotool mousemove 393 599 click 1 sleep 0.3 key ctrl+a type 20
    xdotool sleep 0.2 key Return sleep 0.5
    look options
    xdotool mousemove 400 637 click 1
    editor() { xdotool search --onlyvisible --name '^PickPic .*Editor$'; }
    check "the result opens in the editor" until_true editor
    xdotool windowfocus "$(editor | head -1)" sleep 0.8
    look editor
    xdotool key ctrl+s
    check "it can be saved" until_true size_is "$pictures/shot-1.png" 390x100
    check "the pictures are in the new order" pixel_is "$pictures/shot-1.png" 50 5 20A040
    check "with the gap" pixel_is "$pictures/shot-1.png" 110 50 FFFFFF
    check "and in the middle" pixel_is "$pictures/shot-1.png" 365 50 2040C0
    check "with nothing above" pixel_is "$pictures/shot-1.png" 365 30 FFFFFF
    check "the options are kept" until_true grep -q '^across = true' "$settings"
    # Captures from the history are added to the same window.
    xdotool windowraise "$main" windowfocus "$main" sleep 0.5 mousemove 232 199 click 1 sleep 1.2
    xdotool mousemove 443 343 click 1 sleep 0.5
    look menu
    first=$(editor)
    xdotool mousemove 480 444 click 1 sleep 1.5
    look more
    # winit does not report a jump to where the pointer was in this window before.
    xdotool mousemove 390 630 sleep 0.1 mousemove 400 637 click 1
    second_editor() { editor | grep -vx "$first"; }
    until_true second_editor
    xdotool windowfocus "$(second_editor | head -1)" sleep 0.8 key ctrl+s
    check "pictures from the history are added" until_true size_is "$pictures/shot-2.png" 800x100
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = split ]; then
    mkdir -p "$work/files"
    # Three stripes, and one color that is only in the last one.
    convert -size 300x300 xc:'#C02020' xc:'#20A040' xc:'#2040C0' -append "$work/files/long.png"
    count() { [ "$(ls "$1" 2>/dev/null | wc -l)" = "$2" ]; }
    "$bin" split "$work/files/long.png" --height 400 > "$work/listed"
    check "a command cuts pictures" count "$work/files/long" 3
    check "and prints where they are" test "$(sed -n 3p "$work/listed")" = "$work/files/long/long-3.png"
    check "the last one is smaller" size_is "$work/files/long/long-3.png" 300x100
    whole() { ! "$bin" split "$work/files/long.png" --columns 1; }
    check "nothing to cut is an error" whole
    choices
    "$bin" & app=$!
    pids+=("$app")
    until_true xdotool search --onlyvisible --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 1.2 mousemove 232 464 click 1 sleep 0.6
    echo "$work/files/long.png" > "$work/chosen"
    xdotool mousemove 700 600 click --repeat 12 --delay 60 5 sleep 0.8
    look tools
    xdotool mousemove 420 700 click 1
    window() { xdotool search --onlyvisible --name '^PickPic .*Split a picture$'; }
    check "a window shows the chosen picture" until_true window
    split=$(window | head -1)
    xdotool windowmove "$split" 60 40 windowfocus "$split" sleep 1
    look chosen
    xdotool mousemove 425 638 click 1 sleep 0.3 key ctrl+a type 3
    xdotool sleep 0.2 key Return sleep 0.4 mousemove 96 676 click 1
    check "the pieces go to a new folder" until_true count "$work/files/long (2)" 3
    check "each has its part" pixel_is "$work/files/long (2)/long-2.png" 150 5 20A040
    sleep 0.4
    look done
    xdotool mousemove 200 638 click 1 sleep 0.4
    look by-size
    check "the options are kept" until_true grep -q '^by_size = true' "$settings"
    # From the history, in the same window.
    send region
    until_true overlay_open
    drag 1080 100 1179 249
    until_true test -s "$pictures/shot-1.png"
    xdotool windowraise "$main" windowfocus "$main" sleep 0.5 mousemove 232 199 click 1 sleep 1.2
    xdotool mousemove 443 343 click 1 sleep 0.5
    look menu
    xdotool mousemove 459 479 click 1 sleep 1.2 windowraise "$split" windowfocus "$split" sleep 0.3
    check "the history uses the same window" test "$(window | wc -l)" = 1
    xdotool mousemove 110 638 sleep 0.1 mousemove 116 638 click 1 sleep 0.4 mousemove 90 670 sleep 0.1 mousemove 96 676 click 1
    check "and splits its picture" until_true count "$pictures/shot-1" 3
    check "into equal parts" size_is "$pictures/shot-1/shot-1-3.png" 100x50
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = clipboard ]; then
    # One service has a field for text, the other takes files.
    printf '[upload]\ndestination = "Notes"\n' >> "$settings"
    mkdir -p "$HOME/.config/pickpic/uploaders"
    echo '{"Version": "14.0.0", "Name": "Notes", "RequestURL": "http://127.0.0.1:8096/notes",
        "Body": "MultipartFormData", "Arguments": {"content": "{input}"}}' > "$HOME/.config/pickpic/uploaders/notes.sxcu"
    echo '{"Version": "14.0.0", "Name": "Files", "RequestURL": "http://127.0.0.1:8096/files", "FileFormName": "file"}' \
        > "$HOME/.config/pickpic/uploaders/files.sxcu"
    receive_uploads 8096
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    window() { xdotool search --onlyvisible --name '^PickPic .*Upload the clipboard$'; }
    no_upload_window() { [ -z "$(window)" ]; }
    ask() { # opens the window for what is on the clipboard
        send upload-clipboard
        until_true window && sleep 0.8
        xdotool windowfocus "$(window | head -1)" sleep 0.2
    }

    printf 'a note & "more"\nin two lines' | xclip -selection clipboard
    ask
    look text
    check "nothing is sent before one agrees" sent_are 0
    xdotool key ctrl+Return
    check "text goes to the service" until_true sent_are 1
    check "into its field for text" has 1 $'name="content"\r\n\r\na note & "more"\nin two lines\r\n'
    check "and not as a file" sh -c '! grep -qa filename= "$0"' "$work/sent/1"
    check "the link is copied" until_true clipboard_is https://notes.example/1
    check "the window closes" until_true no_upload_window

    printf 'secret' | xclip -selection clipboard
    ask
    xdotool key Escape
    check "Escape sends nothing" until_true no_upload_window
    check "so far there is one" sent_are 1

    printf 'old' | xclip -selection clipboard
    ask
    xdotool mousemove --window "$(window | head -1)" 200 100 click 1 sleep 0.2 key ctrl+a sleep 0.1 type 'new words'
    xdotool sleep 0.3 key ctrl+Return
    check "the text can be changed" until_true sent_are 2
    check "to other words" has 2 $'\r\n\r\nnew words\r\n'
    # Copied when the reply is there, which must not replace what comes next.
    until_true clipboard_is https://notes.example/2

    convert -size 120x80 xc:'#C02020' "$work/red.png"
    xclip -selection clipboard -t image/png -i "$work/red.png"
    ask
    look picture
    xdotool key ctrl+Return
    check "a picture is uploaded" until_true sent_are 3
    check "as a file" has 3 'Content-Type: image/png'
    until_true clipboard_is https://notes.example/3

    printf 'file://%s\r\nfile://%s\r\nfile://%s\r\n' "$work/red.png" "$settings" "$work" |
        xclip -selection clipboard -t text/uri-list
    ask
    look files
    xdotool key ctrl+Return
    check "files are uploaded, but no folders" until_true sent_are 5
    check "with their names" sh -c 'cat "$0/4" "$0/5" | grep -qa "filename=\"settings.toml\""' "$work/sent"
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = inside ]; then
    # A window with a panel that has a border, and a button and a photo in it.
    convert -size 600x400 xc:'#F0F1F3' -fill white -stroke '#C8CCD2' -draw 'rectangle 40,30 339,229' \
        -stroke none -fill '#2563EB' -draw 'roundrectangle 60,50 179,89 6,6' \
        \( -size 120x90 xc:gray +noise Random \) -geometry +200+110 -composite "$work/window.png"
    display -title "A program" -geometry +10+150 "$work/window.png" & pids+=($!)
    check "there is a window to look into" until_true xdotool search --onlyvisible --name '^A program$'
    [ "$failures" = 0 ] || finish
    sleep 0.5
    window=$(xdotool search --onlyvisible --name '^A program$' | head -1)
    # xdotool adds the frame twice.
    read -r X Y WIDTH HEIGHT < <(xwininfo -id "$window" | awk '/Absolute|Width|Height/ { printf "%s ", $NF }')
    read -r left right top bottom < <(xprop -id "$window" _NET_FRAME_EXTENTS | sed 's/.*= //; s/,//g')
    framed=$((WIDTH + left + right))x$((HEIGHT + top + bottom))
    echo "      window at $X, $Y, with its frame $framed"
    "$bin" --hidden & app=$!
    pids+=("$app")
    sleep 1.5
    at() { xdotool mousemove $((X + $1)) $((Y + $2)) sleep 0.3; }
    begin() { # begin COMMAND X Y
        before=$(newest)
        send "$1"
        until_true overlay_open
        at "$2" "$3"
    }
    larger() { xdotool click --repeat "$1" --delay 100 4 sleep 0.3; }
    smaller() { xdotool click --repeat "$1" --delay 100 5 sleep 0.3; }
    another() { [ "$(newest)" != "$before" ]; }
    taken_is() { until_true another && until_true size_is "$(newest)" "$1"; }
    click() { xdotool click 1; until_true overlay_closed; }

    begin region 80 70
    look button
    click
    check "a click takes the button at the pointer" taken_is 120x40
    check "and nothing around it" pixel_is "$(newest)" 60 0 2563EB
    begin region 260 150
    look photo
    click
    check "a photo is one part" taken_is 120x90
    begin region 80 70
    larger 1
    look panel
    # It stays while the pointer is in it.
    at 210 120
    click
    check "the wheel goes to the panel with its border" taken_is 300x200
    begin region 80 70
    larger 3
    click
    check "then, after what is in its frame, to the window" taken_is "$framed"
    begin region 80 70
    larger 9
    smaller 3
    click
    check "up to the screen and back again" taken_is 300x200
    begin region 80 70
    xdotool key e sleep 0.3
    look windows-only
    click
    check "E is for whole windows" taken_is "$framed"
    begin region 80 70
    drag $((X + 80)) $((Y + 70)) $((X + 129)) $((Y + 99))
    until_true overlay_closed
    check "a drag is not held up by parts" taken_is 50x30
    # The toolbar appears below the first one.
    begin region 260 150
    xdotool keydown ctrl sleep 0.2 click 1 sleep 0.4
    at 80 70
    xdotool click 1 sleep 0.4 keyup ctrl sleep 0.2
    look two-parts
    xdotool key Return
    until_true overlay_closed
    check "several parts can be combined" taken_is 260x150

    begin ruler 80 70
    sleep 0.6
    smaller 1
    look ruler
    xdotool click 1 sleep 0.4 key Return
    until_true overlay_closed
    check "the ruler gets to parts with the wheel" until_true clipboard_is "600 × 400"
    begin region 800 -60
    click
    check "a click on the desktop still takes all of it" taken_is 1280x800
    begin region 800 -60
    smaller 1
    look desktop
    click
    check "and the wheel the half in one color" taken_is 640x800
    begin read-text 80 70
    xdotool key Escape
    check "Escape still cancels" until_true overlay_closed

    "$bin" quit
    until_true no_window '^PickPic'
    sed -i 's/^detect_parts = .*/detect_parts = false/' "$settings"
    "$bin" --hidden & app=$!
    pids+=("$app")
    sleep 1
    begin region 80 70
    click
    check "the setting turns it off" taken_is "$framed"
    begin region 80 70
    xdotool key e sleep 0.6
    click
    check "and E on again" taken_is 120x40
    "$bin" quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = zh ]; then
    cat >> "$settings" <<TOML
[general]
language = "traditional-chinese"
theme = "light"
[record]
format = "mp4"
fps = 15
[[effects]]
name = "全部效果"
steps = [
    { kind = "text", text = "範例文字 © %y", size = 36, place = "everywhere", opacity = 30 },
    { kind = "picture", path = "$work/logo.png" },
    { kind = "border" },
    { kind = "shadow", background = [255, 255, 255] },
    { kind = "scale", percent = 80 },
    { kind = "fit", width = 500 },
]
[[effects]]
name = "網站"
steps = [{ kind = "text", place = "bottom-right" }, { kind = "shadow" }]
[[effects]]
name = "少了圖片"
steps = [{ kind = "picture" }]
TOML
    convert -size 160x60 xc:'#C02020' "$work/logo.png"
    "$bin" & app=$!
    pids+=("$app")
    check "main window opens without a command" until_true xdotool search --name '^PickPic$'
    sleep 1
    look main
    xdotool mousemove 640 600 click --repeat 15 5 sleep 0.5
    look recording-options
    send region
    until_true overlay_open
    xdotool mousemove 500 300
    sleep 0.4
    look overlay
    xdotool key Escape
    until_true overlay_closed
    send record
    until_true overlay_open
    # An odd size, which the H.264 pixel format cannot represent.
    drag 900 600 1100 720
    xdotool key Return
    check "recording controls appear" until_true recorder_windows_are 5
    # The first use loads ffmpeg from disk, which may take a while.
    log=$HOME/.local/share/pickpic/pickpic.log
    check "recording starts" sh -c 'until grep -q "video recording started" "$0"; do sleep 0.1; done' "$log"
    for i in $(seq 10); do
        xdotool mousemove $((910 + i * 15)) 650
        sleep 0.2
    done
    look recording
    # What moves during a pause must not be in the video, nor the time it takes.
    send pause
    sleep 0.3
    look recording-paused
    convert -size 260x180 xc:'#C02020' "$work/red.png"
    display -geometry +870+570 "$work/red.png" & red=$!
    covered() { "$bin" capture 900,600,200x120 -o "$work/covered.png" && pixel_is "$work/covered.png" 100 60 C02020; }
    check "something else is on the screen during the pause" until_true covered
    sleep 2
    kill "$red"
    until_true no_window red.png
    sleep 0.5
    send pause
    sleep 0.5
    send record
    check "recording ends" until_true recorder_windows_are 0
    check "MP4 is saved" test -s "$pictures/shot-1.mp4"
    red=$(ffmpeg -v error -i "$pictures/shot-1.mp4" -vf scale=8:8 -f rawvideo -pix_fmt rgb24 - |
        od -An -v -t u1 -w192 | awk '$1 > 150 && $2 < 90' | wc -l)
    echo "      frames from the pause: $red"
    check "the pause is not in the video" test "$red" = 0
    info=$(ffprobe -v error -select_streams v -count_frames -of csv=p=0 \
        -show_entries stream=codec_name,width,height,pix_fmt,nb_read_frames "$pictures/shot-1.mp4")
    echo "      ffprobe: $info"
    check "MP4 is playable H.264 with even sides" grep -Eq '^h264,200,120,yuv420p,' <<< "$info"
    check "MP4 has about 15 frames per second" test "${info##*,}" -ge 25 -a "${info##*,}" -le 65
    look toast
    send quit
    gone() { ! kill -0 "$app"; }
    until_true gone

    # File names follow the clock of the system unless another zone is chosen.
    sed -i 's/^file_name = .*/file_name = "zone-%d-%h"/; s/^format = "mp4"/format = "gif"/' "$settings"
    for zone in "" Pacific/Kiritimati; do
        extension=png
        if [ -n "$zone" ]; then
            extension=webp
            sed -i 's/^format = "png"/format = "webp"/; s/^webp_lossless = .*/webp_lossless = false/' "$settings"
        fi
        sed -i "s|^timezone = .*|timezone = \"$zone\"|" "$settings"
        TZ=XST-9 "$bin" --hidden & app=$!
        pids+=("$app")
        until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
        sleep 0.3
        expected=zone-$(TZ=$([ -n "$zone" ] && echo XST-14 || echo XST-9) date +%d-%H).$extension
        send fullscreen
        check "file name uses ${zone:-the time zone of the system}" until_true test -s "$pictures/$expected"
        if [ -z "$zone" ]; then send quit; until_true gone; fi
    done
    check "WebP is saved with loss as configured" test "$(head -c 16 "$pictures/$expected" | tail -c 4)" = "VP8 "
    send show
    until_true xdotool search --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 0.8 mousemove 232 504 click 1 sleep 0.5
    look zone
    xdotool mousemove 650 321 click 1 sleep 0.4 type 'asia ta'
    sleep 0.4
    look zones
    xdotool key Escape sleep 0.3 mousemove 232 224 click 1 sleep 0.4 mousemove 700 500 click --repeat 10 5 sleep 0.5
    look saving
    xdotool mousemove 232 344 click 1 sleep 0.5 mousemove 390 180 click 1 sleep 0.5
    look workflows
    xdotool mousemove 232 264 click 1 sleep 0.8
    look effects
    xdotool mousemove 700 500 click --repeat 5 5 sleep 0.5
    look effects-middle
    xdotool click --repeat 15 5 sleep 0.5
    look effects-end
    send quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = effects ]; then
    convert -size 40x20 xc:'#C02020' "$work/logo.png"
    mkdir -p "$HOME/.config/pickpic/uploaders" "$HOME/.config/pickpic/stamps"
    convert -size 80x40 xc:'#3050A0' "$HOME/.config/pickpic/stamps/seal.png"
    convert -size 30x60 xc:'#30A050' "$HOME/.config/pickpic/stamps/tall.png"
    echo '{"Name": "local", "RequestURL": "http://127.0.0.1:9/", "FileFormName": "file"}' \
        > "$HOME/.config/pickpic/uploaders/local.sxcu"
    cat >> "$settings" <<TOML
[after_capture]
effects = "Frame"
[[effects]]
name = "Frame"
[[effects.steps]]
kind = "border"
width = 10
color = [255, 0, 255]
[[effects]]
name = "Half and mark"
[[effects.steps]]
kind = "scale"
percent = 50
[[effects.steps]]
kind = "picture"
path = "$work/logo.png"
place = "top-left"
margin = 5
opacity = 100
[[effects]]
name = "Card"
[[effects.steps]]
kind = "round"
radius = 16
[[effects.steps]]
kind = "border"
width = 5
color = [255, 0, 255]
follow = true
[[effects]]
name = "Scrap"
[[effects.steps]]
kind = "colors"
invert = true
[[effects.steps]]
kind = "torn"
depth = 20
bottom = true
[[effects.steps]]
kind = "rotate"
degrees = 90
[[effects]]
name = "Upside down"
[[effects.steps]]
kind = "rotate"
degrees = 180
[[effects.steps]]
kind = "scale"
percent = 150
[[effects.steps]]
kind = "border"
width = 10
color = [255, 0, 255]
[[effects]]
name = "Broken"
[[effects.steps]]
kind = "picture"
path = "/nowhere/logo.png"
[[workflows]]
name = "Marked"
action = "region"
[workflows.after_capture]
effects = "Half and mark"
[[workflows]]
name = "Edited"
action = "region"
[workflows.after_capture]
open_editor = true
effects = "Frame"
[[workflows]]
name = "Turned"
action = "region"
[workflows.after_capture]
open_editor = true
effects = "Upside down"
[[workflows]]
name = "Unmarked"
action = "region"
destination = "local"
[workflows.after_capture]
save_file = false
upload = true
effects = "Broken"
TOML
    n=0
    next() { n=$((n + 1)) file=$pictures/shot-$n.png; }
    copied_size_is() { xclip -selection clipboard -o -t image/png > "$work/copied.png" && size_is "$work/copied.png" "$1"; }
    choices
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send region
    until_true overlay_open
    drag 540 200 739 299
    next
    check "a capture gets the effects" until_true size_is "$file" 220x120
    check "the border is around it" pixel_is "$file" 9 60 FF00FF
    check "the capture is inside" pixel_is "$file" 10 60 20A040
    check "the clipboard has the same picture" until_true copied_size_is 220x120
    sleep 0.3
    look toast

    send workflow Marked
    until_true overlay_open
    drag 540 200 739 299
    next
    check "a workflow has effects of its own" until_true size_is "$file" 100x50
    check "the watermark is in its place" pixel_is "$file" 5 5 C02020
    check "and as large as it should be" test "$(convert "$file" -fill black +opaque '#C02020' -trim -format '%wx%h%O' info:)" = 40x20+5+5

    # Anything done with a capture has them, but only once.
    send region
    until_true overlay_open
    xdotool key a sleep 0.2
    drag 540 200 749 299
    sleep 0.4
    xdotool key ctrl+c
    check "what the selector copies has them, too" until_true copied_size_is 230x120
    send workflow Edited
    until_true overlay_open
    drag 540 200 739 299
    check "the capture opens in the editor" until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor" sleep 0.6
    look editor
    xdotool key ctrl+s
    next
    check "the editor saves with the effects" until_true size_is "$file" 220x120
    xdotool windowfocus "$editor" key alt+F4
    until_true no_window Editor
    send open "$file"
    until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowfocus "$editor" sleep 0.6 key ctrl+s
    next
    check "a saved picture does not get them again" until_true size_is "$file" 220x120
    xdotool windowfocus "$editor" key alt+F4
    until_true no_window Editor

    # The editor shows the effects, and what is drawn goes to where the mouse is.
    send workflow Turned
    until_true overlay_open
    drag 540 200 739 299
    until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor" sleep 0.8
    on_screen() { # where the border is on the screen
        "$bin" capture -o "$work/screen.png"
        convert "$work/screen.png" -fill black +opaque '#FF00FF' -format '%@' info:
    }
    place=$(on_screen)
    check "the editor shows the effects" test "${place%%+*}" = 320x170
    IFS=x+ read -r _ _ left top <<< "$place"
    drag $((left + 60)) $((top + 40)) $((left + 160)) $((top + 100))
    sleep 0.5
    look editor-turned
    xdotool key Escape sleep 0.6
    "$bin" capture "$left,$top,320x170" -o "$work/seen.png"
    xdotool key ctrl+s
    next
    red_at() { [ "$(convert "$1" -format "%[fx:p{$2,$3}.r>0.85&&p{$2,$3}.g<0.2]" info:)" = 1 ]; }
    check "what was drawn there is saved" until_true red_at "$file" 60 70
    check "just as it was shown" test "$(compare -metric AE "$file" "$work/seen.png" null: 2>&1)" = 0
    # Cropping is about the picture as it is, which has the same middle.
    x=$((left + 160)) y=$((top + 85))
    xdotool key c sleep 0.6
    drag $((x - 50)) $((y - 25)) $((x + 49)) $((y + 24))
    sleep 0.3
    look editor-crop
    xdotool key Return sleep 0.8
    look editor-cropped
    xdotool key ctrl+s
    next
    check "cropping comes before the effects" until_true size_is "$file" 170x95
    xdotool windowfocus "$editor" key alt+F4
    until_true no_window Editor

    # Stamps of one's own.
    convert -size 400x300 xc:white "$work/blank.png"
    send open "$work/blank.png"
    until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor" sleep 0.6 mousemove 448 109 click 1 sleep 0.5
    look stamps
    xdotool mousemove 456 483 click 1 sleep 0.3 mousemove 545 337 click 1 sleep 0.3
    look stamps-placed
    # The other one, drawn as large as it should be.
    xdotool mousemove 448 109 click 1 sleep 0.4 mousemove 498 483 click 1 sleep 0.3
    drag 700 400 720 440
    sleep 0.3
    look stamps-drawn
    xdotool key ctrl+s
    next
    count() { convert "$1" -fill black +opaque "$2" -fill white -opaque "$2" -format '%[fx:int(mean*w*h+0.5)]' info:; }
    check "a picture can be a stamp" until_true test -s "$file"
    sleep 0.2
    echo "      stamped: $(count "$file" '#3050A0') and $(count "$file" '#30A050') pixels"
    check "it is stamped in its usual size" test "$(count "$file" '#3050A0')" = $((64 * 32))
    check "or as it is drawn" test "$(count "$file" '#30A050')" = $((40 * 80))
    xdotool mousemove 448 109 click 1 sleep 0.4 mousemove 646 524 click 1 sleep 0.3
    look stamps-remove
    check "removing one takes two clicks" test -e "$HOME/.config/pickpic/stamps/tall.png"
    xdotool mousemove 498 483 click 1
    check "a stamp can be removed" until_true test ! -e "$HOME/.config/pickpic/stamps/tall.png"
    sleep 0.3
    look stamps-removed
    check "without the others" test -e "$HOME/.config/pickpic/stamps/seal.png"
    xdotool key Escape sleep 0.2 windowfocus "$editor" key alt+F4
    until_true no_window Editor
    send region
    until_true overlay_open
    xdotool key a sleep 0.2
    drag 500 200 799 399
    sleep 0.4
    xdotool mousemove 822 432 click 1 sleep 0.5
    look stamps-selector
    xdotool mousemove 834 390 click 1 sleep 0.3 mousemove 570 270 click 1 sleep 0.3
    look stamps-selected
    xdotool mousemove 1238 432 click 1
    until_true overlay_closed
    next
    check "stamping while selecting saves the capture" until_true test -s "$file"
    sleep 0.2
    check "with the stamp on it" test "$(count "$file" '#3050A0')" = $((64 * 32))

    # Without the watermark, it must not get out.
    echo untouched | xclip -selection clipboard
    send workflow Unmarked
    until_true overlay_open
    drag 540 200 739 299
    next
    log=$HOME/.local/share/pickpic/pickpic.log
    check "effects that fail are reported" until_true grep -q 'ERROR.*Broken.*/nowhere/logo.png' "$log"
    check "the capture is kept as it was" until_true size_is "$file" 200x100
    sleep 1
    look failure
    check "it is not copied" clipboard_is untouched
    check "and not uploaded" sh -c '! grep -qE "Uploading|Upload failed" "$0"' "$log"

    "$bin" capture 540,200,200x100 -o "$work/plain.png"
    "$bin" capture 540,200,200x100 -o "$work/framed.png" --effects Frame
    check "the command line applies them only if asked" size_is "$work/plain.png" 200x100
    check "by their name" size_is "$work/framed.png" 220x120
    wrong() { "$bin" capture 0,0,50x50 -o "$work/wrong.png" --effects Nothing 2>&1 | grep -q 'Nothing' && [ ! -e "$work/wrong.png" ]; }
    check "and refuses unknown ones" wrong
    "$bin" capture 540,200,200x100 -o "$work/card.png" --effects Card
    clear() { [ "$(convert "$1" -format "%[fx:p{$2,$3}.a]" info:)" = 0 ]; }
    check "corners can be round" clear "$work/card.png" 0 0
    check "with a border that follows them" pixel_is "$work/card.png" 7 9 FF00FF
    check "around the capture" pixel_is "$work/card.png" 12 12 20A040
    "$bin" capture 540,200,200x100 -o "$work/scrap.png" --effects Scrap
    check "a capture can be turned" size_is "$work/scrap.png" 100x200
    check "its colors can be changed" pixel_is "$work/scrap.png" 95 5 DF5FBF
    check "its edge can be torn" clear "$work/scrap.png" 0 100
    [ -z "$shots" ] || cp "$work/card.png" "$work/scrap.png" "$shots/"

    # Files that exist already: first on the command line, then from the page.
    mkdir "$work/files"
    convert -size 60x40 xc:'#102030' "$work/files/one.png"
    convert -size 50x30 xc:'#405060' "$work/files/two.jpg"
    convert -size 40x20 xc:'#708090' "$work/files/three.gif"
    echo "no picture" > "$work/files/four.png"
    sums=$(cd "$work/files" && md5sum -- *.*)
    ! "$bin" apply Frame "$work"/files/*.* > "$work/applied" 2> "$work/refused"
    check "effects can be applied to files" test "$(wc -l < "$work/applied")" = 3
    check "which goes on after one that is no picture" grep -q 'four.png.*not a supported image' "$work/refused"
    check "a PNG stays one" size_is "$work/files/Frame/one.png" 80x60
    check "a JPEG stays one" test "$(identify -format '%m %wx%h' "$work/files/Frame/two.jpg")" = "JPEG 70x50"
    check "a GIF becomes a PNG" size_is "$work/files/Frame/three.png" 60x40
    check "no file is changed" test "$(cd "$work/files" && md5sum -- *.*)" = "$sums"
    "$bin" apply Frame "$work/files/one.png" -o "$work/elsewhere" > /dev/null
    check "they can go elsewhere" size_is "$work/elsewhere/one.png" 80x60
    send show
    until_true xdotool search --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 0.8
    look options
    xdotool mousemove 232 264 click 1 sleep 0.8
    look page
    printf '%s\n' "$work/files/one.png" "$work/files/two.jpg" > "$work/chosen"
    xdotool mousemove 832 240 click 1
    check "several files can be chosen on the page" until_true size_is "$work/files/Frame/one (2).png" 80x60
    check "and all of them are taken" until_true size_is "$work/files/Frame/two (2).jpg" 70x50
    sleep 0.5
    look page-applied
    convert -size 3000x2000 plasma:fractal "$work/files/large.png"
    yes "$work/files/large.png" | head -60 > "$work/chosen"
    xdotool mousemove 832 240 click 1
    until_true test -s "$work/files/Frame/large (2).png"
    look page-applying
    xdotool mousemove 1040 738 click 1
    results() { ls "$work/files/Frame" | grep -c '^large'; }
    # The current one is finished first. Then a message comes, and the page has more room.
    until_true xdotool search --onlyvisible --name '^PickPic notification$'
    no_more() {
        count=$(results)
        sleep 2.5
        [ "$(results)" = "$count" ] && [ "$count" -lt 30 ]
    }
    check "which can be cancelled" until_true no_more
    look page-cancelled
    has() { grep -qF "$1" "$settings"; }
    lacks() { ! has "$1"; }
    xdotool mousemove 406 382 click 1 sleep 0.4
    look page-add
    xdotool mousemove 390 517 click 1 sleep 0.4
    check "an effect can be added" until_true has 'kind = "shadow"'
    sleep 0.3
    look page-added
    # 24 more pixels on every side for the shadow.
    send last-region
    next
    check "the next capture has it" until_true size_is "$file" 268x168
    xdotool windowfocus "$main" sleep 0.3 mousemove 614 240 click 1 sleep 0.4
    send last-region
    next
    check "the effects can be switched off" until_true size_is "$file" 200x100
    send quit
    gone() { ! kill -0 "$app"; }
    until_true gone
    sed -i '/ERROR.*nowhere/d; /ERROR.*Nothing$/d' "$log"
    finish
fi

if [ "$PICKPIC_E2E_PART" = tools ]; then
    cat >> "$settings" <<'TOML'
[auto_capture]
interval_seconds = 1
limit = 3
[[effects]]
name = "Frame"
steps = [{ kind = "border", width = 5, color = [255, 0, 255] }]
[[workflows]]
name = "Watch"
action = "region"
[workflows.output]
subfolder = "watch"
file_name = "watch-%i"
[workflows.after_capture]
open_editor = true
copy_image = true
effects = "Frame"
[[workflows]]
name = "Send"
action = "fullscreen"
destination = "local"
[workflows.output]
subfolder = "sent"
[workflows.after_capture]
upload = true
TOML
    mkdir -p "$HOME/.config/pickpic/uploaders"
    echo '{"Name": "local", "RequestURL": "http://127.0.0.1:8099/", "FileFormName": "file"}' \
        > "$HOME/.config/pickpic/uploaders/local.sxcu"
    cat > "$work/server.pl" <<'PERL'
use IO::Socket::INET;
my $server = IO::Socket::INET->new(LocalAddr => "127.0.0.1:8099", Listen => 5, ReuseAddr => 1) or die;
while (my $client = $server->accept) {
    my $length = 0;
    while (<$client>) {
        $length = $1 if /^content-length: (\d+)/i;
        last if /^\r?$/;
    }
    read $client, my $body, $length;
    print $client "HTTP/1.1 200 OK\r\nContent-Length: 26\r\nConnection: close\r\n\r\nhttps://pictures.example/1";
    close $client;
}
PERL
    choices
    "$bin" & app=$!
    pids+=("$app")
    until_true xdotool search --name '^PickPic$'
    sleep 1.5
    look main

    # The ruler.
    convert -size 220x130 xc:'#C02020' "$work/red.png"
    display -geometry +300+500 "$work/red.png" & pids+=($!)
    until_true xdotool search --name red.png
    sleep 0.3
    send ruler
    until_true overlay_open
    xdotool mousemove 400 560 sleep 0.4
    look ruler-window
    drag 200 420 499 221
    sleep 0.4
    look ruler
    # One pixel to the left with the mouse, two down with the keyboard.
    drag 500 300 499 300
    xdotool key Down key Down key ctrl+c
    check "the ruler closes" until_true overlay_closed
    check "the measured size is copied" until_true clipboard_is "299 × 200"
    sleep 0.3
    look ruler-copied
    send ruler
    until_true overlay_open
    xdotool mousemove 400 560 sleep 0.2 click 1 sleep 0.4 key Return
    until_true overlay_closed
    frame=$(xprop -id "$(xdotool search --name red.png | tail -1)" _NET_FRAME_EXTENTS | cut -d= -f2 |
        awk -F, '{ print 220 + $1 + $2, "×", 130 + $3 + $4 }')
    echo "      window with its frame: $frame"
    check "a click measures a window" until_true clipboard_is "$frame"
    # Up to the edges around the pointer, which is remembered.
    send ruler
    until_true overlay_open
    xdotool mousemove 350 600 sleep 0.2 key e sleep 0.4
    look ruler-edges
    xdotool click 1 sleep 0.4 key Return
    until_true overlay_closed
    check "a click measures up to the edges" until_true clipboard_is "220 × 130"
    check "the ruler goes on like that" until_true grep -q '^ruler_edges = true' "$settings"
    send ruler
    until_true overlay_open
    xdotool mousemove 1200 400 sleep 0.4
    look ruler-room
    xdotool click 1 sleep 0.4 key Return
    until_true overlay_closed
    beside_window() { xclip -selection clipboard -o | grep -q '^1[67][0-9] × 800$'; }
    check "also up to the end of the screen" until_true beside_window
    send ruler
    until_true overlay_open
    xdotool key e sleep 0.3 key Escape
    until_true overlay_closed
    check "until it is switched back" until_true grep -q '^ruler_edges = false' "$settings"
    echo untouched | xclip -selection clipboard
    send ruler
    until_true overlay_open
    drag 200 420 499 221
    xdotool key Escape sleep 0.2 key Escape
    check "Escape leaves the ruler" until_true overlay_closed
    check "without copying" clipboard_is untouched

    # The page of tools.
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 0.8 mousemove 232 464 click 1 sleep 0.6
    look tools
    xdotool mousemove 600 458 click 1 sleep 0.2 type --delay 20 'https://pickpic.example/?q=1&lang=zh'
    sleep 0.5
    look tools-code
    echo untouched | xclip -selection clipboard
    send scan-qr
    until_true overlay_open
    drag 878 416 1054 592
    check "the code can be scanned from the screen" until_true clipboard_is 'https://pickpic.example/?q=1&lang=zh'
    xdotool windowfocus "$main" mousemove 380 531 click 1
    check "the code can be copied" until_true clipboard_offers image/png
    echo "$work/code.png" > "$work/chosen"
    xdotool mousemove 454 531 click 1
    check "the code can be saved" until_true test -s "$work/code.png"
    xdotool mousemove 520 531 click 1
    check "the code can be pinned" until_true xdotool search --name '^PickPic pin$'
    pin=$(xdotool search --name '^PickPic pin$' | tail -1)
    xdotool windowfocus "$pin" sleep 0.3 key Escape
    until_true no_window '^PickPic pin$'
    head -c 3000 /dev/zero | tr '\0' 'x' | xclip -selection clipboard
    xdotool windowfocus "$main" mousemove 600 458 click 1 sleep 0.2 key ctrl+a sleep 0.1 key ctrl+v sleep 0.6
    look tools-code-too-long
    xdotool key ctrl+a sleep 0.1 key BackSpace

    head -c 5000000 /dev/urandom > "$work/download.iso"
    sums=$("$bin" checksum "$work/download.iso")
    for program in md5sum sha1sum sha256sum sha512sum; do
        value=$($program "$work/download.iso" | cut -d' ' -f1)
        check "same as $program" grep -q " $value\$" <<< "$sums"
    done
    sha256=$(sha256sum "$work/download.iso" | cut -d' ' -f1)
    echo "$work/download.iso" > "$work/chosen"
    xdotool mousemove 410 670 click 1 sleep 1.5 mousemove 700 500 click --repeat 20 5 sleep 0.5
    look tools-checksums
    xdotool mousemove 444 448 click 1
    check "a checksum can be copied" until_true clipboard_is "$sha256"
    xdotool mousemove 650 522 click 1 sleep 0.2 key ctrl+v sleep 0.4 mousemove 700 500 click --repeat 5 5 sleep 0.5
    look tools-same
    # A single byte makes the difference.
    cp "$work/download.iso" "$work/broken.iso"
    printf x >> "$work/broken.iso"
    echo "$work/broken.iso" > "$work/chosen"
    xdotool mousemove 912 493 click 1 sleep 1.5 mousemove 700 500 click --repeat 5 5 sleep 0.5
    look tools-different

    # Auto capture, first from its button.
    kill %display 2>/dev/null
    log=$HOME/.local/share/pickpic/pickpic.log
    saved() { ls "$1" 2>/dev/null | wc -l; }
    taken() { test "$(saved "$1")" -ge "$2"; }
    ended() { test "$(grep -c 'auto capture ended' "$log")" = "$1"; }
    echo untouched | xclip -selection clipboard
    before=$(saved "$pictures")
    xdotool mousemove 700 400 click --repeat 20 4 sleep 0.4 mousemove 380 336 click 1
    check "auto capture takes the first picture" until_true taken "$pictures" $((before + 1))
    sleep 0.3
    look auto-running
    check "it ends after the number that was set" until_true ended 1
    sleep 1.5
    check "with exactly that many pictures" test "$(saved "$pictures")" = $((before + 3))
    look auto-ended
    for picture in $(ls -t "$pictures" | head -3); do
        check "$picture shows neither the main window" pixel_is "$pictures/$picture" 400 300 20A040
        check "nor a notification" pixel_is "$pictures/$picture" 1000 700 2040C0
    done
    check "the clipboard is left alone" clipboard_is untouched
    send show
    until_true xdotool search --onlyvisible --name '^PickPic$'
    sleep 1
    look auto-shown

    # A workflow with a region, which is chosen once.
    restart() { # restart WORKFLOW LIMIT
        send quit
        until_true sh -c '! kill -0 "$0"' "$app"
        sed -i "s/^workflow = .*/workflow = \"$1\"/; s/^limit = .*/limit = $2/" "$settings"
        "$bin" --hidden & app=$!
        pids+=("$app")
        until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
        sleep 0.5
    }
    restart Watch 0
    send auto-capture
    until_true overlay_open
    drag 540 200 739 299
    until_true overlay_closed
    check "a region is captured again and again" until_true taken "$pictures/watch" 3
    first=$pictures/watch/$(ls -tr "$pictures/watch" | head -1)
    check "with the effects of the workflow" size_is "$first" 210x110
    check "but without opening the editor" no_window Editor
    # While something else is chosen, the screen shows the selection.
    send region
    until_true overlay_open
    sleep 0.3
    before=$(saved "$pictures/watch")
    sleep 2.5
    check "it waits for a selection" test "$(saved "$pictures/watch")" = "$before"
    xdotool key Escape
    until_true overlay_closed
    check "and goes on afterwards" until_true taken "$pictures/watch" $((before + 2))
    send show
    until_true xdotool search --onlyvisible --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 0.8 mousemove 232 464 click 1 sleep 0.6
    look auto-page
    send auto-capture
    check "the same command ends it" until_true ended 1
    sleep 0.3
    look auto-stopped
    before=$(saved "$pictures/watch")
    sleep 1.5
    check "for good" test "$(saved "$pictures/watch")" = "$before"
    check "the clipboard still is left alone" clipboard_is untouched

    # What stands still is kept once.
    sed -i 's/^skip_unchanged = .*/skip_unchanged = true/' "$settings"
    restart Watch 0
    before=$(saved "$pictures/watch")
    send auto-capture
    until_true overlay_open
    drag 540 200 739 299
    until_true taken "$pictures/watch" $((before + 1))
    sleep 3.3
    check "a picture without changes is skipped" test "$(saved "$pictures/watch")" = $((before + 1))
    send show
    until_true xdotool search --onlyvisible --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 330 windowfocus "$main" sleep 0.8 mousemove 232 734 click 1 sleep 0.6
    look auto-skipping
    convert "$work/root.png" -fill red -draw 'rectangle 600,240 640,260' "$work/changed.png"
    display -window root "$work/changed.png"
    check "one with changes is kept" until_true taken "$pictures/watch" $((before + 2))
    sleep 2.3
    check "also once" test "$(saved "$pictures/watch")" = $((before + 2))
    send auto-capture
    until_true ended 1
    check "the others were counted" sh -c '[ "$(sed -n "s/.*auto capture ended.* \([0-9]*\) skipped$/\1/p" "$0")" -ge 4 ]' "$log"
    display -window root "$work/root.png"
    sed -i 's/^skip_unchanged = .*/skip_unchanged = false/' "$settings"

    # Uploads, until the server goes away.
    perl "$work/server.pl" & server=$!
    pids+=("$server")
    restart Send 0
    send auto-capture
    links() { test "$(grep -c '"url":"https://pictures.example/1"' "$HOME/.local/share/pickpic/history.jsonl")" -ge "$1"; }
    check "pictures are uploaded" until_true links 2
    check "without copying their links" clipboard_is untouched
    kill "$server"
    before=$(saved "$pictures/sent")
    check "without the server, pictures are still kept" until_true taken "$pictures/sent" $((before + 4))
    send auto-capture
    until_true ended 1
    count_lines() { grep -cE "^$1.*Upload failed" "$log"; }
    echo "      reported: $(count_lines ERROR), only logged: $(count_lines WARN)"
    check "the failure is reported once" test "$(count_lines ERROR)" = 1 -a "$(count_lines WARN)" -ge 2
    sleep 0.5
    look auto-failure
    send quit
    until_true sh -c '! kill -0 "$0"' "$app"
    sed -i '/Upload failed/d' "$log"
    finish
fi

if [ "$PICKPIC_E2E_PART" = servers ]; then
    # Programs find it on the bus; its password is given here.
    mkdir -p "$HOME/.local/share/keyrings"
    keyring() { printf 'secret' | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1; }
    keyring
    # Where it is started again when something asks for it.
    dbus-update-activation-environment HOME XDG_RUNTIME_DIR DISPLAY
    servers=others . "$(dirname "$0")/servers.sh"
    # Those of the other parts go on.
    end() { # end PROGRAM
        for pid in $(pgrep "$1"); do
            ! grep -qzxF "DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS" "/proc/$pid/environ" || kill "$pid"
        done
    }
    home=/home/tester log=$HOME/.local/share/pickpic/pickpic.log
    cat >> "$settings" <<'TOML'
[[workflows]]
name = "Watch"
action = "fullscreen"
destination = "Backup"
[workflows.output]
subfolder = "watch"
file_name = "watch-%i"
[workflows.after_capture]
upload = true
[[servers]]
name = "Backup"
protocol = "ftps"
host = "127.0.0.1"
port = 2121
user = "tester"
folder = "backup"
subfolder = "%i"
file_name = "screen"
TOML
    start() {
        "$bin" "$@" & app=$!
        pids+=("$app")
        until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
        sleep 0.5
    }
    stop() {
        send quit
        until_true sh -c '! kill -0 "$0"' "$app"
    }
    picture() { convert -size "$1" xc:'#C02020' "$work/$2"; }
    question() { xdotool search --onlyvisible --name "$1\$" 2>/dev/null; }
    questions_are() { [ "$(question "$1" | wc -l)" = "$2" ]; }
    answer() { # answer SERVER [KEY...] types into the window, or accepts what it asks
        until_true questions_are "$1" 1
        local window
        window=$(question "$1")
        xdotool windowfocus "$window" sleep 0.4
        "${@:2}" "$window"
        until_true sh -c '! xdotool getwindowname "$0"' "$window"
    }
    password() { xdotool type --delay 15 "$password" && xdotool sleep 0.1 key Return; }
    trust() { # The button on the right.
        local X Y WIDTH HEIGHT
        eval "$(xdotool getwindowgeometry --shell "$1" | grep -E '^(X|Y|WIDTH|HEIGHT)=')"
        xdotool mousemove --window "$1" $((WIDTH - 70)) $((HEIGHT - 28)) click 1
    }
    dismiss() { xdotool key Escape; }
    kept() { secret-tool lookup application pickpic server "$1"; }
    kept_is() { [ "$(kept "$1")" = "$2" ]; }
    logged() { test "$(grep -c "$1" "$log")" = "$2"; }

    start
    until_true xdotool search --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 1.2 mousemove 232 392 click 1 sleep 0.6
    look page
    xdotool mousemove 440 312 click 1 sleep 0.6
    fill() { # fill Y TEXT [X]
        # A field for numbers takes them only after it was painted anew.
        xdotool mousemove "${3:-560}" "$1" click 1 sleep 0.35 key ctrl+a type --delay 15 "$2"
        sleep 0.15
    }
    look added
    fill 454 127.0.0.1
    fill 454 2222 780
    fill 488 tester
    fill 591 shots
    fill 626 '%i'
    xdotool mousemove 700 500 click --repeat 20 5 sleep 0.5
    look filled
    bottom=$((743 - 122))
    xdotool mousemove 426 $bottom click 1
    check "an unknown host has to be confirmed" until_true questions_are 'Server 1' 1
    sleep 0.4
    look question-host
    answer 'Server 1' trust
    until_true grep -q '^fingerprint = "SHA256' "$settings"
    fingerprint=$(sed -n 's/^fingerprint = "\(SHA256.*\)"/\1/p' "$settings")
    echo "      fingerprint: $fingerprint"
    check "with the fingerprint that the host has" sh -c \
        'cat /etc/ssh/ssh_host_*.pub | ssh-keygen -lf - | grep -qF " $0 "' "${fingerprint:-none}"
    password="wrong horse"
    until_true questions_are 'Server 1' 1
    sleep 0.4
    look question-password
    answer 'Server 1' password
    password="correct horse"
    until_true questions_are 'Server 1' 1
    sleep 0.4
    look question-refused
    answer 'Server 1' password
    sleep 1
    look tested
    check "the test leaves no file behind" test -d $home/shots -a -z "$(find $home/shots -type f)"
    ssh_id=sftp://tester@127.0.0.1:2222
    check "the keyring has the password" until_true kept_is $ssh_id "correct horse"
    check "which is not in the settings" sh -c '! grep -r "correct horse" "$0"' "$HOME/.config/pickpic"

    # The new one is chosen as the destination.
    picture 64x48 first.png
    send upload "$work/first.png"
    check "a file is uploaded" until_true cmp "$work/first.png" $home/shots/0/first.png
    check "its place is copied" until_true clipboard_is sftp://127.0.0.1:2222$home/shots/0/first.png
    sleep 0.3
    look uploaded
    stop
    start --hidden
    picture 65x48 second.png
    send upload "$work/second.png"
    check "after a restart the password is still known" until_true cmp "$work/second.png" $home/shots/0/second.png
    check "nobody was asked again" logged 'the password is missing' 0

    # Two uploads while the server has another password.
    echo 'tester:battery staple' | chpasswd
    picture 66x48 third.png
    picture 67x48 fourth.png
    send upload "$work/third.png"
    send upload "$work/fourth.png"
    check "both uploads notice a new password" until_true logged 'Server 1: the password was refused' 2
    sleep 0.4
    check "but ask only once" questions_are 'Server 1' 1
    look question-again
    password="battery staple"
    answer 'Server 1' password
    check "the answer is for both" until_true cmp "$work/third.png" $home/shots/0/third.png
    check "of them" until_true cmp "$work/fourth.png" $home/shots/0/fourth.png
    check "the keyring has the new one" until_true kept_is $ssh_id "battery staple"
    echo 'tester:correct horse' | chpasswd
    picture 68x48 fifth.png
    send upload "$work/fifth.png"
    answer 'Server 1' dismiss
    check "an upload can be cancelled" until_true logged 'ERROR.*Upload failed: the password was refused' 1
    sleep 0.3
    look cancelled
    stop

    # Started anew, the keyring is locked. It has a window of its own to ask for its
    # password.
    unlocking() { xdotool search --onlyvisible --class gcr-prompter; }
    end gnome-keyring
    sleep 0.3
    start --hidden
    picture 70x48 locked.png
    send upload "$work/locked.png"
    check "a locked keyring can be opened" until_true unlocking
    sleep 0.8
    look unlock-keyring
    xdotool type --delay 15 secret
    xdotool sleep 0.2 key Return
    sleep 1
    questions_are 'Server 1' 1 && password="correct horse" && answer 'Server 1' password
    check "and has the password" until_true cmp "$work/locked.png" $home/shots/0/locked.png
    stop

    # With another host than before.
    sed -i 's/^fingerprint = "SHA256:.*/fingerprint = "SHA256:other"/' "$settings"
    start --hidden
    send upload "$work/fifth.png"
    check "another fingerprint is refused" until_true logged 'ERROR.*identifies itself differently' 1
    check "without a question" questions_are 'Server 1' 0
    sleep 0.3
    look changed
    stop
    sed -i "s|^fingerprint = \"SHA256:.*|fingerprint = \"$fingerprint\"|" "$settings"

    # Without a keyring, or if the user does not want to open it.
    end gnome-keyring
    sleep 0.3
    start --hidden
    password="correct horse"
    send upload "$work/fifth.png"
    until_true unlocking
    xdotool sleep 0.8 key Escape
    answer 'Server 1' password
    check "without a keyring a password works, too" until_true cmp "$work/fifth.png" $home/shots/0/fifth.png
    check "but is not kept" until_true logged 'only known until the program ends' 1
    picture 69x48 sixth.png
    send upload "$work/sixth.png"
    check "until the end it is not asked for" until_true cmp "$work/sixth.png" $home/shots/0/sixth.png
    stop
    # The one that was started by itself would stay locked.
    end gcr-prompter
    end gnome-keyring
    sleep 0.3
    keyring

    # Everything is asked before the first automatic capture.
    sed -i 's/^workflow = .*/workflow = "Watch"/; s/^limit = .*/limit = 2/; s/^interval_seconds = .*/interval_seconds = 1/' "$settings"
    echo untouched | xclip -selection clipboard
    start --hidden
    send auto-capture
    until_true questions_are Backup 1
    sleep 0.4
    look question-certificate
    sleep 1.5
    check "auto capture waits for the answer" test ! -e "$pictures/watch"
    answer Backup trust
    until_true grep -q '^fingerprint = "[0-9A-Fa-f]*:' "$settings"
    confirmed=$(sed -n 's/^fingerprint = "\([0-9A-Fa-f:]*\)"/\1/p' "$settings" | grep :)
    check "a certificate is confirmed by its fingerprint" sh -c \
        'openssl x509 -in /srv/cert.pem -noout -fingerprint -sha256 | grep -qi "=$0\$"' "${confirmed:-none}"
    answer Backup password
    check "then it starts" until_true test -s "$pictures/watch/watch-1.png"
    check "pictures are uploaded over FTP" until_true cmp "$pictures/watch/watch-1.png" $home/backup/1/screen.png
    check "all of them" until_true cmp "$pictures/watch/watch-2.png" $home/backup/2/screen.png
    until_true logged 'auto capture ended: 2 taken, 0 failed' 1
    check "it takes as many as it should" logged 'auto capture ended: 2 taken, 0 failed' 1
    check "and leaves the clipboard alone" clipboard_is untouched
    stop

    # In Chinese, with a key and with storage like S3.
    sed -i 's/^language = .*/language = "traditional-chinese"/; s/^theme = .*/theme = "light"/; s/^destination = "Server 1"/destination = "Store"/' "$settings"
    cat >> "$settings" <<'TOML'
[[servers]]
name = "Store"
protocol = "s3"
host = "http://127.0.0.1:7070"
user = "tester"
bucket = "shots"
subfolder = "2026/中文"
[[servers]]
name = "Web"
protocol = "sftp"
host = "127.0.0.1:2222"
user = "tester"
login = "key"
key_file = "/srv/key-locked"
folder = "public_html/shots"
subfolder = "%y-%mo"
address = "https://img.example/shots"
TOML
    start
    send upload "$work/first.png"
    until_true questions_are Store 1
    sleep 0.4
    look zh-question-secret
    password="top/secret+key"
    answer Store password
    check "a file is stored like in S3" until_true cmp "$work/first.png" /srv/s3/shots/2026/中文/first.png
    check "and its address is copied" until_true clipboard_is http://127.0.0.1:7070/shots/2026/%E4%B8%AD%E6%96%87/first.png
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 1 mousemove 232 392 click 1 sleep 0.6
    look zh-page
    xdotool mousemove 573 364 click 1 sleep 0.8
    look zh-key
    xdotool mousemove 700 500 click --repeat 20 5 sleep 0.5
    look zh-key-below
    xdotool click --repeat 20 4 sleep 0.4 mousemove 503 330 click 1 sleep 0.8
    look zh-store
    xdotool mousemove 700 500 click --repeat 20 5 sleep 0.5
    look zh-store-below

    # A password goes with the last server that needs it.
    check "the password is still there" kept_is $ssh_id "correct horse"
    xdotool click --repeat 20 4 sleep 0.4 mousemove 596 296 click 1 sleep 0.8 \
        mousemove 700 500 click --repeat 20 5 sleep 0.5 mousemove 517 621 click 1 sleep 0.4
    look zh-remove
    xdotool click 1
    check "a server can be removed" until_true sh -c '! grep -q "Server 1" "$0"' "$settings"
    check "and its password is forgotten" until_true kept_is $ssh_id ""
    finish
fi

if [ "$PICKPIC_E2E_PART" = uploads ]; then
    mkdir -p "$HOME/.local/share/keyrings"
    printf 'secret' | gnome-keyring-daemon --unlock --components=secrets > /dev/null 2>&1
    servers=slow . "$(dirname "$0")/servers.sh"
    home=/home/watcher log=$HOME/.local/share/pickpic/pickpic.log history=$HOME/.local/share/pickpic/history.jsonl
    # Nothing has to be asked for the one that takes 1 MB per second.
    printf 'correct horse' | secret-tool store --label=PickPic application pickpic server ftps://watcher@127.0.0.1:2123
    cat >> "$settings" <<TOML
[upload]
destination = "Backup"
[[servers]]
name = "Backup"
protocol = "ftps"
host = "127.0.0.1"
port = 2123
user = "watcher"
folder = "backup"
fingerprint = "$(openssl x509 -in /srv/slow.pem -noout -fingerprint -sha256 | cut -d= -f2)"
[[servers]]
name = "Mute"
protocol = "ftp"
host = "127.0.0.1"
port = 8098
TOML
    # One takes everything, but needs a while to answer. The other never does.
    mkdir -p "$HOME/.config/pickpic/uploaders"
    echo '{"Name": "Slow", "RequestURL": "http://127.0.0.1:8097/", "FileFormName": "file"}' > "$HOME/.config/pickpic/uploaders/slow.sxcu"
    echo '{"Name": "Silent", "RequestURL": "http://127.0.0.1:8098/", "FileFormName": "file"}' > "$HOME/.config/pickpic/uploaders/silent.sxcu"
    cat > "$work/server.pl" <<'PERL'
use IO::Socket::INET;
my $silent = IO::Socket::INET->new(LocalAddr => "127.0.0.1:8098", Listen => 5, ReuseAddr => 1) or die;
my $server = IO::Socket::INET->new(LocalAddr => "127.0.0.1:8097", Listen => 5, ReuseAddr => 1) or die;
while (my $client = $server->accept) {
    my $length = 0;
    while (<$client>) {
        $length = $1 if /^content-length: (\d+)/i;
        last if /^\r?$/;
    }
    read $client, my $body, $length;
    sleep 3;
    print $client "HTTP/1.1 200 OK\r\nContent-Length: 26\r\nConnection: close\r\n\r\nhttps://pictures.example/1";
    close $client;
}
PERL
    perl "$work/server.pl" & pids+=($!)
    film() { head -c "$1" /dev/urandom > "$work/$2"; }
    film 14000000 long.mp4
    film 3000000 short.mp4
    panel() { xdotool search --onlyvisible --name '^PickPic uploads$' 2>/dev/null; }
    no_panel() { [ -z "$(panel)" ]; }
    panel_has_rows() { [ "$(xdotool getwindowgeometry --shell "$(panel)" | sed -n 's/^HEIGHT=//p')" = $((38 + 65 * $1)) ]; }
    logged() { test "$(grep -c "$1" "$log")" = "$2"; }
    gone() { ! kill -0 "$app"; }
    nothing_in() { [ -z "$(ls -A "$1")" ]; }
    # In the row with this number, counted from 0.
    cancel() { xdotool mousemove --window "$(panel)" 306 $((55 + 65 * $1)) click 1 mousemove 640 790; }
    start() {
        "$bin" "$@" & app=$!
        pids+=("$app")
        until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
        sleep 0.5
    }
    echo untouched | xclip -selection clipboard

    start
    until_true xdotool search --onlyvisible --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 20 20 windowfocus "$main" sleep 0.8
    send upload "$work/long.mp4"
    check "an upload is shown in the corner" until_true panel
    until_true test -s $home/backup/long.mp4
    # A point of the bar that is reached after two thirds.
    filled() { "$bin" capture 1144,712,6x3 -o "$work/bar.png" && pixel_is "$work/bar.png" 2 1 2EC4B6; }
    check "the bar is not full at first" sh -c '! "$@"' - filled
    sleep 1
    look sending
    # The windows of this program stay out of pictures, and come back.
    send fullscreen
    check "a capture works meanwhile" until_true test -s "$pictures/shot-1.png"
    check "without the uploads in it" pixel_is "$pictures/shot-1.png" 1100 700 2040C0
    check "they return afterwards" until_true panel
    send region
    until_true overlay_open
    check "nor are they in the way of a selection" no_panel
    xdotool key Escape
    until_true overlay_closed
    until_true panel
    until_true filled
    check "the bar grows" filled
    size() { stat -c %s $home/backup/long.mp4; }
    echo "      $(size) bytes have arrived"
    cancel 0
    check "it can be cancelled" until_true logged 'the upload of long.mp4 to Backup was cancelled$' 1
    check "which leaves nothing on the server" nothing_in $home/backup
    check "nor in the corner" until_true no_panel
    sleep 0.3
    look cancelled

    # Two at the same time. One ends while the other is still going on.
    send upload "$work/long.mp4"
    send upload "$work/short.mp4"
    check "two uploads are shown" until_true panel_has_rows 2
    sleep 1
    look two
    check "the small one arrives" until_true cmp "$work/short.mp4" $home/backup/short.mp4
    check "its place is copied" until_true clipboard_is ftp://127.0.0.1:2123/home/watcher/backup/short.mp4
    check "the other goes on" until_true panel_has_rows 1
    sleep 0.3
    look one-left
    xdotool mousemove --window "$(panel)" 304 21 click 1 mousemove 640 790
    check "it can be hidden" until_true no_panel
    sleep 0.5
    look hidden
    # At the bottom of the main window.
    xdotool mousemove 916 664 click 1 mousemove 640 790
    check "and be cancelled in the main window" until_true logged 'the upload of long.mp4 to Backup was cancelled$' 2
    check "without touching the other file" test "$(ls -A $home/backup)" = short.mp4

    # Everything was sent, so only the server knows what becomes of it.
    sed -i 's/^destination = "Backup"/destination = "Slow"/; s/^upload = false/upload = true/' "$settings"
    send quit
    until_true gone
    start --hidden
    send fullscreen
    until_true panel
    echo untouched | xclip -selection clipboard
    sleep 0.5
    look waiting
    cancel 0
    sleep 0.3
    look cancelling
    check "it can be too late" until_true logged 'too late to cancel the upload to Slow' 1
    check "then the history has the link" until_true grep -q '"url":"https://pictures.example/1"' "$history"
    check "which is not copied" clipboard_is untouched
    sleep 0.3
    look too-late

    # Servers that do not answer cannot hold it up.
    choose() { # choose DESTINATION
        send quit
        until_true gone
        sed -i "s/^destination = .*/destination = \"$1\"/" "$settings"
        start --hidden
    }
    choose Mute
    send upload "$work/short.mp4"
    until_true panel
    sleep 0.3
    look connecting
    cancel 0
    sleep 0.5
    check "while it connects, it ends at once" logged 'the upload of short.mp4 to Mute was cancelled$' 1
    choose Silent
    send upload "$settings"
    until_true panel
    sleep 0.3
    cancel 0
    sleep 4
    check "once everything is sent, it waits for a while" panel
    check "but not forever" until_true logged 'the upload of settings.toml to Silent was cancelled, but may be there$' 1
    sleep 0.3
    look may-be-there

    # The end of the program does not leave half a file behind.
    sed -i 's/^upload = true/upload = false/; s/^\[general\]/&\nlanguage = "traditional-chinese"\ntheme = "light"/; s/^language = "auto"//; s/^theme = "dark"//' "$settings"
    choose Backup
    rm $home/backup/short.mp4
    for i in $(seq 6); do
        ln "$work/long.mp4" "$work/$i 會議錄影 2026-12-25 完整版（未剪輯）.mp4"
        send upload "$work/$i 會議錄影 2026-12-25 完整版（未剪輯）.mp4"
    done
    started() { [ "$(find $home/backup -size +2000k | wc -l)" = 6 ]; }
    until_true started
    look zh-many
    send show
    until_true xdotool search --onlyvisible --name '^PickPic$'
    sleep 0.8
    look zh-main
    send quit
    check "quitting ends all uploads" until_true gone
    check "and removes what was sent" nothing_in $home/backup
    # Without a tray, the program ends with its window, but not before the file is there.
    start
    until_true xdotool search --onlyvisible --name '^PickPic$'
    send upload "$work/short.mp4"
    until_true test -s $home/backup/short.mp4
    xdotool windowfocus "$(xdotool search --name '^PickPic$' | tail -1)" sleep 0.3 key alt+F4
    sleep 0.5
    check "closing the window does not end an upload" kill -0 "$app"
    look closed
    check "the file arrives" until_true cmp "$work/short.mp4" $home/backup/short.mp4
    sleep 0.3
    check "the result is shown" kill -0 "$app"
    check "then the program ends" until_true gone
    finish
fi

if [ "$PICKPIC_E2E_PART" = text ]; then
    cat >> "$settings" <<'TOML'
[[effects]]
name = "Tiny"
[[effects.steps]]
kind = "scale"
percent = 10
[[workflows]]
name = "Read before"
action = "region"
[workflows.after_capture]
save_file = true
copy_image = false
read_text = true
effects = "Tiny"
[[workflows]]
name = "Read it"
action = "region"
[workflows.after_capture]
save_file = true
copy_image = true
read_text = true
TOML
    mkdir "$work/bin"
    printf '#!/bin/sh\necho "$1" > "%s"\n' "$work/visited" > "$work/bin/xdg-open"
    chmod +x "$work/bin/xdg-open"
    PATH=$work/bin:$PATH
    font=$(fc-list | grep -i zenhei | head -1 | cut -d: -f1)
    printf '選取區域時可以直接標註\n完成後照平常的設定存檔。\nError 404: Page not found' > "$work/expected"
    convert -background '#202428' -fill '#E0E0E0' -font "$font" -pointsize 16 label:"$(cat "$work/expected")" \
        -bordercolor '#202428' -border 12 "$work/words.png"
    reads() { [ "$("$bin" read-text "$1")" = "$(cat "$work/expected")" ]; }
    check "the text in a file is printed" reads "$work/words.png"
    nothing_in() { [ -z "$("$bin" read-text "$1")" ]; }
    check "a picture without text gives nothing" nothing_in "$work/root.png"
    without_models() { PICKPIC_MODELS=/nowhere "$bin" read-text "$work/words.png" 2>&1 | grep -q 'Download pickpic-.*-models\.zip'; }
    check "missing models are explained" without_models

    convert "$work/root.png" "$work/words.png" -geometry +500+200 -composite "$work/page.png"
    display -window root "$work/page.png"

    # Without the models: explained before anything is selected, even where the text
    # would only be copied. Once they are there, the running program finds them.
    window() { xdotool search --name 'PickPic .*Text'; }
    echo $'[general]\nshow_text = false' > "$work/extra"
    cat "$settings" "$work/extra" > "$work/lite.toml"
    cp "$settings" "$work/full.toml"
    cp "$work/lite.toml" "$settings"
    PICKPIC_MODELS=$work/models "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send read-text
    check "a window explains how to get the models" until_true window
    sleep 0.5
    look text-models
    check "and nothing has to be selected" no_window 'PickPic selection'
    xdotool windowfocus "$(window | tail -1)" key Escape
    ln -s "$PICKPIC_MODELS" "$work/models"
    send read-text
    check "added models are found at once" until_true overlay_open
    xdotool key Escape
    send quit
    gone() { ! kill -0 "$app"; }
    until_true gone
    cp "$work/full.toml" "$settings"
    size=$(identify -format '%w %h' "$work/words.png")
    around() { drag 498 198 $((502 + ${size% *})) $((202 + ${size#* })); }
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send read-text
    until_true overlay_open
    around
    check "the text opens in a window" until_true window
    copied() { [ "$(xclip -selection clipboard -o)" = "$(cat "$work/expected")" ]; }
    check "the text is copied" until_true copied
    text=$(window | tail -1)
    xdotool windowmove "$text" 100 360 windowfocus "$text" sleep 0.6
    look text
    # Sent to a site: all of it, or only what is selected.
    visited() { [ "$(cat "$work/visited" 2>/dev/null)" = "$1" ]; }
    check "nothing is sent by itself" test ! -e "$work/visited"
    plain=https://translate.google.com/?sl=auto
    encoded=$(printf %s "$(cat "$work/expected")" | od -An -v -tx1 | tr -d ' \n' | tr a-f A-F | sed 's/../%&/g' |
        perl -pe 's/%([2-7][0-9A-F])/my $c = chr hex $1; $c =~ m{[A-Za-z0-9._~-]} ? $c : "%$1"/ge')
    xdotool mousemove 424 740 click 1
    check "the text can be translated" until_true visited "$plain&tl=en&op=translate&text=$encoded"
    xdotool mousemove 400 400 click 1 sleep 0.2 key ctrl+End sleep 0.1 key --repeat 9 --delay 30 shift+Left
    sleep 0.3
    look text-selected
    xdotool mousemove 500 740 click 1
    check "a part of it can be searched" until_true visited 'https://www.google.com/search?q=not%20found'
    # Joined, changed and copied again.
    xdotool mousemove 223 740 click 1 sleep 0.4 mousemove 400 400 click 1 sleep 0.2 key ctrl+End type ' OK'
    sleep 0.3
    look text-joined
    xdotool mousemove 138 740 click 1
    one_line='選取區域時可以直接標註完成後照平常的設定存檔。 Error 404: Page not found OK'
    check "joined and changed text can be copied" until_true clipboard_is "$one_line"
    xdotool key Escape
    check "Escape closes the window" until_true no_window 'PickPic .*Text'

    # After a capture, next to the usual steps.
    send workflow "Read it"
    until_true overlay_open
    around
    check "a workflow can read the text, too" until_true window
    check "and still saves the picture" until_true test -s "$pictures/shot-1.png"
    sleep 1.5
    check "the picture stays in the clipboard" clipboard_offers image/png

    # From the history. The picture there is the same.
    xdotool windowfocus "$(window | tail -1)" key Escape
    until_true no_window 'PickPic .*Text'
    send show
    until_true xdotool search --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 0.8 mousemove 232 184 click 1 sleep 0.8
    xdotool mousemove 443 343 click 1 sleep 0.5
    look text-history
    xdotool mousemove 470 410 click 1
    check "the text of an earlier picture can be read" until_true window
    check "and is copied" until_true copied
    # Effects must not get in the way.
    xdotool windowfocus "$(window | tail -1)" key Escape
    until_true no_window 'PickPic .*Text'
    send workflow "Read before"
    until_true overlay_open
    around
    check "text is read before effects are applied" until_true copied
    tiny() { [ "$(identify -format %h "$pictures/shot-2.png")" -lt 15 ]; }
    check "which the saved picture has" until_true tiny
    check "nothing went wrong so far" sh -c 'kill -0 "$0" && ! grep "^ERROR.*pickpic" "$1"' \
        "$app" "$HOME/.local/share/pickpic/pickpic.log"
    send quit
    until_true gone

    sed -i 's/^show_text = .*/show_text = false/' "$settings"
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send read-text
    until_true overlay_open
    around
    check "without the window, the text is only copied" until_true copied
    sleep 0.3
    look text-toast
    check "and no window opens" no_window 'PickPic .*Text'
    send quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = sound ]; then
    cat >> "$settings" <<'TOML'
[record]
format = "mp4"
fps = 15
system_sound = true
microphone = true
[[workflows]]
name = "Voice"
action = "record"
[workflows.record]
format = "mp4"
codec = "h265"
fps = 15
microphone = true
[[workflows]]
name = "Interrupted"
action = "record"
[workflows.record]
format = "mp4"
codec = "vp9"
fps = 15
system_sound = true
microphone = true
TOML
    # Speakers that nobody hears, and a microphone in a room with a tone of 1000 Hz.
    pulseaudio -n --daemonize=no --exit-idle-time=-1 -L module-native-protocol-unix \
        -L "module-null-sink sink_name=speakers" -L "module-null-sink sink_name=room" 2>/dev/null & server=$!
    pids+=("$server")
    until_true pactl info
    play() { pactl load-module module-sine sink="${2:-speakers}" frequency="$1"; }
    play 1000 room > /dev/null
    microphone=$(pactl load-module module-remap-source source_name=voice master=room.monitor)
    pactl set-default-source voice
    pactl set-default-sink speakers

    only() { echo "bandpass=f=$1:width_type=h:w=60,bandpass=f=$1:width_type=h:w=60"; }
    loudness() { # loudness FILE HERTZ, in dB
        ffmpeg -hide_banner -i "$1" -vn -af "$(only "$2"),volumedetect" -f null - 2>&1 |
            sed -n 's/.*mean_volume: \(-*[0-9]*\).*/\1/p'
    }
    hears() { [ "$(loudness "$1" "$2")" -gt -35 ]; }
    lacks() { [ "$(loudness "$1" "$2")" -lt -50 ]; }
    codec() { ffprobe -v error -select_streams v -show_entries stream=codec_name -of csv=p=0 "$1"; }
    length() { ffprobe -v error -select_streams "$2" -show_entries stream=duration -of csv=p=0 "$1"; }
    about() { awk -v a="$1" -v b="$2" -v by="$3" 'BEGIN {exit !(a != "" && b != "" && a - b < by && b - a < by)}'; }
    start() { # start COMMAND..., returns once the recording runs
        local before
        before=$(grep -c "video recording started" "$log")
        send "$@"
        until_true overlay_open
        drag 300 300 499 419
        xdotool key Return
        begun() { [ "$(grep -c "video recording started" "$log")" -gt "$before" ]; }
        until_true begun
    }
    log=$HOME/.local/share/pickpic/pickpic.log
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5

    start record
    sleep 1.5
    send pause
    # The program answers before it has paused, and a tone starts at once.
    asked=$(date +%s%3N)
    until grep -q "recording paused" "$log" || [ $(($(date +%s%3N) - asked)) -gt 5000 ]; do sleep 0.002; done
    echo "      paused after $(($(date +%s%3N) - asked)) ms"
    tone=$(play 2000)
    sleep 1.5
    pactl unload-module "$tone"
    sleep 0.3
    send pause
    sleep 1
    # The picture and the sound change at the same time.
    xsetroot -solid '#C02020'
    tone=$(play 440)
    sleep 1.5
    look sound
    pactl unload-module "$tone"
    sleep 0.5
    send record
    clip=$pictures/shot-1.mp4
    check "recording with sound is saved" until_true sh -c "grep -q 'recording ready' '$log'"
    video=$(length "$clip" v) sound=$(length "$clip" a)
    echo "      video: $video s, sound: $sound s"
    check "sound is as long as the picture" about "$video" "$sound" 0.15
    echo "      440 Hz: $(loudness "$clip" 440) dB, 1000 Hz: $(loudness "$clip" 1000) dB, 2000 Hz: $(loudness "$clip" 2000) dB"
    check "what the computer plays is recorded" hears "$clip" 440
    check "the microphone is recorded" hears "$clip" 1000
    check "sound from the pause is left out" lacks "$clip" 2000
    seen=$(ffmpeg -v error -i "$clip" -vf scale=8:8 -f rawvideo -pix_fmt rgb24 - | od -An -v -t u1 -w192 |
        awk '$1 > 150 && $2 < 90 {print (NR - 1) / 15; exit}')
    heard=$(ffmpeg -hide_banner -i "$clip" -vn -af "$(only 440),silencedetect=n=-30dB:d=0.3" -f null - 2>&1 |
        sed -n 's/.*silence_end: \([0-9.]*\).*/\1/p' | head -1)
    echo "      seen at $seen s, heard at $heard s"
    check "sound and picture are in step after a pause" about "$seen" "$heard" 0.2

    tone=$(play 440)
    start workflow Voice
    sleep 1.5
    send record
    clip=$pictures/shot-2.mp4
    ready() { [ "$(grep -c 'recording ready' "$log")" = "$1" ]; }
    until_true ready 2
    check "a workflow can record the microphone alone" hears "$clip" 1000
    check "nothing else is in it" lacks "$clip" 440
    check "it can be H.265" test "$(codec "$clip")" = hevc
    pactl unload-module "$tone"

    # The sound server goes away: the video and the sound until then remain.
    start workflow Interrupted
    sleep 1.5
    pactl unload-module "$microphone"
    sleep 1.5
    send record
    clip=$pictures/shot-3.mp4
    until_true ready 3
    check "a device that goes away does not end the recording" hears "$clip" 1000
    check "the sound stays as long as the picture" about "$(length "$clip" v)" "$(length "$clip" a)" 0.15
    check "it can be VP9" test "$(codec "$clip")" = vp9
    check "the loss is reported" grep -q "ERROR.*is saved, but a sound device went away" "$log"
    look sound-lost
    send workflow Voice
    until_true overlay_open
    drag 300 300 499 419
    xdotool key Return
    check "a missing microphone is reported" until_true grep -q "ERROR.*Cannot record the microphone: no microphone" "$log"
    check "the controls close again" until_true recorder_windows_are 0
    check "nothing else is left behind" test "$(ls "$pictures" | tr '\n' ' ')" = "shot-1.mp4 shot-2.mp4 shot-3.mp4 "
    sed -i '/sound device\|no microphone\|sound: /d' "$log"
    send quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = edit ]; then
    count() { # count FILE COLOR, the number of pixels that have it
        convert "$1" -fill black +opaque "$2" -fill white -opaque "$2" -format '%[fx:int(mean*w*h+0.5)]' info:
    }
    # Paper with a black square to remove and a blue one to enlarge.
    convert -size 400x300 xc:'#F0E0D0' -fill '#101010' -draw 'rectangle 40,40 59,59' \
        -fill '#0000FF' -draw 'rectangle 295,95 304,104' "$work/page.png"
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    n=0
    next() { n=$((n + 1)) file=$pictures/shot-$n.png; }

    send region
    until_true overlay_open
    xdotool keydown ctrl
    drag 100 100 199 149
    xdotool keyup ctrl
    sleep 0.3
    check "Ctrl keeps the selector open" overlay_open
    drag 600 300 699 399
    sleep 0.3
    look several
    xdotool key Return
    next
    check "several regions are saved" until_true size_is "$file" 600x300
    check "the first is in its place" pixel_is "$file" 99 49 20A040
    check "the second is in its place" pixel_is "$file" 599 299 2040C0
    empty() { [ "$(convert "$file" -format "%[fx:p{$1,$2}.a]" info:)" = 0 ]; }
    check "there is nothing between them" empty 300 20
    send last-region
    next
    check "all of them are repeated" until_true size_is "$file" 600x300
    check "with nothing between them" empty 300 20

    # Drawing before the capture is finished.
    send region
    until_true overlay_open
    xdotool key a sleep 0.2
    drag 500 200 799 399
    sleep 0.5
    look annotate
    check "A keeps the selector open for drawing" overlay_open
    xdotool key r sleep 0.2
    drag 550 250 650 330
    sleep 0.3
    look annotate-drawn
    xdotool key Return
    next
    check "the capture is saved with the drawing" until_true size_is "$file" 300x200
    check "the drawing is in its place" pixel_is "$file" 50 90 E62828
    check "the rest is untouched" pixel_is "$file" 100 90 20A040

    # Moving the region leaves the drawing where it is. In the editor it can
    # still be changed.
    send region
    until_true overlay_open
    xdotool key a sleep 0.2
    drag 500 200 799 399
    sleep 0.5
    xdotool key r sleep 0.2
    drag 550 250 650 330
    xdotool key Escape sleep 0.1 key Escape sleep 0.1
    drag 700 300 720 310
    sleep 0.4
    look annotate-moved
    xdotool mousemove 1125 442 click 1
    check "the capture continues in the editor" until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor" sleep 0.6 key ctrl+s
    next
    check "with the region at its new place" until_true pixel_is "$file" 30 80 E62828
    check "and the right size" size_is "$file" 300x200
    xdotool key v sleep 0.2 mousemove 536 367 click 1 sleep 0.3
    look annotate-editor
    xdotool key Delete sleep 0.2 key ctrl+s
    next
    until_true test -s "$file"
    sleep 0.2
    check "the drawing can still be removed there" test "$(count "$file" '#E62828')" = 0
    xdotool windowfocus "$editor" key alt+F4
    until_true no_window Editor

    # Two strokes so quick that they come between two frames.
    send region
    until_true overlay_open
    xdotool key a sleep 0.2
    drag 500 200 799 399
    sleep 0.4
    xdotool key r sleep 0.4 mousemove 520 220 sleep 0.3 \
        mousedown 1 mousemove 540 240 mousemove 560 260 mouseup 1 \
        mousemove 700 300 mousedown 1 mousemove 740 340 mousemove 760 360 mouseup 1 sleep 0.4
    look quick
    xdotool key Return
    next
    check "quick strokes are all drawn" until_true pixel_is "$file" 20 40 E62828
    check "each for itself" pixel_is "$file" 200 140 E62828
    check "and nothing between them" pixel_is "$file" 20 100 20A040

    # The same with several regions, between which it is clear.
    send region
    until_true overlay_open
    xdotool key a sleep 0.2 keydown ctrl
    drag 500 200 599 299
    drag 700 300 799 399
    xdotool keyup ctrl sleep 0.4 key r sleep 0.2
    drag 520 220 560 260
    drag 720 320 760 360
    sleep 0.3
    look several-annotate
    xdotool mousemove 1126 432 click 1
    check "several regions continue in the editor" until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor" sleep 0.6 key ctrl+s
    next
    check "with all of them" until_true size_is "$file" 300x200
    check "and what was drawn there" pixel_is "$file" 20 40 E62828
    check "in each of them" pixel_is "$file" 220 140 E62828
    clear_at() { [ "$(convert "$file" -format "%[fx:p{$1,$2}.a]" info:)" = 0 ]; }
    check "it is clear between them" clear_at 150 100
    look several-editor
    xdotool windowfocus "$editor" key alt+F4
    until_true no_window Editor

    # A click on the desktop takes the whole screen, with the toolbar inside.
    send region
    until_true overlay_open
    xdotool key a sleep 0.2 mousemove 300 300 click 1 sleep 0.5 key t sleep 0.2 mousemove 200 200 click 1 sleep 0.4 \
        type 'Mark em'
    sleep 0.3
    look annotate-full
    # Its toolbar can be dragged away from the bottom.
    xdotool key Escape sleep 0.2
    drag 900 767 900 137
    sleep 0.3
    look annotate-dragged
    xdotool key r sleep 0.2
    drag 600 700 700 780
    sleep 0.3
    xdotool key Escape sleep 0.2 key ctrl+c
    check "copying ends it as well" until_true overlay_closed
    copied() { xclip -selection clipboard -o -t image/png > "$work/copied.png" && size_is "$work/copied.png" 1280x800; }
    check "the whole screen is copied" until_true copied
    echo "      text: $(count "$work/copied.png" '#E62828') pixels"
    check "with the text" test "$(count "$work/copied.png" '#E62828')" -gt 300
    check "and what was below the toolbar" pixel_is "$work/copied.png" 600 740 E62828
    sleep 0.5
    check "and not saved" test ! -e "$pictures/shot-$((n + 1)).png"

    send pin-region
    until_true overlay_open
    xdotool key a sleep 0.2
    drag 200 300 399 399
    sleep 0.4
    xdotool key e sleep 0.1
    drag 230 320 330 380
    sleep 0.3
    xdotool key Return
    check "a region can be pinned" until_true xdotool search --name 'PickPic pin'
    sleep 0.4
    look pinned
    "$bin" capture 200,300,200x100 -o "$work/pinned.png"
    check "with what was drawn on it" pixel_is "$work/pinned.png" 80 20 E62828
    xdotool mousemove 300 350 key Escape sleep 0.2 windowclose "$(xdotool search --name 'PickPic pin' | head -1)"

    send open "$work/page.png"
    check "editor opens" until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowmove "$editor" 100 60 windowfocus "$editor"
    sleep 0.6
    # Where the picture is on the screen.
    "$bin" capture -o "$work/screen.png"
    IFS=x+ read -r _ _ _ _ ox oy <<< "$(convert "$work/screen.png" -fill black +opaque '#F0E0D0' -trim -format '%g' info: |
        sed 's/^/0x0x/')"
    echo "      the picture is at $ox, $oy"
    on() { drag $((ox + $1)) $((oy + $2)) $((ox + $3)) $((oy + $4)); sleep 0.3; }
    saved() { # saves and waits for the file
        next
        xdotool windowfocus "$editor" key ctrl+s
        until_true test -s "$file"
        sleep 0.2
    }
    xdotool key d
    on 30 30 70 70
    look eraser
    saved
    check "smart eraser leaves only the paper" test "$(count "$file" '#101010')" = 0 -a "$(count "$file" '#F0E0D0')" = 119900
    xdotool key g
    on 270 70 330 130
    look lens
    saved
    echo "      blue: 100 pixels before, $(count "$file" '#0000FF') after"
    check "lens enlarges what is below it" test "$(count "$file" '#0000FF')" -ge 320
    xdotool key ctrl+z sleep 0.1 key o
    on 100 100 199 199
    on 250 150 299 199
    look spotlight
    saved
    paper=$(count "$file" '#F0E0D0')
    echo "      clear: $paper pixels"
    check "only the spotlights stay clear" test "$paper" -ge 12100 -a "$paper" -le 12600
    for i in 1 2 3 4; do xdotool key ctrl+z sleep 0.1; done
    xdotool key n sleep 0.2
    for x in 50 100 150 200; do xdotool mousemove $((ox + x)) $((oy + 200)) click 1 sleep 0.4; done
    look steps
    saved
    before=$file
    start_with() { # types where the steps start
        xdotool mousemove 588 142 click 1 sleep 0.3 key ctrl+a sleep 0.1 type "$1"
        xdotool key Return sleep 0.4
    }
    differ() { compare -metric AE "$file" "$before" null: 2>&1; }
    xdotool mousemove 492 142 click 1 sleep 0.4
    start_with 7
    look steps-roman
    saved
    check "steps can be counted another way" test "$(differ)" -gt 100
    for i in 1 2; do xdotool key ctrl+z sleep 0.1; done
    saved
    check "for all of them in one go" test "$(differ)" = 0
    xdotool mousemove 411 142 click 1 sleep 0.4
    start_with 7
    look steps-from-7
    saved
    check "steps can start with another number" test "$(differ)" -gt 100
    xdotool key ctrl+z sleep 0.2
    xdotool key ctrl+z sleep 0.1 key ctrl+z sleep 0.1 key ctrl+z sleep 0.1 key ctrl+z sleep 0.1
    saved
    check "everything can be undone" test "$(compare -metric AE "$file" "$work/page.png" null: 2>&1)" = 0
    # Down across the black square, then sideways across the blue one.
    xdotool key u
    on 200 30 210 69
    look cut-out
    xdotool key Return sleep 0.2 key u
    on 280 $((100 + 20)) 319 $((105 + 20))
    xdotool key Return sleep 0.2
    saved
    check "two strips are cut out" size_is "$file" 360x260
    check "what was in them is gone" test "$(count "$file" '#F0E0D0')" = 93600
    for i in 1 2; do xdotool key ctrl+z sleep 0.1; done
    # Pasted into the middle, then made twice as large by its corner.
    convert -size 60x40 xc:'#C020A0' "$work/logo.png"
    xclip -selection clipboard -t image/png -i "$work/logo.png"
    xdotool windowfocus "$editor" sleep 0.2 key ctrl+v sleep 0.8
    look pasted
    saved
    echo "      pasted: $(count "$file" '#C020A0') pixels"
    check "a picture can be pasted" test "$(count "$file" '#C020A0')" = 2400
    check "it is in the middle" pixel_is "$file" 170 130 C020A0
    on 230 170 290 200
    saved
    echo "      enlarged: $(count "$file" '#C020A0') pixels"
    check "it can be enlarged" test "$(count "$file" '#C020A0')" -ge 9300
    # What was copied here can be pasted here; the same picture covers itself.
    before=$file
    xdotool key ctrl+c
    until_true clipboard_offers image/png
    sleep 0.5
    xdotool key ctrl+v sleep 1 key --repeat 5 --delay 60 Left sleep 0.8
    saved
    check "a copy can be pasted" test "$(convert "$file" -crop 395x300+0+0 +repage "$work/a.png"
        convert "$before" -crop 395x300+5+0 +repage "$work/b.png"
        compare -metric AE "$work/a.png" "$work/b.png" null: 2>&1)" = 0
    for i in 1 2 3 4 5 6 7 8; do xdotool key ctrl+z sleep 0.1; done
    saved
    check "cutting out and pasting can be undone" test "$(compare -metric AE "$file" "$work/page.png" null: 2>&1)" = 0
    send quit
    finish
fi

if [ "$PICKPIC_E2E_PART" = flows ]; then
    cat > "$work/mark" <<'SH'
#!/bin/sh
# Keeps the arguments and turns the picture around.
printf '%s\n' "$@" > "$HOME/arguments"
convert "$1" -rotate 90 "$2"
SH
    printf '#!/bin/sh\necho "no luck today" >&2\nexit 1\n' > "$work/broken"
    chmod +x "$work/mark" "$work/broken"
    cat >> "$settings" <<TOML
[after_capture]
copy_path = true
copy_image = false
programs = ["Turn"]
[[programs]]
name = "Turn"
path = "$work/mark"
arguments = '\$input \$output "two words"'
output_extension = "bmp"
[[programs]]
name = "Broken"
path = "$work/broken"
[[workflows]]
name = "For the docs"
action = "region"
hotkey = "Ctrl+Shift+D"
[workflows.after_capture]
save_file = true
copy_image = false
open_editor = true
[workflows.output]
directory = "$HOME/docs"
subfolder = ""
file_name = "doc-%i"
format = "jpeg"
[[workflows]]
name = "Clip"
action = "record"
[workflows.record]
fps = 5
countdown_seconds = 2
limit_seconds = 2
[workflows.output]
directory = "$HOME/clips"
subfolder = ""
file_name = "clip"
[workflows.after_capture]
copy_path = true
TOML
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send fullscreen
    check "program writes a new file" until_true size_is "$pictures/shot-1.bmp" 800x1280
    check "program gets its arguments" test "$(tail -1 "$HOME/arguments")" = "two words"
    check "later steps use the new file" until_true clipboard_is "$pictures/shot-1.bmp"
    look toast

    # A workflow has its own folder, name, format and steps, also after editing.
    xdotool key ctrl+shift+d
    check "hotkey starts a workflow" until_true overlay_open
    drag 540 200 739 299
    check "workflow opens the editor" until_true xdotool search --name Editor
    editor=$(xdotool search --name Editor | head -1)
    xdotool windowfocus "$editor" sleep 0.5 key ctrl+s
    check "edited image is saved the way of the workflow" until_true size_is "$HOME/docs/doc-2.jpg" 200x100
    xdotool windowfocus "$editor" key alt+F4
    until_true no_window Editor
    send workflow Clip
    check "workflow starts by name" until_true overlay_open
    drag 300 300 499 419
    xdotool key Return
    until_true recorder_windows_are 5
    sleep 0.5
    look countdown
    # It starts and ends by itself, and stays with its workflow.
    for i in $(seq 40); do xdotool mousemove $((320 + i * 3)) 350 sleep 0.09; done
    check "recording is saved the way of the workflow" until_true clipboard_is "$HOME/clips/clip.gif"
    length=$(identify -format '%T ' "$HOME/clips/clip.gif" | awk '{for (i = 1; i <= NF; i++) sum += $i; print sum}')
    echo "      recorded: ${length}0 ms"
    check "recording has the length of the workflow" test "$length" -ge 195 -a "$length" -le 225
    frames=$(identify "$HOME/clips/clip.gif" 2>/dev/null | wc -l)
    echo "      recorded frames: $frames"
    check "recording has the rate of the workflow" test "$frames" -ge 3 -a "$frames" -le 12
    send workflow Clip
    until_true overlay_open
    drag 300 300 499 419
    xdotool key Return
    until_true recorder_windows_are 5
    # Any capture command ends the recording, or here its countdown.
    send region
    check "a recording can be cancelled before it starts" until_true recorder_windows_are 0
    sleep 0.3
    check "nothing is kept of it" test "$(ls "$HOME/clips")" = clip.gif
    check "general settings are untouched" test "$(ls "$pictures" | tr '\n' ' ')" = "shot-1.bmp shot-1.png "

    send show
    until_true xdotool search --name '^PickPic$'
    main=$(xdotool search --name '^PickPic$' | tail -1)
    xdotool windowmove "$main" 150 60 windowfocus "$main" sleep 0.8
    look workflow-buttons
    xdotool mousemove 232 424 click 1 sleep 0.6
    look programs
    xdotool mousemove 232 344 click 1 sleep 0.6
    look workflows
    has() { grep -qF "$1" "$settings"; }
    lacks() { ! has "$1"; }
    xdotool mousemove 510 240 click 1 sleep 0.2 key ctrl+a type 'Manual'
    xdotool key Tab
    check "workflow can be renamed" until_true has 'name = "Manual"'
    xdotool mousemove 510 579 click 1 sleep 0.2 type 'Ctrl+Shift+K'
    xdotool key Tab
    check "workflow can get a hotkey" until_true has 'hotkey = "Ctrl+Shift+K"'
    sleep 0.3
    xdotool key ctrl+shift+k
    check "new hotkey works at once" until_true overlay_open
    xdotool key Escape
    until_true overlay_closed
    xdotool windowfocus "$main" sleep 0.3 mousemove 734 511 click 1 sleep 0.4
    look workflow-remove
    check "removing asks first" has 'name = "Clip"'
    xdotool click 1
    check "workflow can be removed" until_true lacks 'name = "Clip"'
    xdotool mousemove 576 346 click 1
    check "options can be given to a workflow" until_true has '[workflows.capture]'
    sleep 0.4
    look workflow-options
    send quit
    gone() { ! kill -0 "$app"; }
    until_true gone

    # A failing program must keep the capture from being uploaded.
    mkdir -p "$HOME/.config/pickpic/uploaders"
    echo '{"Name": "local", "RequestURL": "http://127.0.0.1:9/", "FileFormName": "file"}' \
        > "$HOME/.config/pickpic/uploaders/local.sxcu"
    sed -i 's/^programs = .*/programs = ["Turn", "Broken"]/; s/^upload = .*/upload = true/;
        s/^destination = .*/destination = "local"/' "$settings"
    "$bin" --hidden & app=$!
    pids+=("$app")
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send fullscreen
    log=$HOME/.local/share/pickpic/pickpic.log
    check "failing program is reported" until_true grep -q 'ERROR.*Broken.*no luck today' "$log"
    check "capture is kept" test -s "$pictures/shot-5.bmp"
    check "an upload was asked for" sh -c 'grep -q "^upload = true" "$0" && grep -q "^destination = .local" "$0"' "$settings"
    sleep 1
    look program-failure
    send workflow Nothing
    check "unknown workflow is reported" until_true grep -q 'ERROR.*workflow.*Nothing' "$log"
    check "nothing is uploaded after a failure" sh -c '! grep -qE "Uploading|Upload failed" "$0"' "$log"
    check "history has no link" sh -c '! grep -q "\"url\":\"" "$0"' "$HOME/.local/share/pickpic/history.jsonl"
    send quit
    until_true gone
    sed -i '/no luck today/d; /ERROR.*Nothing$/d' "$log"
    finish
fi

"$bin" --hidden & app=$!
pids+=("$app")
check "starts hidden and listens" until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
sleep 0.7
check "idle program uses no CPU" idle_is_quiet

send region
check "region selector opens" until_true overlay_open
xdotool mousemove 500 300
sleep 0.4
look overlay
drag 540 200 739 299
check "selector closes after the drag" until_true overlay_closed
check "region is saved" until_true test -s "$pictures/shot-1.png"
check "region has the exact size" size_is "$pictures/shot-1.png" 200x100
check "left edge shows the left colour" pixel_is "$pictures/shot-1.png" 99 50 20A040
check "right half shows the right colour" pixel_is "$pictures/shot-1.png" 100 50 2040C0
check "image is on the clipboard" until_true clipboard_offers image/png
xclip -selection clipboard -o -t image/png > "$work/clip.png" 2>/dev/null
check "clipboard image matches" size_is "$work/clip.png" 200x100
sleep 0.4
look toast

xdotool key ctrl+Print
check "hotkey opens the selector" until_true overlay_open
xdotool key Escape
check "Escape cancels it" until_true overlay_closed
check "cancelling saves nothing" test ! -e "$pictures/shot-2.png"

xdotool key Print
check "full screen hotkey saves" until_true test -s "$pictures/shot-2.png"
check "full screen has the screen's size" size_is "$pictures/shot-2.png" 1280x800

send last-region
check "last region is repeated" until_true test -s "$pictures/shot-3.png"
check "last region has the same size" size_is "$pictures/shot-3.png" 200x100

send color-picker
until_true overlay_open
xdotool mousemove 1000 400
sleep 0.4
look picker
xdotool click 1
check "colour picker copies the colour" until_true clipboard_is "#2040C0"

convert -size 400x300 xc:white "$work/blank.png"
send open "$work/blank.png"
check "editor opens" until_true xdotool search --name Editor
editor=$(xdotool search --name Editor | head -1)
xdotool windowmove "$editor" 100 60 windowfocus "$editor"
sleep 0.6
eval "$(xdotool getwindowgeometry --shell "$editor")"
cx=$((X + WIDTH / 2)) cy=$((Y + HEIGHT / 2 + 40))
drag $((cx - 100)) $((cy - 60)) $((cx + 100)) $((cy + 60))
sleep 0.3
xdotool key a
drag $((cx - 60)) $((cy + 30)) $((cx + 60)) $((cy - 30))
sleep 0.3
xdotool key t sleep 0.2 mousemove $((cx - 80)) $((cy - 40)) click 1 sleep 0.4 type 'Hello'
sleep 0.4
look editor
xdotool key Escape sleep 0.2 key ctrl+s
check "editor saves with Ctrl+S" until_true test -s "$pictures/shot-4.png"
check "edited image keeps its size" size_is "$pictures/shot-4.png" 400x300
red=$(convert "$pictures/shot-4.png" -fuzz 5% -fill black +opaque '#E62828' -fill white -opaque '#E62828' \
    -format '%[fx:int(mean*w*h)]' info: 2>/dev/null)
echo "      annotated pixels: ${red:-none}"
check "annotations are in the file" test "${red:-0}" -gt 2500
xdotool windowfocus "$editor" key ctrl+z sleep 0.1 key ctrl+z sleep 0.1 key ctrl+z sleep 0.1 key ctrl+s
check "saves again after undoing" until_true test -s "$pictures/shot-5.png"
check "undo removed every annotation" test "$(identify -format %k "$pictures/shot-5.png")" = 1
color_count() { # FILE COLOR
    convert "$1" -fuzz 3% -fill black +opaque "$2" -fill white -opaque "$2" -format '%[fx:int(mean*w*h)]' info: 2>/dev/null
}
# The galleries open below their buttons; the window is at 100,60.
xdotool mousemove 224 109 click 1 sleep 0.5
look shapes
xdotool mousemove 483 189 click 1 sleep 0.3
drag $((cx - 150)) $((cy - 90)) $((cx - 10)) $((cy + 40))
sleep 0.3
xdotool mousemove $((cx - 80)) $((cy - 30)) click --repeat 2 --delay 80 1 sleep 0.5 type 'Hi'
sleep 0.3
xdotool key Escape sleep 0.3 mousemove 448 109 click 1 sleep 0.5
look stamps
xdotool mousemove 749 231 click 1 sleep 0.3 mousemove $((cx + 90)) "$cy" click 1 sleep 0.3
look figures
xdotool windowfocus "$editor" key ctrl+s
check "saves shapes and stamps" until_true test -s "$pictures/shot-6.png"
sleep 0.3
heart=$(color_count "$pictures/shot-6.png" '#E62828') face=$(color_count "$pictures/shot-6.png" '#FFCC40')
echo "      heart: $heart, stamp: $face pixels"
check "shape is in the file" test "${heart:-0}" -gt 1300
check "stamp is in the file" test "${face:-0}" -gt 2000
xdotool windowfocus "$editor" key alt+F4
check "editor closes" until_true no_window Editor
sleep 0.3

send record
until_true overlay_open
drag 300 300 499 419
xdotool key Return
check "recording controls appear" until_true recorder_windows_are 5
for i in 1 2 3 4 5 6; do
    xdotool mousemove $((320 + i * 20)) 350
    sleep 0.25
done
look recording
send record
check "recording is saved" until_true sh -c "ls $pictures/*.gif"
sleep 0.4
gif=$(ls "$pictures"/*.gif | head -1)
frames=$(identify "$gif" 2>/dev/null | wc -l)
echo "      recorded frames: $frames"
check "recording shows the pointer moving" test "$frames" -ge 4
check "recording has the exact size" size_is "$gif[0]" 200x120

xterm -geometry 60x24+700+100 -sl 2000 -e sh -c 'for i in $(seq 1 160); do echo "line $i ========= $((i * 7919))"; done; sleep 100' &
pids+=($!)
sleep 1
xdotool mousemove 850 250 click --repeat 60 --delay 8 4
sleep 0.4
send scrolling
until_true overlay_open
drag 720 130 1000 390
xdotool key Return
tall() { [ "$(identify -format %h "$(newest)" 2>/dev/null || echo 0)" -gt 1500 ]; }
check "scrolling capture is stitched" until_true tall
echo "      stitched size: $(identify -format '%wx%h' "$(newest)")"
[ -z "$shots" ] || cp "$(newest)" "$shots/scrolling.png"

bytes() { stat -c %s "$1" 2>/dev/null || echo 0; }
for file in low.jpg:10 high.jpg:95 low.webp:10 high.webp:95; do
    "$bin" capture 720,130,280x260 -o "$work/${file%:*}" --quality "${file#*:}"
done
echo "      bytes: JPEG $(bytes "$work/low.jpg") $(bytes "$work/high.jpg"), WebP $(bytes "$work/low.webp") $(bytes "$work/high.webp")"
check "JPEG quality changes the size" test $(($(bytes "$work/low.jpg") * 2)) -lt "$(bytes "$work/high.jpg")"
check "WebP quality changes the size" test $(($(bytes "$work/low.webp") * 2)) -lt "$(bytes "$work/high.webp")"
check "other programs can read lossy WebP" size_is "$work/low.webp" 280x260

xdotool mousemove 850 250 click --repeat 60 --delay 8 4
sleep 0.4
before=$(newest)
send scrolling
until_true overlay_open
drag 720 130 1000 390
xdotool key Return
until_true recorder_windows_are 5
sleep 0.5
xdotool mousemove 300 600
sleep 2.5
look scrolling-paused
check "scrolling waits while the pointer is elsewhere" recorder_windows_are 5
xdotool key Escape
saved_more() { [ "$(newest)" != "$before" ]; }
check "Escape ends scrolling and keeps the result" until_true saved_more

send show
check "main window opens" until_true xdotool search --name '^PickPic$'
main=$(xdotool search --name '^PickPic$' | tail -1)
xdotool windowmove "$main" 150 60 windowfocus "$main"
sleep 0.8
look main
# xdotool reports the position with the title bar counted twice.
X=$(xwininfo -id "$main" | awk '/Absolute upper-left X/ {print $NF}')
Y=$(xwininfo -id "$main" | awk '/Absolute upper-left Y/ {print $NF}')
i=0
for page in history saving effects hotkeys workflows upload programs general; do
    i=$((i + 1))
    xdotool mousemove $((X + 80)) $((Y + 79 + i * 40)) click 1
    sleep 0.7
    look "page-$page"
done
check "history is recorded" test "$(wc -l < "$HOME/.local/share/pickpic/history.jsonl")" -ge 6

send quit
gone() { ! kill -0 "$app" 2>/dev/null; }
check "quits on request" until_true gone
wait "$app"
check "it does not crash at the end" test $? = 0
check "settings are still valid" grep -q 'counter = ' "$settings"
finish
