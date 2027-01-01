# Tools

**English** | [繁體中文](../zh-TW/tools.md)

**Ruler**, **Color picker**, and **QR code** scanning live on the **Capture** page; the remaining tools live on the **Tools** page.

![Tools page](../images/en/tools.png)

## Screen ruler

- Drag to measure width, height, diagonal length, and angle, or click once to measure a window.
- Drag edges or use arrow keys to fine-tune; press `Enter` to copy the dimensions.
- Press `E` to switch to **edge detection**: measures outward from the pointer in all four directions until the pixel color changes—ideal for measuring a button's size or spacing between UI elements. Press `E` again to switch back.

## Color picker and QR scanner

- **Color picker**: inspect the pixel color under the pointer with a magnifier and copy its value.
- **QR code**: select a region on screen containing a QR code to decode and copy its content.

## Make a QR code

Type or paste any text or link on the **Tools** page to see the QR code update live. Copy it, save it to a file, or pin it on screen.

## Checksums of a file

Choose a file (or drag one onto the window) to compute **CRC-32**, **MD5**, **SHA-1**, **SHA-256**, and **SHA-512** at once. Paste a checksum from a website into **Compare** to verify whether it matches, or pick a second file to compare them directly.

## Combine pictures

Join several pictures vertically, horizontally, or in a multi-row grid.

![Combine pictures](../images/en/combine.png)

- Reorder items, set alignment, gap spacing, transparent or solid background, or scale smaller images to the same width/height.
- Preview updates live; click **Combine and edit** to open the combined picture in the editor.
- Add images by choosing files, dragging them into the window, or clicking **Combine with other pictures** in the `…` menu of **History**.
- Also available via `pickpic combine`; see [Command line](command-line.md).

## Split a picture

Slice one image into multiple pieces—for example, splitting a long [scrolling capture](capturing.md#scrolling-capture) into pages or cutting a 3×3 grid.

![Split a picture](../images/en/split.png)

- Split by **number of columns and rows** or by **pixel width and height**; cut lines are previewed on the image.
- Pieces are saved in a new folder named after the picture beside the original, numbered left-to-right and top-to-bottom. The original file is never modified.
- Open by choosing a file, dragging into the window, or clicking **Split…** in the `…` menu of **History**.
- Also available via `pickpic split`; see [Command line](command-line.md).

## Timed automatic capture

Capture on a schedule every **1 second to 1 day**, optionally stopping after a set number of pictures. Choose **Full screen**, **Monitor**, **Active window**, a **region** picked when starting, or any [workflow](workflows.md).

- Always saves to disk and runs configured image effects, external programs, and uploads. Never touches the clipboard and never opens windows or pop-ups, so it stays out of your way.
- Starting from the **Tools** page minimizes the main window. Stop by triggering **Auto capture** again (system tray, hotkey, or `pickpic auto-capture`) or clicking **Stop** on the **Tools** page.
- **Skip pictures without changes**: saves only when the image differs from the previous saved capture (skipped frames do not count toward the limit). Adjust the ignore threshold (default `0.1%`) so a ticking clock or blinking cursor does not trigger a capture.
- If the previous capture is still saving or uploading, the tick is skipped; capturing pauses automatically while you are selecting a region.
- On errors (such as losing the network), PickPic notifies you once and keeps going; the latest error is displayed on the **Tools** page.
- Automatic capture can run during screen recording, provided you start it before starting the recording.
