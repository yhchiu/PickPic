# Image effects

**English** | [繁體中文](../zh-TW/image-effects.md)

Add a named set of effects on the **Image effects** page; the preview on the right updates as you change each step. Check **Apply to every capture** to use a set automatically, or assign a different set per [workflow](workflows.md) under **After a capture**.

![Image effects page](../images/en/effects.png)

## Available effects

| Effect | Description |
|---|---|
| **Text watermark** | Supports the same [file name tokens](saving.md#file-name-patterns) such as `© %y`. A contrasting rim keeps text readable on both dark and light backgrounds. |
| **Picture watermark** | Overlay an image such as a logo; transparency is preserved. |
| **Border** | Added around the outside of the picture without covering its content. |
| **Shadow** | Drop shadow with either a transparent or solid-color background. |
| **Rounded corners** | Rounds the four corners of the image. |
| **Torn edges** | Choose which sides are torn, along with depth and wave length. |
| **Rotate** | Rotate by any angle; multiples of 90° stay crisp without blurring. |
| **Color adjustment** | Brightness, contrast, saturation, hue, and invert. |
| **Scale** | Resize up or down by a percentage. |
| **Limit size** | Shrink only when the image exceeds a maximum width or height; smaller images stay untouched. |

## How effects behave

- **Order matters**: effects run from top to bottom. For example, scaling before adding a watermark keeps the watermark at full size.
- **Transparency**: areas trimmed by rounded corners, torn edges, or rotation are transparent. Formats without transparency (JPEG and BMP) fill them with white.
- **Border outline**: enable **Follow the outline** so the border wraps around rounded corners and torn edges instead of forming a plain box.
- **Watermarks**: place in any of nine positions, or tile diagonally across the whole picture (**Everywhere**). On small images the watermark scales down so it is not clipped.
- **Where they apply**: effects apply when saving, copying, pinning, and uploading, including the quick Copy / Save buttons while selecting a region. Recordings are not affected.
- **Live preview in the editor**: the editor shows the image with effects applied while you annotate, and renders them for real when you save, copy, or upload. In the upper right you can switch to another set or **None**, or click the eye icon to peek at the original image. Crop and Cut out a strip show the original image.
- **Per-picture adjustments**: click the sliders icon beside the eye icon in the editor to tweak effects for this picture only, without changing your saved set. If you like the result, click **Save back to this set** or **Save as a new set**.

![Adjusting image effects in the editor](../images/en/adjust.png)

- **Reopened files and history**: images opened from disk or history may already have effects baked in, so PickPic does not reapply effects automatically; choose a set in the editor if you want one.
- **Text recognition**: [OCR](text-recognition.md) always reads the image before effects are applied.
- **Error handling**: if an effect fails (for example, a missing watermark image), PickPic keeps the original image without effects, explains why, and does not copy or upload it.

## Applying effects to existing files

Click **Apply to files…** on any effect set to process multiple pictures at once.

- Results are written into a subfolder named after the effect set right beside the original files, keeping their file names and formats (animated GIFs use the first frame and are saved as PNG).
- Original files are never modified or overwritten; if a result file already exists, a number is appended.
- Processing runs in the background so you can keep working; progress and a Cancel button appear at the bottom of the main window. If one file fails, the rest still complete and the errors are summarized at the end.
- Phone photos are auto-oriented according to EXIF rotation. EXIF metadata and color profiles are not preserved.
- Also available from the [command line](command-line.md):

```sh
pickpic apply "Website" *.png -o out
```
