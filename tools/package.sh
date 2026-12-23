#!/bin/bash
# Turns finished release builds into packages under dist/.
# Usage: package.sh [linux] [windows]   (default: both)
# Build first with build-linux.sh build --locked --release -p pickpic and
# build-windows.sh x86_64 / i686.
set -euo pipefail
cd "$(dirname "$0")/.."
version=$(sed -n '/^\[workspace.package\]/,/^\[/s/^version = "\(.*\)"/\1/p' Cargo.toml)
stage=target/package
mkdir -p dist
rm -rf "$stage"
mkdir -p "$stage"

# Cargo and Python come from the image, so that only Docker is required.
in_container() {
    docker run --rm -v "$PWD:/work" -v "${CARGO_HOME:-$HOME/.cargo}/registry:/opt/cargo/registry" pickpic-windows "$@"
}

in_container tools/fetch-models.sh

package_linux() {
    local bin=target/linux/release/pickpic root=$stage/deb tar=$stage/pickpic-$version-linux-x86_64
    in_container tools/third_party_licenses.py x86_64-unknown-linux-gnu > "$stage/licenses-linux.txt"
    install -Dm755 "$bin" "$root/usr/bin/pickpic"
    install -Dm644 crates/pickpic/linux/pickpic.desktop "$root/usr/share/applications/pickpic.desktop"
    install -Dm644 crates/pickpic/linux/pickpic.png "$root/usr/share/icons/hicolor/256x256/apps/pickpic.png"
    install -Dm644 -t "$root/usr/share/pickpic/models" models/PP-OCRv6_*
    install -Dm644 README.md "$root/usr/share/doc/pickpic/README.md"
    install -Dm644 "$stage/licenses-linux.txt" "$root/usr/share/doc/pickpic/THIRD-PARTY-LICENSES.txt"
    cat > "$root/usr/share/doc/pickpic/copyright" <<COPYRIGHT
PickPic is Copyright (C) 2026 PickPic contributors.

It is free software: you can redistribute it and/or modify it under the terms
of version 3 of the GNU General Public License as published by the Free Software
Foundation. It comes without any warranty. On Debian systems the full text is in
/usr/share/common-licenses/GPL-3.

The models that read text, in /usr/share/pickpic/models, are part of PaddleOCR,
Copyright (C) PaddlePaddle Authors, and licensed under the Apache License,
Version 2.0. On Debian systems the full text is in
/usr/share/common-licenses/Apache-2.0.

The licences of the libraries it contains are in THIRD-PARTY-LICENSES.txt.
COPYRIGHT
    mkdir -p "$root/DEBIAN"
    # The X11 libraries are loaded at run time, so no tool can detect them.
    cat > "$root/DEBIAN/control" <<CONTROL
Package: pickpic
Version: $version
Architecture: amd64
Maintainer: PickPic <pickpic@pickpic.example>
Section: graphics
Priority: optional
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.28), libgcc1 | libgcc-s1, libwayland-client0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: xdg-desktop-portal, xdg-desktop-portal-gtk | xdg-desktop-portal-backend, fonts-noto-cjk | fonts-wqy-zenhei
Suggests: ffmpeg, grim, libpulse0, zenity
Description: Screen capture, annotation, recording and sharing
 Captures regions, windows and scrolling content, annotates the result and
 saves, copies or uploads it. Reads the text in pictures. Records the screen as
 GIF or, with ffmpeg, as MP4 with sound.
CONTROL
    # Built inside the image so that Debian 10's dpkg can read the result.
    docker run --rm -v "$PWD:/work" pickpic-linux \
        dpkg-deb --root-owner-group --build "$root" "dist/pickpic_${version}_amd64.deb"
    install -Dm644 -t "$tar/models" models/PP-OCRv6_*
    cp "$bin" crates/pickpic/linux/pickpic.desktop crates/pickpic/linux/pickpic.png README.md LICENSE "$tar/"
    cp "$stage/licenses-linux.txt" "$tar/THIRD-PARTY-LICENSES.txt"
    tar -C "$stage" --owner=0 --group=0 -czf "dist/$(basename "$tar").tar.gz" "$(basename "$tar")"
}

package_windows() {
    local arch label dir exe
    for arch in x86_64 i686; do
        exe=target/windows/$arch-win7-windows-gnu/release/pickpic.exe
        [ -f "$exe" ] || continue
        label=$([ $arch = x86_64 ] && echo x64 || echo x86)
        in_container tools/check_win7_imports.py "$exe"
        dir=$stage/pickpic-$version-windows-$label
        install -Dm644 -t "$dir/models" models/PP-OCRv6_*
        cp "$exe" "$dir/pickpic.exe"
        cp README.md "$dir/README.md"
        # Windows shows nothing useful for a file without an extension.
        cp LICENSE "$dir/LICENSE.txt"
        in_container tools/third_party_licenses.py "$arch-pc-windows-gnu" > "$dir/THIRD-PARTY-LICENSES.txt"
        # Makes the program keep its settings and pictures in its own folder.
        echo "Delete this file to keep settings and pictures in the user profile instead." > "$dir/portable"
        rm -f "dist/$(basename "$dir").zip"
        in_container sh -c 'cd "$1" && zip -qr "../../dist/$2.zip" "$2"' zip "$stage" "$(basename "$dir")"
    done
}

for what in "${@:-linux windows}"; do
    for one in $what; do "package_$one"; done
done
(cd dist && sha256sum -- *.deb *.tar.gz *.zip 2>/dev/null | tee SHA256SUMS)
