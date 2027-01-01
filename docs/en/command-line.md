# Command line

**English** | [繁體中文](../zh-TW/command-line.md)

When PickPic is already running, GUI commands are forwarded to the running instance. You can also drop an image file onto the PickPic executable to open it in the editor.

## Quick reference

```sh
pickpic                         # Start, or show the window of the running instance
pickpic --hidden                # Start hidden in the system tray
pickpic --version               # Print version, copyright and license
pickpic --help                  # Print full usage

# Capture and tools
pickpic region                  # Capture a region
pickpic fullscreen              # Capture the full screen
pickpic monitor                 # Capture the current monitor
pickpic window                  # Capture the active window
pickpic last-region             # Repeat the last region
pickpic scrolling               # Scrolling capture
pickpic record                  # Start or stop recording
pickpic pause                   # Pause or resume recording
pickpic color-picker            # Screen color picker
pickpic scan-qr                 # Scan a QR code on screen
pickpic read-text               # Select a region and read its text (OCR)
pickpic pin-region              # Select a region and pin it on screen
pickpic ruler                   # Screen ruler
pickpic auto-capture            # Start or stop timed automatic capture
pickpic upload-clipboard        # Preview the clipboard and upload on confirmation

# Workflows and files
pickpic workflow "Docs"         # Run a named workflow
pickpic open image.png          # Open in the editor
pickpic upload file.png         # Upload to the selected destination
pickpic print image.png         # Open the print preview window

# Control the running instance
pickpic show                    # Show the main window
pickpic folder                  # Open the screenshots folder
pickpic quit                    # Quit PickPic
```

## Headless and batch commands

These commands run directly in the terminal without opening the main window, making them handy for scripts.

### Headless capture

```sh
pickpic capture [AREA] -o FILE [--cursor] [--delay SECONDS] [--quality 1-100] [--effects NAME]
```

- `AREA`: `fullscreen` (default), `monitor`, `window`, or `X,Y,WIDTHxHEIGHT`.
- `--quality`: JPEG or lossy WebP quality (defaults to your program settings).
- `--effects`: apply a named [image effect set](image-effects.md) (none are applied unless named here).

Examples:

```sh
pickpic capture -o shot.png
pickpic capture 100,100,800x600 -o shot.jpg --quality 85 --effects "Website"
```

### Batch image effects

```sh
pickpic apply "Website" *.png
pickpic apply "Website" *.jpg -o out
```

Applies the named effect set to every matching file. Results go to `-o FOLDER`, or into a new subfolder beside each file. Original files are never changed or overwritten.

### Combine pictures

```sh
pickpic combine 1.png 2.png -o joined.png
pickpic combine *.png --across --per-line 3 --gap 10 --align middle --same-size --background FFFFFF -o grid.png
```

Options: `--across`, `--per-line NUMBER`, `--gap PIXELS`, `--align start|middle|end`, `--same-size`, `--background RRGGBB`, `--quality 1-100`.

### Split pictures

```sh
pickpic split long.png --height 1200
pickpic split photo.png --columns 3 --rows 3 -o pieces
```

Specify either `--columns` / `--rows` or `--width` / `--height` (not both). Output goes to `-o FOLDER` or a new subfolder beside each input file.

### Read text (OCR) and file checksums

```sh
pickpic read-text image.png     # Print recognized text to stdout
pickpic checksum archive.zip    # Print CRC-32, MD5, SHA-1, SHA-256 and SHA-512
```
