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
