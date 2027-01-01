#!/bin/bash
# Takes the pictures of the documentation, in English and in Chinese.
# Runs inside the pickpic-linux image, on a virtual display of its own:
#   docker run --rm --init -v "$PWD:/work" -w /work pickpic-linux tools/screenshots.sh target/linux/release/pickpic
# The pictures go to docs/images/en and docs/images/zh-TW. Only PART (a name below)
# is taken when it is given, which helps while one of them is being changed.
set -u
if [ -z "${PICKPIC_SHOTS_LANG:-}" ]; then
    here=$(dirname "$0")
    for lang in en zh-TW; do
        PICKPIC_SHOTS_LANG=$lang "$here/with-xvfb.sh" dbus-run-session -- "$0" "$@" || exit 1
    done
    exit
fi
. "$(dirname "$0")/xdotool.sh"
. "$(dirname "$0")/printers.sh"
bin=$(realpath "$1")
only=${2:-}
out=$(realpath "$(dirname "$0")/..")/docs/images/$PICKPIC_SHOTS_LANG
mkdir -p "$out"
work=$(mktemp -d)
export HOME=$work/home XDG_RUNTIME_DIR=$work/run LANG=C.UTF-8
unset XDG_CONFIG_HOME XDG_DATA_HOME
export PICKPIC_MODELS=${PICKPIC_MODELS:-$(realpath "$(dirname "$0")/..")/models}
mkdir -p "$HOME/Pictures" "$XDG_RUNTIME_DIR" "$HOME/.config/pickpic" "$work/bin" "$work/files"
chmod 700 "$XDG_RUNTIME_DIR"
settings=$HOME/.config/pickpic/settings.toml
pids=()
trap 'kill "${pids[@]}" 2>/dev/null; rm -rf "$work"' EXIT

# Fake zenity so file dialogs choose whatever we list in $work/chosen.
printf '#!/bin/sh\ncat "%s"\n' "$work/chosen" > "$work/bin/zenity"
chmod +x "$work/bin/zenity"
export PATH=$work/bin:$PATH

zh() { [ "$PICKPIC_SHOTS_LANG" = zh-TW ]; }
pick() { if zh; then echo "$2"; else echo "$1"; fi; } # pick ENGLISH CHINESE
until_true() {
    for _ in $(seq 100); do
        "$@" >/dev/null 2>&1 && return 0
        sleep 0.1
    done
    return 1
}
send() { timeout 5 "$bin" "$@"; }
find_window() { xdotool search --onlyvisible --name "$1" 2>/dev/null | tail -1; }
wait_window() { until_true find_window "$1" && sleep 0.8 && find_window "$1"; }
# Any visible PickPic window other than the main window (immune to UTF-8 titles).
other_window() {
    xdotool search --onlyvisible --name '^PickPic' 2>/dev/null | grep -vx "${win:-0}" | tail -1
}
no_other_window() { [ -z "$(other_window)" ]; }
wait_other_window() {
    for _ in $(seq 100); do
        local id
        id=$(other_window)
        if [ -n "$id" ]; then
            sleep 0.9
            echo "$id"
            return 0
        fi
        sleep 0.1
    done
    return 1
}
close_window() {
    xdotool windowfocus "$1" sleep 0.1 key alt+F4
    until_true no_other_window
    sleep 0.2
}
overlay_open() { xdotool search --name '^PickPic selection$' 2>/dev/null | grep -qx "$(xdotool getwindowfocus)"; }
overlay_closed() { ! xwininfo -root -tree | grep -q '"PickPic selection"'; }
close_overlay() {
    for _ in $(seq 6); do
        overlay_closed && return 0
        xdotool key Escape sleep 0.25
    done
    overlay_closed
}
drag() {
    xdotool mousemove "$1" "$2" sleep 0.15 mousedown 1 sleep 0.1 mousemove "$((($1 + $3) / 2))" "$((($2 + $4) / 2))" \
        sleep 0.1 mousemove "$3" "$4" sleep 0.15 mouseup 1
}
drag_in() { # drag_in WINDOW X1 Y1 X2 Y2
    local id=$1 x1=$2 y1=$3 x2=$4 y2=$5
    xdotool mousemove --window "$id" "$x1" "$y1" sleep 0.15 mousedown 1 sleep 0.1 \
        mousemove --window "$id" "$(((x1 + x2) / 2))" "$(((y1 + y2) / 2))" sleep 0.1 \
        mousemove --window "$id" "$x2" "$y2" sleep 0.15 mouseup 1 sleep 0.2
}
at() { xdotool mousemove --window "$win" "$1" "$2" sleep 0.1 click 1 sleep "${3:-0.5}"; }
screen() { "$bin" capture -o "$work/screen.png"; }
frame_of() {
    local id=$1 parent root
    [ -n "$id" ] || return 1
    root=$(xwininfo -root | awk '/Window id:/ {print $4}')
    for _ in $(seq 16); do
        parent=$(xwininfo -tree -id "$id" 2>/dev/null | awk '/Parent window id:/ {print $4}')
        [ -n "$parent" ] && [ "$parent" != "$root" ] || break
        id=$parent
    done
    echo "$id"
}
shot() { # shot NAME [WINDOW]: the window with its frame
    local info x y w h
    sleep 0.3
    info=$(xwininfo -id "$(frame_of "${2:-$win}")")
    x=$(awk '/Absolute upper-left X:/ {print $4}' <<< "$info")
    y=$(awk '/Absolute upper-left Y:/ {print $4}' <<< "$info")
    w=$(awk '/Width:/ {print $2}' <<< "$info")
    h=$(awk '/Height:/ {print $2}' <<< "$info")
    screen
    convert "$work/screen.png" -crop "${w}x$h+$x+$y" +repage "$out/$1.png"
    echo "$PICKPIC_SHOTS_LANG/$1"
}
shot_exact() { # shot_exact NAME WINDOW: undecorated popup window
    local info x y w h
    sleep 0.3
    info=$(xwininfo -id "$2")
    x=$(awk '/Absolute upper-left X:/ {print $4}' <<< "$info")
    y=$(awk '/Absolute upper-left Y:/ {print $4}' <<< "$info")
    w=$(awk '/Width:/ {print $2}' <<< "$info")
    h=$(awk '/Height:/ {print $2}' <<< "$info")
    screen
    convert "$work/screen.png" -crop "${w}x$h+$x+$y" +repage "$out/$1.png"
    echo "$PICKPIC_SHOTS_LANG/$1"
}
area() { # area NAME X Y WIDTH HEIGHT
    sleep 0.3
    screen
    convert "$work/screen.png" -crop "$4x$5+$2+$3" +repage "$out/$1.png"
    echo "$PICKPIC_SHOTS_LANG/$1"
}
wanted() { [ -z "$only" ] || [ "$only" = "$1" ]; }
page() {
    at 60 $((77 + 40 * $1)) 0.5
    # Reset the shared scroll area back to the top.
    xdotool mousemove --window "$win" 500 300 click --repeat 20 --delay 25 4 sleep 0.3
}

# Debian's configuration gives PrintScreen to scrot; ours leaves all keys free except Alt+F4.
cat > "$work/openbox.xml" <<'XML'
<openbox_config xmlns="http://openbox.org/3.4/rc">
  <keyboard><keybind key="A-F4"><action name="Close"/></keybind></keyboard>
</openbox_config>
XML
start_openbox --config-file "$work/openbox.xml"

# Solid desktop backdrop.
convert -size 1280x800 xc:'#E6ECF2' "$work/bg.png"
display -window root "$work/bg.png"

# Start virtual CUPS printer ("Office") for print preview.
if wanted print; then
    start_printers
fi

# Clean note card for OCR.
note=$(pick "Meeting notes
1. Send the draft by Friday.
2. Book the room for the review.
3. Ask for the new figures." "會議紀錄
1. 週五前寄出草稿。
2. 預約檢討會議的會議室。
3. 向財務部索取新的數字。")
convert -background white -fill '#222222' -font "$(pick DejaVu-Sans WenQuanYi-Zen-Hei)" -pointsize 24 \
    -interline-spacing 10 label:"$note" -bordercolor white -border 40 "$work/note.png"

# Tall mock web page (900 x 3000) for Split and Print previews.
long_name=$(pick "long-page.png" "長網頁.png")
convert -size 900x3000 xc:'#FFFFFF' \
    -fill '#284366' -draw 'rectangle 0,0 900,130' \
    -fill '#4A90D9' -draw 'roundrectangle 50,190 360,500 18,18' \
    -fill '#3E4C5E' -draw 'rectangle 400,210 780,234' \
    -fill '#B4C0CE' -draw 'rectangle 400,264 840,282 rectangle 400,302 820,320 rectangle 400,340 845,358 rectangle 400,378 740,396' \
    -fill '#4DAE76' -draw 'roundrectangle 50,580 360,890 18,18' \
    -fill '#3E4C5E' -draw 'rectangle 400,600 760,624' \
    -fill '#B4C0CE' -draw 'rectangle 400,654 835,672 rectangle 400,692 810,710 rectangle 400,730 840,748 rectangle 400,768 700,786' \
    -fill '#DF9C3B' -draw 'roundrectangle 50,970 360,1280 18,18' \
    -fill '#3E4C5E' -draw 'rectangle 400,990 790,1014' \
    -fill '#B4C0CE' -draw 'rectangle 400,1044 840,1062 rectangle 400,1082 800,1100 rectangle 400,1120 830,1138 rectangle 400,1158 720,1176' \
    -fill '#C95A52' -draw 'roundrectangle 50,1360 360,1670 18,18' \
    -fill '#3E4C5E' -draw 'rectangle 400,1380 770,1404' \
    -fill '#B4C0CE' -draw 'rectangle 400,1434 835,1452 rectangle 400,1472 815,1490 rectangle 400,1510 840,1528 rectangle 400,1548 690,1566' \
    -fill '#8763B8' -draw 'roundrectangle 50,1750 360,2060 18,18' \
    -fill '#3E4C5E' -draw 'rectangle 400,1770 785,1794' \
    -fill '#B4C0CE' -draw 'rectangle 400,1824 840,1842 rectangle 400,1862 805,1880 rectangle 400,1900 835,1918 rectangle 400,1938 710,1956' \
    -fill '#3FA9A0' -draw 'roundrectangle 50,2140 360,2450 18,18' \
    -fill '#3E4C5E' -draw 'rectangle 400,2160 760,2184' \
    -fill '#B4C0CE' -draw 'rectangle 400,2214 830,2232 rectangle 400,2252 810,2270 rectangle 400,2290 840,2308 rectangle 400,2328 730,2346' \
    -fill '#CE789E' -draw 'roundrectangle 50,2530 360,2840 18,18' \
    -fill '#3E4C5E' -draw 'rectangle 400,2550 775,2574' \
    -fill '#B4C0CE' -draw 'rectangle 400,2604 840,2622 rectangle 400,2642 820,2660 rectangle 400,2680 835,2698 rectangle 400,2718 700,2736' \
    "$work/files/$long_name"

effects=$(pick "Website" "網站用")
company=$(pick "© %y Example Inc." "© %y 範例公司")
server=$(pick "Company site" "公司網站")
docs=$(pick "Docs" "文件截圖")
share=$(pick "Share" "分享")

write_base_settings() {
    cat > "$settings" << TOML
[general]
language = "$(pick english traditional-chinese)"
theme = "light"
[output]
subfolder = ""
file_name = "shot-%i"
[upload]
destination = "$server"
[combine]
across = true
gap = 24
per_line = 2
[split]
by_size = false
columns = 1
rows = 5
[print]
several_pages = true
[[effects]]
name = "$effects"
steps = [
    { kind = "fit", width = 1280 },
    { kind = "text", text = "$company", size = 32, place = "bottom-right", margin = 20, opacity = 80 },
    { kind = "border", width = 1, color = [160, 170, 185] },
    { kind = "shadow" },
]
[[servers]]
name = "$server"
protocol = "sftp"
host = "files.example"
port = 22
user = "editor"
folder = "/var/www/shots"
subfolder = "%y-%mo"
address = "https://img.example/shots"
TOML
}

start_app() {
    "$bin" & app=$!
    pids+=($app)
    win=$(wait_window '^PickPic$')
    xdotool windowmove "$win" 40 20 windowfocus "$win"
    sleep 0.9
}
stop_app() {
    "$bin" quit
    until_true sh -c "! kill -0 $app 2>/dev/null"
    sleep 0.3
}

# === Phase 1: clean main window (no workflow chips or extra programs on Capture page) ===
write_base_settings
start_app

if wanted main || wanted combine || wanted editor; then
    page 0
    shot main
    cp "$out/main.png" "$work/files/$(pick Capture.png 擷取.png)"
fi
if wanted effects || wanted combine; then
    page 3
    shot effects
    cp "$out/effects.png" "$work/files/$(pick Effects.png 圖片效果.png)"
fi
if wanted upload || wanted combine; then
    page 6
    at "$(pick 466 441)" 180 0.7
    xdotool mousemove --window "$win" 500 400 click --repeat 3 --delay 50 5 sleep 0.5
    shot upload
    cp "$out/upload.png" "$work/files/$(pick Upload.png 上傳.png)"
fi
if wanted tools || wanted combine; then
    page 8
    at 350 400 0.4
    xdotool type --delay 15 'https://pickpic.example/'
    sleep 0.6
    shot tools
    cp "$out/tools.png" "$work/files/$(pick Tools.png 小工具.png)"
fi

if wanted combine; then
    page 8
    printf '%s\n' \
        "$work/files/$(pick Upload.png 上傳.png)" \
        "$work/files/$(pick Effects.png 圖片效果.png)" \
        "$work/files/$(pick Tools.png 小工具.png)" \
        "$work/files/$(pick Capture.png 擷取.png)" > "$work/chosen"
    xdotool mousemove --window "$win" 500 500 click --repeat 20 --delay 40 5 sleep 0.6
    at 260 545 0.5
    comb=$(wait_other_window)
    xdotool windowmove "$comb" 60 40 windowfocus "$comb" sleep 0.8
    shot combine "$comb"
    close_window "$comb"
fi

if wanted split; then
    page 8
    printf '%s\n' "$work/files/$long_name" > "$work/chosen"
    xdotool mousemove --window "$win" 500 500 click --repeat 20 --delay 40 5 sleep 0.6
    at 260 630 0.5
    spl=$(wait_other_window)
    xdotool windowmove "$spl" 60 40 windowfocus "$spl" sleep 0.8
    shot split "$spl"
    close_window "$spl"
fi

if wanted print; then
    send print "$work/files/$long_name"
    prn=$(wait_other_window)
    xdotool windowmove "$prn" 60 40 windowfocus "$prn" sleep 1.2
    shot print "$prn"
    xdotool windowfocus "$prn" key Escape
    until_true no_other_window
    sleep 0.3
fi

if wanted annotate; then
    page 0
    sleep 0.4
    send region
    until_true overlay_open
    sleep 0.4
    xdotool key a sleep 0.3
    drag 212 52 968 338
    sleep 0.6
    # Draw a red rectangle around Color picker, an arrow to Read text, and two numbered steps.
    xdotool key r sleep 0.3
    drag 347 195 460 296
    sleep 0.3
    xdotool key a sleep 0.3
    drag 565 326 620 272
    sleep 0.3
    xdotool key n sleep 0.3
    xdotool mousemove 234 114 click 1 sleep 0.25
    xdotool mousemove 832 114 click 1 sleep 0.25
    xdotool key Escape sleep 0.3
    xdotool mousemove 1020 420 sleep 0.4
    area annotate 20 10 1050 725
    close_overlay
fi

if wanted editor; then
    send open "$work/files/$(pick Capture.png 擷取.png)"
    ed=$(wait_other_window)
    xdotool windowmove "$ed" 40 30 windowfocus "$ed" sleep 0.9
    # Draw clean annotations directly on the screenshot in the editor.
    xdotool key r sleep 0.3
    drag_in "$ed" 338 312 618 600
    xdotool key a sleep 0.3
    drag_in "$ed" 860 562 762 465
    xdotool key n sleep 0.3
    xdotool mousemove --window "$ed" 338 312 click 1 sleep 0.25
    xdotool mousemove --window "$ed" 626 312 click 1 sleep 0.25
    xdotool key Escape sleep 0.3
    xdotool mousemove --window "$ed" 1020 400 sleep 0.4
    shot editor "$ed"
    close_window "$ed"
fi

if wanted record; then
    page 0
    sleep 0.4
    send record
    until_true overlay_open
    sleep 0.3
    drag 212 96 958 312
    xdotool key Return
    sleep 2.3
    area record 30 15 965 720
    send record
    sleep 1.2
fi

if [ "$only" = general ]; then
    page 9
    xdotool mousemove --window "$win" 500 500 click --repeat 20 --delay 40 5 sleep 0.6
    shot general
fi

stop_app

# === Phase 2: workflows, editor effect adjustments, and ask-before-upload ===
# Rewrite base settings first, since Phase 1 saved `workflows = []`.
write_base_settings
cat >> "$settings" << TOML
[[workflows]]
name = "$docs"
action = "region"
hotkey = "Ctrl+Shift+D"
[workflows.after_capture]
save_file = true
copy_image = false
open_editor = true
effects = "$effects"
[[workflows]]
name = "$share"
action = "region"
hotkey = "Ctrl+Shift+U"
[workflows.after_capture]
save_file = true
copy_image = false
upload = true
ask_upload = true
TOML

start_app

if wanted workflows; then
    page 5
    shot workflows
fi

if wanted adjust; then
    page 0
    sleep 0.3
    send workflow "$docs"
    until_true overlay_open
    sleep 0.3
    drag 40 20 982 727
    until_true overlay_closed
    ed=$(wait_other_window)
    xdotool windowmove "$ed" 40 30 windowfocus "$ed" sleep 0.9
    # Open the per-image effect adjustment sidebar (sliders icon beside the eye).
    xdotool mousemove --window "$ed" "$(pick 871 831)" 57 sleep 0.1 click 1 sleep 0.8
    shot adjust "$ed"
    close_window "$ed"
fi

if wanted ask; then
    page 8
    at 350 400 0.3
    xdotool type --delay 10 'https://pickpic.example/'
    sleep 0.5
    send workflow "$share"
    until_true overlay_open
    sleep 0.3
    drag 40 20 982 727
    until_true overlay_closed
    ask=$(wait_other_window)
    xdotool windowmove "$ask" 200 100 windowfocus "$ask" sleep 0.8
    shot ask "$ask"
    xdotool windowfocus "$ask" key Escape
    until_true no_other_window
    sleep 0.3
fi

stop_app

# === Phase 3: headless-backed OCR (unobstructed desktop) & upload progress ===
if wanted text; then
    win=0
    "$bin" --hidden & app=$!
    pids+=($app)
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    display -title Notes -geometry +260+180 "$work/note.png" & note_pid=$!
    pids+=($note_pid)
    sleep 1
    send read-text
    until_true overlay_open
    sleep 0.3
    drag 265 205 860 460
    until_true overlay_closed
    res=$(wait_other_window)
    xdotool windowmove "$res" 120 100 windowfocus "$res" sleep 0.8
    shot text "$res"
    close_window "$res"
    kill "$note_pid" 2>/dev/null || :
    stop_app
fi

if wanted progress; then
    mkdir -p "$HOME/.config/pickpic/uploaders"
    cat > "$HOME/.config/pickpic/uploaders/demo.sxcu" << JSON
{"Version":"14.0.0","Name":"$server","RequestURL":"http://127.0.0.1:8097/upload","FileFormName":"file"}
JSON
    cat > "$settings" << TOML
[general]
language = "$(pick english traditional-chinese)"
theme = "light"
[upload]
destination = "$server"
TOML
    cat > "$work/slow-server.pl" << 'PERL'
use IO::Socket::INET;
use Time::HiRes qw(usleep);
$SIG{CHLD} = 'IGNORE';
my $server = IO::Socket::INET->new(LocalAddr => "127.0.0.1:8097", Listen => 10, ReuseAddr => 1) or die;
while (my $client = $server->accept) {
    if (fork() == 0) {
        my $len = 0;
        while (<$client>) { $len = $1 if /^content-length:\s*(\d+)/i; last if /^\r?$/; }
        my $got = 0;
        while ($got < $len) {
            my $n = read($client, my $buf, 65536);
            last unless $n;
            $got += $n;
            usleep(72000); # ~900 KB/s
        }
        print $client "HTTP/1.1 200 OK\r\nContent-Length: 26\r\nConnection: close\r\n\r\nhttps://img.example/shots1";
        close $client;
        exit 0;
    }
    close $client;
}
PERL
    perl "$work/slow-server.pl" & srv_pid=$!
    pids+=($srv_pid)
    sleep 0.3
    file1="$work/$(pick demo-capture.mp4 '操作示範 1225.mp4')"
    file2="$work/$(pick product-tour.mp4 '產品簡介.mp4')"
    head -c 52000000 /dev/zero > "$file1"
    head -c 24000000 /dev/zero > "$file2"
    "$bin" --hidden & app=$!
    pids+=($app)
    until_true test -S "$XDG_RUNTIME_DIR/pickpic.sock"
    sleep 0.5
    send upload "$file1"
    send upload "$file2"
    panel() { xdotool search --onlyvisible --name '^PickPic uploads$' 2>/dev/null | tail -1; }
    until_true panel
    sleep 2.2
    shot_exact progress "$(panel)"
    stop_app
    kill "$srv_pid" 2>/dev/null || :
fi
