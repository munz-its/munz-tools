// SPDX-License-Identifier: GPL-3.0-only
//! Windows DPAPI (CurrentUser): bindet ein Geheimnis an die Windows-Anmeldung des Nutzers.
//!
//! Der Tresor nutzt das für den Windows-Hello-Zugang (Slot v2). Der Schlüssel entsteht dort
//! aus der Hello-Signatur **und** einem Zufallswert, den DPAPI schützt. Mit einem
//! Quantenrechner ließe sich die RSA-Signatur aus dem öffentlichen Hello-Schlüssel
//! nachbauen. Den DPAPI-Wert bekommt ein Angreifer damit nicht. DPAPI arbeitet mit
//! symmetrischen Schlüsseln, die aus der Windows-Anmeldung stammen.

use zeroize::Zeroizing;

use crate::error::{AppError, AppResult};

/// Zusätzliche Bindung an Munz SSH: Andere Programme mit derselben Anmeldung
/// müssen diesen Wert kennen, um den Blob zu öffnen.
const ENTROPY: &[u8] = b"munz-ssh/v2/hello-dpapi";

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::{LocalFree, HLOCAL};
    use windows::Win32::Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    };

    fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
        CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
    }

    /// Kopiert das Ergebnis und gibt den Speicher von Windows frei.
    unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
        let v = if out.pbData.is_null() {
            Vec::new()
        } else {
            let s = unsafe { std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize) };
            let v = s.to_vec();
            // Klartext im Windows-Puffer vor dem Freigeben überschreiben
            zeroize::Zeroize::zeroize(s);
            v
        };
        if !out.pbData.is_null() {
            unsafe {
                let _ = LocalFree(Some(HLOCAL(out.pbData as *mut core::ffi::c_void)));
            }
        }
        Zeroizing::new(v)
    }

    pub fn protect(data: &[u8]) -> AppResult<Vec<u8>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptProtectData(&input, PCWSTR::null(), Some(&entropy as *const CRYPT_INTEGER_BLOB), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                .map_err(|e| AppError::Hello(crate::i18n::trf("rust.dpapi.fehler", &[("e", e.message().to_string())])))?;
            Ok(take(out).to_vec())
        }
    }

    pub fn unprotect(data: &[u8]) -> AppResult<Zeroizing<Vec<u8>>> {
        let input = blob(data);
        let entropy = blob(ENTROPY);
        let mut out = CRYPT_INTEGER_BLOB::default();
        unsafe {
            CryptUnprotectData(&input, None, Some(&entropy as *const CRYPT_INTEGER_BLOB), None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut out)
                .map_err(|e| AppError::Hello(crate::i18n::trf("rust.dpapi.fehler", &[("e", e.message().to_string())])))?;
            Ok(take(out))
        }
    }
}

/// Entwicklungs-Ersatz für Linux/macOS (wie der Hello-Ersatz). Nur zum Testen, nicht sicher.
#[cfg(not(windows))]
mod imp {
    use super::*;

    const MARK: &[u8] = b"dev-dpapi:";

    pub fn protect(data: &[u8]) -> AppResult<Vec<u8>> {
        let mut v = MARK.to_vec();
        v.extend(data.iter().zip(ENTROPY.iter().cycle()).map(|(a, b)| a ^ b));
        Ok(v)
    }

    pub fn unprotect(data: &[u8]) -> AppResult<Zeroizing<Vec<u8>>> {
        let body = data
            .strip_prefix(MARK)
            .ok_or_else(|| AppError::Hello(crate::i18n::trf("rust.dpapi.fehler", &[("e", "dev".into())])))?;
        Ok(Zeroizing::new(body.iter().zip(ENTROPY.iter().cycle()).map(|(a, b)| a ^ b).collect()))
    }
}

pub use imp::{protect, unprotect};

#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let secret = [42u8; 32];
        let blob = super::protect(&secret).unwrap();
        assert_ne!(&blob[..], &secret[..]);
        assert_eq!(&super::unprotect(&blob).unwrap()[..], &secret[..]);
        assert!(super::unprotect(b"kaputt").is_err());
    }
}
