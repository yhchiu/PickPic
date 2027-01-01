# Limitations

**English** | [繁體中文](../zh-TW/limitations.md)

- **Wayland**: Wayland prevents applications from inspecting other windows or grabbing global hotkeys, so **scrolling capture**, **active-window capture**, and **global hotkeys** work only under X11. On Wayland, bind your desktop's own keyboard shortcuts to commands such as `pickpic region`, `pickpic record`, or `pickpic workflow "Name"`. [Wayland recording](recording.md#recording-under-wayland) records one monitor at a time. Dragging files into the PickPic window is also unavailable on Wayland—use the file-chooser buttons instead.
- **Uploading**: single files uploaded to S3 are limited to 5 GB. Under Wayland, upload progress is shown in the main window rather than as a floating corner panel.
- **GNOME**: GNOME does not provide a system tray out of the box; install the AppIndicator extension if you want a tray icon. Without a system tray, closing the main window quits PickPic (waiting for any active uploads to finish first).
- **Text recognition (OCR)**: on 32-bit builds, or on CPUs without AVX2 (mostly pre-2013 hardware), OCR takes two to three times longer.
- **MP4 recording on Windows 7**: third-party `ffmpeg.exe` builds generally target Windows 10+; on Windows 7 they require at least the Universal C Runtime update (KB2999226) and are not guaranteed to work. Built-in GIF recording works on Windows 7 without `ffmpeg`.
- **ShareX parity**: differences compared with ShareX are tracked in [docs/plans/20261222_sharex-parity/spec.md](../plans/20261222_sharex-parity/spec.md) (Chinese).
