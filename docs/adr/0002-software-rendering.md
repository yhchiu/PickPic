# 2. Draw the interface without a GPU

Windows 7 without a vendor driver, virtual machines and remote desktop sessions
offer OpenGL 1.1 at best, while the usual egui backends need 2.0 or later.
Shipping a software OpenGL library would add tens of megabytes.

`crates/pickpic/src/raster.rs` draws egui's triangles on the CPU, and softbuffer
copies the result into the window. The full-screen selector mostly consists of
unscaled images and plain rectangles, which have fast paths.

## Consequences

- The interface behaves the same on every machine and has no driver bugs.
- Custom shaders and egui paint callbacks are unavailable.
- Large animated areas would be slow, so the interface has none.
