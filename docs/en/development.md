# Development and testing

**English** | [繁體中文](../zh-TW/development.md)

Start with [Building from source](building.md) to get the Docker images and a first build.

## Layout

| Crate | What it holds |
|---|---|
| `crates/pickpic-core` | Logic that does not depend on the system: geometry, annotations, image effects, file names, uploads, history, text recognition |
| `crates/pickpic-platform` | The system interfaces: screen capture, windows, input, clipboard, for Windows, X11 and Wayland |
| `crates/pickpic` | The interface and the program itself |
| `crates/pageant` | Takes the place of the library of the same name, which cannot run on Windows 7 |

`tools/` holds the build, packaging and test scripts, and the Dockerfiles in `tools/docker/`.

- Design decisions: [docs/adr](../adr)
- Terms used in the code and the documentation: [GLOSSARY.md](../../GLOSSARY.md) (Chinese)
- Comparison with ShareX and the plans that followed from it: [docs/plans](../plans/20261222_sharex-parity/spec.md) (Chinese)

## More images for the tests

```sh
docker build -t pickpic-browser -f tools/docker/browser.Dockerfile tools/docker                 # long pages in browsers
docker build -t pickpic-sway    --target sway  -f tools/docker/wayland.Dockerfile tools/docker  # Wayland (Sway)
docker build -t pickpic-gnome   --target gnome -f tools/docker/wayland.Dockerfile tools/docker  # Wayland (GNOME)
```

## Tests

Most end-to-end tests drive the real program with mouse and keyboard events on a virtual display. Several need the text recognition models: run `tools/fetch-models.sh` first.

| Check | Command |
|---|---|
| Unit and integration tests | `tools/with-xvfb.sh cargo test` (needs Rust and Xvfb on your computer) |
| End to end on Debian 10 | `docker run --rm -v "$PWD:/work" pickpic-linux tools/e2e-linux.sh target/linux/release/pickpic` |
| End to end under Wayland (Sway) | `docker run --rm --init -v "$PWD:/work" pickpic-sway tools/e2e-wayland.sh target/linux/release/pickpic` |
| End to end under Wayland (GNOME) | `docker run --rm --init -v "$PWD:/work" pickpic-gnome tools/e2e-wayland.sh target/linux/release/pickpic` |
| Long pages in Chromium and Firefox | `docker run --rm --init --shm-size 512m -v "$PWD:/work" pickpic-browser tools/e2e-browser.sh target/linux/release/pickpic` |
| Uploads to real servers (OpenSSH, vsftpd, an S3 gateway) and keyrings | `tools/test-servers.sh` |
| Windows (Wine acting as Windows 7) | `tools/wine-docker.sh tools/smoke-windows.sh <program>` |
| Windows 7 compatibility | `python3 tools/check_win7_imports.py <program>` (also run while packaging) |
| `.deb` on a clean Debian, with and without models | `tools/test-deb.sh dist/pickpic_<version>_amd64.deb dist/pickpic-ocr-models_<version>_all.deb debian:buster-slim` (add older `.deb` files to test upgrading as well) |
| Windows NSIS installers under Wine | `tools/test-installer.sh dist/pickpic-<version>-windows-x64-setup.exe dist/pickpic-<version>-windows-x86-setup.exe` |
| zip and tar.gz: full, lite, and adding the models | `tools/test-archives.sh` |

`tools/e2e-linux.sh` takes a folder as a second argument and saves what the screen looked like at each step there, which helps when a check fails.

## Releasing

Pushing a version tag matching `Cargo.toml` (for example `v1.0.0`) triggers [.github/workflows/release.yml](../../.github/workflows/release.yml), which builds Linux (x86_64) and Windows (x64 and x86) in Docker, verifies glibc 2.28 / Windows 7 compatibility, tests the `.deb` packages and Windows installers, and publishes all installers, portable archives, and `SHA256SUMS` to a GitHub Release. You can also run the workflow manually via `workflow_dispatch` for a dry-run build.

## Pictures in the documentation

The pictures in `docs/images/en` and `docs/images/zh-TW` are taken by a script, in both languages:

```sh
docker run --rm --init -v "$PWD:/work" -w /work pickpic-linux tools/screenshots.sh target/linux/release/pickpic
```

Add the name of one picture (for example `editor`) at the end to take only that one.

## Style

- `cargo fmt` with the settings in [rustfmt.toml](../../rustfmt.toml).
- Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/).
- Every text in the interface lives in `crates/pickpic-core/locales/{en,zh-TW,zh-CN,ja,ko}.toml` and is validated at compile time by `crates/pickpic-core/build.rs`.
