use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    App, Emitter, Manager,
};

pub fn setup_tray(app: &App) -> tauri::Result<()> {
    let show = MenuItem::with_id(app, "show", "Show Agent Hotkeys", true, None::<&str>)?;
    let palette = MenuItem::with_id(app, "palette", "Open action palette", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&show, &palette, &quit])?;

    let mut builder = TrayIconBuilder::new()
        .tooltip("Agent Hotkeys")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show_main_window(app),
            "palette" => open_palette(app),
            "quit" => quit_app(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon() {
        builder = builder.icon(icon.clone());
    }

    builder.build(app)?;
    Ok(())
}

pub(crate) fn show_main_window<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

pub(crate) fn open_palette<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    show_main_window(app);
    let _ = app.emit("agent-hotkeys://open-palette", ());
}

pub(crate) fn quit_app<R: tauri::Runtime>(app: &tauri::AppHandle<R>) {
    app.exit(0);
}

#[cfg(feature = "native-acceptance")]
pub(crate) fn acceptance_action<R: tauri::Runtime>(
    app: &tauri::AppHandle<R>,
    action: &str,
) -> Result<(), String> {
    match action {
        "show" => {
            show_main_window(app);
            Ok(())
        }
        "palette" => {
            open_palette(app);
            Ok(())
        }
        "quit" => {
            quit_app(app);
            Ok(())
        }
        _ => Err(format!("Unknown native acceptance tray action '{action}'")),
    }
}
