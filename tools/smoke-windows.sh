#!/bin/bash
# Runs the Windows executable under Wine, set to report Windows 7, inside the
# pickpic-windows image. Wine has functions that Windows 7 lacks, so this does
# not replace check_win7_imports.py; it shows that the Windows code works.
# CPU use cannot be judged here: even an empty winit program keeps a core busy
# under Wine, whose paint flag for winit's helper window never clears.
# Usage: smoke-windows.sh EXE [SCREENSHOT_DIR]
set -u
# Creating a Wine installation takes a minute more.
[ -n "${LIMITED:-}" ] || LIMITED=1 exec "$(dirname "$0")/limit.sh" 420 "$0" "$@"
exe=$(realpath "$1")
shots=${2:+$(realpath -m "$2")}
work=$(mktemp -d)
pids=()
failed=0
[ -z "$shots" ] || mkdir -p "$shots"
export HOME=$work PICKPIC_LOG=debug WINEDEBUG=-all WINEDLLOVERRIDES="mscoree=;mshtml="
arch=win64
file -b "$exe" | grep -q x86-64 || arch=win32
# Creating a Wine installation takes a minute, so it is kept for later runs.
# The program runs in portable mode and leaves nothing in it.
tools=$(cd "$(dirname "$0")" && pwd)
cache=$tools/../target/cache
export WINEARCH=$arch WINEPREFIX=$cache/wine-$arch
. "$tools/xdotool.sh"
. "$tools/printers.sh"
start_printers
is_windows_7() { timeout 60 wine cmd /c ver 2>/dev/null | grep -q '6\.1\.7601'; }

finish() {
    timeout 10 wineserver -k
    [ ${#pids[@]} = 0 ] || kill "${pids[@]}" 2>/dev/null
    rm -rf "$work"
}
trap finish EXIT

check() {
    local name=$1
    shift
    if "$@" >/dev/null 2>&1; then
        echo "ok    $name"
    else
        echo "FAIL  $name"
        failed=$((failed + 1))
        [ -z "$shots" ] || import -window root "$shots/failure-$failed.png"
    fi
}
until_true() {
    for _ in $(seq 60); do "$@" && return; sleep 0.1; done
    return 1
}
processes() { pgrep -f '^([^ ]*[\\/])?pickpic\.exe'; }
none_left() { ! processes; }
size_is() { [ "$(identify -format %wx%h "$1" 2>/dev/null)" = "$2" ]; }
pixel_is() { [ "$(convert "$1" -format "%[hex:p{$2}]" info: | cut -c1-6)" = "$3" ]; }

exec 3>"$work/display"
Xvfb -displayfd 3 -screen 0 1280x800x24 -nolisten tcp 2>/dev/null &
pids+=($!)
# Starting several of these at once takes longer.
until_true test -s "$work/display" || until_true test -s "$work/display" || { echo "Xvfb did not start" >&2; exit 1; }
export DISPLAY=:$(cat "$work/display")

start_openbox

# Wine passes these on as the sound devices: speakers that nobody hears, and a
# microphone in a room with a tone of 1000 Hz.
export XDG_RUNTIME_DIR=$work/run
mkdir -m 700 "$XDG_RUNTIME_DIR"
pulseaudio -n --daemonize=no --exit-idle-time=-1 -L module-native-protocol-unix \
    -L "module-null-sink sink_name=speakers" -L "module-null-sink sink_name=room" 2>/dev/null &
pids+=($!)
until_true pactl info >/dev/null 2>&1
{
    pactl load-module module-sine sink=room frequency=1000
    pactl load-module module-remap-source source_name=voice master=room.monitor
    pactl set-default-source voice
    pactl set-default-sink speakers
} >/dev/null
if [ ! -f "$WINEPREFIX/ready" ]; then
    rm -rf "$WINEPREFIX"
    mkdir -p "$cache"
    timeout 200 wineboot -i >/dev/null 2>&1
    timeout 60 wine reg add 'HKCU\Software\Wine' /v Version /d win7 /f >/dev/null 2>&1
    timeout 60 wineserver -w
    cp /usr/share/fonts/truetype/dejavu/DejaVuSans.ttf /usr/share/fonts/truetype/wqy/wqy-zenhei.ttc \
        "$WINEPREFIX/drive_c/windows/Fonts/"
    is_windows_7 && touch "$WINEPREFIX/ready"
fi
check "reports Windows 7 SP1" is_windows_7

# Portable mode keeps everything in one directory that the test can read.
app=$work/app
mkdir -p "$app/config"
cp "$exe" "$app/pickpic.exe"
touch "$app/portable"
"$tools/fetch-models.sh"
cp -r "$tools/../models" "$app/models"
cat > "$app/config/settings.toml" <<'TOML'
[general]
language = "traditional-chinese"
[output]
subfolder = ""
file_name = "shot-%i"
[auto_capture]
interval_seconds = 1
limit = 2
[[programs]]
name = "Copy"
path = "cmd.exe"
arguments = "/c copy $input $output"
output_extension = "bak"
[[effects]]
name = "Rahmen"
[[effects.steps]]
kind = "border"
width = 10
color = [255, 0, 255]
[[effects.steps]]
kind = "text"
text = "浮水印"
size = 40
color = [255, 255, 0]
rim = false
place = "middle"
opacity = 100
[[effects.steps]]
kind = "picture"
path = 'config\logo.png'
margin = 20
opacity = 100
[[workflows]]
name = "Meine Doku"
action = "fullscreen"
hotkey = "Ctrl+Shift+D"
[workflows.output]
subfolder = "docs"
file_name = "a page"
format = "jpeg"
[workflows.after_capture]
copy_image = false
copy_path = true
programs = ["Copy"]
[[workflows]]
name = "Film"
action = "record"
[workflows.record]
format = "mp4"
fps = 5
system_sound = true
microphone = true
[workflows.output]
subfolder = "films"
file_name = "film"
[workflows.after_capture]
copy_file = true
TOML
# Places to upload to.
server() { # server NAME PROTOCOL HOST [LINE...]
    printf '%s\n' '[[workflows]]' "name = \"To $1\"" 'action = "fullscreen"' "destination = \"$1\"" \
        '[workflows.after_capture]' 'copy_image = false' 'upload = true' "ask_upload = ${asks:-false}" \
        '[workflows.output]' 'subfolder = "sent"' "file_name = \"$1\"" \
        '[[servers]]' "name = \"$1\"" "protocol = \"$2\"" "host = \"$3\"" 'user = "tester"' "${@:4}" \
        >> "$app/config/settings.toml"
}
server Files sftp 127.0.0.1:2222 'folder = "shots"' 'subfolder = "%y"'
asks=true server Backup ftps 127.0.0.1:2121 'folder = "backup"'
server Keys sftp 127.0.0.1:2222 'folder = "keys"' 'login = "agent"'
server Store s3 http://127.0.0.1:7070 'bucket = "shots"'
server Slow ftps 127.0.0.1:2123 'folder = "slow"'
printf '%s\n' '[upload]' 'destination = "Slow"' >> "$app/config/settings.toml"
. "$tools/servers.sh"
cd "$app"
compiler=x86_64-w64-mingw32-gcc
[ $arch = win64 ] || compiler=i686-w64-mingw32-gcc
$compiler -O2 -o ffmpeg.exe "$tools/testdata/ffmpeg.c"
# A window with a known colour, drawn by Windows code.
convert -size 200x100 xc:'#20a040' "$work/green.png"

check "headless capture" timeout 30 wine pickpic.exe capture -o 'Z:'"$(echo "$work/full.png" | tr / '\\')"
check "capture has the screen's size" size_is "$work/full.png" 1280x800
check "lossy WebP capture" timeout 30 wine pickpic.exe capture 0,0,320x200 --quality 40 \
    -o 'Z:'"$(echo "$work/lossy.webp" | tr / '\\')"
check "WebP is lossy" sh -c 'test "$(head -c 16 "$0" | tail -c 4)" = "VP8 "' "$work/lossy.webp"

convert -size 40x20 xc:'#c02020' "$app/config/logo.png"
check "capture with image effects" timeout 30 wine pickpic.exe capture 0,0,320x200 --effects Rahmen \
    -o 'Z:'"$(echo "$work/effects.png" | tr / '\\')"
check "the border is around it" size_is "$work/effects.png" 340x220
check "the watermark is in its corner" pixel_is "$work/effects.png" 281,181 C02020
yellow=$(convert "$work/effects.png" -fill black +opaque '#FFFF00' -fill white -opaque '#FFFF00' -format '%[fx:int(mean*w*h)]' info:)
echo "      yellow: $yellow pixels"
check "and so is the text" test "$yellow" -gt 500
[ -z "$shots" ] || cp "$work/effects.png" "$shots/effects.png"
mkdir "$work/files"
convert -size 300x200 xc:'#406080' "$work/files/one.png"
convert -size 200x300 xc:'#406080' "$work/files/two.png"
echo "no picture" > "$work/files/three.txt"
# The shells of Windows leave wildcards to the program.
check "effects for several files" timeout 60 wine pickpic.exe apply Rahmen 'Z:'"$(echo "$work/files/*.PNG" | tr / '\\')"
check "the first is in a folder of its own" size_is "$work/files/Rahmen/one.png" 320x220
check "so is the second" size_is "$work/files/Rahmen/two.png" 220x320
files="Z:$(echo "$work/files" | tr / '\\')"
timeout 60 wine pickpic.exe combine "$files\\*.png" --across --gap 10 -o "$files\\all.bmp"
check "files can be combined" size_is "$work/files/all.bmp" 510x300

font=$(fc-list | grep -i zenhei | head -1 | cut -d: -f1)
printf '選取區域時可以直接標註\n完成後照平常的設定存檔。\nError 404: Page not found' > "$work/expected"
convert -background '#202428' -fill '#E0E0E0' -font "$font" -pointsize 16 label:"$(cat "$work/expected")" \
    -bordercolor '#202428' -border 12 "$work/words.png"
begun=$(date +%s%N)
timeout 60 wine pickpic.exe read-text 'Z:'"$(echo "$work/words.png" | tr / '\\')" 2>/dev/null | tr -d '\r' > "$work/read"
echo "      read in $((($(date +%s%N) - begun) / 1000000)) ms"
check "the text in a file is printed" test "$(cat "$work/read")" = "$(cat "$work/expected")"

wine pickpic.exe open 'Z:'"$(echo "$work/green.png" | tr / '\\')" 2>"$work/stderr" &
check "editor opens" until_true xdotool search --name '^PickPic . '
sleep 2
[ -z "$shots" ] || import -window root "$shots/editor.png"
check "second instance hands over its command" timeout 20 wine pickpic.exe show
check "main window opens" until_true xdotool search --name '^PickPic$'
sleep 1
[ -z "$shots" ] || import -window root "$shots/main.png"
check "region selector starts" timeout 20 wine pickpic.exe region
check "selector opens" until_true xdotool search --name 'PickPic selection'
sleep 1
xdotool mousemove 300 200 sleep 0.2 mousedown 1 sleep 0.1 mousemove 400 260 sleep 0.1 mousemove 499 319 sleep 0.2
[ -z "$shots" ] || import -window root "$shots/overlay.png"
xdotool mouseup 1
check "region is saved" until_true test -s Screenshots/shot-1.png
sleep 1
check "region has the exact size" size_is Screenshots/shot-1.png 200x120
clipboard_offers() { xclip -selection clipboard -o -t TARGETS | grep -qx image/png; }
check "image is on the clipboard" until_true clipboard_offers
[ -z "$shots" ] || import -window root "$shots/toast.png"

# Drawing on the region before it is saved, and a second region with Ctrl.
timeout 20 wine pickpic.exe region
check "selector opens for drawing" until_true xdotool search --name 'PickPic selection'
sleep 1
xdotool key a sleep 0.3
slow_drag() { xdotool mousemove "$1" "$2" sleep 0.2 mousedown 1 sleep 0.2 mousemove $((($1 + $3) / 2)) $((($2 + $4) / 2)) \
    sleep 0.1 mousemove "$3" "$4" sleep 0.2 mouseup 1 sleep 0.5; }
slow_drag 300 200 499 319
xdotool key r sleep 0.3
slow_drag 340 230 420 290
xdotool key t sleep 0.3 mousemove 440 240 click 1 sleep 0.5 type 'ab'
sleep 0.3
[ -z "$shots" ] || import -window root "$shots/annotate.png"
xdotool key Escape sleep 0.3 key Escape sleep 0.3 key Escape sleep 0.3 keydown ctrl sleep 0.2
slow_drag 600 440 699 489
xdotool keyup ctrl sleep 0.2
[ -z "$shots" ] || import -window root "$shots/several.png"
xdotool key Return
check "two regions are saved as one picture" until_true size_is Screenshots/shot-2.png 400x290
check "the drawing is on it" pixel_is Screenshots/shot-2.png 40,60 E62828
check "the text is on it" test "$(convert Screenshots/shot-2.png -crop 60x50+130+30 -fill black +opaque '#E62828' \
    -fill white -opaque '#E62828' -format '%[fx:int(mean*w*h)]' info:)" -gt 30
check "nothing is between the regions" test "$(convert Screenshots/shot-2.png -format '%[fx:p{250,100}.a]' info:)" = 0

# Pasted into the editor that is open since the start.
convert -size 60x40 xc:'#C020A0' "$work/logo.png"
xclip -selection clipboard -t image/png -i "$work/logo.png"
editor=$(xdotool search --name '^PickPic . ' | head -1)
xdotool windowactivate --sync "$editor" sleep 0.5 key ctrl+v sleep 1
[ -z "$shots" ] || import -window root "$shots/pasted.png"
xdotool key ctrl+s
check "a picture can be pasted" until_true pixel_is Screenshots/shot-3.png 100,50 C020A0

for i in $(seq 200); do printf 'line %d of a long document %d\r\n' "$i" $((i * 7919)); done > "$work/long.txt"
wine notepad 'Z:'"$(echo "$work/long.txt" | tr / '\\')" 2>/dev/null &
check "Notepad opens" until_true xdotool search --name 'long'
notepad=$(xdotool search --name 'long' | tail -1)
xdotool windowsize "$notepad" 640 500 windowmove "$notepad" 500 200 windowraise "$notepad" windowfocus "$notepad"
sleep 1
check "scrolling selector starts" timeout 20 wine pickpic.exe scrolling
check "scrolling selector opens" until_true xdotool search --name 'PickPic selection'
sleep 1
xdotool mousemove 520 270 sleep 0.2 mousedown 1 sleep 0.1 mousemove 700 400 sleep 0.1 mousemove 1099 639 sleep 0.2 \
    mouseup 1 sleep 0.4 key Return
long_wait() { for _ in $(seq 40); do "$@" && return; sleep 1; done; return 1; }
check "scrolling capture is saved" long_wait test -s Screenshots/shot-4.png
sleep 1
height=$(identify -format %h Screenshots/shot-4.png 2>/dev/null)
echo "      stitched height: ${height:-none}"
check "scrolling capture has the whole document" test "${height:-0}" -gt 2400
[ -z "$shots" ] || cp Screenshots/shot-4.png "$shots/scrolling.png"
xdotool windowclose "$notepad"

# A click takes what is at the pointer: here the picture in the editor.
xdotool windowactivate --sync "$editor" sleep 0.7
green() { import -window root "$work/screen.png" && convert "$work/screen.png" txt:- | grep -m1 '#20A040'; }
until_true green >/dev/null
IFS=, read -r x y < <(green | cut -d: -f1)
echo "      the picture is at ${x:-?}, ${y:-?}"
timeout 20 wine pickpic.exe region
until_true xdotool search --name 'PickPic selection' >/dev/null
xdotool mousemove $((x + 10)) $((y + 10)) sleep 1.5
[ -z "$shots" ] || import -window root "$shots/part.png"
xdotool click 1
check "a click takes a part of a window" until_true size_is Screenshots/shot-5.png 200x100

check "workflow starts by name" timeout 20 wine pickpic.exe workflow "Meine Doku"
check "workflow saves its own way" until_true test -s "Screenshots/docs/a page.jpg"
check "external program runs" until_true cmp "Screenshots/docs/a page.jpg" "Screenshots/docs/a page.bak"
path_copied() { xclip -selection clipboard -o | grep -q 'a page\.bak$'; }
check "later steps use its result" until_true path_copied
sleep 0.5
[ -z "$shots" ] || import -window root "$shots/workflow.png"

# Text on the screen: copied, and shown in a window.
display -geometry +500+200 "$work/words.png" 2>/dev/null &
pids+=($!)
until_true xdotool search --name 'words.png' >/dev/null
sleep 0.5
words=$(xdotool search --name 'words.png' | tail -1)
xdotool windowactivate --sync "$words" sleep 0.5
check "text selector starts" timeout 20 wine pickpic.exe read-text
until_true xdotool search --name 'PickPic selection' >/dev/null
sleep 1
slow_drag 503 224 715 307
# The editor is still open. xdotool cannot search for Chinese titles.
text_window() { xdotool search --name '^PickPic . ' | grep -vx "$editor"; }
check "the text opens in a window" until_true text_window
text_copied() { [ "$(xclip -selection clipboard -o | tr -d '\r')" = "$(cat "$work/expected")" ]; }
check "the text is copied" long_wait text_copied
sleep 0.5
[ -z "$shots" ] || import -window root "$shots/text.png"
xdotool windowactivate --sync "$(text_window)" sleep 0.3 key Escape
one_editor() { [ "$(xdotool search --name '^PickPic . ' | wc -l)" = 1 ]; }
check "Escape closes the window" until_true one_editor
xdotool windowclose "$words"

check "the ruler starts" timeout 20 wine pickpic.exe ruler
until_true xdotool search --name 'PickPic selection' >/dev/null
sleep 1
slow_drag 600 500 699 559
xdotool sleep 0.4 key Return
measured() { [ "$(xclip -selection clipboard -o | tr -d '\r')" = "100 × 60" ]; }
check "the measured size is copied" until_true measured

sha256=$(sha256sum pickpic.exe | cut -d' ' -f1)
timeout 60 wine pickpic.exe checksum pickpic.exe 2>/dev/null | tr -d '\r' > "$work/sums"
check "checksums are printed" grep -qx "SHA-256  $sha256" "$work/sums"

before=$(ls Screenshots/*.png | wc -l)
check "auto capture starts by its name" timeout 20 wine pickpic.exe auto-capture
check "it ends after two pictures" until_true grep -q 'auto capture ended: 2 taken, 0 failed' data/pickpic.log
check "both are there" test "$(ls Screenshots/*.png | wc -l)" = $((before + 2))

# Nothing plays at first, when Windows has no sound to offer. Then a tone starts.
check "recording starts by name" timeout 20 wine pickpic.exe workflow Film
until_true xdotool search --name 'PickPic selection' >/dev/null
sleep 1
xdotool mousemove 300 200 sleep 0.2 mousedown 1 sleep 0.1 mousemove 400 260 sleep 0.1 mousemove 499 319 sleep 0.2 \
    mouseup 1 sleep 0.4 key Return
check "recording runs" until_true grep -q 'video recording started' data/pickpic.log
sleep 1.5
tone=$(pactl load-module module-sine sink=speakers frequency=440)
sleep 1.5
[ -z "$shots" ] || import -window root "$shots/recording.png"
pactl unload-module "$tone"
timeout 20 wine pickpic.exe pause
sleep 1
check "recording ends" timeout 20 wine pickpic.exe record
check "recording is ready" until_true grep -q 'recording ready' data/pickpic.log
check "recording is saved" test -s Screenshots/films/film.mp4
check "nothing else is left behind" test "$(ls Screenshots/films)" = film.mp4
# Wine writes every character as a number.
film_copied() {
    printf '%b' "$(xclip -selection clipboard -o -t text/uri-list | sed 's/%/\\x/g')" | tr -d '\r' |
        grep -q '^file://.*/Screenshots/films/film\.mp4$'
}
check "the file itself is copied" until_true film_copied
heard() { # heard NUMBER: length in seconds and loudness in dB of 440, 1000 and 2000 Hz
    local file
    file=$(ls heard-*-"$1".raw) && IFS=- read -r _ rate channels _ <<< "$file" &&
        python3 "$tools/tones.py" "$file" "$rate" "$channels" 440 1000 2000
}
read -r length played voice other <<< "$(heard 1)"
echo "      speakers: $length s; 440 Hz: $played dB, 1000 Hz: $voice dB, 2000 Hz: $other dB"
check "what the computer plays is recorded" test "${played:--99}" -gt -25 -a "${voice:-0}" -lt -50 -a "${other:-0}" -lt -50
read -r length2 played voice other <<< "$(heard 2)"
echo "      microphone: $length2 s; 440 Hz: $played dB, 1000 Hz: $voice dB, 2000 Hz: $other dB"
check "the microphone is recorded" test "${voice:--99}" -gt -25 -a "${played:-0}" -lt -50
# Each may be off by a tenth of a second, as correcting that would be heard.
check "both have the same length" awk -v a="${length:-0}" -v b="${length2:-9}" 'BEGIN { exit !(a - b <= 0.1 && b - a <= 0.1) }'

# The first upload asks for everything that is missing.
question() { xdotool search --onlyvisible --name "$1\$" 2>/dev/null; }
questions_are() { [ "$(question "$1" | wc -l)" = "$2" ]; }
answer() { # answer SERVER [PASSWORD] agrees if there is none
    until_true questions_are "$1" 1 || return
    local window
    window=$(question "$1")
    xdotool windowactivate --sync "$window" sleep 0.5
    [ -z "$shots" ] || import -window root "$shots/question-$1${2:+-password}.png"
    if [ -n "${2:-}" ]; then
        xdotool type --delay 30 "$2"
        xdotool sleep 0.2 key Return
    else
        eval "$(xdotool getwindowgeometry --shell "$window" | grep -E '^(WIDTH|HEIGHT)=')"
        xdotool mousemove --window "$window" $((WIDTH - 70)) $((HEIGHT - 28)) sleep 0.2 click 1
    fi
    until_true sh -c '! xdotool getwindowname "$0" 2>/dev/null' "$window"
}
sent() { cmp "Screenshots/sent/$1.png" "$2"; }
year=$(date +%Y)
timeout 20 wine pickpic.exe workflow 'To Files'
answer Files
answer Files 'correct horse'
check "uploads over SFTP" until_true sent Files "/home/tester/shots/$year/Files.png"
timeout 20 wine pickpic.exe workflow 'To Backup'
until_true text_window >/dev/null && sleep 1.5
check "an upload can be asked for first" test ! -e /home/tester/backup/Backup.png
[ -z "$shots" ] || import -window root "$shots/ask.png"
xdotool windowactivate --sync "$(text_window)" sleep 0.5 key ctrl+Return
answer Backup
answer Backup 'correct horse'
check "uploads over FTPS" until_true sent Backup /home/tester/backup/Backup.png
timeout 20 wine pickpic.exe workflow 'To Store'
answer Store 'top/secret+key'
check "uploads to storage like S3" until_true sent Store /srv/s3/shots/Store.png
# The agent has nothing to ask for, and the server is confirmed already.
$compiler -O2 -mwindows -o "$work/pageant.exe" "$tools/testdata/pageant.c" -lws2_32
eval "$(ssh-agent -a "$work/agent")" > /dev/null
ssh-add -q /srv/key-open
python3 "$tools/bridge.py" 2200 "$work/agent" & pids+=($!)
wine "$work/pageant.exe" & pids+=($!)
sleep 1.5
timeout 20 wine pickpic.exe workflow 'To Keys'
check "logs in with a key of Pageant" until_true sent Keys /home/tester/keys/Keys.png
# One that takes long enough to be watched and cancelled.
head -c 14000000 /dev/urandom > "$work/film.mp4"
timeout 20 wine pickpic.exe upload 'Z:'"$(echo "$work/film.mp4" | tr / '\\')"
answer Slow
answer Slow 'correct horse'
panel() { xdotool search --onlyvisible --name '^PickPic uploads$' 2>/dev/null; }
check "an upload shows its progress" until_true panel
until_true test -s /home/tester/slow/film.mp4
sleep 2
[ -z "$shots" ] || import -window root "$shots/upload.png"
xdotool mousemove --window "$(panel)" 306 55 sleep 0.2 click 1
check "it can be cancelled" until_true grep -q 'the upload of film.mp4 to Slow was cancelled.\?$' data/pickpic.log
check "which leaves nothing behind" test -d /home/tester/slow -a ! -e /home/tester/slow/film.mp4
sleep 0.5
[ -z "$shots" ] || import -window root "$shots/upload-cancelled.png"
passwords_are() { [ "$(grep -c . config/passwords.txt)" = "$1" ]; }
check "the passwords are kept" until_true passwords_are 3
check "but cannot be read" sh -c '! grep -rE "correct horse|top/secret" config'

no_errors() { ! grep -E "ERROR|panicked" data/pickpic.log; }
check "quits on request" timeout 20 wine pickpic.exe quit
check "no process is left" until_true none_left
check "no errors were logged" no_errors
mv data/pickpic.log "$work/first.log"

# Windows still knows the password after a restart.
# Otherwise the next file gets another name.
rm -r Screenshots/sent "/home/tester/shots/$year"
wine pickpic.exe --hidden 2>>"$work/stderr" &
until_true grep -qs 'registered hotkey' data/pickpic.log
sleep 1
timeout 20 wine pickpic.exe workflow 'To Files'
check "uploads again after a restart" until_true test -s "/home/tester/shots/$year/Files.png"
check "without a question" questions_are Files 0
sleep 1
[ -z "$shots" ] || import -window root "$shots/uploaded.png"

# What was copied elsewhere, after a look at it.
send_window() { xdotool search --onlyvisible --name '^PickPic . [^A-Za-z]' 2>/dev/null; }
send_clipboard() {
    timeout 20 wine pickpic.exe upload-clipboard
    until_true send_window && sleep 1.5
    [ -z "$shots" ] || import -window root "$shots/send-$1.png"
    xdotool windowactivate --sync "$(send_window | head -1)" sleep 0.5 key ctrl+Return
    until_true no_send_window
}
no_send_window() { [ -z "$(send_window)" ]; }
printf '中文 and\nmore' | xclip -selection clipboard
send_clipboard text
# The upload that was cancelled did not get as far as keeping it.
answer Slow 'correct horse'
text_arrived() { [ "$(cat /home/tester/slow/*.txt | tr -d '\r')" = $'中文 and\nmore' ]; }
check "copied text is uploaded" until_true text_arrived
sleep 1
printf 'file://%s\r\n' "$work/logo.png" | xclip -selection clipboard -t text/uri-list
send_clipboard files
check "copied files are uploaded" until_true cmp -s "$work/logo.png" /home/tester/slow/logo.png

# On paper. 800 pixels are 212 mm, more than is free across an upright page.
convert -size 800x400 xc:'#C02020' "$work/wide.png"
convert -size 600x1500 xc:'#C02020' xc:'#20A040' xc:'#2040C0' -append "$work/long.png"
show_page() { # show_page NAME
    until_true no_send_window
    timeout 20 wine pickpic.exe print "Z:$(echo "$work/$1.png" | tr / '\\')"
    until_true send_window && sleep 2
    print=$(send_window | head -1)
    xdotool windowmove "$print" 60 40 windowactivate --sync "$print" sleep 0.5
}
show_page wide
[ -z "$shots" ] || import -window root "$shots/print-wide.png"
xdotool key ctrl+p
check "a picture is printed" until_true pages_are wide 1
page_of wide 1 "$work/page.png"
check "turned to fit" pixel_like "$work/page.png" 105 50 C02020
check "in the middle" pixel_like "$work/page.png" 105 247 C02020
check "in its size" pixel_like "$work/page.png" 47 148 FFFFFF
show_page long
xdotool mousemove 80 341 click 1 sleep 0.6
# The driver's own settings, which are left as they are.
xdotool mousemove 130 381 click 1 sleep 2
[ -z "$shots" ] || import -window root "$shots/print-settings.png"
driver_asks() { [ "$(xdotool getactivewindow)" != "$print" ]; }
check "the printer has settings of its own" driver_asks
xdotool key Escape sleep 0.5 windowactivate --sync "$print" sleep 0.5
[ -z "$shots" ] || import -window root "$shots/print-long.png"
xdotool key ctrl+p
check "a long one takes several pages" until_true pages_are long 5
page_of long 1 "$work/page.png"
check "in its size as well" pixel_like "$work/page.png" 30 20 C02020
page_of long 5 "$work/page.png"
check "up to the end" pixel_like "$work/page.png" 105 15 2040C0
check "which leaves the rest empty" pixel_like "$work/page.png" 105 280 FFFFFF
timeout 20 wine pickpic.exe quit
until_true none_left
check "no errors were logged then" no_errors
cat "$work/first.log" data/pickpic.log "$work/stderr" 2>/dev/null | grep -E 'ERROR|WARN|panicked' | head -20
[ $failed = 0 ] && echo "all checks passed" || echo "$failed check(s) failed"
exit $((failed > 0))
