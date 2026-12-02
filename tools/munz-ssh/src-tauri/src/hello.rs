// SPDX-License-Identifier: GPL-3.0-only
//! Windows Hello über den KeyCredentialManager.
//!
//! Windows legt einen RSA-Schlüssel im TPM an. Der Schlüssel unterschreibt eine feste
//! Challenge nur nach Fingerabdruck, Gesicht oder PIN. RSA-PKCS#1-v1.5-Signaturen sind
//! deterministisch, deshalb ergibt dieselbe Challenge immer dieselbe Signatur. Aus der
//! Signatur leitet der Tresor seinen Entsperr-Schlüssel ab.

use crate::error::{AppError, AppResult};

/// Bleibt trotz Umbenennung in Munz SSH, sonst findet Windows Hello den vorhandenen Schlüssel nicht.
pub const CREDENTIAL_NAME: &str = "de.munzits.sshtool.vault";

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::{w, Array, HSTRING, PCWSTR};
    use windows::Security::Credentials::{
        KeyCredential, KeyCredentialCreationOption, KeyCredentialManager, KeyCredentialStatus,
    };
    use windows::Security::Cryptography::CryptographicBuffer;
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};

    impl From<windows::core::Error> for AppError {
        fn from(e: windows::core::Error) -> Self {
            AppError::Hello(e.message().to_string())
        }
    }

    fn status_text(s: KeyCredentialStatus) -> String {
        match s {
            KeyCredentialStatus::UserCanceled => crate::i18n::tr("rust.hello.vorgang_abgebrochen"),
            KeyCredentialStatus::NotFound => {
                crate::i18n::tr("rust.hello.kein_windows_hello_schluessel_gefunden")
            }
            KeyCredentialStatus::UserPrefersPassword => crate::i18n::tr("rust.hello.windows_hello_wurde_abgelehnt"),
            KeyCredentialStatus::SecurityDeviceLocked => {
                crate::i18n::tr("rust.hello.das_sicherheitsgeraet_ist_gesperrt_warte")
            }
            KeyCredentialStatus::CredentialAlreadyExists => crate::i18n::tr("rust.hello.der_schluessel_existiert_bereits"),
            _ => crate::i18n::tr("rust.hello.unbekannter_fehler"),
        }
    }

    /// Der Hello-Dialog öffnet sich bei Desktop-Apps manchmal hinter dem Fenster.
    /// Dieser Helfer holt ihn nach vorne, sobald er auftaucht.
    fn bring_prompt_to_front() {
        std::thread::spawn(|| {
            for _ in 0..60 {
                unsafe {
                    if let Ok(h) = FindWindowW(w!("Credential Dialog Xaml Host"), PCWSTR::null()) {
                        if !h.is_invalid() {
                            let _ = SetForegroundWindow(h);
                            return;
                        }
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
        });
    }

    fn sign_with(cred: &KeyCredential, challenge: &[u8]) -> AppResult<Vec<u8>> {
        let buf = CryptographicBuffer::CreateFromByteArray(challenge)?;
        bring_prompt_to_front();
        let res = cred.RequestSignAsync(&buf)?.join()?;
        let st = res.Status()?;
        if st != KeyCredentialStatus::Success {
            return Err(AppError::Hello(status_text(st)));
        }
        let out = res.Result()?;
        let mut arr = Array::<u8>::new();
        CryptographicBuffer::CopyToByteArray(&out, &mut arr)?;
        Ok(arr.to_vec())
    }

    pub fn is_supported() -> bool {
        KeyCredentialManager::IsSupportedAsync()
            .and_then(|op| op.join())
            .unwrap_or(false)
    }

    pub fn create_and_sign(name: &str, challenge: &[u8]) -> AppResult<Vec<u8>> {
        bring_prompt_to_front();
        let res = KeyCredentialManager::RequestCreateAsync(
            &HSTRING::from(name),
            KeyCredentialCreationOption::ReplaceExisting,
        )?
        .join()?;
        let st = res.Status()?;
        if st != KeyCredentialStatus::Success {
            return Err(AppError::Hello(status_text(st)));
        }
        let cred = res.Credential()?;
        sign_with(&cred, challenge)
    }

    pub fn sign(name: &str, challenge: &[u8]) -> AppResult<Vec<u8>> {
        let res = KeyCredentialManager::OpenAsync(&HSTRING::from(name))?.join()?;
        let st = res.Status()?;
        if st != KeyCredentialStatus::Success {
            return Err(AppError::Hello(status_text(st)));
        }
        let cred = res.Credential()?;
        sign_with(&cred, challenge)
    }
}

/// Entwicklungs-Ersatz für Linux/macOS. Nur zum Testen, nicht sicher.
#[cfg(not(windows))]
mod imp {
    use super::*;
    use sha2::{Digest, Sha256};

    pub fn is_supported() -> bool {
        true
    }
    pub fn create_and_sign(name: &str, challenge: &[u8]) -> AppResult<Vec<u8>> {
        sign(name, challenge)
    }
    pub fn sign(name: &str, challenge: &[u8]) -> AppResult<Vec<u8>> {
        if std::env::var("MUNZ_DEV_HELLO_FAIL").is_ok() {
            return Err(AppError::Hello(crate::i18n::tr("rust.hello.vorgang_abgebrochen")));
        }
        let mut h = Sha256::new();
        h.update(b"dev-hello");
        h.update(name.as_bytes());
        h.update(challenge);
        Ok(h.finalize().to_vec())
    }
}

pub use imp::{create_and_sign, is_supported, sign};
