use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, Runtime, State, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

struct HotkeysState {
    enabled: AtomicBool,
}

fn app_switcher_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::ALT), Code::Space)
}

#[cfg(target_os = "macos")]
fn configure_macos_pill_inner<R: Runtime>(pill: &tauri::WebviewWindow<R>) {
    use objc2_app_kit::{NSPopUpMenuWindowLevel, NSWindow, NSWindowCollectionBehavior};

    if let Ok(ptr) = pill.ns_window() {
        let ns_window = unsafe { &*(ptr as *const NSWindow) };
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        ns_window.setLevel(NSPopUpMenuWindowLevel);
        ns_window.setHidesOnDeactivate(false);
    }
}

#[cfg(target_os = "macos")]
fn activate_macos_app() {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    if let Some(mtm) = MainThreadMarker::new() {
        let ns_app = NSApplication::sharedApplication(mtm);
        #[allow(deprecated)]
        ns_app.activateIgnoringOtherApps(true);
    }
}

#[cfg(target_os = "macos")]
fn release_macos_focus_if_background<R: Runtime>(app: &AppHandle<R>) {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;

    let main_visible = app
        .get_webview_window("main")
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);

    if !main_visible {
        let _ = app.run_on_main_thread(move || {
            if let Some(mtm) = MainThreadMarker::new() {
                let ns_app = NSApplication::sharedApplication(mtm);
                ns_app.deactivate();
            }
        });
    }
}

fn show_main_window<R: Runtime>(app: &AppHandle<R>) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.show();
        let _ = main.set_focus();
        #[cfg(target_os = "macos")]
        {
            let _ = app.run_on_main_thread(|| {
                activate_macos_app();
            });
        }
    }
}

fn position_pill_near_cursor<R: Runtime>(app: &AppHandle<R>, pill: &tauri::WebviewWindow<R>) {
    let Ok(cursor) = app.cursor_position() else {
        let _ = pill.center();
        return;
    };

    let monitors = app.available_monitors().unwrap_or_default();
    let monitor = monitors
        .into_iter()
        .find(|m| {
            let p = m.position();
            let s = m.size();
            let x0 = p.x as f64;
            let y0 = p.y as f64;
            cursor.x >= x0
                && cursor.x < x0 + s.width as f64
                && cursor.y >= y0
                && cursor.y < y0 + s.height as f64
        })
        .or_else(|| app.primary_monitor().ok().flatten());

    let Some(monitor) = monitor else {
        let _ = pill.center();
        return;
    };

    let scale = monitor.scale_factor();
    let outer = pill.outer_size().ok();
    let pill_w = outer.map(|s| s.width as f64).unwrap_or(360.0 * scale);
    let pill_h = outer.map(|s| s.height as f64).unwrap_or(116.0 * scale);

    let mon_pos = monitor.position();
    let mon_size = monitor.size();
    let min_x = mon_pos.x as f64 + 8.0 * scale;
    let max_x = (mon_pos.x + mon_size.width as i32) as f64 - pill_w - 8.0 * scale;
    let min_y = mon_pos.y as f64 + 8.0 * scale;
    let max_y = (mon_pos.y + mon_size.height as i32) as f64 - pill_h - 8.0 * scale;

    // Visible pill sits inside ~19px of transparent padding on top/bottom for shadow.
    // Offset so the visible glass capsule appears just below the cursor (flip above near bottom).
    let mut x = cursor.x - pill_w / 2.0;
    let mut y = cursor.y - 7.0 * scale;

    if y > max_y {
        y = cursor.y - pill_h + 7.0 * scale;
    }

    if max_x >= min_x {
        x = x.clamp(min_x, max_x);
    }
    if max_y >= min_y {
        y = y.clamp(min_y, max_y);
    }

    let _ = pill.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

fn show_pill_window<R: Runtime>(app: &AppHandle<R>, mode: &str) {
    let app_handle = app.clone();
    let mode_owned = mode.to_string();

    let _ = app.run_on_main_thread(move || {
        if let Some(pill) = app_handle.get_webview_window("pill") {
            #[cfg(target_os = "macos")]
            configure_macos_pill_inner(&pill);

            position_pill_near_cursor(&app_handle, &pill);
            let _ = app_handle.emit_to("pill", "swiftclick-mode", mode_owned);
            let _ = pill.show();

            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::NSWindow;
                if let Ok(ptr) = pill.ns_window() {
                    let ns_window = unsafe { &*(ptr as *const NSWindow) };
                    ns_window.orderFrontRegardless();
                    ns_window.makeKeyAndOrderFront(None);
                }
                activate_macos_app();
            }

            let _ = pill.set_focus();
        }
    });
}

fn hide_pill_window<R: Runtime>(app: &AppHandle<R>, restore_focus: bool) {
    if let Some(pill) = app.get_webview_window("pill") {
        let _ = app.emit_to("pill", "swiftclick-hide", ());
        let _ = pill.hide();
        #[cfg(target_os = "macos")]
        if restore_focus {
            release_macos_focus_if_background(app);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = restore_focus;
    }
}

fn toggle_pill_window<R: Runtime>(app: &AppHandle<R>, mode: &str) {
    if let Some(pill) = app.get_webview_window("pill") {
        if pill.is_visible().unwrap_or(false) {
            hide_pill_window(app, true);
        } else {
            show_pill_window(app, mode);
        }
    }
}

#[tauri::command]
fn get_hotkeys_enabled(state: State<'_, HotkeysState>) -> bool {
    state.enabled.load(Ordering::Relaxed)
}

#[tauri::command]
fn set_hotkeys_enabled(
    app: AppHandle,
    state: State<'_, HotkeysState>,
    enabled: bool,
) -> Result<bool, String> {
    let shortcut = app_switcher_shortcut();
    let manager = app.global_shortcut();

    if enabled {
        if !manager.is_registered(shortcut) {
            manager
                .register(shortcut)
                .map_err(|e| format!("Failed to register shortcut: {e}"))?;
        }
    } else if manager.is_registered(shortcut) {
        manager
            .unregister(shortcut)
            .map_err(|e| format!("Failed to unregister shortcut: {e}"))?;
    }

    state.enabled.store(enabled, Ordering::Relaxed);
    let _ = app.emit("hotkeys-state", enabled);
    Ok(enabled)
}

#[tauri::command]
fn show_pill(app: AppHandle, mode: Option<String>) {
    show_pill_window(&app, mode.as_deref().unwrap_or("apps"));
}

#[tauri::command]
fn hide_pill(app: AppHandle) {
    hide_pill_window(&app, true);
}

#[tauri::command]
fn launch_app(app: AppHandle, app_id: String) -> Result<(), String> {
    hide_pill_window(&app, false);
    launch_app_native(&app_id)
}

#[cfg(target_os = "macos")]
fn find_macos_app(candidates: &[&str]) -> Option<String> {
    use std::path::Path;

    let home = std::env::var("HOME").ok();
    for name in candidates {
        let app_bundle = format!("{name}.app");
        let roots = [
            format!("/Applications/{app_bundle}"),
            format!("/System/Applications/{app_bundle}"),
            format!("/System/Applications/Utilities/{app_bundle}"),
        ];
        if roots.iter().any(|p| Path::new(p).exists()) {
            return Some((*name).to_string());
        }
        if let Some(ref home_dir) = home {
            if Path::new(&format!("{home_dir}/Applications/{app_bundle}")).exists() {
                return Some((*name).to_string());
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn default_macos_browser_path() -> Option<String> {
    use objc2_app_kit::NSWorkspace;
    use objc2_foundation::{NSString, NSURL};

    let url_str = NSString::from_str("https://example.com");
    let url = NSURL::URLWithString(&url_str)?;
    let workspace = NSWorkspace::sharedWorkspace();
    let app_url = workspace.URLForApplicationToOpenURL(&url)?;
    let path = app_url.path()?;
    Some(path.to_string())
}

#[cfg(target_os = "macos")]
fn launch_app_native(app_id: &str) -> Result<(), String> {
    use std::process::Command;

    if app_id == "browser" {
        if let Some(browser_path) = default_macos_browser_path() {
            Command::new("open")
                .arg(&browser_path)
                .spawn()
                .map_err(|e| format!("Failed to open default browser ({browser_path}): {e}"))?;
            return Ok(());
        }
    }

    let target = match app_id {
        "vscode" => find_macos_app(&["Visual Studio Code", "Cursor", "VSCodium"])
            .unwrap_or_else(|| "Visual Studio Code".to_string()),
        "browser" => "Safari".to_string(),
        "terminal" => find_macos_app(&["Ghostty", "Warp", "iTerm", "Terminal"])
            .unwrap_or_else(|| "Terminal".to_string()),
        "notes" => find_macos_app(&["Notes", "Obsidian", "Notion"])
            .unwrap_or_else(|| "Notes".to_string()),
        other => return Err(format!("Unknown app id: {other}")),
    };

    Command::new("open")
        .args(["-a", &target])
        .spawn()
        .map_err(|e| format!("Failed to open {target}: {e}"))?;

    Ok(())
}

#[cfg(target_os = "windows")]
fn launch_app_native(app_id: &str) -> Result<(), String> {
    use std::process::Command;

    let result = match app_id {
        "vscode" => Command::new("cmd").args(["/C", "start", "", "code"]).spawn(),
        "browser" => Command::new("cmd")
            .args(["/C", "start", "", "https://"])
            .spawn(),
        "terminal" => Command::new("cmd")
            .args(["/C", "start", "", "wt"])
            .spawn()
            .or_else(|_| Command::new("cmd").args(["/C", "start", "", "cmd"]).spawn()),
        "notes" => Command::new("cmd")
            .args(["/C", "start", "", "notepad"])
            .spawn(),
        other => return Err(format!("Unknown app id: {other}")),
    };

    result.map_err(|e| format!("Failed to launch {app_id}: {e}"))?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn launch_app_native(app_id: &str) -> Result<(), String> {
    use std::process::Command;

    let spawn_first = |bins: &[&str]| -> Result<(), String> {
        for bin in bins {
            if Command::new(bin).spawn().is_ok() {
                return Ok(());
            }
        }
        Err(format!("No matching executable found for {app_id}"))
    };

    match app_id {
        "vscode" => spawn_first(&["code", "codium", "cursor"]),
        "browser" => Command::new("xdg-open")
            .arg("https://")
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Failed to open browser: {e}")),
        "terminal" => spawn_first(&["ghostty", "alacritty", "kitty", "gnome-terminal", "konsole", "xterm"]),
        "notes" => spawn_first(&["obsidian", "gnome-text-editor", "gedit", "kate"]),
        other => Err(format!("Unknown app id: {other}")),
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let shortcut = app_switcher_shortcut();

    let app = tauri::Builder::default()
        .manage(HotkeysState {
            enabled: AtomicBool::new(false),
        })
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, triggered, event| {
                    if event.state() == ShortcutState::Pressed && triggered == &shortcut {
                        toggle_pill_window(app, "apps");
                    }
                })
                .build(),
        )
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);

            if let Some(pill) = app.get_webview_window("pill") {
                #[cfg(target_os = "macos")]
                configure_macos_pill_inner(&pill);
                #[cfg(not(target_os = "macos"))]
                let _ = pill.set_visible_on_all_workspaces(true);
            }

            // System tray / menu bar icon so main can always be reopened after hiding
            let open_item = MenuItem::with_id(app, "open", "Open SwiftClick", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit SwiftClick", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("SwiftClick")
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_main_window(app),
                    "quit" => app.exit(0),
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

            if let Some(icon) = app.default_window_icon().cloned() {
                tray_builder = tray_builder.icon(icon);
            }
            let _ = tray_builder.build(app)?;

            let state = app.state::<HotkeysState>();
            match app.global_shortcut().register(shortcut) {
                Ok(_) => {
                    state.enabled.store(true, Ordering::Relaxed);
                }
                Err(err) => {
                    eprintln!("Could not register Option/Alt+Space shortcut: {err}");
                    state.enabled.store(false, Ordering::Relaxed);
                }
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            get_hotkeys_enabled,
            set_hotkeys_enabled,
            show_pill,
            hide_pill,
            launch_app
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app_handle, event| {
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Reopen { .. } = event {
            show_main_window(app_handle);
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (app_handle, event);
    });
}
