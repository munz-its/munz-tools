// SPDX-License-Identifier: GPL-3.0-only
use serde::Serialize;

use crate::i18n::{tr, trf};

/// Fehler, die an die Oberfläche gehen. Die Texte sind für den Nutzer gedacht.
#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("{}", tr("rust.error.locked"))]
    Locked,
    #[error("{}", tr("rust.error.not_initialized"))]
    NotInitialized,
    #[error("{}", tr("rust.error.already_initialized"))]
    AlreadyInitialized,
    #[error("{}", trf("rust.error.hello", &[("msg", .0.clone())]))]
    Hello(String),
    #[error("{}", tr("rust.error.wrong_recovery_key"))]
    WrongRecoveryKey,
    #[error("{}", tr("rust.error.corrupt"))]
    Corrupt,
    #[error("{}", trf("rust.error.not_found", &[("what", .0.clone())]))]
    NotFound(String),
    #[error("{0}")]
    Invalid(String),
    #[error("{}", trf("rust.error.io", &[("msg", .0.to_string())]))]
    Io(#[from] std::io::Error),
    #[error("{}", trf("rust.error.json", &[("msg", .0.to_string())]))]
    Json(#[from] serde_json::Error),
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type AppResult<T> = Result<T, AppError>;
