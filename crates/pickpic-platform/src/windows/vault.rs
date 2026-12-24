//! Passwords encrypted by Windows, so that only this user on this computer can
//! read them.

use super::last_error;
use anyhow::{ensure, Context as _, Result};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::LocalFree;
use windows_sys::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

/// One line for each: the encrypted password as hexadecimal digits, and for what
/// it is.
pub struct Vault(PathBuf);

fn blob(bytes: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: bytes.len() as u32, pbData: bytes.as_ptr().cast_mut() }
}

/// Copies what Windows has allocated, and frees it.
fn take(blob: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    // SAFETY: Windows returned a buffer of this length, which nothing else uses.
    unsafe {
        let bytes = std::slice::from_raw_parts(blob.pbData, blob.cbData as usize).to_vec();
        std::ptr::write_bytes(blob.pbData, 0, blob.cbData as usize);
        LocalFree(blob.pbData.cast());
        bytes
    }
}

fn protect(secret: &[u8]) -> Result<Vec<u8>> {
    let (input, mut output) = (blob(secret), blob(&[]));
    // SAFETY: Windows only reads `input`, and all other arguments are optional.
    let done =
        unsafe { CryptProtectData(&input, null(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output) };
    ensure!(done != 0, last_error("CryptProtectData"));
    Ok(take(output))
}

fn unprotect(encrypted: &[u8]) -> Result<Vec<u8>> {
    let (input, mut output) = (blob(encrypted), blob(&[]));
    // SAFETY: as above.
    let done = unsafe {
        CryptUnprotectData(&input, null_mut(), null(), null(), null(), CRYPTPROTECT_UI_FORBIDDEN, &mut output)
    };
    ensure!(done != 0, last_error("CryptUnprotectData"));
    Ok(take(output))
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    let digits: Option<Vec<u8>> = text.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect();
    digits.filter(|d| d.len() % 2 == 0).map(|d| d.chunks(2).map(|pair| pair[0] << 4 | pair[1]).collect())
}

impl Vault {
    pub fn new(dir: &Path) -> Self {
        Self(dir.join("passwords.txt"))
    }

    fn lines(&self) -> Result<Vec<String>> {
        match std::fs::read_to_string(&self.0) {
            Ok(text) => Ok(text.lines().map(str::to_owned).collect()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
            Err(e) => Err(e).with_context(|| format!("cannot read {}", self.0.display())),
        }
    }

    /// Without the line for `id`, and with a new one if there is any.
    fn replace(&self, id: &str, line: Option<String>) -> Result<()> {
        let before = self.lines()?;
        let others = before.iter().filter(|line| line.split_once(' ').is_none_or(|(_, other)| other != id));
        let lines: Vec<String> = others.cloned().chain(line).collect();
        if lines == before {
            return Ok(());
        }
        let text: String = lines.iter().map(|line| format!("{line}\r\n")).collect();
        pickpic_core::config::write_private(&self.0, text.as_bytes())
    }

    /// Windows never has to ask. A password from another computer or user counts
    /// as missing.
    pub fn find(&self, id: &str, _ask: bool) -> Result<Option<String>> {
        let lines = self.lines()?;
        let Some((digits, _)) = lines.iter().filter_map(|l| l.split_once(' ')).find(|(_, other)| *other == id) else {
            return Ok(None);
        };
        match unprotect(&from_hex(digits).context("the file with passwords is damaged")?) {
            Ok(secret) => Ok(Some(String::from_utf8(secret)?)),
            Err(e) => {
                log::warn!("a password cannot be read: {e:#}");
                Ok(None)
            }
        }
    }

    pub fn keep(&self, id: &str, secret: &str) -> Result<()> {
        let digits: String = protect(secret.as_bytes())?.iter().map(|byte| format!("{byte:02x}")).collect();
        self.replace(id, Some(format!("{digits} {id}")))
    }

    pub fn forget(&self, id: &str) -> Result<()> {
        self.replace(id, None)
    }
}
