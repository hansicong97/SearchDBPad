//! Explicit connection-scoped X.509 trust. Accept exactly one PEM certificate.
//! No key, bundle, source filename, user certificate store or persisted override.
use crate::{Failure, Result};
use searchdbpad_transport::SessionRoot;
use std::path::Path;

pub struct Authority {
    pub fingerprint: String,
    pub root: SessionRoot,
}

impl Authority {
    pub fn load(endpoint: &str, path: &Path) -> Result<Self> {
        if !std::fs::symlink_metadata(path)?.is_file() {
            return Err(Failure::Invalid);
        }
        let source = crate::store::bounded(path, 65536)?;
        let content = body(&source).ok_or(Failure::Invalid)?;
        let (der, fingerprint) = decode(content).ok_or(Failure::Invalid)?;
        let root = SessionRoot::from_der(endpoint, &der).ok_or(Failure::Invalid)?;
        Ok(Self { fingerprint, root })
    }
}

fn body(data: &[u8]) -> Option<&[u8]> {
    let bytes = data
        .trim_ascii()
        .strip_prefix(b"-----BEGIN CERTIFICATE-----")?
        .strip_suffix(b"-----END CERTIFICATE-----")?
        .trim_ascii();
    if bytes.is_empty()
        || bytes
            .iter()
            .any(|c| !c.is_ascii_alphanumeric() && !b"+/=\r\n".contains(c))
    {
        return None;
    }
    let mut length = 0usize;
    let mut padding = 0;
    for &c in bytes {
        match c {
            b'\n' | b'\r' => continue,
            b'=' if padding < 2 => padding += 1,
            _ if padding != 0 => return None,
            _ => (),
        }
        length += 1;
    }
    length.is_multiple_of(4).then_some(bytes)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn decode(body: &[u8]) -> Option<(Vec<u8>, String)> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Security::Cryptography::{
        BCRYPT_SHA256_ALGORITHM, CRYPT_STRING_BASE64, CryptHashCertificate2, CryptStringToBinaryA,
    };
    let size = u32::try_from(body.len()).ok()?;
    let mut der = vec![0; body.len()];
    let mut len = size;
    let mut hash = [0u8; 32];
    let mut hash_len = hash.len() as u32;
    // SAFETY: buffers stay live for both synchronous calls, every input has
    // an explicit byte count, and each output capacity is supplied in bytes.
    unsafe {
        if CryptStringToBinaryA(
            body.as_ptr(),
            size,
            CRYPT_STRING_BASE64,
            der.as_mut_ptr(),
            &mut len,
            null_mut(),
            null_mut(),
        ) == 0
            || len == 0
            || len > size
        {
            return None;
        }
        der.truncate(len as usize);
        if CryptHashCertificate2(
            BCRYPT_SHA256_ALGORITHM,
            0,
            null(),
            der.as_ptr(),
            len,
            hash.as_mut_ptr(),
            &mut hash_len,
        ) == 0
            || hash_len != 32
        {
            return None;
        }
    }
    let fingerprint = hash.map(|b| format!("{b:02X}")).join(":");
    Some((der, fingerprint))
}

#[cfg(not(windows))]
fn decode(_: &[u8]) -> Option<(Vec<u8>, String)> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reject_keys_headers_and_duplicate_blocks() {
        let valid = "-----BEGIN CERTIFICATE-----\r\nQUJDRA==\r\n-----END CERTIFICATE-----\r\n";
        assert_eq!(body(valid.as_bytes()), Some(b"QUJDRA==".as_slice()));
        for invalid in [
            valid.repeat(2),
            valid.replace("CERTIFICATE", "PRIVATE KEY"),
            valid.replace("QUJDRA==", "AA=A"),
            valid.replace("QUJDRA==", "QUJ\0"),
            format!("text\n{valid}"),
            format!("{valid}-----BEGIN PRIVATE KEY-----"),
        ] {
            assert!(body(invalid.as_bytes()).is_none());
        }
        #[cfg(windows)]
        {
            let (bytes, fingerprint) = decode(body(valid.as_bytes()).unwrap()).unwrap();
            assert_eq!(bytes, b"ABCD");
            assert_eq!(
                fingerprint,
                "E1:2E:11:5A:CF:45:52:B2:56:8B:55:E9:3C:BD:39:39:4C:4E:F8:1C:82:44:7F:AF:C9:97:88:2A:02:D2:36:77"
            );
            assert!(SessionRoot::from_der("https://127.0.0.1", &bytes).is_none());
        }
    }
}
