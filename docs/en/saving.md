# Saving and copying

**English** | [繁體中文](../zh-TW/saving.md)

Configure folders, file names, formats, and extra outputs on the **Saving** page. Each [workflow](workflows.md) can override these settings with its own.

## File name patterns

Subfolders and file names use the same `%` tokens as ShareX:

| Token | Meaning |
|---|---|
| `%y`, `%yy` | Year (4 digits / 2 digits) |
| `%mo`, `%d` | Month, day |
| `%h`, `%mi`, `%s`, `%ms` | Hour (24h), minute, second, millisecond |
| `%unix` | Unix timestamp |
| `%i`, `%i{4}` | Auto-increment counter (optional zero-padding width) |
| `%rn{6}` | Random digits |
| `%ra{8}` | Random letters and digits |
| `%rx{8}` | Random hexadecimal digits |
| `%guid` | Random GUID |
| `%width`, `%height` | Image width and height |
| `%t` | Window title |
| `%pn` | Process name |
| `%un`, `%cn` | User name, computer name |

File names, folders, and history timestamps follow the system time zone by default. You can set a specific time zone (such as `Asia/Taipei` or `UTC+8`) on the **General** page.

## Picture formats

PickPic saves **PNG**, **JPEG**, **WebP**, and **BMP**:

- **JPEG**: configurable quality, chroma subsampling (`4:4:4`, `4:2:2`, `4:2:0`), and progressive encoding.
- **WebP**: lossless or lossy with configurable quality.

### Save as JPEG when large

Enable **Files larger than … are saved as JPEG** and set a size threshold on the **Saving** page.

- Photos and game screenshots saved as PNG can reach tens of megabytes; saving as JPEG makes them much smaller, at the cost of some compression loss and turning transparency white, so this option is off by default.
- If the JPEG is not actually smaller, PickPic keeps the original format.
- Manual **Save as…** with your own chosen file name is unaffected.

### Save a thumbnail

Enable **Save a thumbnail** to write a smaller copy beside the main image with `-thumbnail` appended to its file name.

- Set maximum width and height (`0` means no limit).
- Smaller images are never enlarged, and thumbnails are never uploaded.

## Copying the file

Check **Copy the file** under **After a capture**, or choose **Copy the file** from the `…` menu of an item in **History**, to paste the actual file directly into file managers, email clients, or chat apps. Recorded MP4 and GIF files work too.

- Copying the file requires saving it first, so enabling **Copy the file** automatically turns on **Save to a file**.
- The clipboard holds one item at a time. When several copy actions are enabled together, the last one in this order stays on the clipboard: **image → file → file path → uploaded link**. PickPic displays which one will remain right below the checkboxes.
- Do not move or delete the file before pasting—the clipboard only stores a reference to its path.
- On Linux, quitting PickPic clears the clipboard (for both images and files). Closing only the main window while staying in the system tray keeps the clipboard intact.
- [Automatic captures](tools.md#timed-automatic-capture) never touch the clipboard.
