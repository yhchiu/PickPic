# Current browsers for the end-to-end test of scrolling captures. Terminals and
# simple toolkits scroll at once; browsers animate, load late and pin things.
FROM debian:trixie-slim

RUN echo force-unsafe-io > /etc/dpkg/dpkg.cfg.d/unsafe-io \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates chromium firefox-esr dbus dbus-x11 procps python3 python3-numpy python3-pil \
      xvfb openbox xdotool x11-utils imagemagick fonts-dejavu-core fonts-wqy-zenhei \
      libx11-6 libx11-xcb1 libxcursor1 libxi6 libxkbcommon0 libxkbcommon-x11-0 \
 && rm -rf /var/lib/apt/lists/*

WORKDIR /work
