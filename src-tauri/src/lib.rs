#[cfg(all(feature = "native-acceptance", not(debug_assertions)))]
compile_error!("native-acceptance is debug-only and must never be included in a release binary");

mod autostart;
mod commands;
mod discovery;
mod error;
mod executor;
mod manifest;
mod models;
mod path_security;
mod persistence;
mod state;
mod tray;

use tauri::{Manager, WindowEvent};

use crate::state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_single_instance::init(
            |app, _arguments, _cwd| {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            },
        ));

    // Local qualification adds tauri-plugin-wdio-webdriver as an optional
    // dependency bound to this feature. Normal/default builds never register it.
    #[cfg(feature = "native-acceptance")]
    let builder = builder.plugin(tauri_plugin_wdio_webdriver::init());

    let builder = builder.setup(|app| {
        let data_dir = app.path().app_local_data_dir()?;
        let state = AppState::load(data_dir)?;
        reconcile_startup_state(&state)?;
        app.manage(state);
        tray::setup_tray(app)?;

        if let Some(window) = app.get_webview_window("main") {
            let app_handle = app.handle().clone();
            window.on_window_event(move |event| {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    let state = app_handle.state::<AppState>();
                    let minimize_to_tray =
                        state.persisted.blocking_read().settings.minimize_to_tray;
                    if minimize_to_tray {
                        api.prevent_close();
                        if let Some(window) = app_handle.get_webview_window("main") {
                            let _ = window.hide();
                        }
                    }
                }
            });
        }
        Ok(())
    });

    #[cfg(not(feature = "native-acceptance"))]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::get_snapshot,
        commands::add_project,
        commands::remove_project,
        commands::select_project,
        commands::pin_project,
        commands::inspect_manifest,
        commands::approve_manifest,
        commands::generate_manifest,
        commands::run_action,
        commands::cancel_run,
        commands::stop_service,
        commands::set_paused,
        commands::set_start_at_login,
        commands::update_settings,
        commands::clear_run_history,
        commands::reveal_path,
    ]);

    #[cfg(feature = "native-acceptance")]
    let builder = builder.invoke_handler(tauri::generate_handler![
        commands::get_snapshot,
        commands::add_project,
        commands::remove_project,
        commands::select_project,
        commands::pin_project,
        commands::inspect_manifest,
        commands::approve_manifest,
        commands::generate_manifest,
        commands::run_action,
        commands::cancel_run,
        commands::stop_service,
        commands::set_paused,
        commands::set_start_at_login,
        commands::update_settings,
        commands::clear_run_history,
        commands::reveal_path,
        commands::acceptance_tray_action,
    ]);

    builder
        .run(tauri::generate_context!())
        .expect("error while running Agent Hotkeys");
}

fn reconcile_startup_state(state: &AppState) -> Result<(), Box<dyn std::error::Error>> {
    let persisted_start_at_login = state.persisted.blocking_read().settings.start_at_login;
    let reconciliation = autostart::reconcile_packaged_startup(persisted_start_at_login)?;

    match reconciliation.outcome {
        autostart::ReconciliationOutcome::RepairedMalformedValue => {
            eprintln!("Repaired the exact legacy Agent Hotkeys start-at-login registration.");
        }
        autostart::ReconciliationOutcome::RecreatedMissingUpgradeValue => {
            eprintln!(
                "Recreated the missing Agent Hotkeys start-at-login registration after upgrade."
            );
        }
        autostart::ReconciliationOutcome::ExternallyDisabled
        | autostart::ReconciliationOutcome::Conflict => {
            eprintln!(
                "Agent Hotkeys start-at-login is disabled: outcome={:?}, run_state={:?}, approval_state={:?}, reason={}",
                reconciliation.outcome,
                reconciliation.run_state,
                reconciliation.approval_state,
                reconciliation.reason.unwrap_or("not provided")
            );
        }
        _ => {}
    }

    let Some(effective_enabled) = reconciliation.effective_enabled else {
        return Ok(());
    };
    if effective_enabled == persisted_start_at_login {
        return Ok(());
    }

    let mut updated = state.persisted.blocking_read().clone();
    updated.settings.start_at_login = effective_enabled;
    if let Err(save_error) = state.storage.save_state(&updated) {
        if let Err(rollback_error) = autostart::rollback_reconciliation(reconciliation) {
            return Err(std::io::Error::other(format!(
                "could not persist verified start-at-login state: {save_error}; registry rollback also failed: {rollback_error}"
            ))
            .into());
        }
        return Err(save_error.into());
    }
    *state.persisted.blocking_write() = updated;
    Ok(())
}
