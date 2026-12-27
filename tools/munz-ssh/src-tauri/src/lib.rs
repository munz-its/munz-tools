// SPDX-License-Identifier: GPL-3.0-only

// Befund F-17: Unter Linux und macOS gibt es für Windows Hello und DPAPI nur Ersatz zum Testen,
// der Geheimnisse nicht schützt. Ein Release-Build für diese Systeme darf deshalb nicht entstehen.
// Tests und Entwicklung (Debug-Build, auch die E2E-Tests unter Linux) bleiben möglich.
#[cfg(all(not(windows), not(debug_assertions)))]
compile_error!("Munz SSH: Release-Builds nur für Windows. Hello- und DPAPI-Ersatz auf anderen Systemen ist nicht sicher.");
mod commands;
mod i18n;
mod logging;
mod updater;
mod commands_p3;
mod commands_sftp;
mod creds;
mod dpapi;
mod edit;
mod effects;
mod error;
mod exec;
mod export;
mod group;
mod hello;
mod localfs;
mod migrate;
mod monitor;
mod pqc;
mod session;
mod settings;
mod safename;
mod import;
mod sftp;
mod ssh;
mod state;
mod sync;
mod termlog;
mod transfer;
mod tunnel;
#[cfg(test)]
mod tests_sftp;
#[cfg(test)]
mod tests_netsim;
#[cfg(test)]
mod tests_sync;
#[cfg(test)]
mod tests_export;
mod vault;
#[cfg(windows)]
mod winlock;

use tauri::{Emitter, Manager};

/// Anzahl laufender Verbindungen, Tunnel und Syncs, meldet die Oberfläche.
pub static BUSY: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Gesetzt, sobald die Oberfläche das Beenden bestätigt hat.
pub static QUITTING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .on_window_event(|window, event| {
            // Schließen: Läuft noch etwas und ist die Abfrage an, entscheidet die Oberfläche
            // (Einstellungen → Windows). Sie beendet danach mit app_quit.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let ask = window
                    .try_state::<state::AppState>()
                    .map(|s| s.settings.lock().unwrap().confirm_quit)
                    .unwrap_or(false);
                let busy = BUSY.load(std::sync::atomic::Ordering::SeqCst) > 0;
                if ask && busy && !QUITTING.load(std::sync::atomic::Ordering::SeqCst) {
                    api.prevent_close();
                    let _ = window.emit("munz-close-requested", ());
                }
            }
        })
        .setup(|app| {
            edit::cleanup_all();
            let dir = app.path().app_data_dir()?;
            logging::init(&dir);
            log::info!("Munz SSH {} gestartet", env!("CARGO_PKG_VERSION"));
            migrate::from_old_id(&dir);
            let vault = vault::Vault::load(&dir)?;
            let settings = settings::Settings::load(&dir);
            i18n::set_language(&settings.language);
            log::info!("Sprache {}", i18n::current());
            // Alter Startmenü-Eintrag aus 1.0.0 (nur wenn er nicht auf die installierte App zeigt)
            updater::cleanup_legacy_startmenu(&dir);
            app.manage(state::AppState::new(dir, vault, settings));
            state::spawn_watchers(app.handle().clone());
            // Sicherheitsnetz: Das Fenster erscheint normalerweise, sobald die Oberfläche
            // ihr erstes Bild gemalt hat. Klappt das nicht, nach 3 Sekunden trotzdem zeigen.
            let h2 = app.handle().clone();
            std::thread::spawn(move || {
                std::thread::sleep(std::time::Duration::from_secs(3));
                if let Some(w) = h2.get_webview_window("main") {
                    if !w.is_visible().unwrap_or(true) {
                        let _ = w.show();
                    }
                }
            });
            // Windows-Hello-Prüfung früh im Hintergrund, damit der erste Statusabruf nicht wartet
            let h = app.handle().clone();
            std::thread::spawn(move || {
                let v = hello::is_supported();
                let _ = h.state::<state::AppState>().hello_supported.set(v);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            effects::window_effect,
            commands_p3::ssh_log_start,
            commands_p3::ssh_log_stop,
            commands_p3::log_dir_get,
            commands_p3::snippet_save,
            commands_p3::snippet_delete,
            commands_p3::snippet_remember,
            exec::exec_run,
            monitor::monitor_start,
            monitor::monitor_stop,
            monitor::monitor_action,
            monitor::monitor_logs,
            tunnel::tunnel_start,
            tunnel::tunnel_stop,
            tunnel::tunnel_active,
            sync::sync_defaults,
            sync::sync_save,
            sync::sync_delete,
            sync::sync_run,
            sync::sync_cancel,
            sync::sync_resolve,
            sync::sync_status,
            export::export_counts,
            export::export_write,
            export::import_preview,
            export::import_apply,
            export::import_discard,
            exec::exec_cancel,
            commands::vault_status,
            commands::vault_setup,
            commands::vault_unlock_hello,
            commands::vault_unlock_recovery,
            commands::vault_rebind_hello,
            commands::vault_rotate_recovery,
            commands::recovery_key_save,
            commands::vault_lock,
            commands::activity_ping,
            commands::library_get,
            commands::server_save,
            commands::server_delete,
            commands::server_favorite,
            commands::server_duplicate,
            commands::group_save,
            commands::group_delete,
            commands::tag_save,
            commands::tag_delete,
            commands::key_read_file,
            commands::key_import,
            commands::key_rename,
            commands::key_delete,
            commands::known_host_delete,
            commands::kex_hosts,
            commands::pqc_warning_ack,
            commands::ssh_connect,
            commands::ssh_write,
            commands::ssh_resize,
            commands::ssh_close,
            commands::hostkey_decide,
            commands::settings_get,
            commands::settings_save,
            commands::logs_open,
            commands::app_quit,
            commands::set_busy,
            commands::log_write,
            commands::app_info,
            crate::import::session::migrate_begin,
            crate::import::session::migrate_add_file,
            crate::import::session::migrate_unlock,
            crate::import::session::migrate_apply,
            crate::import::session::migrate_cancel,
            commands::activity_add,
            commands::startup_ms,
            commands_sftp::sftp_open,
            commands_sftp::sftp_close,
            commands_sftp::sftp_list,
            commands_sftp::sftp_mkdir,
            commands_sftp::sftp_touch,
            commands_sftp::sftp_rename,
            commands_sftp::sftp_delete,
            commands_sftp::sftp_chmod,
            commands_sftp::local_list,
            commands_sftp::local_places,
            commands_sftp::local_is_dir,
            commands_sftp::local_mkdir,
            commands_sftp::local_touch,
            commands_sftp::local_rename,
            commands_sftp::local_delete,
            commands_sftp::transfer_plan,
            commands_sftp::transfer_commit,
            commands_sftp::transfer_discard,
            commands_sftp::transfer_cancel,
            commands_sftp::transfer_clear,
            commands_sftp::transfer_busy,
            commands_sftp::sftp_edit,
            commands_sftp::edit_decide,
            commands_sftp::vscode_detect,
        ])
        .build(tauri::generate_context!())
        .expect("Fehler beim Start der Anwendung")
        .run(|_app, event| {
            // Temp-Kopien aus der VS-Code-Bearbeitung beim Beenden löschen
            if let tauri::RunEvent::Exit = event {
                edit::cleanup_all();
            }
        });
}
