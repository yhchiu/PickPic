//! Pictures of the screen from PipeWire, which passes them on from the compositor.
//! Loaded when a recording needs it: Debian 10 has an older version that works
//! differently.

use super::library::library;
use super::pod::{self, Format, Layout, Pod};
use anyhow::{bail, ensure, Context as _, Result};
use pickpic_core::{Rect, RgbaImage};
use std::ffi::{c_char, c_int, c_void, CStr};
use std::os::fd::{IntoRawFd, OwnedFd};
use std::ptr::null_mut;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// Points to something whose contents only the library knows.
type Opaque = *mut c_void;

#[repr(C)]
struct Hook {
    link: [Opaque; 2],
    events: *const Events,
    data: *const c_void,
    removed: Opaque,
    private: Opaque,
}

/// Called on threads of the library.
#[repr(C)]
struct Events {
    version: u32,
    destroy: Opaque,
    state_changed: unsafe extern "C" fn(*const State, c_int, c_int, *const c_char),
    control_info: Opaque,
    io_changed: Opaque,
    param_changed: unsafe extern "C" fn(*const State, u32, *const u32),
    add_buffer: Opaque,
    remove_buffer: Opaque,
    process: unsafe extern "C" fn(*const State),
    drained: Opaque,
}

/// The table never changes.
unsafe impl Sync for Events {}

static EVENTS: Events = Events {
    version: 0,
    destroy: null_mut(),
    state_changed,
    control_info: null_mut(),
    io_changed: null_mut(),
    param_changed,
    add_buffer: null_mut(),
    remove_buffer: null_mut(),
    process,
    drained: null_mut(),
};

#[repr(C)]
struct QueuedBuffer {
    buffer: *const Buffer,
    // More follows.
}

#[repr(C)]
struct Buffer {
    meta_count: u32,
    data_count: u32,
    metas: *const Meta,
    datas: *const Data,
}

#[repr(C)]
struct Meta {
    kind: u32,
    size: u32,
    data: *const c_void,
}

#[repr(C)]
struct Data {
    kind: u32,
    flags: u32,
    fd: i64,
    map_offset: u32,
    max_size: u32,
    data: *const u8,
    chunk: *const Chunk,
}

#[repr(C)]
struct Chunk {
    offset: u32,
    size: u32,
    stride: i32,
    flags: i32,
}

/// Where the picture is within a larger one.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
struct Crop {
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

const META_HEADER: u32 = 1;
const META_CROP: u32 = 2;
/// The size of a header, which begins with its flags.
const HEADER_SIZE: u32 = 32;
const HEADER_CORRUPTED: u32 = 1 << 1;
const CHUNK_CORRUPTED: i32 = 1 << 0;
/// Plain memory, and memory that is shared as a file. What stays on the graphics card
/// would need its driver to be read.
const MEMORY: u32 = 1 << 1 | 1 << 2;

const INPUT: c_int = 0;
const AUTOCONNECT: u32 = 1 << 0;
const MAP_BUFFERS: u32 = 1 << 2;
/// Otherwise a camera might take the place of a screen that is no longer shared.
const DONT_RECONNECT: u32 = 1 << 7;

/// Pictures come at once, on a thread that must not wait. Otherwise each one comes with
/// the next, so the last change of the screen would never be seen.
const RT_PROCESS: u32 = 1 << 4;

const STATE_UNCONNECTED: c_int = 0;

library! { c"libpipewire-0.3.so.0", "recording under Wayland needs PipeWire 0.3 or later", "pw_":
    init(*mut c_int, *mut c_void);
    thread_loop_new(*const c_char, *const c_void) -> Opaque;
    thread_loop_get_loop(Opaque) -> Opaque;
    thread_loop_start(Opaque) -> c_int;
    thread_loop_stop(Opaque);
    thread_loop_destroy(Opaque);
    context_new(Opaque, Opaque, usize) -> Opaque;
    context_connect_fd(Opaque, c_int, Opaque, usize) -> Opaque;
    context_destroy(Opaque);
    core_disconnect(Opaque) -> c_int;
    properties_new_string(*const c_char) -> Opaque;
    stream_new(Opaque, *const c_char, Opaque) -> Opaque;
    stream_add_listener(Opaque, *mut Hook, *const Events, *const c_void);
    stream_connect(Opaque, c_int, u32, u32, *const *const u64, u32) -> c_int;
    stream_update_params(Opaque, *const *const u64, u32) -> c_int;
    stream_dequeue_buffer(Opaque) -> *const QueuedBuffer;
    stream_queue_buffer(Opaque, *const QueuedBuffer) -> c_int;
    stream_destroy(Opaque);
}

/// Whether recording is possible, or what is missing.
pub fn check() -> Result<()> {
    Library::load().map(drop)
}

/// What the threads of the library share with ours.
struct State {
    library: Library,
    /// Set before the first event.
    stream: Opaque,
    latest: Mutex<Latest>,
    changed: Condvar,
}

#[derive(Default)]
struct Latest {
    format: Option<Format>,
    picture: Option<Arc<Picture>>,
    /// The one before, whose memory is used again.
    spare: Option<Arc<Picture>>,
    /// Why no more pictures will come.
    end: Option<String>,
}

/// As it came, but without gaps between the rows.
#[derive(Default)]
struct Picture {
    layout: Option<Layout>,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl State {
    fn latest(&self) -> MutexGuard<'_, Latest> {
        self.latest.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn end(&self, reason: String) {
        self.latest().end.get_or_insert(reason);
        self.changed.notify_all();
    }
}

unsafe extern "C" fn state_changed(state: *const State, old: c_int, new: c_int, error: *const c_char) {
    let state = unsafe { &*state };
    log::debug!("the stream went from state {old} to {new}");
    if new <= STATE_UNCONNECTED {
        let reason = if error.is_null() { "".into() } else { unsafe { CStr::from_ptr(error) }.to_string_lossy() };
        state.end(reason.into_owned());
    }
}

unsafe extern "C" fn param_changed(state: *const State, id: u32, param: *const u32) {
    if id != pod::FORMAT || param.is_null() {
        return;
    }
    let state = unsafe { &*state };
    // It begins with its size, without the first two numbers.
    let object = unsafe { std::slice::from_raw_parts(param.cast::<u8>(), *param as usize + 8) };
    let Some(format) = pod::format(object) else { return state.end("unknown format".into()) };
    log::debug!("the stream has {format:?}");
    state.latest().format = Some(format);
    let params = [
        pod::memory(MEMORY),
        pod::information(META_HEADER, HEADER_SIZE),
        pod::information(META_CROP, size_of::<Crop>() as u32),
    ];
    let result = unsafe { update(state, &params) };
    if result < 0 {
        state.end(std::io::Error::from_raw_os_error(-result).to_string());
    }
}

unsafe fn update(state: &State, params: &[Pod]) -> c_int {
    let pointers: Vec<_> = params.iter().map(Pod::as_ptr).collect();
    unsafe { (state.library.stream_update_params)(state.stream, pointers.as_ptr(), pointers.len() as u32) }
}

unsafe extern "C" fn process(state: *const State) {
    let state = unsafe { &*state };
    let pw = &state.library;
    let mut newest: *const QueuedBuffer = std::ptr::null();
    // Only the last picture is of interest.
    loop {
        let next = unsafe { (pw.stream_dequeue_buffer)(state.stream) };
        if next.is_null() {
            break;
        }
        if !newest.is_null() {
            unsafe { (pw.stream_queue_buffer)(state.stream, newest) };
        }
        newest = next;
    }
    if newest.is_null() {
        return;
    }
    // Nobody has to wait while a picture is copied.
    let (format, spare) = {
        let mut latest = state.latest();
        (latest.format, latest.spare.take())
    };
    let mut picture = spare.and_then(|spare| Arc::try_unwrap(spare).ok()).unwrap_or_default();
    let copied = format.and_then(|format| unsafe { copy(&*(*newest).buffer, format, &mut picture) });
    unsafe { (pw.stream_queue_buffer)(state.stream, newest) };
    // One without content only says that the pointer moved, for example.
    let mut latest = state.latest();
    if copied.is_some() {
        latest.spare = latest.picture.replace(Arc::new(picture));
        state.changed.notify_all();
    } else {
        latest.spare = Some(Arc::new(picture));
    }
}

/// `None` if there is nothing usable in the buffer.
unsafe fn copy(buffer: &Buffer, format: Format, picture: &mut Picture) -> Option<()> {
    if buffer.data_count == 0 {
        return None;
    }
    let data = unsafe { &*buffer.datas };
    if data.data.is_null() || data.chunk.is_null() {
        return None;
    }
    let chunk = unsafe { &*data.chunk };
    let mut crop = Crop { width: format.width, height: format.height, ..Crop::default() };
    let metas = unsafe { std::slice::from_raw_parts(buffer.metas, buffer.meta_count as usize) };
    for meta in metas.iter().filter(|meta| !meta.data.is_null()) {
        match meta.kind {
            META_HEADER if unsafe { *meta.data.cast::<u32>() } & HEADER_CORRUPTED != 0 => return None,
            META_CROP if meta.size as usize >= size_of::<Crop>() => {
                let given = unsafe { *meta.data.cast::<Crop>() };
                // Without a size, the whole picture is meant.
                if given.width > 0 && given.height > 0 {
                    crop = given;
                }
            }
            _ => {}
        }
    }
    if chunk.size == 0 || chunk.flags & CHUNK_CORRUPTED != 0 {
        return None;
    }
    let offset = (chunk.offset % data.max_size.max(1)) as usize;
    let memory = unsafe { std::slice::from_raw_parts(data.data, data.max_size as usize) };
    let stride = if chunk.stride > 0 { chunk.stride as usize } else { format.width as usize * 4 };
    let whole = Rect::new(0, 0, format.width, format.height);
    let part = Rect::new(crop.x, crop.y, crop.width, crop.height).intersect(&whole)?;
    let (from, width) = (part.x as usize * 4, part.w as usize * 4);
    let last = offset + (part.bottom() as usize - 1) * stride + from + width;
    if from + width > stride || last > memory.len() {
        return None;
    }
    picture.pixels.clear();
    for y in part.y as usize..part.bottom() as usize {
        let start = offset + y * stride + from;
        picture.pixels.extend_from_slice(&memory[start..start + width]);
    }
    (picture.layout, picture.width, picture.height) = (Some(format.layout), part.w, part.h);
    Some(())
}

/// Shows what is shared as long as it exists.
pub struct Stream {
    /// Neither may this move.
    state: Box<State>,
    looper: Opaque,
    context: Opaque,
    core: Opaque,
    /// The library keeps its address.
    hook: Box<Hook>,
}

/// The library is only called by one thread at a time: its main one is stopped before
/// anything is destroyed, and it ends the others itself.
unsafe impl Send for Stream {}

impl Stream {
    /// Connects to the screen or window with this number. `rate` is how many pictures
    /// per second are of use.
    pub fn open(remote: OwnedFd, node: u32, rate: u32) -> Result<Self> {
        let library = Library::load()?;
        let state = State { library, stream: null_mut(), latest: Mutex::default(), changed: Condvar::new() };
        let hook = Hook {
            link: [null_mut(); 2],
            events: std::ptr::null(),
            data: std::ptr::null(),
            removed: null_mut(),
            private: null_mut(),
        };
        let mut stream = Self {
            state: Box::new(state),
            looper: null_mut(),
            context: null_mut(),
            core: null_mut(),
            hook: Box::new(hook),
        };
        let failure = || format!("cannot connect to PipeWire: {}", std::io::Error::last_os_error());
        let pw = &stream.state.library;
        unsafe {
            (pw.init)(null_mut(), null_mut());
            stream.looper = (pw.thread_loop_new)(c"pictures".as_ptr(), std::ptr::null());
            ensure!(!stream.looper.is_null(), failure());
            stream.context = (pw.context_new)((pw.thread_loop_get_loop)(stream.looper), null_mut(), 0);
            ensure!(!stream.context.is_null(), failure());
            // Closed by the library.
            stream.core = (pw.context_connect_fd)(stream.context, remote.into_raw_fd(), null_mut(), 0);
            ensure!(!stream.core.is_null(), failure());
            let properties = c"media.type=Video media.category=Capture media.role=Screen";
            let properties = (pw.properties_new_string)(properties.as_ptr());
            let new = (pw.stream_new)(stream.core, c"PickPic".as_ptr(), properties);
            ensure!(!new.is_null(), failure());
            stream.state.stream = new;
        }
        let state: *const State = &*stream.state;
        let pw = &stream.state.library;
        // Kept until the library has copied it.
        let accepted = pod::accepted(rate.max(1));
        let params = [accepted.as_ptr()];
        let flags = AUTOCONNECT | MAP_BUFFERS | DONT_RECONNECT | RT_PROCESS;
        unsafe {
            (pw.stream_add_listener)(stream.state.stream, &mut *stream.hook, &EVENTS, state.cast());
            let result = (pw.stream_connect)(stream.state.stream, INPUT, node, flags, params.as_ptr(), 1);
            if result < 0 {
                bail!("cannot connect to the screen: {}", std::io::Error::from_raw_os_error(-result));
            }
            ensure!((pw.thread_loop_start)(stream.looper) >= 0, failure());
        }
        Ok(stream)
    }

    /// Waits for the first picture.
    pub fn wait(&self, patience: Duration) -> Result<()> {
        let until = Instant::now() + patience;
        let mut latest = self.state.latest();
        while latest.picture.is_none() {
            if let Some(reason) = &latest.end {
                bail!("the screen is not shared any more: {reason}");
            }
            let left = until.saturating_duration_since(Instant::now());
            ensure!(!left.is_zero(), "no picture of the screen arrived");
            latest = self.state.changed.wait_timeout(latest, left).unwrap_or_else(PoisonError::into_inner).0;
        }
        Ok(())
    }

    /// Whether no more pictures will come.
    pub fn ended(&self) -> bool {
        self.state.latest().end.is_some()
    }

    /// Of the latest picture.
    pub fn size(&self) -> Option<(u32, u32)> {
        self.state.latest().picture.as_ref().map(|picture| (picture.width, picture.height))
    }

    /// Part of the latest picture. What lies outside of it stays black.
    pub fn capture(&self, rect: Rect) -> Result<RgbaImage> {
        let picture = self.state.latest().picture.clone().context("there is no picture of the screen yet")?;
        Ok(picture.part(rect))
    }
}

impl Picture {
    fn part(&self, rect: Rect) -> RgbaImage {
        let mut image = RgbaImage::from_pixel(rect.w, rect.h, pickpic_core::output::rgb(0, 0, 0));
        let Some(part) = rect.intersect(&Rect::new(0, 0, self.width, self.height)) else { return image };
        let (stride, target_stride) = (self.width as usize * 4, rect.w as usize * 4);
        let bgr = self.layout == Some(Layout::Bgr);
        for y in part.y..part.bottom() {
            let from = y as usize * stride + part.x as usize * 4;
            let to = (y - rect.y) as usize * target_stride + (part.x - rect.x) as usize * 4;
            let length = part.w as usize * 4;
            let source = self.pixels[from..from + length].as_chunks::<4>().0;
            let target = image.as_flat_samples_mut().samples[to..to + length].as_chunks_mut::<4>().0;
            for (new, old) in target.iter_mut().zip(source) {
                *new = if bgr { [old[2], old[1], old[0], 255] } else { [old[0], old[1], old[2], 255] };
            }
        }
        image
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let pw = &self.state.library;
        unsafe {
            if !self.looper.is_null() {
                (pw.thread_loop_stop)(self.looper);
            }
            if !self.state.stream.is_null() {
                (pw.stream_destroy)(self.state.stream);
            }
            if !self.core.is_null() {
                (pw.core_disconnect)(self.core);
            }
            if !self.context.is_null() {
                (pw.context_destroy)(self.context);
            }
            if !self.looper.is_null() {
                (pw.thread_loop_destroy)(self.looper);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three pixels wide, two high, each with its number in blue.
    fn pixels(stride: usize) -> Vec<u8> {
        let mut bytes = vec![9; stride * 2 + 4];
        for i in 0..6 {
            let at = 4 + i / 3 * stride + i % 3 * 4;
            bytes[at..at + 4].copy_from_slice(&[i as u8, 100, 200, 0]);
        }
        bytes
    }

    fn picture(crop: Option<Crop>, change: impl FnOnce(&mut Data, &mut Chunk)) -> Option<Picture> {
        let memory = pixels(16);
        let mut chunk = Chunk { offset: 4, size: 32, stride: 16, flags: 0 };
        let size = memory.len() as u32;
        let mut data =
            Data { kind: 1, flags: 0, fd: -1, map_offset: 0, max_size: size, data: memory.as_ptr(), chunk: &chunk };
        let mut copy_of_chunk = Chunk { ..chunk };
        change(&mut data, &mut copy_of_chunk);
        chunk = copy_of_chunk;
        if !data.chunk.is_null() {
            data.chunk = &chunk;
        }
        let header = [0u32; 8];
        let crop = crop.unwrap_or_default();
        let metas = [
            Meta { kind: META_HEADER, size: HEADER_SIZE, data: header.as_ptr().cast() },
            Meta { kind: META_CROP, size: 16, data: (&raw const crop).cast() },
        ];
        let buffer = Buffer { meta_count: 2, data_count: 1, metas: metas.as_ptr(), datas: &data };
        let mut picture = Picture::default();
        let format = Format { layout: Layout::Bgr, width: 3, height: 2 };
        unsafe { copy(&buffer, format, &mut picture) }.map(|()| picture)
    }

    #[test]
    fn copies_pictures_without_the_gaps() {
        let whole = picture(None, |_, _| {}).unwrap();
        assert_eq!((whole.width, whole.height, whole.pixels.len()), (3, 2, 24));
        let image = whole.part(Rect::new(1, 1, 3, 2));
        assert_eq!(image.get_pixel(0, 0).0, [200, 100, 4, 255]);
        assert_eq!(image.get_pixel(1, 0).0, [200, 100, 5, 255]);
        assert_eq!(image.get_pixel(2, 0).0, [0, 0, 0, 255], "outside");
        assert_eq!(image.get_pixel(0, 1).0, [0, 0, 0, 255], "outside");
    }

    #[test]
    fn a_window_is_part_of_a_larger_picture() {
        let window = picture(Some(Crop { x: 1, y: 0, width: 2, height: 2 }), |_, _| {}).unwrap();
        assert_eq!((window.width, window.height), (2, 2));
        assert_eq!(window.part(Rect::new(0, 0, 2, 2)).get_pixel(0, 1).0, [200, 100, 4, 255]);
        let beyond = picture(Some(Crop { x: 2, y: 1, width: 9, height: 9 }), |_, _| {}).unwrap();
        assert_eq!((beyond.width, beyond.height), (1, 1));
    }

    #[test]
    fn unusable_buffers_are_ignored() {
        assert!(picture(None, |_, chunk| chunk.size = 0).is_none());
        assert!(picture(None, |_, chunk| chunk.flags = CHUNK_CORRUPTED).is_none());
        assert!(picture(None, |_, chunk| chunk.stride = 8).is_none());
        assert!(picture(None, |data, _| data.max_size = 20).is_none(), "too short");
        assert!(picture(None, |data, _| data.data = std::ptr::null()).is_none());
        assert!(picture(None, |data, _| data.chunk = std::ptr::null()).is_none());
        assert!(picture(Some(Crop { x: 5, y: 5, width: 1, height: 1 }), |_, _| {}).is_none());
    }
}
