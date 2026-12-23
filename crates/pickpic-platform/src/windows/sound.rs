//! Sound through WASAPI, which Windows has since Vista. windows-sys does not
//! describe COM interfaces, so the few that are needed are written out here.

use super::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use crate::SoundSource;
use anyhow::{bail, ensure, Result};
use pickpic_core::sound::SoundFormat;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use windows_sys::core::{GUID, HRESULT};
use windows_sys::Win32::Media::Audio::*;

const DEVICE_ENUMERATOR: GUID = GUID::from_u128(0xa95664d2_9614_4f35_a746_de8db63617e6);
const AUDIO_CLIENT: GUID = GUID::from_u128(0x1cb9ad4c_dbfa_4c32_b178_c2f568a703b2);
const CAPTURE_CLIENT: GUID = GUID::from_u128(0xc8adbd64_e71e_48a0_a4de_185c395cd317);

const CLSCTX_ALL: u32 = 23;
const COINIT_MULTITHREADED: u32 = 0;

const FORMAT_PCM: u32 = 1;
const FORMAT_FLOAT: u32 = 3;
const FORMAT_EXTENSIBLE: u16 = 0xfffe;

type This = *mut c_void;
/// Present in the interface but not used here.
type Unused = usize;

#[repr(C)]
struct Unknown {
    query_interface: Unused,
    add_ref: Unused,
    release: unsafe extern "system" fn(This) -> u32,
}

#[repr(C)]
struct DeviceEnumerator {
    unknown: Unknown,
    enum_audio_endpoints: Unused,
    get_default_audio_endpoint: unsafe extern "system" fn(This, EDataFlow, ERole, *mut This) -> HRESULT,
}

#[repr(C)]
struct Device {
    unknown: Unknown,
    activate: unsafe extern "system" fn(This, *const GUID, u32, *const c_void, *mut This) -> HRESULT,
}

#[repr(C)]
struct AudioClient {
    unknown: Unknown,
    initialize:
        unsafe extern "system" fn(This, AUDCLNT_SHAREMODE, u32, i64, i64, *const WAVEFORMATEX, *const GUID) -> HRESULT,
    get_buffer_size: Unused,
    get_stream_latency: Unused,
    get_current_padding: Unused,
    is_format_supported: Unused,
    get_mix_format: unsafe extern "system" fn(This, *mut *mut WAVEFORMATEX) -> HRESULT,
    get_device_period: Unused,
    start: unsafe extern "system" fn(This) -> HRESULT,
    stop: Unused,
    reset: Unused,
    set_event_handle: Unused,
    get_service: unsafe extern "system" fn(This, *const GUID, *mut This) -> HRESULT,
}

#[repr(C)]
struct CaptureClient {
    unknown: Unknown,
    get_buffer: unsafe extern "system" fn(This, *mut *mut u8, *mut u32, *mut u32, *mut u64, *mut u64) -> HRESULT,
    release_buffer: unsafe extern "system" fn(This, u32) -> HRESULT,
    get_next_packet_size: unsafe extern "system" fn(This, *mut u32) -> HRESULT,
}

/// Owns a reference to an object with the methods `T`.
struct Object<T>(*mut *const T);

impl<T> Object<T> {
    /// `get` is handed the place for the object.
    fn get(what: &str, get: impl FnOnce(*mut This) -> HRESULT) -> Result<Self> {
        let mut object = null_mut();
        check(what, get(&mut object))?;
        ensure!(!object.is_null(), "{what}: nothing was returned");
        Ok(Self(object.cast()))
    }

    fn this(&self) -> This {
        self.0.cast()
    }

    fn methods(&self) -> &T {
        unsafe { &**self.0 }
    }
}

impl<T> Drop for Object<T> {
    fn drop(&mut self) {
        // Every table of methods begins with those of `Unknown`.
        unsafe { ((**self.0.cast::<*const Unknown>()).release)(self.this()) };
    }
}

/// Keeps COM available on this thread.
struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn check(what: &str, result: HRESULT) -> Result<()> {
    if result >= 0 {
        return Ok(());
    }
    match result as u32 {
        0x8007_0490 => bail!("no such sound device is connected"),
        0x8007_0005 => bail!("{what}: Windows denies access; see its privacy settings"),
        0x8889_0004 => bail!("{what}: the sound device is gone"),
        0x8889_0010 => bail!("{what}: the Windows Audio service is not running"),
        code => bail!("{what}: error {code:#010x}"),
    }
}

/// Sound as it is played or heard. Belongs to the thread that opened it.
pub struct Sound {
    capture: Object<CaptureClient>,
    // The order matters: COM has to outlive all objects.
    _client: Object<AudioClient>,
    _apartment: Apartment,
    format: SoundFormat,
    float: bool,
}

impl Sound {
    pub fn open(source: SoundSource) -> Result<Self> {
        unsafe {
            check("cannot use COM", CoInitializeEx(null(), COINIT_MULTITHREADED))?;
            let apartment = Apartment;
            let devices: Object<DeviceEnumerator> = Object::get("cannot list the sound devices", |out| {
                CoCreateInstance(&MMDeviceEnumerator, null_mut(), CLSCTX_ALL, &DEVICE_ENUMERATOR, out)
            })?;
            let flow = if source == SoundSource::System { eRender } else { eCapture };
            let device: Object<Device> = Object::get("cannot find the sound device", |out| {
                (devices.methods().get_default_audio_endpoint)(devices.this(), flow, eConsole, out)
            })?;
            let client: Object<AudioClient> = Object::get("cannot open the sound device", |out| {
                (device.methods().activate)(device.this(), &AUDIO_CLIENT, CLSCTX_ALL, null(), out)
            })?;

            let mut mix = null_mut();
            check("the sound device has no format", (client.methods().get_mix_format)(client.this(), &mut mix))?;
            let described = describe(mix);
            log::debug!("recording {source:?} sound as {described:?}");
            // Microphones and speakers alike are read; for the latter, Windows
            // calls that a loopback. The buffer holds one second.
            let flags = if source == SoundSource::System { AUDCLNT_STREAMFLAGS_LOOPBACK } else { 0 };
            let initialize = client.methods().initialize;
            let result = initialize(client.this(), AUDCLNT_SHAREMODE_SHARED, flags, 10_000_000, 0, mix, null());
            CoTaskMemFree(mix.cast());
            check("cannot open the sound device", result)?;
            let (format, float) = described?;
            let capture: Object<CaptureClient> = Object::get("cannot read from the sound device", |out| {
                (client.methods().get_service)(client.this(), &CAPTURE_CLIENT, out)
            })?;
            check("cannot start the sound device", (client.methods().start)(client.this()))?;
            Ok(Self { capture, _client: client, _apartment: apartment, format, float })
        }
    }

    pub fn format(&self) -> SoundFormat {
        self.format
    }

    /// Appends what has arrived since the last time, without waiting for more.
    /// Nothing arrives from the speakers while no program plays anything.
    pub fn read(&mut self, samples: &mut Vec<i16>) -> Result<()> {
        let (this, methods) = (self.capture.this(), self.capture.methods());
        unsafe {
            loop {
                let mut waiting = 0;
                check("cannot read from the sound device", (methods.get_next_packet_size)(this, &mut waiting))?;
                if waiting == 0 {
                    return Ok(());
                }
                let (mut data, mut count, mut flags) = (null_mut(), 0, 0);
                let result = (methods.get_buffer)(this, &mut data, &mut count, &mut flags, null_mut(), null_mut());
                check("cannot read from the sound device", result)?;
                let values = count as usize * self.format.channels as usize;
                if flags & AUDCLNT_BUFFERFLAGS_SILENT as u32 != 0 || data.is_null() {
                    samples.resize(samples.len() + values, 0);
                } else if self.float {
                    let bytes = std::slice::from_raw_parts(data, values * 4);
                    let values = bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b));
                    samples.extend(values.map(|v| (v * 32767.0) as i16));
                } else {
                    let bytes = std::slice::from_raw_parts(data, values * 2);
                    samples.extend(bytes.as_chunks::<2>().0.iter().map(|b| i16::from_le_bytes(*b)));
                }
                check("cannot read from the sound device", (methods.release_buffer)(this, count))?;
            }
        }
    }
}

/// The format, and whether the samples are floating-point numbers, as they are
/// in practice whenever programs share a device.
unsafe fn describe(format: *const WAVEFORMATEX) -> Result<(SoundFormat, bool)> {
    let f = format.read_unaligned();
    let (tag, bits, size) = (f.wFormatTag, f.wBitsPerSample, f.cbSize);
    let kind = if tag == FORMAT_EXTENSIBLE && size >= 22 {
        format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned().SubFormat.data1
    } else {
        tag as u32
    };
    let float = match (kind, bits) {
        (FORMAT_FLOAT, 32) => true,
        (FORMAT_PCM, 16) => false,
        _ => bail!("the sound device uses an unknown format ({kind}, {bits} bits)"),
    };
    let format = SoundFormat { rate: f.nSamplesPerSec, channels: f.nChannels };
    ensure!(format.rate > 0 && format.channels > 0, "the sound device has no channels");
    Ok((format, float))
}
