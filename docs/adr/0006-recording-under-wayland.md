# 6. Take pictures for recordings from PipeWire, without its headers

Under Wayland only the compositor can read the screen. It passes pictures on
through PipeWire once the user has agreed in a dialog of the desktop portal.

The bindings for Rust link to `libpipewire-0.3` and need its headers to build.
Debian 10 has neither: its version 0.2 works differently. PickPic therefore loads
the library when a recording needs it, as it does with PulseAudio, and declares
the few functions and structures it uses in `linux/pipewire.rs`. The library
expects parameters in a binary format that is normally built by macros of its
headers. `linux/pod.rs` writes it, and a test compares the result with that of the
official library.

Pictures come in ordinary memory, not as buffers of the graphics card. Reading
those would need OpenGL or Vulkan, while every compositor can offer the others.

The stream asks to be processed on the realtime thread. PipeWire delays all others
by one picture, and compositors only send one when something changes: the last
change before the screen stands still would not arrive.

## Consequences

- Recording needs PipeWire 0.3, which Debian has since version 11. Elsewhere it is
  explained why it is not available.
- The compositor copies every picture out of the graphics card. It is told how many
  per second are needed.
- The structures are part of the stable interface of PipeWire 0.3 and later, but
  the compiler cannot check them.
