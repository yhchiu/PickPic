# Annotating and the editor

**English** | [繁體中文](../zh-TW/annotating.md)

You can annotate directly while selecting a region (press `A`, or uncheck **Finish when the mouse is released, without drawing first** on the **Capture** page), or take your time in the image editor. Every annotation stays editable—you can move, resize, reword, or delete it until you finish.

![Annotating while selecting a region](../images/en/annotate.png)

![Image editor](../images/en/editor.png)

## Tools and shortcuts

| Shortcut | Tool | Notes |
|---|---|---|
| `V` | Select and move | Drag to move or resize; arrow keys nudge; `Delete` or `Backspace` removes |
| `R` | Rectangle | Outline or filled |
| `E` | Ellipse | Outline or filled |
| `S` | Shapes | Opens the gallery of 29 geometric shapes (polygons, stars, arrows, callouts, etc.); double-click to write text inside |
| `L` | Line | Straight line |
| `A` | Arrow | Directional arrow |
| `P` | Freehand | Freehand pen |
| `H` | Highlighter | Semi-transparent highlight |
| `T` | Text | Text label (`Ctrl+Enter` or `Esc` finishes typing) |
| `N` | Numbered step | Cycles `1`, `A`, `a`, `I`, `i` |
| `M` | Stamps | Opens the gallery of 35 icon stamps, editable text stamps, and your own custom stamps |
| `B` | Blur | Blurs sensitive content |
| `X` | Pixelate | Mosaic / pixelation |
| `D` | Smart eraser | Covers the dragged area with surrounding colors |
| `G` | Magnifying glass | Enlarges the area inside the frame |
| `O` | Spotlight | Darkens everything outside the frame; multiple spotlights can be placed |
| `C` | Crop | Editor only |
| `U` | Cut out a strip | Editor only |
| `I` | Insert picture | Editor only; opens a file chooser |

Other editor shortcuts:

- `Ctrl+Z`: undo
- `Ctrl+Shift+Z` or `Ctrl+Y`: redo
- `Ctrl+V`: paste an image from the clipboard into the canvas
- `Ctrl+C` / `Ctrl+S`: copy or save
- `Ctrl+P`: [print](printing.md)

## Details on specific tools

- **Shapes (`S`) and stamps (`M`)**: drag to draw a shape and double-click it to add text inside. Click to place a stamp, or press and drag to choose its size right away. Double-click a text stamp to change its wording.
- **Custom stamps**: in the editor's stamp gallery, click **Add your own picture…**. Custom stamps are also available when annotating during region selection. Each image is copied to the `stamps` folder inside your PickPic configuration directory (so the original file can be moved or deleted), and transparency is preserved.
- **Numbered steps (`N`)**: choose `1`, `A`, `a`, `I`, or `i`; switching changes the whole group together. **Start at** sets the first number (for example, continuing from a previous screenshot) and updates existing steps too.
- **Smart eraser (`D`)**: covers the dragged area with colors sampled from around it. Works best on solid or gradient backgrounds.
- **Cut out a strip (`U`, editor only)**: drag a horizontal or vertical band across the image to remove the middle and stitch the two sides together.
- **Insert picture**: press `Ctrl+V` to paste from the clipboard; in the editor you can also press `I` to pick a file or drag image files straight into the window (on X11 and Windows).

You can also preview and tweak [image effects](image-effects.md) right inside the editor.
