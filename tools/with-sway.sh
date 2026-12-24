#!/bin/bash
# Runs a command in a Wayland desktop without a screen, inside the pickpic-sway
# image: Sway with two monitors, of which the second shows everything twice as large,
# PipeWire and the desktop portal.
#   [MONITORS=1] tools/with-sway.sh COMMAND...
# The portal asks "$HOME/choose" what to share, which stands for its dialog: a script
# that prints "Monitor: NAME" or "Window: ID", or nothing to decline.
set -u
if [ -z "${PICKPIC_SESSION:-}" ]; then
    export PICKPIC_SESSION=1 HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d) LANG=C.UTF-8
    unset DISPLAY WAYLAND_DISPLAY XDG_CONFIG_HOME XDG_DATA_HOME
    exec dbus-run-session -- "$0" "$@"
fi
mkdir -p "$HOME/.config"/{sway,xdg-desktop-portal,xdg-desktop-portal-wlr}
cat > "$HOME/.config/sway/config" <<'CONF'
output HEADLESS-1 mode --custom 1280x800@60Hz position 0 0 bg #2040c0 solid_color
output HEADLESS-2 mode --custom 2000x1400@60Hz position 1280 0 scale 2 bg #20a040 solid_color
default_border none
focus_follows_mouse no
CONF
printf '[preferred]\ndefault=gtk\norg.freedesktop.impl.portal.ScreenCast=wlr\norg.freedesktop.impl.portal.Screenshot=wlr\n' \
    > "$HOME/.config/xdg-desktop-portal/portals.conf"
printf '[screencast]\nchooser_type=simple\nchooser_cmd=%s/choose\n' "$HOME" > "$HOME/.config/xdg-desktop-portal-wlr/config"
printf '#!/bin/sh\necho "Monitor: HEADLESS-1"\n' > "$HOME/choose"
chmod +x "$HOME/choose"

pids=()
trap 'kill "${pids[@]}" 2>/dev/null' EXIT
wait_for() { # wait_for COMMAND... for up to 10 seconds
    for _ in $(seq 100); do "$@" > /dev/null 2>&1 && return; sleep 0.1; done
    echo "still not: $*" >&2
    return 1
}
export XDG_CURRENT_DESKTOP=sway XDG_SESSION_TYPE=wayland
export WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 WLR_HEADLESS_OUTPUTS=${MONITORS:=2}
sway > "$HOME/sway.log" 2>&1 & pids+=($!)
ready() { SWAYSOCK=$(ls "$XDG_RUNTIME_DIR"/sway-ipc.*.sock) && export SWAYSOCK && swaymsg -t get_outputs | grep -q "HEADLESS-$MONITORS"; }
wait_for ready || { cat "$HOME/sway.log"; exit 1; }
export WAYLAND_DISPLAY=$(basename "$(ls -d "$XDG_RUNTIME_DIR"/wayland-? | head -1)")
unset WLR_BACKENDS WLR_RENDERER WLR_LIBINPUT_NO_DEVICES WLR_HEADLESS_OUTPUTS
# That of XWayland, which it starts when it is needed.
swaymsg "exec echo \$DISPLAY > '$HOME/display'" > /dev/null
wait_for test -s "$HOME/display" && export DISPLAY=$(cat "$HOME/display")
dbus-update-activation-environment --all
pipewire > "$HOME/pipewire.log" 2>&1 & pids+=($!)
wait_for test -S "$XDG_RUNTIME_DIR/pipewire-0"
wireplumber > "$HOME/wireplumber.log" 2>&1 & pids+=($!)
"$@"
