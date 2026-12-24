#!/bin/bash
# Runs a command in GNOME without a screen, inside the pickpic-gnome image: one
# monitor of 1280 × 800, PipeWire, and the desktop portal with its real dialogs.
#   tools/with-gnome.sh COMMAND...
# GNOME evaluates scripts sent to it here, which shows where windows are.
set -u
if [ -z "${PICKPIC_SESSION:-}" ]; then
    export PICKPIC_SESSION=1 HOME=$(mktemp -d) XDG_RUNTIME_DIR=$(mktemp -d) LANG=C.UTF-8
    export NO_AT_BRIDGE=1 GTK_A11Y=none GSETTINGS_BACKEND=memory
    unset DISPLAY WAYLAND_DISPLAY XDG_CONFIG_HOME XDG_DATA_HOME
    # Both are there once a system has started.
    mkdir -p /run/dbus && mkdir -pm1777 /tmp/.X11-unix
    [ -S /run/dbus/system_bus_socket ] || dbus-daemon --system --fork
    exec dbus-run-session -- "$0" "$@"
fi
pids=()
trap 'kill "${pids[@]}" 2>/dev/null' EXIT
wait_for() { # wait_for COMMAND... for up to 20 seconds
    for _ in $(seq 200); do "$@" > /dev/null 2>&1 && return; sleep 0.1; done
    echo "still not: $*" >&2
    return 1
}
export XDG_CURRENT_DESKTOP=GNOME XDG_SESSION_TYPE=wayland XDG_SESSION_DESKTOP=gnome WAYLAND_DISPLAY=wayland-pickpic
pipewire > "$HOME/pipewire.log" 2>&1 & pids+=($!)
wait_for test -S "$XDG_RUNTIME_DIR/pipewire-0"
wireplumber > "$HOME/wireplumber.log" 2>&1 & pids+=($!)
# GNOME asks it about the session.
python3 -m dbusmock --system --template logind > "$HOME/logind.log" 2>&1 & pids+=($!)
wait_for gdbus call --system -d org.freedesktop.login1 -o /org/freedesktop/login1 -m org.freedesktop.DBus.Peer.Ping
gnome-shell --headless --wayland --unsafe-mode --virtual-monitor 1280x800 --wayland-display "$WAYLAND_DISPLAY" \
    > "$HOME/shell.log" 2>&1 & pids+=($!)
wait_for gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.freedesktop.DBus.Peer.Ping ||
    { cat "$HOME/shell.log"; exit 1; }
evaluate() { gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.gnome.Shell.Eval "$1"; }
# Where XWayland is and the key to it. It starts when it is needed.
of_shell() { evaluate "imports.gi.GLib.getenv('$1')" | sed -n "s/^(true, '\"\(.*\)\"')\$/\1/p"; }
has_display() { [ -n "$(of_shell DISPLAY)" ]; }
wait_for has_display
DISPLAY=$(of_shell DISPLAY) XAUTHORITY=$(of_shell XAUTHORITY)
export DISPLAY XAUTHORITY
dbus-update-activation-environment --all 2> /dev/null
portal=/org/freedesktop/portal/desktop
wait_for sh -c "gdbus introspect --session -d org.freedesktop.impl.portal.desktop.gnome -o $portal | grep -q ScreenCast"
wait_for sh -c "gdbus introspect --session -d org.freedesktop.portal.Desktop -o $portal | grep -q ScreenCast"
# It starts with the overview, where the first click only leaves that.
on_desktop() {
    evaluate "Main.layoutManager._startingUp || (Main.overview.hide(), Main.overview.visible)" | grep -q "'false'"
}
wait_for on_desktop
"$@"
