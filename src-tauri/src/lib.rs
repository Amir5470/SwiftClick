mod app_commands;
mod app_icons;

use app_commands::{ActiveContextState, ClipboardHistoryState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, LogicalSize, Manager, PhysicalPosition, Runtime, State, WindowEvent,
};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};

struct HotkeysState {
    enabled: AtomicBool,
}

const TRAY_ICON_ID: &str = "main-tray";
const TRAY_ACTIVE_PNG: &[u8] = include_bytes!("../../src/assets/swiftclick_menubar_active_ready.png");
const TRAY_PAUSED_PNG: &[u8] = include_bytes!("../../src/assets/swiftclick_menubar_paused_ready.png");

fn load_tray_icon(bytes: &'static [u8]) -> Result<tauri::image::Image<'static>, String> {
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    let mut reader = decoder
        .read_info()
        .map_err(|e| format!("Failed to decode tray icon PNG: {e}"))?;
    let buffer_len = reader
        .output_buffer_size()
        .ok_or_else(|| "Tray icon PNG reported no output buffer size".to_string())?;
    let mut buf = vec![0; buffer_len];
    let info = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("Failed to read tray icon frame: {e}"))?;
    let rgba = buf[..info.buffer_size()].to_vec();
    Ok(tauri::image::Image::new_owned(rgba, info.width, info.height))
}

fn update_tray_icon<R: Runtime>(app: &AppHandle<R>, active: bool) {
    if let Some(tray) = app.tray_by_id(TRAY_ICON_ID) {
        let bytes = if active {
            TRAY_ACTIVE_PNG
        } else {
            TRAY_PAUSED_PNG
        };
        if let Ok(icon) = load_tray_icon(bytes) {
            #[cfg(target_os = "macos")]
            let _ = tray.set_icon_templated(Some(icon));
            #[cfg(not(target_os = "macos"))]
            let _ = tray.set_icon(Some(icon));
        }
        let _ = tray.set_tooltip(Some(if active {
            "SwiftClick — Active"
        } else {
            "SwiftClick — Paused"
        }));
    }
}

fn app_switcher_shortcut() -> Shortcut {
    Shortcut::new(Some(Modifiers::ALT), Code::Space)
}

fn app_commands_shortcut() -> Shortcut {
    #[cfg(target_os = "linux")]
    let mods = Modifiers::CONTROL | Modifiers::SHIFT;
    #[cfg(not(target_os = "linux"))]
    let mods = Modifiers::SUPER | Modifiers::SHIFT;
    Shortcut::new(Some(mods), Code::Space)
}

fn pill_window_dimensions(mode: &str) -> (f64, f64) {
    match mode {
        "apps" => (420.0, 156.0),
        "vsc" => (404.0, 264.0),
        "browser" => (432.0, 276.0),
        "general" => (448.0, 312.0),
        "clipboard" | "terminal" | "shelf" => (464.0, 332.0),
        _ => (420.0, 156.0),
    }
}

pub fn refocus_pill_window<R: Runtime>(app: &AppHandle<R>) {
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(pill) = app_handle.get_webview_window("pill") {
            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::NSWindow;
                if let Ok(ptr) = pill.ns_window() {
                    let ns_window = unsafe { &*(ptr as *const NSWindow) };
                    ns_window.orderFrontRegardless();
                }
            }
        }
    });
}

#[cfg(target_os = "macos")]
fn configure_macos_pill_inner<R: Runtime>(pill: &tauri::WebviewWindow<R>) {
    use objc2_app_kit::{NSPopUpMenuWindowLevel, NSWindow, NSWindowCollectionBehavior};

    if let Ok(ptr) = pill.ns_window() {
        let ns_window = unsafe { &*(ptr as *const NSWindow) };
        ns_window.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::CanJoinAllApplications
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
fn set_macos_activation_policy<R: Runtime>(app: &AppHandle<R>, policy: tauri::ActivationPolicy) {
    if let Err(err) = app.set_activation_policy(policy) {
        eprintln!("Failed to set macOS activation policy: {err}");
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
    #[cfg(target_os = "macos")]
    set_macos_activation_policy(app, tauri::ActivationPolicy::Regular);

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

fn clamp_pill_position<R: Runtime>(
    app: &AppHandle<R>,
    pill: &tauri::WebviewWindow<R>,
    logical_w: f64,
    logical_h: f64,
    anchor_x: f64,
    anchor_y: f64,
) {
    let monitors = app.available_monitors().unwrap_or_default();
    let monitor = monitors
        .into_iter()
        .find(|m| {
            let p = m.position();
            let s = m.size();
            let x0 = p.x as f64;
            let y0 = p.y as f64;
            anchor_x >= x0
                && anchor_x < x0 + s.width as f64
                && anchor_y >= y0
                && anchor_y < y0 + s.height as f64
        })
        .or_else(|| app.primary_monitor().ok().flatten());

    let Some(monitor) = monitor else {
        let _ = pill.center();
        return;
    };

    let scale = monitor.scale_factor();
    let pill_w = logical_w * scale;
    let pill_h = logical_h * scale;

    let mon_pos = monitor.position();
    let mon_size = monitor.size();
    let min_x = mon_pos.x as f64;
    let max_x = (mon_pos.x + mon_size.width as i32) as f64 - pill_w;
    let min_y = mon_pos.y as f64;
    let max_y = (mon_pos.y + mon_size.height as i32) as f64 - pill_h;

    let mut x = anchor_x - pill_w / 2.0;
    let mut y = anchor_y - 12.0 * scale;

    // Visible content sits 24px below window top; flip above cursor if it would overflow bottom.
    let visible_bottom_offset = (logical_h - 42.0) * scale;
    if y + visible_bottom_offset > (mon_pos.y + mon_size.height as i32) as f64 - 8.0 * scale {
        y = anchor_y - visible_bottom_offset - 12.0 * scale;
    }

    if max_x >= min_x {
        x = x.clamp(min_x, max_x);
    }
    if max_y >= min_y {
        y = y.clamp(min_y, max_y);
    }

    let _ = pill.set_position(PhysicalPosition::new(x.round() as i32, y.round() as i32));
}

fn position_pill_near_cursor<R: Runtime>(
    app: &AppHandle<R>,
    pill: &tauri::WebviewWindow<R>,
    logical_w: f64,
    logical_h: f64,
) {
    let Ok(cursor) = app.cursor_position() else {
        let _ = pill.center();
        return;
    };

    clamp_pill_position(app, pill, logical_w, logical_h, cursor.x, cursor.y);
}

fn show_pill_window<R: Runtime>(app: &AppHandle<R>, mode: &str) {
    #[cfg(target_os = "macos")]
    set_macos_activation_policy(app, tauri::ActivationPolicy::Accessory);

    let app_handle = app.clone();
    let mode_owned = mode.to_string();

    let _ = app.run_on_main_thread(move || {
        if let Some(pill) = app_handle.get_webview_window("pill") {
            #[cfg(target_os = "macos")]
            configure_macos_pill_inner(&pill);

            let (w, h) = pill_window_dimensions(&mode_owned);
            let _ = pill.set_size(LogicalSize::new(w, h));
            position_pill_near_cursor(&app_handle, &pill, w, h);
            let _ = app_handle.emit_to("pill", "swiftclick-mode", mode_owned);
            let _ = pill.show();

            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::NSWindow;
                if let Ok(ptr) = pill.ns_window() {
                    let ns_window = unsafe { &*(ptr as *const NSWindow) };
                    ns_window.orderFrontRegardless();
                }
            }
        }
    });
}

fn open_commands_pill<R: Runtime>(app: &AppHandle<R>) {
    let state = app.state::<ActiveContextState>();
    let ctx = app_commands::detect_frontmost_context(&state);
    let mode = ctx.mode.clone();
    let _ = app.emit_to("pill", "swiftclick-context", ctx);
    show_pill_window(app, &mode);
}

#[tauri::command]
fn resize_pill(app: AppHandle, view: String) {
    let app_handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        if let Some(pill) = app_handle.get_webview_window("pill") {
            let (new_w, new_h) = pill_window_dimensions(&view);
            let scale = pill.scale_factor().unwrap_or(1.0);
            let old_pos = pill.outer_position().ok();
            let old_size = pill.outer_size().ok();

            let _ = pill.set_size(LogicalSize::new(new_w, new_h));

            // Keep horizontal center and visible top edge anchored while morphing
            if let (Some(pos), Some(size)) = (old_pos, old_size) {
                let anchor_x = pos.x as f64 + size.width as f64 / 2.0;
                let anchor_y = pos.y as f64 + 12.0 * scale;
                clamp_pill_position(&app_handle, &pill, new_w, new_h, anchor_x, anchor_y);
            }
        }
    });
}

pub(crate) fn hide_pill_window<R: Runtime>(app: &AppHandle<R>, restore_focus: bool) {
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

    #[cfg(target_os = "macos")]
    set_macos_activation_policy(app, tauri::ActivationPolicy::Regular);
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

fn toggle_commands_pill<R: Runtime>(app: &AppHandle<R>) {
    if let Some(pill) = app.get_webview_window("pill") {
        if pill.is_visible().unwrap_or(false) {
            hide_pill_window(app, true);
        } else {
            open_commands_pill(app);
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
    let switcher = app_switcher_shortcut();
    let commands = app_commands_shortcut();
    let manager = app.global_shortcut();

    if enabled {
        if !manager.is_registered(switcher) {
            manager
                .register(switcher)
                .map_err(|e| format!("Failed to register Option/Alt+Space: {e}"))?;
        }
        if !manager.is_registered(commands) {
            if let Err(err) = manager.register(commands) {
                eprintln!("Could not register Cmd/Win+Shift+Space shortcut: {err}");
            }
        }
    } else {
        if manager.is_registered(switcher) {
            manager
                .unregister(switcher)
                .map_err(|e| format!("Failed to unregister Option/Alt+Space: {e}"))?;
        }
        if manager.is_registered(commands) {
            let _ = manager.unregister(commands);
        }
    }

    state.enabled.store(enabled, Ordering::Relaxed);
    update_tray_icon(&app, enabled);
    let _ = app.emit("hotkeys-state", enabled);
    Ok(enabled)
}

#[tauri::command]
fn show_pill(app: AppHandle, mode: Option<String>) {
    match mode.as_deref() {
        Some("commands") => open_commands_pill(&app),
        Some(other) => show_pill_window(&app, other),
        None => show_pill_window(&app, "apps"),
    }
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
fn launch_app_native(app_id: &str) -> Result<(), String> {
    use std::process::Command;

    if let Some(app_path) = app_icons::resolve_macos_app_path(app_id) {
        Command::new("open")
            .arg(&app_path)
            .spawn()
            .map_err(|e| format!("Failed to open {app_path}: {e}"))?;
        return Ok(());
    }

    let target = match app_id {
        "vscode" => "Visual Studio Code",
        "browser" => "Safari",
        "terminal" => "Terminal",
        "notes" => "Notes",
        other => return Err(format!("Unknown app id: {other}")),
    };

    Command::new("open")
        .args(["-a", target])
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
    let switcher_shortcut = app_switcher_shortcut();
    let commands_shortcut = app_commands_shortcut();

    let app = tauri::Builder::default()
        .manage(HotkeysState {
            enabled: AtomicBool::new(false),
        })
        .manage(ActiveContextState(Mutex::new(None)))
        .manage(ClipboardHistoryState(Mutex::new(Vec::new())))
        .plugin(tauri_plugin_opener::init())
        .plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, triggered, event| {
                    if event.state() != ShortcutState::Pressed {
                        return;
                    }
                    if triggered == &switcher_shortcut {
                        toggle_pill_window(app, "apps");
                    } else if triggered == &commands_shortcut {
                        toggle_commands_pill(app);
                    }
                })
                .build(),
        )
        .setup(move |app| {
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Regular);

            if let Some(pill) = app.get_webview_window("pill") {
                #[cfg(target_os = "macos")]
                configure_macos_pill_inner(&pill);
                #[cfg(not(target_os = "macos"))]
                let _ = pill.set_visible_on_all_workspaces(true);
            }

            app_commands::start_clipboard_monitor(app.handle().clone());

            let state = app.state::<HotkeysState>();
            let switcher_ok = app.global_shortcut().register(switcher_shortcut);
            if let Err(ref err) = switcher_ok {
                eprintln!("Could not register Option/Alt+Space shortcut: {err}");
            }
            if let Err(err) = app.global_shortcut().register(commands_shortcut) {
                eprintln!("Could not register Cmd/Win+Shift+Space shortcut: {err}");
            }
            let hotkeys_active = switcher_ok.is_ok();
            state.enabled.store(hotkeys_active, Ordering::Relaxed);

            // System tray / menu bar icon so main can always be reopened after hiding
            let open_item = MenuItem::with_id(app, "open", "Open SwiftClick", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit SwiftClick", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::with_id(TRAY_ICON_ID)
                .menu(&tray_menu)
                .tooltip(if hotkeys_active {
                    "SwiftClick — Active"
                } else {
                    "SwiftClick — Paused"
                })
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

            let initial_tray_bytes = if hotkeys_active {
                TRAY_ACTIVE_PNG
            } else {
                TRAY_PAUSED_PNG
            };
            match load_tray_icon(initial_tray_bytes) {
                Ok(icon) => {
                    #[cfg(target_os = "macos")]
                    {
                        tray_builder = tray_builder.icon_templated(icon);
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        tray_builder = tray_builder.icon(icon);
                    }
                }
                Err(err) => {
                    eprintln!("{err}");
                    if let Some(icon) = app.default_window_icon().cloned() {
                        tray_builder = tray_builder.icon(icon);
                    }
                }
            }
            let _ = tray_builder.build(app)?;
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
            resize_pill,
            launch_app,
            app_icons::get_app_icon,
            app_icons::get_app_icons,
            app_commands::get_audio_state,
            app_commands::set_system_volume,
            app_commands::toggle_system_mute,
            app_commands::run_command_action,
            app_commands::get_clipboard_history,
            app_commands::copy_clipboard_item,
            app_commands::run_mini_terminal,
            app_commands::reveal_file_in_finder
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
