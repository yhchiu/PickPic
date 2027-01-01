# Capturing

**English** | [繁體中文](../zh-TW/capturing.md)

![Main window](../images/en/main.png)

## Capture modes

Start a capture from the **Capture** page, the system tray, a global hotkey, or the [command line](command-line.md).

| Default hotkey | Action |
|---|---|
| `Ctrl+PrintScreen` | Capture a region |
| `PrintScreen` | Capture the full screen |
| `Alt+PrintScreen` | Capture the active window |
| `Shift+PrintScreen` | Start or stop [recording](recording.md) |

All actions on the **Capture** page:

- **Region**: select any rectangle, window, UI part, or several regions at once.
- **Full screen**: capture all monitors together.
- **Monitor**: capture the monitor where the pointer is.
- **Window**: capture the active window.
- **Last region**: capture the same region as last time.
- **Scrolling**: scroll a long page and stitch it into one image.
- **Pin region**: capture a region and float it on top of other windows.
- **Record**, **Color picker**, **QR code**, **Read text**, **Ruler**: see [Recording](recording.md), [Text recognition](text-recognition.md), and [Tools](tools.md).

On the **Capture** page you can also set a **delay** before capturing and choose whether to **include the mouse pointer**.

## Selecting a region

Drag to select an area, or click a highlighted part: a button, panel, picture, or window under the pointer.

| Key or mouse | Action |
|---|---|
| Mouse wheel | Scroll up to widen to the enclosing container, up to the whole window and screen; scroll down to move back in |
| `E` | Detect windows only; press again to restore |
| `A` | Keep the selection open after releasing the mouse and show the toolbar to annotate right away; press again to restore |
| `Ctrl` + drag | Add another region; all regions are saved into one image with transparent space between them (white for JPEG) |
| Arrow keys | Nudge by 1 px; hold `Ctrl` for 10 px; hold `Shift` to resize |
| `M` | Toggle the magnifier |
| `Enter`, double-click | Finish |
| `Ctrl+C`, `Ctrl+S` | When the toolbar is visible, only copy or only save |
| `Esc`, right-click | Step back, or cancel |

- To always annotate before finishing, uncheck **Finish when the mouse is released, without drawing first** on the **Capture** page (or only in a specific [workflow](workflows.md)).
- If the floating toolbar covers what you want to see, drag its empty area to move it aside.
- If you click **Open in editor** from the toolbar, all drawn annotations remain editable, including with multiple selected regions.
- Recording, scrolling capture, and the ruler start by highlighting the whole window; scroll the wheel down to enter parts inside it. In the ruler, `E` toggles edge detection instead—see [Tools](tools.md).
- Buttons and panels are detected from the colors on screen. On photographs or faint borders they may not be found; drag to select instead. To disable part detection, uncheck **and parts of them** on the **Capture** page.

## Scrolling capture

Use **Scrolling** to capture long web pages, chat logs, and other scrollable views.

1. Start **Scrolling**, then click a window or drag over the scrollable area.
2. Press `Enter`. PickPic scrolls downward automatically and stitches the frames into one picture until it reaches the bottom.

Notes:

- Capturing starts from the current scroll position. Scroll to the top first, or enable **Scrolling starts at the top of the page** on the **Capture** page.
- Moving the mouse outside the selected area pauses scrolling; moving it back resumes. Press `Esc` or **Done** to finish early and keep what has been captured so far.
- Sticky headers and floating buttons at the top or bottom appear only once. Fixed sidebars repeat on every step; drag to select only the main scrolling column to avoid them.
- On pages where images load slowly, increase **ms between scroll steps**. Maximum image height is about 65,000 pixels.
- Scrolling capture and active-window capture require X11 on Linux; see [Limitations](limitations.md).
