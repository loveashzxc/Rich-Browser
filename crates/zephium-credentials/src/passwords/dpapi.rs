//! Current-user protection for secrets owned by this browser only.
use super::StoreError;
use std::ptr::{null, null_mut};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};
use zeroize::{Zeroize, Zeroizing};

const MAX_PROTECTED_BYTES: usize = 8192;
const MAX_INPUT_BYTES: usize = 8192;

struct Output {
    blob: CRYPT_INTEGER_BLOB,
    plaintext: bool,
}

impl Output {
    fn new(plaintext: bool) -> Self {
        Self {
            blob: CRYPT_INTEGER_BLOB {
                cbData: 0,
                pbData: null_mut(),
            },
            plaintext,
        }
    }

    fn bounded_bytes(&self) -> Result<&[u8], StoreError> {
        let len = self.blob.cbData as usize;
        if self.blob.pbData.is_null() || len == 0 || len > MAX_PROTECTED_BYTES {
            return Err(StoreError::Protection);
        }
        // SAFETY: successful DPAPI output owns an allocation of exactly
        // cbData bytes. Output keeps that allocation live until drop.
        Ok(unsafe { std::slice::from_raw_parts(self.blob.pbData, len) })
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        if self.blob.pbData.is_null() {
            return;
        }
        // SAFETY: DPAPI returned this sole-owned LocalAlloc buffer. Wipe
        // plaintext before releasing the allocation exactly once.
        unsafe {
            if self.plaintext && self.blob.cbData != 0 {
                std::slice::from_raw_parts_mut(self.blob.pbData, self.blob.cbData as usize)
                    .zeroize();
            }
            LocalFree(self.blob.pbData.cast());
        }
    }
}

fn input(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, StoreError> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT_BYTES {
        return Err(StoreError::Invalid);
    }
    Ok(CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

pub(super) fn seal(secret: &[u8], scope: &[u8]) -> Result<Vec<u8>, StoreError> {
    let source = input(secret)?;
    let entropy = input(scope)?;
    let mut out = Output::new(false);
    // SAFETY: input and entropy borrow live bounded buffers for this
    // synchronous call. The API only reads those buffers. No machine-wide
    // flag is set; no UI or caller-provided prompt is allowed.
    let result = unsafe {
        CryptProtectData(
            &source,
            null(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out.blob,
        )
    };
    if result == 0 {
        return Err(StoreError::Protection);
    }
    Ok(out.bounded_bytes()?.to_vec())
}

pub(super) fn unseal(protected: &[u8], scope: &[u8]) -> Result<Zeroizing<Vec<u8>>, StoreError> {
    let source = input(protected)?;
    let entropy = input(scope)?;
    let mut out = Output::new(true);
    // SAFETY: matching entropy is bound to the exact profile and record.
    // The input buffers are live and read-only; Output owns the result.
    let result = unsafe {
        CryptUnprotectData(
            &source,
            null_mut(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out.blob,
        )
    };
    if result == 0 {
        return Err(StoreError::Protection);
    }
    Ok(Zeroizing::new(out.bounded_bytes()?.to_vec()))
}
