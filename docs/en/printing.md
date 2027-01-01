# Printing

**English** | [繁體中文](../zh-TW/printing.md)

![Print window](../images/en/print.png)

Open the print preview in any of four ways:

- Press `Ctrl+P` or click the printer icon in the editor.
- Click **Print…** in the `…` menu of an item in **History**.
- Check **Print** under **After a capture**.
- Run `pickpic print image.png` from the [command line](command-line.md).

The window previews exactly how the pages will look before you click **Print**.

## Options

- **Sizing and orientation**: images print at their screen size (96 pixels per inch) and only shrink if they do not fit on the paper. **Auto** picks portrait or landscape according to whichever prints larger. Enable **Enlarge to the page** to scale the picture up to fill the printable area.
- **Continue on more pages**: ideal for long [scrolling captures](capturing.md#scrolling-capture). The image fits the page width and flows across consecutive pages (up to 200 pages). When unchecked, the whole image scales down to fit on a single page.
- **Duplex, tray, and color**: click **Printer settings…** on Windows to open the driver dialog. On Linux, PickPic uses the printer's system defaults.
- **Linux requirement**: printing on Linux requires `cups-client`, which is normally already installed on desktops configured with a printer.
- **Automatic captures**: [timed automatic capture](tools.md#timed-automatic-capture) never opens the print window.
