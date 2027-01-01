# Cross-compiles for Windows 7 with mingw-w64 (msvcrt, so no UCRT update is
# needed on Windows 7) and carries Wine for smoke tests.
FROM debian:trixie-slim

RUN dpkg --add-architecture i386 \
 && apt-get update \
 && apt-get install -y --no-install-recommends \
      ca-certificates curl gcc libc6-dev make pkg-config python3 zip file \
      gcc-mingw-w64-x86-64-win32 gcc-mingw-w64-i686-win32 binutils-mingw-w64 \
      wine wine64 wine32:i386 xvfb xauth openbox xdotool imagemagick procps \
      fonts-dejavu-core fonts-wqy-zenhei \
 && rm -rf /var/lib/apt/lists/*

ARG RUST_VERSION=1.100.1
ENV RUSTUP_HOME=/opt/rustup CARGO_HOME=/opt/cargo PATH=/opt/cargo/bin:$PATH
# rust-src is required because the win7 targets are tier 3: std has to be
# compiled from source with -Zbuild-std.
RUN curl -fsSL https://sh.rustup.rs \
    | sh -s -- -y --no-modify-path --profile minimal -c rust-src \
        --default-toolchain "$RUST_VERSION"

WORKDIR /work

# Without XInput2 (libxi6), Wine loops forever when a full-screen window is clicked.
RUN apt-get update && apt-get install -y --no-install-recommends \
      xclip libxi6 libxi6:i386 libxcursor1 libxcursor1:i386 \
 && rm -rf /var/lib/apt/lists/*

# Recordings with sound: Wine passes its sound devices through to PulseAudio.
RUN apt-get update && apt-get install -y --no-install-recommends \
      pulseaudio pulseaudio-utils libpulse0:i386 \
 && rm -rf /var/lib/apt/lists/*

# Uploads: servers to send to.
RUN apt-get update && apt-get install -y --no-install-recommends openssh-server vsftpd openssl \
 && rm -rf /var/lib/apt/lists/*
# Speaks the protocol of S3 and checks every signature.
ARG VERSITYGW=1.12.0
RUN curl -fsSLo /tmp/gw.tar.gz "https://github.com/versity/versitygw/releases/download/v$VERSITYGW/versitygw_v${VERSITYGW}_Linux_x86_64.tar.gz" \
 && echo "15b44981a0e50e3c96eaa44c416b396a12122fe3f625e71f2db1c26cf36d508e  /tmp/gw.tar.gz" | sha256sum -c \
 && tar xzf /tmp/gw.tar.gz -C /usr/local/bin --strip-components=1 --wildcards '*/versitygw' \
 && rm /tmp/gw.tar.gz

# Printing: Wine offers the printers of CUPS, here one that writes PDF files.
RUN apt-get update && apt-get install -y --no-install-recommends \
      cups cups-client printer-driver-cups-pdf poppler-utils libcups2 libcups2:i386 \
 && rm -rf /var/lib/apt/lists/*

# Windows installers (NSIS 3 runs natively on Windows 7 SP1 and later).
RUN apt-get update && apt-get install -y --no-install-recommends nsis \
 && rm -rf /var/lib/apt/lists/*
