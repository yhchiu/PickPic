//! Loads libraries when they are needed, so that PickPic also starts without them.

use anyhow::{ensure, Result};
use std::ffi::{c_void, CStr};

pub struct Handle(*mut c_void);

impl Handle {
    /// Never unloaded: these libraries keep threads and locks of their own.
    pub fn open(name: &CStr, missing: &str) -> Result<Self> {
        let handle = unsafe { libc::dlopen(name.as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL) };
        ensure!(!handle.is_null(), "{} is missing; {missing}", name.to_string_lossy());
        Ok(Self(handle))
    }

    /// Never null.
    pub fn symbol(&self, name: &CStr) -> Result<*mut c_void> {
        let symbol = unsafe { libc::dlsym(self.0, name.as_ptr()) };
        ensure!(!symbol.is_null(), "the library has no {}", name.to_string_lossy());
        Ok(symbol)
    }
}

/// Declares the `Library` of a module: its file, what to do if it is missing, how the
/// names of all its functions start, and those that are needed.
macro_rules! library {
    ($file:literal, $missing:literal, $prefix:literal: $($name:ident($($argument:ty),*) $(-> $result:ty)?;)*) => {
        struct Library {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
        }

        impl Library {
            fn load() -> anyhow::Result<Self> {
                let handle = $crate::imp::library::Handle::open($file, $missing)?;
                Ok(Self {
                    $($name: unsafe {
                        let name = concat!($prefix, stringify!($name), "\0").as_bytes();
                        let symbol = handle.symbol(std::ffi::CStr::from_bytes_with_nul_unchecked(name))?;
                        std::mem::transmute::<
                            *mut std::ffi::c_void,
                            unsafe extern "C" fn($($argument),*) $(-> $result)?,
                        >(symbol)
                    },)*
                })
            }
        }
    };
}
pub(super) use library;
