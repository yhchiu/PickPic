# 3. Capture sound ourselves and add it after the recording

ffmpeg can record sound, but not in a way to rely on: many builds for Windows
cannot capture what the computer plays, and builds for Linux often lack
PulseAudio. The `windows` crate, which has the interfaces of WASAPI, links to
`combase.dll`, which Windows 7 does not have.

PickPic therefore reads sound itself: from WASAPI, with the four interfaces it
needs written out in `windows/sound.rs`, and from PulseAudio, which PipeWire
imitates, with `libpulse.so.0` loaded only when a recording needs it.

ffmpeg already receives the pictures through its input. A second pipe works
differently on each system, and two pipes can wait for each other forever. So
each sound goes to a file beside the video, and ffmpeg combines them once the
recording has ended, without encoding the pictures again.

Every sample is placed by the clock of the recording. Windows sends nothing at
all while no program plays anything, and devices never run at exactly the same
speed, so sound would otherwise drift away from the pictures.

## Consequences

- A recording needs about 11 MB per minute and sound until it has ended.
- When sound cannot be added, the video is still there, without it.
- Only the default devices of the system are used.
