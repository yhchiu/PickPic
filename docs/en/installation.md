# Installation

**English** | [繁體中文](../zh-TW/installation.md)

Download PickPic from the [latest release](https://github.com/yhchiu/PickPic/releases/latest) on GitHub. To build it yourself instead, see [Building from source](building.md).

## Which file

Every release comes in a full and a lite version. They are the same program; lite only leaves out the models that [text recognition](text-recognition.md) needs.

| System | Full (about 35–39 MB) | Lite (about 9–13 MB) |
|---|---|---|
| Windows, 64-bit | `pickpic-<version>-windows-x64.zip` | `pickpic-<version>-windows-x64-lite.zip` |
| Windows, 32-bit | `pickpic-<version>-windows-x86.zip` | `pickpic-<version>-windows-x86-lite.zip` |
| Debian, Ubuntu | `pickpic_<version>_amd64.deb` and `pickpic-ocr-models_<version>_all.deb` | `pickpic_<version>_amd64.deb` only |
| Other Linux | `pickpic-<version>-linux-x86_64.tar.gz` | `pickpic-<version>-linux-x86_64-lite.tar.gz` |

`SHA256SUMS` in the release lists the checksum of every file. Check them with `sha256sum -c SHA256SUMS --ignore-missing`, or with the **File checksums** tool in PickPic.

### System requirements

| System | Oldest version | Architecture |
|---|---|---|
| Windows | Windows 7 SP1, with no extra updates or graphics drivers | x64, x86 |
| Linux | Debian 10, or another distribution with glibc 2.28 or later | x64 |

## Windows

Unpack the zip anywhere and run `pickpic.exe`. Nothing else needs to be installed.

PickPic is portable: its settings and pictures stay in the same folder. Delete the file named `portable` next to `pickpic.exe` to keep them in your user profile instead.

## Debian, Ubuntu

```sh
sudo apt install ./pickpic_<version>_amd64.deb ./pickpic-ocr-models_<version>_all.deb
```

Leave out the second file if you do not need text recognition. PickPic appears in the application menu.

When upgrading from 0.6.0, install both packages: in 0.6.0 the models were part of the program's package, and upgrading the program alone would leave it unable to read text. From 0.6.1 on, upgrading the program is enough; the models have not changed.

## Other Linux

Unpack the tar.gz and run `pickpic`. `pickpic.desktop` and `pickpic.png` are there to add it to your application menu.

## Adding the models later

- Windows and tar.gz: unpack `pickpic-<version>-models.zip` and put its `models` folder next to the program.
- Debian, Ubuntu: install `pickpic-ocr-models_<version>_all.deb`.

PickPic does not need to be restarted. To remove them, delete the `models` folder or remove the package.

## Optional programs

| For | Install |
|---|---|
| MP4 recording | **Debian, Ubuntu**: `sudo apt install ffmpeg`. **Windows**: download the [essentials build from gyan.dev](https://www.gyan.dev/ffmpeg/builds/) and put `ffmpeg.exe` next to `pickpic.exe`. That build targets Windows 10; on Windows 7 it needs at least the Universal C Runtime update (KB2999226) and is not guaranteed to work. |
| Recording sound on Linux | PulseAudio or PipeWire (package `libpulse0`, included in most desktops) |
| Recording under Wayland | PipeWire 0.3 or later |
| Printing on Linux | `cups-client`, usually already installed on desktops with a printer |
| System tray on GNOME | The AppIndicator extension |

## Where settings and pictures are kept

| | Settings | History and logs | Pictures |
|---|---|---|---|
| Windows zip (portable) | `config` next to `pickpic.exe` | `data` next to `pickpic.exe` | `Screenshots` next to `pickpic.exe` |
| Windows without `portable` | `%APPDATA%\pickpic` | `%LOCALAPPDATA%\pickpic` | `Pictures\PickPic` |
| Linux | `~/.config/pickpic` | `~/.local/share/pickpic` | `~/Pictures/PickPic` |

The folder for pictures can be changed on the **Saving** page.

## Uninstalling

- Windows and tar.gz: delete the folder, and the folders in the table above if you want your settings and history gone too.
- Debian, Ubuntu: `sudo apt remove pickpic pickpic-ocr-models`.
