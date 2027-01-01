# Workflows and external programs

**English** | [繁體中文](../zh-TW/workflows.md)

## Workflows

Workflows let you bind different hotkeys to different capture setups without changing your regular settings. For example, a **Docs** workflow on `Ctrl+Shift+D` can capture a region, apply a watermark effect set, open the editor, and save as JPEG to your project folder while everyday captures stay untouched.

![Workflows page](../images/en/workflows.png)

- Add and manage workflows on the **Workflows** page.
- Only sections checked under **Own settings** (**After a capture**, **Options**, **Saving**, **Upload destination**) override your general settings; everything else follows your defaults.
- Trigger a workflow from its hotkey, its button on the **Capture** page, the system tray, or the command line (`pickpic workflow "Docs"`).
- When a workflow opens the editor, finishing in the editor still saves, runs external programs, and uploads according to that workflow's settings.

## External programs

Configure external tools on the **Programs** page, then enable them under **After a capture** or inside any workflow to process saved files automatically.

| Use case | Program | Arguments | Output extension |
|---|---|---|---|
| Compress PNG in place | `oxipng` | `$input` | *(blank)* |
| Shrink to 50% into a new file | `magick` | `$input -resize 50% $output` | *(blank)* |
| Open in another app | `gimp` | `$input` *(uncheck **Wait for it to finish**)* | *(blank)* |

- `$input` expands to the saved capture file.
- `$output` expands to a new file in the same folder (using **Output extension** if set, otherwise keeping the original extension). Later steps such as copying the path and uploading use `$output` instead.
- Wrap arguments containing spaces in double quotes; `$input` and `$output` do not need quotes.
- If any program fails (non-zero exit code), PickPic stops the remaining steps and notifies you; the saved file is preserved and not uploaded.
