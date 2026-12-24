//! One small FFI boundary. No plaintext fallback, machine-wide flag or UI.
//! Blobs are bound to this Windows account and to their purpose.
use crate::{Failure, Result};
use zeroize::Zeroizing;

#[cfg(windows)]
#[allow(unsafe_code)]
fn transform(input: &[u8], purpose: &str, encrypt: bool) -> Result<Zeroizing<Vec<u8>>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB as Blob, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData,
            CryptUnprotectData,
        },
    };
    use zeroize::Zeroize;
    fn bytes(value: &[u8]) -> Result<Blob> {
        Ok(Blob {
            cbData: value.len().try_into().map_err(|_| Failure::Capacity)?,
            pbData: value.as_ptr().cast_mut(),
        })
    }
    let source = bytes(input)?;
    let context = format!("SearchDBPad.Native.v1/{purpose}");
    let entropy = bytes(context.as_bytes())?;
    let mut out = Blob::default();
    // SAFETY: DPAPI reads both input buffers synchronously. Their owners stay
    // in scope. On success it allocates exactly cbData bytes via LocalAlloc.
    let ok = unsafe {
        if encrypt {
            CryptProtectData(
                &source,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &source,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        }
    };
    if ok == 0 || out.pbData.is_null() {
        return Err(Failure::Protection);
    }
    // SAFETY: exclusively owned DPAPI output, released once using LocalFree.
    let output = unsafe {
        let raw = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = Zeroizing::new(raw.to_vec());
        raw.zeroize();
        LocalFree(out.pbData.cast());
        copy
    };
    Ok(output)
}

#[cfg(not(windows))]
fn transform(_: &[u8], _: &str, _: bool) -> Result<Zeroizing<Vec<u8>>> {
    Err(Failure::Protection)
}

pub(crate) fn seal(input: &[u8], purpose: &str) -> Result<Zeroizing<Vec<u8>>> {
    transform(input, purpose, true)
}
pub(crate) fn open(input: &[u8], purpose: &str) -> Result<Zeroizing<Vec<u8>>> {
    transform(input, purpose, false)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn account_and_context_bound() {
        let text = b"synthetic-canary-12345";
        let sealed = seal(text, "test").unwrap();
        assert!(!sealed.windows(text.len()).any(|v| v == text));
        assert_eq!(open(&sealed, "test").unwrap().as_slice(), text);
        assert!(open(&sealed, "other").is_err());
        assert!(open(&sealed[..sealed.len() - 1], "test").is_err());
    }
}
