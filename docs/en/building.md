# Building from source

**English** | [繁體中文](../zh-TW/building.md)

Most people should download a ready-made package from the [releases](https://github.com/yhchiu/PickPic/releases/latest) instead; see [Installation](installation.md).

## What you need

Only Docker. The toolchains live in the images, so Rust does not have to be installed on your computer. Builds run in a Debian 10 image, which is what lets the result start on the oldest supported systems (glibc 2.28, Windows 7).

```sh
git clone https://github.com/yhchiu/PickPic.git
cd PickPic
```

## Build the images

```sh
docker build -t pickpic-linux   -f tools/docker/linux.Dockerfile   tools/docker
docker build -t pickpic-windows -f tools/docker/windows.Dockerfile tools/docker
```

## Build the program

```sh
tools/fetch-models.sh                                   # the text recognition models, into models/
tools/build-linux.sh build --locked --release -p pickpic  # → target/linux/release/pickpic
tools/build-windows.sh x86_64                           # → target/windows/x86_64-win7-windows-gnu/release/pickpic.exe
tools/build-windows.sh i686                             # → target/windows/i686-win7-windows-gnu/release/pickpic.exe
```

The models are too large for the repository. `fetch-models.sh` downloads them and checks every file against its checksum. The program runs without them, but cannot read text; it looks for them in the folder named by the `PICKPIC_MODELS` environment variable, in a `models` folder next to itself, and in `../share/pickpic/models` relative to itself (where the Debian package puts them).

The Windows builds use the tier 3 `*-win7-windows-gnu` targets, whose standard library is compiled from source. See [ADR 0001](../adr/0001-windows-7-toolchain.md) for why.

## Make the packages

```sh
tools/package.sh            # or: tools/package.sh linux / tools/package.sh windows
```

This writes the same files as a release into `dist/`: the Windows NSIS installers (`-setup.exe`), the portable zip and tar.gz archives (full and lite), the `.deb` packages, the standalone models zip, and `SHA256SUMS`. It also checks that the Windows programs import nothing that Windows 7 lacks.

## Building without Docker

On a recent Linux with Rust installed (see `rust-version` in [Cargo.toml](../../Cargo.toml)) a plain build works for trying things out:

```sh
cargo build --release -p pickpic
```

The result needs the glibc of the computer it was built on, so it may not start on older distributions. It needs the development files of X11, xkbcommon and Wayland, as listed in [linux.Dockerfile](../../tools/docker/linux.Dockerfile).

## Next

[Development and testing](development.md) explains the layout of the code and how to run the tests.
