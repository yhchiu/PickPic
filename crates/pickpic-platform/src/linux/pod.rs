//! The binary format in which PipeWire describes what a stream offers and accepts, as
//! far as pictures of the screen need it.

const INT: u32 = 4;
const ID: u32 = 3;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const OBJECT: u32 = 15;
const CHOICE: u32 = 19;

const CHOICE_RANGE: u32 = 1;
const CHOICE_ENUM: u32 = 3;
const CHOICE_FLAGS: u32 = 4;

const OBJECT_FORMAT: u32 = 0x40003;
const OBJECT_BUFFERS: u32 = 0x40004;
const OBJECT_META: u32 = 0x40005;

/// The kinds of parameters.
pub const ENUM_FORMAT: u32 = 3;
pub const FORMAT: u32 = 4;
const BUFFERS: u32 = 5;
const META: u32 = 6;

const MEDIA_TYPE: u32 = 1;
const MEDIA_SUBTYPE: u32 = 2;
const VIDEO_FORMAT: u32 = 0x20001;
const VIDEO_SIZE: u32 = 0x20003;
const VIDEO_FRAMERATE: u32 = 0x20004;
const VIDEO_MAX_FRAMERATE: u32 = 0x20005;
const VIDEO: u32 = 2;
const RAW: u32 = 1;

/// How the four bytes of a pixel are arranged. The last one is of no interest: a
/// recording has nothing behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Rgb,
    Bgr,
}

const RGBX: u32 = 7;
const BGRX: u32 = 8;
const RGBA: u32 = 11;
const BGRA: u32 = 12;

/// The arrangement of the pictures that will come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub layout: Layout,
    pub width: u32,
    pub height: u32,
}

/// One parameter. Everything in it is aligned to 8 bytes, and so has to be its start.
pub struct Pod(Vec<u64>);

impl Pod {
    fn new(kind: u32, id: u32, properties: &[(u32, Vec<u8>)]) -> Self {
        let mut body = [kind.to_ne_bytes(), id.to_ne_bytes()].concat();
        for (key, value) in properties {
            body.extend([key.to_ne_bytes(), 0u32.to_ne_bytes()].concat());
            body.extend(value);
            body.resize(body.len().next_multiple_of(8), 0);
        }
        let bytes = value(OBJECT, &body);
        Self(bytes.as_chunks::<8>().0.iter().map(|chunk| u64::from_ne_bytes(*chunk)).collect())
    }

    pub fn as_ptr(&self) -> *const u64 {
        self.0.as_ptr()
    }
}

fn value(kind: u32, body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32).to_ne_bytes(), &kind.to_ne_bytes(), body].concat()
}

fn numbers(numbers: &[u32]) -> Vec<u8> {
    numbers.iter().flat_map(|n| n.to_ne_bytes()).collect()
}

/// The first of the options is the one that is preferred.
fn choice(how: u32, kind: u32, options: &[&[u32]]) -> Vec<u8> {
    let size = options[0].len() as u32 * 4;
    value(CHOICE, &[numbers(&[how, 0, size, kind]), numbers(&options.concat())].concat())
}

/// Pictures per second.
fn rates(usual: u32, least: u32, most: u32) -> Vec<u8> {
    choice(CHOICE_RANGE, FRACTION, &[&[usual, 1], &[least, 1], &[most, 1]])
}

/// What we can take: any size, but no more pictures per second than are used.
pub fn accepted(rate: u32) -> Pod {
    Pod::new(
        OBJECT_FORMAT,
        ENUM_FORMAT,
        &[
            (MEDIA_TYPE, value(ID, &numbers(&[VIDEO]))),
            (MEDIA_SUBTYPE, value(ID, &numbers(&[RAW]))),
            (VIDEO_FORMAT, choice(CHOICE_ENUM, ID, &[&[BGRX], &[BGRX], &[BGRA], &[RGBX], &[RGBA]])),
            (VIDEO_SIZE, choice(CHOICE_RANGE, RECTANGLE, &[&[1920, 1080], &[1, 1], &[16384, 16384]])),
            // Pictures come when something changes, which is called a rate of zero.
            (VIDEO_FRAMERATE, rates(0, 0, 1000)),
            (VIDEO_MAX_FRAMERATE, rates(rate, 1, rate)),
        ],
    )
}

/// Asks for these kinds of memory, given as bits.
pub fn memory(kinds: u32) -> Pod {
    const DATA_TYPE: u32 = 6;
    Pod::new(OBJECT_BUFFERS, BUFFERS, &[(DATA_TYPE, choice(CHOICE_FLAGS, INT, &[&[kinds]]))])
}

/// Asks for this kind of information with every picture.
pub fn information(kind: u32, size: u32) -> Pod {
    const TYPE: u32 = 1;
    const SIZE: u32 = 2;
    Pod::new(OBJECT_META, META, &[(TYPE, value(ID, &numbers(&[kind]))), (SIZE, value(INT, &numbers(&[size])))])
}

fn number(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_ne_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

/// The value of a property. Of several options, the first one is meant.
fn property(object: &[u8], wanted: u32) -> Option<&[u8]> {
    // Behind the size and type of the object, and its own kind and id.
    let mut at = 16;
    loop {
        let (key, size, kind) = (number(object, at)?, number(object, at + 8)? as usize, number(object, at + 12)?);
        let value = object.get(at + 16..at + 16 + size)?;
        if key == wanted {
            return if kind == CHOICE { value.get(16..) } else { Some(value) };
        }
        at += 16 + size.next_multiple_of(8);
    }
}

/// The format that both sides agreed on, from a whole object.
pub fn format(object: &[u8]) -> Option<Format> {
    let layout = match number(property(object, VIDEO_FORMAT)?, 0)? {
        RGBX | RGBA => Layout::Rgb,
        BGRX | BGRA => Layout::Bgr,
        _ => return None,
    };
    let size = property(object, VIDEO_SIZE)?;
    Some(Format { layout, width: number(size, 0)?, height: number(size, 4)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Built by the official library, version 1.4.2.
    const ACCEPTED: &str = "180100000f0000000300040003000000010000000000000004000000030000000200000000000000020000000000000004000000030000000100000000000000010002000000000024000000130000000300000000000000040000000300000008000000080000000c000000070000000b00000000000000030002000000000028000000130000000100000000000000080000000a000000800700003804000001000000010000000040000000400000040002000000000028000000130000000100000000000000080000000b00000000000000010000000000000001000000e803000001000000050002000000000028000000130000000100000000000000080000000b0000000f0000000100000001000000010000000f00000001000000";
    const MEMORY: &str = "300000000f000000040004000500000006000000000000001400000013000000040000000000000004000000040000000600000000000000";
    const CROP: &str = "380000000f0000000500040006000000010000000000000004000000030000000200000000000000020000000000000004000000040000001000000000000000";
    const AGREED: &str = "980000000f0000000300040004000000010000000000000004000000030000000200000000000000020000000000000004000000030000000100000000000000010002000000000004000000030000000c000000000000000300020000000000080000000a00000000050000200300000400020000000000080000000b00000000000000010000000500020000000000080000000b0000003c00000001000000";

    fn hex(pod: &Pod) -> String {
        pod.0.iter().flat_map(|word| word.to_ne_bytes()).map(|byte| format!("{byte:02x}")).collect()
    }

    fn bytes(hex: &str) -> Vec<u8> {
        (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap()).collect()
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn parameters_are_like_those_of_the_official_library() {
        assert_eq!(hex(&accepted(15)), ACCEPTED);
        assert_eq!(hex(&memory(1 << 1 | 1 << 2)), MEMORY);
        assert_eq!(hex(&information(2, 16)), CROP);
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn understands_the_format_that_was_agreed_on() {
        let agreed = Format { layout: Layout::Bgr, width: 1280, height: 800 };
        assert_eq!(format(&bytes(AGREED)), Some(agreed));
        // The first of several options counts.
        assert_eq!(format(&bytes(ACCEPTED)), Some(Format { width: 1920, height: 1080, ..agreed }));
    }

    #[test]
    #[cfg(target_endian = "little")]
    fn broken_parameters_do_no_harm() {
        let whole = bytes(AGREED);
        for end in 0..whole.len() - 48 {
            assert_eq!(format(&whole[..end.min(100)]), None);
        }
        assert_eq!(format(&bytes(CROP)), None);
        let mut endless = whole.clone();
        endless[24..28].copy_from_slice(&u32::MAX.to_ne_bytes());
        assert_eq!(format(&endless), None);
    }
}
