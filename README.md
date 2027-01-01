# PickPic

**English** | [繁體中文](README.zh-TW.md)

A cross-platform screen capture tool written in Rust, with the features of ShareX. No runtime required—unpack and run.

| System | Oldest version | Architecture |
|---|---|---|
| Windows | Windows 7 SP1 (no extra updates or graphics drivers needed) | x64, x86 |
| Linux | Debian 10, or another distribution with glibc 2.28 or later | x64 |

![Main window](docs/images/en/main.png)

## Features

- **Capture**: region (with window and UI-part detection, magnifier, and multi-region selection), full screen, current monitor, active window, last region, scrolling capture, and pin to screen—with optional delay and cursor.
- **Annotate and edit**: draw directly while selecting or take your time in the editor. Rectangles, ellipses, 29 shapes, 35 icon stamps, editable text stamps, custom image stamps, lines, arrows, freehand, highlighter, text, numbered steps, blur, pixelate, smart eraser, magnifier, spotlight, crop, cut out a strip, and insert picture—all editable with undo/redo.
- **Image effects**: text and picture watermarks, borders, shadows, rounded corners, torn edges, rotation, color adjustment, scaling, and size limits. Apply automatically after capture, tweak per picture in the editor, or batch-apply to existing files.
- **Screen recording**: built-in GIF and MP4 (via `ffmpeg`) with system audio and microphone, pause, countdown, time limit, and Wayland support.
- **Offline text recognition (OCR)**: select an area to copy Chinese, English, Japanese, and Latin-script text locally with no network required; one-click translate or web search.
- **Flexible output and sharing**: PNG, JPEG, WebP, BMP, auto-JPEG for large files, thumbnails, copy image/file/path, print with multi-page preview, upload to SFTP/FTPS/FTP/S3, Imgur, or ShareX `.sxcu` uploaders (with ask-before-upload confirmation and cancellable progress).
- **Automation and tools**: custom workflows with dedicated hotkeys, external programs, screen ruler, color picker, QR scanner and generator, file checksums, combine and split pictures, timed automatic capture, and a full CLI.
- **Multilingual and themed**: English, Traditional Chinese, Simplified Chinese, Japanese, and Korean UI, with dark and light themes.

## Installation

Download the package for your system from [GitHub Releases](https://github.com/yhchiu/PickPic/releases/latest).

| System | Installer | Portable (Full, ~35–39 MB) | Portable (Lite, ~9–13 MB) |
|---|---|---|---|
| Windows (x64 / x86) | `pickpic-<version>-windows-x64-setup.exe`, `…-x86-setup.exe` | `pickpic-<version>-windows-x64.zip`, `…-x86.zip` | `pickpic-<version>-windows-x64-lite.zip`, `…-x86-lite.zip` |
| Debian, Ubuntu | `pickpic_<version>_amd64.deb` + `pickpic-ocr-models_<version>_all.deb` | — | — |
| Other Linux | — | `pickpic-<version>-linux-x86_64.tar.gz` | `pickpic-<version>-linux-x86_64-lite.tar.gz` |

Full and lite are the exact same binary; lite only omits the offline OCR models (the Windows installer lets you choose whether to include them).

- **Windows**: run the `-setup.exe` installer, or extract the `.zip` and run `pickpic.exe` (portable by default).
- **Debian, Ubuntu**: `sudo apt install ./pickpic_<version>_amd64.deb ./pickpic-ocr-models_<version>_all.deb`
- **Other Linux**: extract the `.tar.gz` and run `pickpic`.

For upgrading, adding OCR models later, optional tools such as `ffmpeg`, and data folders, see [Installation](docs/en/installation.md). To compile PickPic yourself, see [Building from source](docs/en/building.md).

## Usage

PickPic stays in the system tray. Trigger a capture with a global hotkey or from the main window:

| Hotkey | Action |
|---|---|
| `Ctrl+PrintScreen` | Capture a region |
| `PrintScreen` | Capture the full screen |
| `Alt+PrintScreen` | Capture the active window |
| `Shift+PrintScreen` | Start or stop recording |

Drag to select a region, or click a highlighted button, panel, or window; press `A` to annotate immediately before finishing, `Enter` to confirm, or `Esc` to cancel. Choose what happens afterward (save, copy, open editor, print, OCR, upload) under **After a capture**.

![Annotating while selecting a region](docs/images/en/annotate.png)

![Image editor](docs/images/en/editor.png)

### Documentation

| Topic | Guide |
|---|---|
| Setup | [Installation](docs/en/installation.md) · [Limitations](docs/en/limitations.md) |
| Capture and edit | [Capturing](docs/en/capturing.md) · [Annotating and the editor](docs/en/annotating.md) · [Image effects](docs/en/image-effects.md) |
| Output and sharing | [Saving and copying](docs/en/saving.md) · [Printing](docs/en/printing.md) · [Uploading](docs/en/uploading.md) |
| Recording and OCR | [Screen recording](docs/en/recording.md) · [Text recognition (OCR)](docs/en/text-recognition.md) |
| Automation and tools | [Workflows and external programs](docs/en/workflows.md) · [Tools](docs/en/tools.md) · [Command line](docs/en/command-line.md) |
| Development | [Building from source](docs/en/building.md) · [Development and testing](docs/en/development.md) · [Licenses](docs/en/licenses.md) |

## License

Copyright (C) Yu-Hsiung Chiu

PickPic is free software released under the [GNU General Public License version 3](LICENSE) (`GPL-3.0-only`), without any warranty. See [Licenses](docs/en/licenses.md) for bundled libraries and models.
