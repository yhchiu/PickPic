# Debian 10 build and test image. Linking against glibc 2.28 here is what
# guarantees the binary starts on the oldest supported distribution.
FROM debian:buster-slim

RUN printf '%s\n' \
      'deb http://archive.debian.org/debian buster main' \
      'deb http://archive.debian.org/debian-security buster/updates main' \
      > /etc/apt/sources.list \
 && echo 'Acquire::Check-Valid-Until "false";' > /etc/apt/apt.conf.d/99archive \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl gcc libc6-dev make pkg-config dpkg-dev fakeroot file \
      xvfb openbox xdotool xclip x11-utils x11-apps x11-xserver-utils imagemagick \
      dbus dbus-x11 procps fonts-dejavu-core fonts-wqy-zenhei \
      libx11-6 libx11-xcb1 libxcursor1 libxi6 libxrandr2 libxkbcommon0 \
      libxkbcommon-x11-0 libwayland-client0 libxcb-shm0 \
 && rm -rf /var/lib/apt/lists/*

ARG RUST_VERSION=1.100.1
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
RUN curl -fsSL https://sh.rustup.rs \
    | sh -s -- -y --no-modify-path --profile minimal -c clippy -c rustfmt \
        --default-toolchain "$RUST_VERSION"

WORKDIR /work

# A scrollable program for the end-to-end test of scrolling captures.
RUN apt-get update && apt-get install -y --no-install-recommends xterm \
 && rm -rf /var/lib/apt/lists/*

# MP4 recording is tested with the ffmpeg version Debian 10 users have.
RUN apt-get update && apt-get install -y --no-install-recommends ffmpeg \
 && rm -rf /var/lib/apt/lists/*

# Recordings with sound: a sound server whose devices play and hear test tones.
RUN apt-get update && apt-get install -y --no-install-recommends pulseaudio pulseaudio-utils \
 && rm -rf /var/lib/apt/lists/*

# Uploads: servers to send to, and a keyring for passwords, which may not lock its
# memory in a container.
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server vsftpd openssl \
      gnome-keyring libsecret-tools libcap2-bin \
 && setcap -r /usr/bin/gnome-keyring-daemon \
 && rm -rf /var/lib/apt/lists/*
# Speaks the protocol of S3 and checks every signature.
ARG VERSITYGW=1.12.0
RUN curl -fsSLo /tmp/gw.tar.gz "https://github.com/versity/versitygw/releases/download/v$VERSITYGW/versitygw_v${VERSITYGW}_Linux_x86_64.tar.gz" \
 && echo "15b44981a0e50e3c96eaa44c416b396a12122fe3f625e71f2db1c26cf36d508e  /tmp/gw.tar.gz" | sha256sum -c \
 && tar xzf /tmp/gw.tar.gz -C /usr/local/bin --strip-components=1 --wildcards '*/versitygw' \
 && rm /tmp/gw.tar.gz

# Printing: a printer that writes PDF files, and a program to look at them.
RUN apt-get update && apt-get install -y --no-install-recommends cups cups-client printer-driver-cups-pdf poppler-utils \
 && rm -rf /var/lib/apt/lists/*
