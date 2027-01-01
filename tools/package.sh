#!/bin/bash
# Turns finished release builds into packages under dist/. Each program is packed
# twice: with the models that read text, and as "lite" without them. The models
# are there on their own as well, to be added later. The Debian package never
# contains them; they are in a second one, pickpic-ocr-models.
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

package_models() {
    in_container tools/fetch-models.sh
    install -Dm644 -t "$stage/models" models/PP-OCRv6_*
    {
        echo "The models PP-OCRv6 small are part of PaddleOCR, https://github.com/PaddlePaddle/PaddleOCR"
        echo "Copyright (c) PaddlePaddle Authors. All Rights Reserved."
        echo
        in_container cat /usr/share/common-licenses/Apache-2.0
    } > "$stage/models/LICENSE.txt"
    zip_folder models "pickpic-$version-models"
}

zip_folder() { # zip_folder FOLDER NAME: both without a path
    rm -f "dist/$2.zip"
    in_container sh -c 'cd "$1" && zip -qr "../../dist/$3.zip" "$2"' zip "$stage" "$1" "$2"
}

# The same folder again, with the models and without "-lite" in its name.
complete() { # complete LITE_FOLDER
    cp -r "$1" "${1%-lite}"
    cp -r "$stage/models" "${1%-lite}/models"
}

build_deb() { # build_deb ROOT FILE
    # Built inside the image so that Debian 10's dpkg can read the result.
    docker run --rm -v "$PWD:/work" pickpic-linux dpkg-deb --root-owner-group --build "$1" "dist/$2"
}

package_linux() {
    local bin=target/linux/release/pickpic root=$stage/deb tar=$stage/pickpic-$version-linux-x86_64-lite one
    in_container tools/third_party_licenses.py x86_64-unknown-linux-gnu > "$stage/licenses-linux.txt"
    install -Dm755 "$bin" "$root/usr/bin/pickpic"
    install -Dm644 crates/pickpic/linux/pickpic.desktop "$root/usr/share/applications/pickpic.desktop"
    install -Dm644 crates/pickpic/linux/pickpic.png "$root/usr/share/icons/hicolor/256x256/apps/pickpic.png"
    install -Dm644 README.md "$root/usr/share/doc/pickpic/README.md"
    install -Dm644 README.zh-TW.md "$root/usr/share/doc/pickpic/README.zh-TW.md"
    install -Dm644 "$stage/licenses-linux.txt" "$root/usr/share/doc/pickpic/THIRD-PARTY-LICENSES.txt"
    cat > "$root/usr/share/doc/pickpic/copyright" <<COPYRIGHT
PickPic is Copyright (C) Yu-Hsiung Chiu.
https://github.com/yhchiu/PickPic

It is free software: you can redistribute it and/or modify it under the terms
of version 3 of the GNU General Public License as published by the Free Software
Foundation. It comes without any warranty. On Debian systems the full text is in
/usr/share/common-licenses/GPL-3.

The licences of the libraries it contains are in THIRD-PARTY-LICENSES.txt.
COPYRIGHT
    mkdir -p "$root/DEBIAN"
    # The X11 libraries are loaded at run time, so no tool can detect them.
    cat > "$root/DEBIAN/control" <<CONTROL
Package: pickpic
Version: $version
Architecture: amd64
Maintainer: PickPic <pickpic@pickpic.example>
Homepage: https://github.com/yhchiu/PickPic
Section: graphics
Priority: optional
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: libc6 (>= 2.28), libgcc1 | libgcc-s1, libwayland-client0, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0
Recommends: pickpic-ocr-models, xdg-desktop-portal, xdg-desktop-portal-gtk | xdg-desktop-portal-backend, fonts-noto-cjk | fonts-wqy-zenhei
Suggests: cups-client, ffmpeg, grim, libpipewire-0.3-0 | libpipewire-0.3-0t64, libpulse0, zenity
Description: Screen capture, annotation, recording and sharing
 Captures regions, windows and scrolling content, annotates the result and
 saves, copies or uploads it. Records the screen as GIF or, with ffmpeg, as MP4
 with sound. Reads the text in pictures if pickpic-ocr-models is installed.
CONTROL
    build_deb "$root" "pickpic_${version}_amd64.deb"

    root=$stage/deb-models
    install -Dm644 -t "$root/usr/share/pickpic/models" models/PP-OCRv6_*
    mkdir -p "$root/usr/share/doc/pickpic-ocr-models" "$root/DEBIAN"
    cat > "$root/usr/share/doc/pickpic-ocr-models/copyright" <<COPYRIGHT
The models PP-OCRv6 small are part of PaddleOCR,
https://github.com/PaddlePaddle/PaddleOCR
Copyright (C) PaddlePaddle Authors.

They are licensed under the Apache License, Version 2.0. On Debian systems the
full text is in /usr/share/common-licenses/Apache-2.0.
COPYRIGHT
    # In 0.6.0 these files were part of pickpic itself.
    cat > "$root/DEBIAN/control" <<CONTROL
Package: pickpic-ocr-models
Version: $version
Architecture: all
Maintainer: PickPic <pickpic@pickpic.example>
Homepage: https://github.com/yhchiu/PickPic
Section: graphics
Priority: optional
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Enhances: pickpic
Breaks: pickpic (<< 0.6.1~)
Replaces: pickpic (<< 0.6.1~)
Description: Models with which PickPic reads the text in pictures
 PickPic finds them by itself. They read Chinese, Japanese, English and other
 languages in Latin script, without a network connection.
CONTROL
    build_deb "$root" "pickpic-ocr-models_${version}_all.deb"

    mkdir -p "$tar"
    cp "$bin" crates/pickpic/linux/pickpic.desktop crates/pickpic/linux/pickpic.png README.md README.zh-TW.md LICENSE "$tar/"
    cp "$stage/licenses-linux.txt" "$tar/THIRD-PARTY-LICENSES.txt"
    complete "$tar"
    for one in "$tar" "${tar%-lite}"; do
        tar -C "$stage" --owner=0 --group=0 -czf "dist/$(basename "$one").tar.gz" "$(basename "$one")"
    done
}

package_windows() {
    local arch label dir exe vi_version
    vi_version=$(echo "${version%%-*}" | awk -F. '{printf "%d.%d.%d.%d", $1, $2, $3, ($4 ? $4 : 0)}')
    for arch in x86_64 i686; do
        exe=target/windows/$arch-win7-windows-gnu/release/pickpic.exe
        [ -f "$exe" ] || continue
        label=$([ $arch = x86_64 ] && echo x64 || echo x86)
        in_container tools/check_win7_imports.py "$exe"
        dir=$stage/pickpic-$version-windows-$label-lite
        mkdir -p "$dir"
        cp "$exe" "$dir/pickpic.exe"
        cp README.md "$dir/README.md"
        cp README.zh-TW.md "$dir/README.zh-TW.md"
        # Windows shows nothing useful for a file without an extension.
        cp LICENSE "$dir/LICENSE.txt"
        in_container tools/third_party_licenses.py "$arch-pc-windows-gnu" > "$dir/THIRD-PARTY-LICENSES.txt"
        # Makes the program keep its settings and pictures in its own folder.
        echo "Delete this file to keep settings and pictures in the user profile instead." > "$dir/portable"
        complete "$dir"
        zip_folder "$(basename "$dir")" "$(basename "$dir")"
        zip_folder "$(basename "${dir%-lite}")" "$(basename "${dir%-lite}")"
        rm -f "dist/pickpic-$version-windows-$label-setup.exe"
        in_container makensis -V2 \
            "-DVERSION=$version" \
            "-DVI_VERSION=$vi_version" \
            "-DARCH=$label" \
            "-DSRC_DIR=/work/$dir" \
            "-DMODELS_DIR=/work/$stage/models" \
            "-DICON_FILE=/work/crates/pickpic/windows/pickpic.ico" \
            "-DOUT_FILE=/work/dist/pickpic-$version-windows-$label-setup.exe" \
            crates/pickpic/windows/installer.nsi
    done
}

package_models
for what in "${@:-linux windows}"; do
    for one in $what; do "package_$one"; done
done
(
    cd dist
    shopt -s nullglob
    files=(
        "pickpic_${version}_"*.deb
        "pickpic-ocr-models_${version}_"*.deb
        "pickpic-${version}-"*.exe
        "pickpic-${version}-"*.tar.gz
        "pickpic-${version}-"*.zip
    )
    [ ${#files[@]} -eq 0 ] || sha256sum -- "${files[@]}" | tee SHA256SUMS
)
