// SPDX-License-Identifier: GPL-3.0-only
//! Zugangsdaten für Verbindungen, die bei Bedarf neu aufbauen (SFTP-Tabs, Tunnel).
//!
//! Beim Sperren des Tresors werden alle hier gehaltenen Passwörter und Keys gelöscht
//! (Befund M2 im Sicherheitscheck 1.0.0). Laufende Verbindungen bleiben bestehen. Ein
//! neuer Aufbau holt die Daten wieder aus dem Tresor und geht nur, wenn er entsperrt ist.

use std::sync::{Arc, Mutex, OnceLock, Weak};

use tauri::{AppHandle, Manager};

use crate::commands_p3::target_for;
use crate::ssh::Target;
use crate::state::AppState;

pub fn locked() -> String {
    crate::i18n::tr("rust.creds.locked")
}

pub struct Creds {
    cached: Mutex<Option<Target>>,
    source: Option<(AppHandle, String)>,
}

fn registry() -> &'static Mutex<Vec<Weak<Creds>>> {
    static R: OnceLock<Mutex<Vec<Weak<Creds>>>> = OnceLock::new();
    R.get_or_init(|| Mutex::new(Vec::new()))
}

impl Creds {
    /// Zugangsdaten eines Servers aus dem Tresor. Nach dem Sperren werden sie neu geladen.
    pub fn from_vault(app: &AppHandle, server_id: &str, target: Target) -> Arc<Self> {
        let c = Arc::new(Self { cached: Mutex::new(Some(target)), source: Some((app.clone(), server_id.to_string())) });
        let mut r = registry().lock().unwrap();
        r.retain(|w| w.strong_count() > 0);
        r.push(Arc::downgrade(&c));
        c
    }

    /// Feste Zugangsdaten ohne Tresor, nur für Tests.
    #[cfg(test)]
    pub fn fixed(target: Target) -> Arc<Self> {
        Arc::new(Self { cached: Mutex::new(Some(target)), source: None })
    }

    pub fn get(&self) -> Result<Target, String> {
        if let Some(t) = self.cached.lock().unwrap().as_ref() {
            return Ok(t.clone());
        }
        let (app, server_id) = self.source.as_ref().ok_or_else(locked)?;
        let state = app.state::<AppState>();
        let v = state.vault.lock().unwrap();
        let d = v.data().map_err(|_| locked())?;
        let (t, _) = target_for(d, server_id).map_err(|e| e.to_string())?;
        *self.cached.lock().unwrap() = Some(t.clone());
        Ok(t)
    }

    #[cfg(test)]
    pub fn forget_for_test(&self) {
        self.forget();
    }

    #[cfg(test)]
    pub fn restore_for_test(&self, t: Target) {
        *self.cached.lock().unwrap() = Some(t);
    }

    fn forget(&self) {
        // Drop von Target löscht Passwort und Key (Zeroizing)
        self.cached.lock().unwrap().take();
    }
}

/// Beim Sperren: alle zwischengespeicherten Zugangsdaten löschen.
pub fn forget_all() {
    let mut r = registry().lock().unwrap();
    r.retain(|w| match w.upgrade() {
        Some(c) => {
            c.forget();
            true
        }
        None => false,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ssh::Auth;
    use zeroize::Zeroizing;

    #[test]
    fn fixed_creds_are_returned() {
        let t = Target { host: "h".into(), port: 22, username: "u".into(), auth: Auth::Password(Zeroizing::new("pw".into())) };
        let c = Creds::fixed(t);
        assert_eq!(c.get().unwrap().host, "h");
        c.forget();
        assert_eq!(c.get().err().as_deref(), Some(locked().as_str()));
    }
}
