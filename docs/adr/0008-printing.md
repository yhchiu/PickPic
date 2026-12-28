# 8. Printing with a window of our own

Date: 2026-12-28

## Status

Accepted

## Context

Captures should be printable on Windows 7 and Debian 10 and later. Every system has a
print dialog, but none that both share, and we do not link against GTK or Qt.

- Windows has `PrintDlgW`, which does not show the picture. The "print" verb of files
  opens a wizard that crops pictures by default and can be taken over by other programs.
- On Linux the desktop portal has a dialog, but Debian 10 does not install portals by
  default. CUPS has no dialog; its commands `lp`, `lpstat` and `lpoptions` are there
  wherever printers are set up.

## Decision

One window for both systems shows the page as it will be printed, and asks for the
printer, the paper, the copies and the layout. The layout is worked out in
`pickpic-core`, in millimetres.

- On Windows, printers come from winspool, and pages are drawn with GDI. The driver's own
  settings can be opened from the window, since only it knows about trays and duplex.
- On Linux, a PDF file is written and handed to `lp`. Its pages always have the
  orientation of the paper, with what is on them turned if necessary, so that nothing
  depends on how the filters of a CUPS version turn pages.

## Consequences

- The preview, the layout and most tests are the same on both systems.
- Without the commands of CUPS (package `cups-client`) nothing can be printed on Linux;
  the window says so.
- Papers are taken from what `lpoptions` lists, as far as their size is known.
- Settings of the printer other than paper and copies cannot be changed from here on
  Linux; its defaults apply.
- Both systems are tested with a real print queue: CUPS writes PDF files, also for Wine.
