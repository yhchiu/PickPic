//! Sound from PulseAudio, or from PipeWire, which offers the same interface. The
//! library is loaded when a recording needs it, so PickPic also starts without.

use crate::SoundSource;
use anyhow::{bail, ensure, Result};
use pickpic_core::sound::SoundFormat;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

/// Points to something whose contents only the library knows.
type Opaque = *mut c_void;

#[repr(C)]
struct SampleSpec {
    format: c_int,
    rate: u32,
    channels: u8,
}

#[repr(C)]
struct BufferAttr {
    maxlength: u32,
    tlength: u32,
    prebuf: u32,
    minreq: u32,
    fragsize: u32,
}

const SAMPLE_S16LE: c_int = 3;
const STREAM_ADJUST_LATENCY: c_int = 0x2000;
const CONTEXT_READY: c_int = 4;
const STREAM_READY: c_int = 2;

const FORMAT: SoundFormat = SoundFormat { rate: 48_000, channels: 2 };

macro_rules! library {
    ($($name:ident($($argument:ty),*) $(-> $result:ty)?;)*) => {
        struct Library {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
        }

        impl Library {
            fn load() -> Result<Self> {
                // Never unloaded: the library keeps threads and locks of its own.
                let handle = unsafe { libc::dlopen(c"libpulse.so.0".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
                ensure!(!handle.is_null(), "libpulse.so.0 is missing; install the package libpulse0");
                Ok(Self {
                    $($name: unsafe {
                        let symbol = libc::dlsym(handle, concat!("pa_", stringify!($name), "\0").as_ptr().cast());
                        ensure!(!symbol.is_null(), concat!("libpulse.so.0 has no pa_", stringify!($name)));
                        std::mem::transmute::<*mut c_void, unsafe extern "C" fn($($argument),*) $(-> $result)?>(symbol)
                    },)*
                })
            }
        }
    };
}

library! {
    mainloop_new() -> Opaque;
    mainloop_get_api(Opaque) -> Opaque;
    mainloop_iterate(Opaque, c_int, *mut c_int) -> c_int;
    mainloop_free(Opaque);
    context_new(Opaque, *const c_char) -> Opaque;
    context_connect(Opaque, *const c_char, c_int, *const c_void) -> c_int;
    context_get_state(Opaque) -> c_int;
    context_errno(Opaque) -> c_int;
    context_disconnect(Opaque);
    context_unref(Opaque);
    stream_new(Opaque, *const c_char, *const SampleSpec, *const c_void) -> Opaque;
    stream_connect_record(Opaque, *const c_char, *const BufferAttr, c_int) -> c_int;
    stream_get_state(Opaque) -> c_int;
    stream_get_device_name(Opaque) -> *const c_char;
    stream_peek(Opaque, *mut *const c_void, *mut usize) -> c_int;
    stream_drop(Opaque) -> c_int;
    stream_disconnect(Opaque) -> c_int;
    stream_unref(Opaque);
    strerror(c_int) -> *const c_char;
}

/// Sound as it is played or heard. Belongs to the thread that opened it.
pub struct Sound {
    library: Library,
    mainloop: Opaque,
    context: Opaque,
    stream: Opaque,
}

impl Sound {
    pub fn open(source: SoundSource) -> Result<Self> {
        let library = Library::load()?;
        let mut sound = Self { library, mainloop: null_mut(), context: null_mut(), stream: null_mut() };
        let pa = &sound.library;
        unsafe {
            sound.mainloop = (pa.mainloop_new)();
            ensure!(!sound.mainloop.is_null(), "out of memory");
            sound.context = (pa.context_new)((pa.mainloop_get_api)(sound.mainloop), c"PickPic".as_ptr());
            ensure!(!sound.context.is_null(), "out of memory");
            if (pa.context_connect)(sound.context, null(), 0, null()) < 0 {
                bail!("no sound server: {}", sound.error());
            }
            sound.wait("no sound server", |s| (s.library.context_get_state)(s.context), CONTEXT_READY)?;

            let spec = SampleSpec { format: SAMPLE_S16LE, rate: FORMAT.rate, channels: FORMAT.channels as u8 };
            sound.stream = (pa.stream_new)(sound.context, c"Recording".as_ptr(), &spec, null());
            ensure!(!sound.stream.is_null(), "cannot open the sound device: {}", sound.error());
            // Without a fragment size, sound may come seconds late.
            let fragsize = FORMAT.rate * FORMAT.channels as u32 * 2 / 50;
            let default = u32::MAX;
            let attr = BufferAttr { maxlength: default, tlength: default, prebuf: default, minreq: default, fragsize };
            let device = match source {
                SoundSource::System => c"@DEFAULT_MONITOR@".as_ptr(),
                SoundSource::Microphone => null(),
            };
            if (pa.stream_connect_record)(sound.stream, device, &attr, STREAM_ADJUST_LATENCY) < 0 {
                bail!("cannot open the sound device: {}", sound.error());
            }
            sound.wait("cannot open the sound device", |s| (s.library.stream_get_state)(s.stream), STREAM_READY)?;

            let name = (pa.stream_get_device_name)(sound.stream);
            let name = if name.is_null() { "".into() } else { CStr::from_ptr(name).to_string_lossy() };
            log::debug!("recording sound from {name}");
            // Without a microphone, the server offers what the speakers play.
            let played = name.ends_with(".monitor");
            ensure!(!played || source == SoundSource::System, "no microphone is connected");
        }
        Ok(sound)
    }

    pub fn format(&self) -> SoundFormat {
        FORMAT
    }

    /// Appends what has arrived since the last time, without waiting for more.
    pub fn read(&mut self, samples: &mut Vec<i16>) -> Result<()> {
        let pa = &self.library;
        unsafe {
            self.work()?;
            if (pa.stream_get_state)(self.stream) != STREAM_READY {
                bail!("the sound device is gone: {}", self.error());
            }
            loop {
                let (mut data, mut bytes) = (null(), 0);
                if (pa.stream_peek)(self.stream, &mut data, &mut bytes) < 0 {
                    bail!("cannot read from the sound device: {}", self.error());
                }
                if bytes == 0 {
                    return Ok(());
                }
                // There is no data where the server lost some.
                if !data.is_null() {
                    let bytes = std::slice::from_raw_parts(data.cast::<u8>(), bytes);
                    samples.extend(bytes.as_chunks::<2>().0.iter().map(|s| i16::from_le_bytes(*s)));
                }
                (pa.stream_drop)(self.stream);
            }
        }
    }

    /// Exchanges messages with the server as long as there are any.
    fn work(&self) -> Result<()> {
        for _ in 0..1000 {
            match unsafe { (self.library.mainloop_iterate)(self.mainloop, 0, null_mut()) } {
                0 => break,
                done if done < 0 => bail!("the sound server is gone: {}", self.error()),
                _ => {}
            }
        }
        Ok(())
    }

    /// Waits until `state` is `ready`; everything above means failure.
    fn wait(&self, what: &str, state: unsafe fn(&Self) -> c_int, ready: c_int) -> Result<()> {
        let begun = Instant::now();
        loop {
            self.work()?;
            let now = unsafe { state(self) };
            if now == ready {
                return Ok(());
            }
            ensure!(now < ready, "{what}: {}", self.error());
            ensure!(begun.elapsed() < Duration::from_secs(5), "{what}: no answer");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn error(&self) -> String {
        unsafe {
            let text = (self.library.strerror)((self.library.context_errno)(self.context));
            if text.is_null() {
                "unknown error".into()
            } else {
                CStr::from_ptr(text).to_string_lossy().into_owned()
            }
        }
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        let pa = &self.library;
        unsafe {
            if !self.stream.is_null() {
                (pa.stream_disconnect)(self.stream);
                (pa.stream_unref)(self.stream);
            }
            if !self.context.is_null() {
                (pa.context_disconnect)(self.context);
                (pa.context_unref)(self.context);
            }
            if !self.mainloop.is_null() {
                (pa.mainloop_free)(self.mainloop);
            }
        }
    }
}
