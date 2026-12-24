//! Checksums of files, to tell whether a download is complete and genuine.

use anyhow::{ensure, Context as _, Result};
use md5::{Digest as _, Md5};
use ring::digest;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Crc32,
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Kind {
    pub const ALL: [Kind; 5] = [Kind::Crc32, Kind::Md5, Kind::Sha1, Kind::Sha256, Kind::Sha512];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Crc32 => "CRC-32",
            Kind::Md5 => "MD5",
            Kind::Sha1 => "SHA-1",
            Kind::Sha256 => "SHA-256",
            Kind::Sha512 => "SHA-512",
        }
    }

    /// Number of hexadecimal digits.
    fn digits(self) -> usize {
        match self {
            Kind::Crc32 => 8,
            Kind::Md5 => 32,
            Kind::Sha1 => 40,
            Kind::Sha256 => 64,
            Kind::Sha512 => 128,
        }
    }
}

enum Sum {
    Crc32(crc32fast::Hasher),
    Md5(Md5),
    Sha(digest::Context),
}

impl Sum {
    fn new(kind: Kind) -> Self {
        match kind {
            Kind::Crc32 => Sum::Crc32(crc32fast::Hasher::new()),
            Kind::Md5 => Sum::Md5(Md5::new()),
            Kind::Sha1 => Sum::Sha(digest::Context::new(&digest::SHA1_FOR_LEGACY_USE_ONLY)),
            Kind::Sha256 => Sum::Sha(digest::Context::new(&digest::SHA256)),
            Kind::Sha512 => Sum::Sha(digest::Context::new(&digest::SHA512)),
        }
    }

    fn update(&mut self, bytes: &[u8]) {
        match self {
            Sum::Crc32(sum) => sum.update(bytes),
            Sum::Md5(sum) => sum.update(bytes),
            Sum::Sha(sum) => sum.update(bytes),
        }
    }

    fn finish(self) -> String {
        match self {
            Sum::Crc32(sum) => hex(&sum.finalize().to_be_bytes()),
            Sum::Md5(sum) => hex(&sum.finalize()),
            Sum::Sha(sum) => hex(sum.finish().as_ref()),
        }
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

/// How far the work on a file is, and a way to end it early.
#[derive(Default)]
pub struct Progress {
    done: AtomicU64,
    size: AtomicU64,
    stopped: AtomicBool,
}

impl Progress {
    /// From 0 to 1.
    pub fn share(&self) -> f32 {
        let size = self.size.load(Ordering::Relaxed).max(1);
        (self.done.load(Ordering::Relaxed) as f64 / size as f64).min(1.0) as f32
    }

    pub fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checksums {
    pub size: u64,
    /// In lower case, in the order of [`Kind::ALL`].
    pub values: Vec<(Kind, String)>,
}

/// What a comparison with an expected checksum says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Same(Kind),
    Different(Kind),
    /// There is no checksum in this text.
    Unclear,
}

const BLOCK: u64 = 1 << 20;

impl Checksums {
    /// Reads the file once and works on all kinds at the same time.
    pub fn of_file(path: &Path, progress: &Progress) -> Result<Self> {
        let name = || format!("cannot read {}", path.display());
        let mut file = File::open(path).with_context(name)?;
        progress.size.store(file.metadata().with_context(name)?.len(), Ordering::Relaxed);
        let mut size = 0;
        let values = std::thread::scope(|scope| {
            let workers = Kind::ALL.map(|kind| {
                let (sender, blocks) = sync_channel::<Arc<Vec<u8>>>(4);
                let work = move || {
                    let mut sum = Sum::new(kind);
                    blocks.into_iter().for_each(|block| sum.update(&block));
                    (kind, sum.finish())
                };
                (sender, scope.spawn(work))
            });
            loop {
                ensure!(!progress.stopped.load(Ordering::Relaxed), "stopped");
                let mut block = Vec::with_capacity(BLOCK as usize);
                (&mut file).take(BLOCK).read_to_end(&mut block).with_context(name)?;
                if block.is_empty() {
                    break;
                }
                size += block.len() as u64;
                let block = Arc::new(block);
                // Fails only if a worker panicked, which joining it reports.
                workers.iter().for_each(|(sender, _)| drop(sender.send(block.clone())));
                progress.done.store(size, Ordering::Relaxed);
            }
            let finish = |(sender, worker): (_, std::thread::ScopedJoinHandle<(Kind, String)>)| {
                drop(sender);
                worker.join().map_err(|_| anyhow::anyhow!("a thread failed"))
            };
            workers.into_iter().map(finish).collect::<Result<Vec<_>>>()
        })?;
        Ok(Self { size, values })
    }

    pub fn get(&self, kind: Kind) -> &str {
        self.values.iter().find(|(k, _)| *k == kind).map_or("", |(_, value)| value)
    }

    /// Compares with a checksum as web pages and files with checksums show them,
    /// perhaps with the name of the file or among those of others.
    pub fn compare(&self, expected: &str) -> Verdict {
        let mut different = None;
        for word in expected.split(|c: char| !c.is_ascii_alphanumeric()) {
            let hexadecimal = word.bytes().all(|b| b.is_ascii_hexdigit());
            let Some(kind) = Kind::ALL.into_iter().find(|kind| hexadecimal && kind.digits() == word.len()) else {
                continue;
            };
            if word.eq_ignore_ascii_case(self.get(kind)) {
                return Verdict::Same(kind);
            }
            // The longest one, as short ones may be a date in a name.
            if different.is_none_or(|other: Kind| other.digits() < kind.digits()) {
                different = Some(kind);
            }
        }
        different.map_or(Verdict::Unclear, Verdict::Different)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums(bytes: &[u8]) -> Checksums {
        let file = tempfile::NamedTempFile::new().unwrap();
        std::fs::write(file.path(), bytes).unwrap();
        let progress = Progress::default();
        let sums = Checksums::of_file(file.path(), &progress).unwrap();
        assert_eq!(sums.size, bytes.len() as u64);
        assert!(bytes.is_empty() || progress.share() == 1.0);
        sums
    }

    /// The values are those of the programs in coreutils, and of gzip.
    #[test]
    fn values_are_those_of_other_programs() {
        let abc = sums(b"abc");
        assert_eq!(abc.get(Kind::Crc32), "352441c2");
        assert_eq!(abc.get(Kind::Md5), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(abc.get(Kind::Sha1), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(abc.get(Kind::Sha256), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(abc.get(Kind::Sha512).starts_with("ddaf35a193617abacc417349ae204131"));
        assert_eq!(sums(b"").get(Kind::Md5), "d41d8cd98f00b204e9800998ecf8427e");
        for (kind, value) in &abc.values {
            assert_eq!(value.len(), kind.digits());
        }
    }

    #[test]
    fn files_of_several_blocks_are_read_completely() {
        let bytes: Vec<u8> = (0..5 * BLOCK as usize / 2).map(|i| (i % 251) as u8).collect();
        let expected = hex(digest::digest(&digest::SHA256, &bytes).as_ref());
        assert_eq!(sums(&bytes).get(Kind::Sha256), expected);
    }

    #[test]
    fn finds_the_checksum_in_what_was_pasted() {
        let abc = sums(b"abc");
        let (md5, sha256) = (abc.get(Kind::Md5), abc.get(Kind::Sha256));
        for text in [
            sha256.to_owned(),
            format!("  {}\n", sha256.to_uppercase()),
            format!("{sha256}  abc-20261224.txt"),
            format!("SHA256 (abc.txt) = {sha256}"),
            format!("{}  other.txt\n{sha256} *abc.txt\n", "0".repeat(64)),
        ] {
            assert_eq!(abc.compare(&text), Verdict::Same(Kind::Sha256), "{text}");
        }
        assert_eq!(abc.compare(md5), Verdict::Same(Kind::Md5));
        let wrong = format!("{}  backup-20261224.zip", "1".repeat(64));
        assert_eq!(abc.compare(&wrong), Verdict::Different(Kind::Sha256));
        assert_eq!(abc.compare("352441c3"), Verdict::Different(Kind::Crc32));
        for text in ["", "abc", &sha256[1..], &"z".repeat(64)] {
            assert_eq!(abc.compare(text), Verdict::Unclear, "{text}");
        }
    }

    #[test]
    fn can_be_stopped_and_explains_what_is_wrong() {
        let progress = Progress::default();
        progress.stop();
        let file = tempfile::NamedTempFile::new().unwrap();
        assert!(Checksums::of_file(file.path(), &progress).is_err());
        let error = Checksums::of_file(Path::new("/missing/file"), &Progress::default()).unwrap_err();
        assert!(format!("{error:#}").contains("/missing/file"));
    }
}
