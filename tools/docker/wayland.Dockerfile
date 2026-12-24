# Wayland desktops without a screen, to test captures and recordings the way they
# work there: through desktop portals and PipeWire. Build both with
#   docker build -t pickpic-sway  --target sway  -f tools/docker/wayland.Dockerfile tools/docker
#   docker build -t pickpic-gnome --target gnome -f tools/docker/wayland.Dockerfile tools/docker
# For an earlier GNOME, add --build-arg DEBIAN=bookworm.
ARG DEBIAN=trixie

# Sway is driven by its own commands. Earlier versions of its portal cannot share the
# screen without a graphics card, nor single windows at all.
FROM debian:forky-slim AS sway
RUN apt-get update && apt-get install -y --no-install-recommends \
      sway xwayland xdg-desktop-portal xdg-desktop-portal-wlr \
      pipewire wireplumber grim wtype wl-clipboard foot python3-minimal \
      ffmpeg imagemagick dbus procps file \
      fonts-dejavu-core fonts-wqy-zenhei libxkbcommon0 libwayland-client0 libxkbcommon-x11-0 \
      libx11-6 libx11-xcb1 libxcursor1 libxi6 \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /work

# The desktop that most people have.
FROM debian:${DEBIAN}-slim AS gnome
RUN apt-get update && apt-get install -y --no-install-recommends \
      gnome-shell xdg-desktop-portal xdg-desktop-portal-gnome xdg-desktop-portal-gtk adwaita-icon-theme \
      pipewire wireplumber python3-gi python3-dbus python3-dbusmock xwayland xclip \
      ffmpeg imagemagick dbus procps file \
      fonts-dejavu-core fonts-wqy-zenhei libxkbcommon0 libwayland-client0 libxkbcommon-x11-0 \
      libx11-6 libx11-xcb1 libxcursor1 libxi6 \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /work
