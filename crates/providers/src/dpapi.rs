//! Windows DPAPI secret protection for API keys and credentials.
//!
//! Uses `CryptProtectData` and `CryptUnprotectData` from `crypt32.dll` via raw
//! FFI (no `windows-sys` dependency required) with `CRYPTPROTECT_UI_FORBIDDEN`
//! so headless services and CLI tools never trigger interactive prompts.
//!
//! On non-Windows targets, a compile-safe fallback is provided that returns an
//! explicit unsupported-platform error rather than silently downgrading to
//! plaintext storage.

use anyhow::Result;

/// Encrypts `plaintext` for the current Windows user using DPAPI and returns a
/// lowercase hex-encoded ciphertext blob.
pub fn protect_secret(plaintext: &str) -> Result<String> {
    imp::protect_secret(plaintext)
}

/// Decrypts a hex-encoded DPAPI blob previously produced by [`protect_secret`]
/// and returns the original UTF-8 plaintext secret.
pub fn unprotect_secret(hex_blob: &str) -> Result<String> {
    imp::unprotect_secret(hex_blob)
}

#[cfg(windows)]
mod imp {
    use std::ffi::c_void;
    use std::ptr;

    use anyhow::{bail, Context, Result};

    const CRYPTPROTECT_UI_FORBIDDEN: u32 = 0x1;

    #[repr(C)]
    struct DataBlob {
        cb_data: u32,
        pb_data: *mut u8,
    }

    #[link(name = "crypt32")]
    extern "system" {
        fn CryptProtectData(
            p_data_in: *mut DataBlob,
            sz_data_descr: *const u16,
            p_optional_entropy: *mut DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;

        fn CryptUnprotectData(
            p_data_in: *mut DataBlob,
            ppsz_data_descr: *mut *mut u16,
            p_optional_entropy: *mut DataBlob,
            pv_reserved: *mut c_void,
            p_prompt_struct: *mut c_void,
            dw_flags: u32,
            p_data_out: *mut DataBlob,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LocalFree(h_mem: *mut c_void) -> *mut c_void;
        fn GetLastError() -> u32;
    }

    struct LocalAllocGuard {
        ptr: *mut u8,
        len: usize,
        zeroize: bool,
    }

    impl LocalAllocGuard {
        fn new(ptr: *mut u8, len: usize, zeroize: bool) -> Self {
            Self { ptr, len, zeroize }
        }
    }

    impl Drop for LocalAllocGuard {
        fn drop(&mut self) {
            if self.ptr.is_null() {
                return;
            }
            if self.zeroize && self.len > 0 {
                for i in 0..self.len {
                    unsafe { ptr::write_volatile(self.ptr.add(i), 0) };
                }
            }
            unsafe {
                LocalFree(self.ptr.cast::<c_void>());
            }
        }
    }

    fn last_os_error() -> std::io::Error {
        let code = unsafe { GetLastError() };
        std::io::Error::from_raw_os_error(code as i32)
    }

    pub fn protect_secret(plaintext: &str) -> Result<String> {
        let bytes = plaintext.as_bytes();
        let cb_data = u32::try_from(bytes.len())
            .context("plaintext exceeds maximum DPAPI input length (u32::MAX)")?;

        let mut data_in = DataBlob {
            cb_data,
            pb_data: if bytes.is_empty() {
                ptr::null_mut()
            } else {
                bytes.as_ptr().cast_mut()
            },
        };
        let mut data_out = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptProtectData(
                &mut data_in,
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        };

        if ok == 0 {
            return Err(last_os_error()).context("CryptProtectData failed");
        }

        let _guard = LocalAllocGuard::new(data_out.pb_data, data_out.cb_data as usize, false);

        if data_out.cb_data == 0 || data_out.pb_data.is_null() {
            bail!("CryptProtectData succeeded but returned an empty buffer");
        }

        let encrypted = unsafe {
            std::slice::from_raw_parts(data_out.pb_data, data_out.cb_data as usize)
        };

        Ok(hex::encode(encrypted))
    }

    pub fn unprotect_secret(hex_blob: &str) -> Result<String> {
        let mut encrypted =
            hex::decode(hex_blob.trim()).context("invalid hex-encoded DPAPI blob")?;

        if encrypted.is_empty() {
            bail!("DPAPI blob is empty");
        }

        let cb_data = u32::try_from(encrypted.len())
            .context("DPAPI blob exceeds maximum length (u32::MAX)")?;

        let mut data_in = DataBlob {
            cb_data,
            pb_data: encrypted.as_mut_ptr(),
        };
        let mut data_out = DataBlob {
            cb_data: 0,
            pb_data: ptr::null_mut(),
        };

        let ok = unsafe {
            CryptUnprotectData(
                &mut data_in,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut data_out,
            )
        };

        if ok == 0 {
            return Err(last_os_error()).context("CryptUnprotectData failed");
        }

        let _guard = LocalAllocGuard::new(data_out.pb_data, data_out.cb_data as usize, true);

        if data_out.cb_data == 0 || data_out.pb_data.is_null() {
            return Ok(String::new());
        }

        let plaintext_bytes = unsafe {
            std::slice::from_raw_parts(data_out.pb_data, data_out.cb_data as usize)
        };

        let plaintext = String::from_utf8(plaintext_bytes.to_vec())
            .context("decrypted DPAPI secret is not valid UTF-8")?;

        Ok(plaintext)
    }
}

#[cfg(not(windows))]
mod imp {
    use anyhow::{bail, Result};

    pub fn protect_secret(_plaintext: &str) -> Result<String> {
        bail!("Windows DPAPI is only supported on Windows targets")
    }

    pub fn unprotect_secret(_hex_blob: &str) -> Result<String> {
        bail!("Windows DPAPI is only supported on Windows targets")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn round_trip_api_key() {
        let secret = "sk-proj-test-key-1234567890-αβγ";
        let protected = protect_secret(secret).expect("protect_secret should succeed");
        assert_ne!(protected, secret);
        assert!(protected.chars().all(|c| c.is_ascii_hexdigit()));

        let unprotected = unprotect_secret(&protected).expect("unprotect_secret should succeed");
        assert_eq!(unprotected, secret);
    }

    #[cfg(not(windows))]
    #[test]
    fn non_windows_fallback_returns_error() {
        assert!(protect_secret("sk-test").is_err());
        assert!(unprotect_secret("deadbeef").is_err());
    }
}
