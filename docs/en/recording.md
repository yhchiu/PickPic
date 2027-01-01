# Screen recording

**English** | [繁體中文](../zh-TW/recording.md)

Record any region, window, or screen as **GIF** (built in) or **MP4** (requires `ffmpeg`; see [Installation — Optional programs](installation.md#optional-programs)).

![Screen recording control bar](../images/en/record.png)

## Recording

Start **Record** from the **Capture** page, the system tray, `Shift+PrintScreen`, or `pickpic record`, then select a region or window.

- Use the floating control bar beside the frame to **Pause**, **Stop**, or **Discard**. Pressing the recording hotkey again also stops and saves.
- When recording the full screen, the control bar appears inside the recorded frame. Assign a hotkey to **Pause or resume recording** on the **Hotkeys** page if you want to control it without showing the bar.
- **Paused time** is omitted from the finished video.
- You can configure a **countdown** before recording starts and a **time limit** to stop automatically.
- **Sound (MP4 only)**: independently record **system sound** (what the computer plays) and the **microphone** using the system's default devices. The level bar on the control strip shows live volume—if it does not move, nothing is being captured. On Linux this requires PulseAudio or PipeWire (`libpulse0`, already installed on most desktops).
- **Video codecs**: **H.264** plays almost everywhere; **H.265** and **VP9** produce files roughly one-third smaller but require a faster CPU.

## Recording under Wayland

1. Your desktop first prompts you to pick which screen or window to share. Choosing a window records the whole window directly; choosing a screen lets you select a region next.
2. When recording a screen, the control bar may initially appear inside the capture area because Wayland does not let applications choose window coordinates. Drag it outside the frame before clicking **Start**. When recording the entire screen with no room outside, it automatically shrinks.
3. To stop, click **Stop** on the control bar, run `pickpic record` again, or use your desktop's own "Stop sharing" indicator.

Notes:

- Check **Remember** in the desktop portal dialog to skip it next time. To pick a different screen or window later, click **Choose again next time** under **Recording** on the **Capture** page.
- When recording a window, the video keeps its initial dimensions; if the window is resized, frames scale proportionally. Closing the window stops and saves the recording.
- Requires **PipeWire 0.3 or later** (included in Debian 11+ and Ubuntu 22.04+). Debian 10 ships an older PipeWire—choose an Xorg session at login instead.
- Only one monitor can be recorded at a time under Wayland.
