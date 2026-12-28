# Find the parts of windows in the picture

ShareX lets the pointer snap to controls by asking Windows for child windows.
That only works for classic programs: browsers and most newer toolkits draw
everything into a single window. Under Wayland nobody tells us about windows at
all.

We considered the interfaces for accessibility, UI Automation on Windows and
AT-SPI on Linux. They know buttons by name, but every question goes to the other
program, which may take long or not answer; browsers switch to a slower mode once
they are asked; and many programs offer nothing. Two implementations would be
needed, one of them tested under Wine only.

The selector already works on a frozen picture of the screen, so we look there:

- Pixels that differ little from their neighbours belong together. That gives
  areas such as the background of a panel or the face of a button.
- The outline of an area, and the outline of every hole in it, is a candidate. The
  holes find what has no background of its own, such as a photo.
- Only candidates that are nearly rectangles are kept. That leaves out letters.
- Of candidates that are almost the same, such as a button with and without its
  border, the one with the clearest edge is kept.

Consequences: the same code works for every program and on every system, and can be
tested with drawn pictures. It cannot tell what is not visible: two panels of the
same color without a line between them are one. As the guess can be wrong, the mouse
wheel goes to the next larger or smaller part, up to the window.
