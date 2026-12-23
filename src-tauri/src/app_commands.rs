use serde::Serialize;
use std::process::Command;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, Runtime, State};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ActiveContext {
    pub mode: String,
    pub app_name: String,
    pub bundle_id: String,
    #[serde(skip_serializing)]
    pub pid: i32,
}

#[derive(Debug, Clone, Serialize)]
pub struct AudioState {
    pub volume: u8,
    pub muted: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommandResult {
    pub keep_open: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: Option<i32>,
}

pub struct ActiveContextState(pub Mutex<Option<ActiveContext>>);

pub struct ClipboardHistoryState(pub Mutex<Vec<String>>);

fn classify_mode(bundle_id: &str, app_name: &str) -> String {
    let bid = bundle_id.to_ascii_lowercase();
    let name = app_name.to_ascii_lowercase();

    if bid.contains("vscode")
        || bid.contains("vscodium")
        || bid.contains("todesktop.230313mzl4w4u92")
        || name.contains("visual studio code")
        || name == "code"
        || name == "cursor"
        || name == "vscodium"
    {
        return "vsc".to_string();
    }

    let browser_keywords = [
        "safari",
        "chrome",
        "chromium",
        "arc",
        "vivaldi",
        "firefox",
        "brave",
        "edgemac",
        "microsoft edge",
        "opera",
        "orion",
        "zen",
        "dia",
        "duckduckgo",
        "floorp",
        "librewolf",
        "sidekick",
        "browser",
    ];
    if browser_keywords
        .iter()
        .any(|k| bid.contains(k) || name.contains(k))
    {
        return "browser".to_string();
    }

    "general".to_string()
}

#[cfg(target_os = "macos")]
fn is_firefox_family(bundle_id: &str, app_name: &str) -> bool {
    let bid = bundle_id.to_ascii_lowercase();
    let name = app_name.to_ascii_lowercase();
    ["firefox", "zen", "librewolf", "floorp", "waterfox"]
        .iter()
        .any(|k| bid.contains(k) || name.contains(k))
}

#[cfg(target_os = "macos")]
fn is_self_app(bundle_id: &str, pid: i32) -> bool {
    pid == std::process::id() as i32
        || bundle_id.eq_ignore_ascii_case("com.amirm.getswiftclick")
}

#[cfg(target_os = "macos")]
pub fn detect_frontmost_context(state: &ActiveContextState) -> ActiveContext {
    use objc2_app_kit::NSWorkspace;

    let workspace = NSWorkspace::sharedWorkspace();
    if let Some(front) = workspace.frontmostApplication() {
        let pid = front.processIdentifier();
        let bundle_id = front
            .bundleIdentifier()
            .map(|s| s.to_string())
            .unwrap_or_default();
        let app_name = front
            .localizedName()
            .map(|s| s.to_string())
            .unwrap_or_else(|| "Desktop".to_string());

        if !is_self_app(&bundle_id, pid) {
            let ctx = ActiveContext {
                mode: classify_mode(&bundle_id, &app_name),
                app_name,
                bundle_id,
                pid,
            };
            if let Ok(mut guard) = state.0.lock() {
                *guard = Some(ctx.clone());
            }
            return ctx;
        }
    }

    // If SwiftClick itself is frontmost, reuse the last external app context.
    if let Ok(guard) = state.0.lock() {
        if let Some(prev) = guard.clone() {
            return prev;
        }
    }

    ActiveContext {
        mode: "general".to_string(),
        app_name: "System".to_string(),
        bundle_id: String::new(),
        pid: -1,
    }
}

#[cfg(not(target_os = "macos"))]
pub fn detect_frontmost_context(_state: &ActiveContextState) -> ActiveContext {
    ActiveContext {
        mode: "general".to_string(),
        app_name: "System".to_string(),
        bundle_id: String::new(),
        pid: -1,
    }
}

#[cfg(target_os = "macos")]
fn reactivate_target(ctx: &ActiveContext) {
    use objc2_app_kit::{NSApplicationActivationOptions, NSRunningApplication};

    if ctx.pid > 0 {
        if let Some(app) = NSRunningApplication::runningApplicationWithProcessIdentifier(ctx.pid) {
            #[allow(deprecated)]
            let _ = app.activateWithOptions(NSApplicationActivationOptions::ActivateIgnoringOtherApps);
            return;
        }
    }
    if !ctx.bundle_id.is_empty() {
        let _ = Command::new("open").args(["-b", &ctx.bundle_id]).spawn();
    }
}

#[cfg(target_os = "macos")]
fn run_osascript(script: &str) -> Result<String, String> {
    let output = Command::new("osascript")
        .args(["-e", script])
        .output()
        .map_err(|e| format!("Failed to run osascript: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.contains("not allowed assistive access") || stderr.contains("1002") {
            return Err(
                "Grant SwiftClick Accessibility access in System Settings → Privacy & Security → Accessibility."
                    .to_string(),
            );
        }
        return Err(if stderr.is_empty() {
            "AppleScript command failed".to_string()
        } else {
            stderr
        });
    }

    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

#[cfg(target_os = "macos")]
fn send_keystroke_to_target(ctx: &ActiveContext, script_body: &str) -> Result<(), String> {
    reactivate_target(ctx);
    std::thread::sleep(std::time::Duration::from_millis(90));
    let full = format!("tell application \"System Events\"\n{script_body}\nend tell");
    let _ = run_osascript(&full)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn snap_target_window<R: Runtime>(
    app: &AppHandle<R>,
    ctx: &ActiveContext,
    position: &str,
) -> Result<(), String> {
    let cursor = app.cursor_position().ok();
    let monitors = app.available_monitors().unwrap_or_default();
    let monitor = cursor
        .and_then(|c| {
            monitors.into_iter().find(|m| {
                let p = m.position();
                let s = m.size();
                c.x >= p.x as f64
                    && c.x < (p.x + s.width as i32) as f64
                    && c.y >= p.y as f64
                    && c.y < (p.y + s.height as i32) as f64
            })
        })
        .or_else(|| app.primary_monitor().ok().flatten())
        .ok_or_else(|| "Could not determine target display bounds".to_string())?;

    let scale = monitor.scale_factor();
    let mx = (monitor.position().x as f64 / scale).round() as i32;
    let my = (monitor.position().y as f64 / scale).round() as i32;
    let mw = (monitor.size().width as f64 / scale).round() as i32;
    let mh = (monitor.size().height as f64 / scale).round() as i32;

    // Reserve standard macOS menu bar height so snapped windows never slide underneath it.
    let menu_bar = 28;
    let top = my + menu_bar;
    let usable_h = (mh - menu_bar).max(200);

    let (x, y, w, h) = match position {
        "left" => (mx, top, mw / 2, usable_h),
        "right" => (mx + mw / 2, top, mw - mw / 2, usable_h),
        _ => (mx, top, mw, usable_h),
    };

    reactivate_target(ctx);
    std::thread::sleep(std::time::Duration::from_millis(80));

    let script = format!(
        "tell application \"System Events\"\n\
         set targetProc to first process whose unix id is {}\n\
         tell targetProc\n\
           if (count of windows) > 0 then\n\
             set position of window 1 to {{{x}, {y}}}\n\
             set size of window 1 to {{{w}, {h}}}\n\
           end if\n\
         end tell\n\
         end tell",
        ctx.pid
    );

    if ctx.pid <= 0 {
        return Err("No active window selected to snap.".to_string());
    }

    let _ = run_osascript(&script)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn control_media(action: &str) -> Result<(), String> {
    let cmd = match action {
        "prev" => "previous track",
        "next" => "next track",
        _ => "playpause",
    };
    let script = format!(
        "tell application \"System Events\"\n\
           set spotifyRunning to exists (processes where name is \"Spotify\")\n\
           set musicRunning to exists (processes where name is \"Music\")\n\
         end tell\n\
         if spotifyRunning then\n\
           tell application \"Spotify\" to {cmd}\n\
         else if musicRunning then\n\
           tell application \"Music\" to {cmd}\n\
         end if"
    );
    let _ = run_osascript(&script)?;
    Ok(())
}

#[cfg(target_os = "macos")]
fn open_airdrop_window() -> Result<(), String> {
    let _ = Command::new("open").args(["-a", "Finder"]).spawn();
    std::thread::sleep(std::time::Duration::from_millis(120));
    let script = "tell application \"System Events\" to tell process \"Finder\" to click menu item \"AirDrop\" of menu \"Go\" of menu bar 1";
    let _ = run_osascript(script)?;
    Ok(())
}

#[tauri::command]
pub fn get_audio_state() -> AudioState {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = run_osascript(
            "set s to get volume settings\nreturn (output volume of s as string) & \",\" & (output muted of s as string)",
        ) {
            let mut parts = out.split(',');
            let volume = parts
                .next()
                .and_then(|v| v.trim().parse::<u8>().ok())
                .unwrap_or(50);
            let muted = parts.next().map(|v| v.trim() == "true").unwrap_or(false);
            return AudioState { volume, muted };
        }
    }
    AudioState {
        volume: 50,
        muted: false,
    }
}

#[tauri::command]
pub fn set_system_volume(level: u8) -> Result<AudioState, String> {
    let clamped = level.min(100);
    #[cfg(target_os = "macos")]
    {
        let script = format!("set volume output volume {clamped}");
        let _ = run_osascript(&script)?;
    }
    Ok(get_audio_state())
}

#[tauri::command]
pub fn toggle_system_mute() -> Result<AudioState, String> {
    #[cfg(target_os = "macos")]
    {
        let current = get_audio_state();
        let next = if current.muted { "false" } else { "true" };
        let _ = run_osascript(&format!("set volume output muted {next}"))?;
    }
    Ok(get_audio_state())
}

#[tauri::command]
pub fn run_command_action(
    app: AppHandle,
    context_state: State<'_, ActiveContextState>,
    action: String,
) -> Result<CommandResult, String> {
    let ctx = context_state
        .0
        .lock()
        .ok()
        .and_then(|g| g.clone())
        .unwrap_or(ActiveContext {
            mode: "general".to_string(),
            app_name: "System".to_string(),
            bundle_id: String::new(),
            pid: -1,
        });

    let keep_open = matches!(
        action.as_str(),
        "browser_zoom_in"
            | "browser_zoom_out"
            | "browser_zoom_reset"
            | "media_prev"
            | "media_play_pause"
            | "media_next"
            | "volume_down"
            | "volume_up"
            | "volume_mute"
    );

    if !keep_open {
        if let Some(pill) = app.get_webview_window("pill") {
            let _ = app.emit_to("pill", "swiftclick-hide", ());
            let _ = pill.hide();
        }
    }

    #[cfg(target_os = "macos")]
    {
        match action.as_str() {
            // VS Code (2x2 grid)
            "vsc_save" => send_keystroke_to_target(&ctx, "keystroke \"s\" using command down")?,
            "vsc_git" => {
                send_keystroke_to_target(&ctx, "keystroke \"g\" using {control down, shift down}")?
            }
            "vsc_terminal" => {
                send_keystroke_to_target(&ctx, "key code 50 using control down")?
            }
            "vsc_format" => {
                send_keystroke_to_target(&ctx, "keystroke \"f\" using {shift down, option down}")?
            }

            // Browser
            "browser_new_tab" => {
                send_keystroke_to_target(&ctx, "keystroke \"t\" using command down")?
            }
            "browser_incognito" => {
                let key = if is_firefox_family(&ctx.bundle_id, &ctx.app_name) {
                    "p"
                } else {
                    "n"
                };
                send_keystroke_to_target(
                    &ctx,
                    &format!("keystroke \"{key}\" using {{command down, shift down}}"),
                )?;
            }
            "browser_devtools" => {
                send_keystroke_to_target(&ctx, "keystroke \"i\" using {command down, option down}")?
            }
            "browser_reopen_tab" => {
                send_keystroke_to_target(&ctx, "keystroke \"t\" using {command down, shift down}")?
            }
            "browser_zoom_in" => {
                send_keystroke_to_target(&ctx, "keystroke \"=\" using command down")?;
                crate::refocus_pill_window(&app);
            }
            "browser_zoom_out" => {
                send_keystroke_to_target(&ctx, "keystroke \"-\" using command down")?;
                crate::refocus_pill_window(&app);
            }
            "browser_zoom_reset" => {
                send_keystroke_to_target(&ctx, "keystroke \"0\" using command down")?;
                crate::refocus_pill_window(&app);
            }

            // General: Window snapping
            "snap_left" => snap_target_window(&app, &ctx, "left")?,
            "snap_max" => snap_target_window(&app, &ctx, "max")?,
            "snap_right" => snap_target_window(&app, &ctx, "right")?,

            // General: Media & Volume
            "media_prev" => control_media("prev")?,
            "media_play_pause" => control_media("playpause")?,
            "media_next" => control_media("next")?,
            "volume_down" => {
                let state = get_audio_state();
                let _ = set_system_volume(state.volume.saturating_sub(10))?;
            }
            "volume_up" => {
                let state = get_audio_state();
                let _ = set_system_volume(state.volume.saturating_add(10).min(100))?;
            }
            "volume_mute" => {
                let _ = toggle_system_mute()?;
            }

            // General: AirDrop
            "open_airdrop" => open_airdrop_window()?,

            other => return Err(format!("Unknown command action: {other}")),
        }
        let _ = app.emit_to("pill", "swiftclick-context", ctx);
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = (&ctx, &action);
    }

    Ok(CommandResult {
        keep_open,
        message: None,
    })
}

#[cfg(target_os = "macos")]
pub fn start_clipboard_monitor<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};

        let mut last_change: isize = -1;
        loop {
            let current = {
                let pb = NSPasteboard::generalPasteboard();
                let count = pb.changeCount();
                if count != last_change {
                    last_change = count;
                    pb.stringForType(unsafe { NSPasteboardTypeString })
                        .map(|s| s.to_string())
                } else {
                    None
                }
            };

            if let Some(text) = current {
                let trimmed = text.trim();
                if !trimmed.is_empty() && text.len() <= 50_000 {
                    let state = app.state::<ClipboardHistoryState>();
                    if let Ok(mut history) = state.0.lock() {
                        history.retain(|item| item != &text);
                        history.insert(0, text);
                        history.truncate(25);
                    }
                }
            }

            std::thread::sleep(std::time::Duration::from_millis(900));
        }
    });
}

#[cfg(not(target_os = "macos"))]
pub fn start_clipboard_monitor<R: Runtime>(_app: AppHandle<R>) {}

#[tauri::command]
pub fn get_clipboard_history(state: State<'_, ClipboardHistoryState>) -> Vec<String> {
    state.0.lock().map(|g| g.clone()).unwrap_or_default()
}

#[tauri::command]
pub fn copy_clipboard_item(
    app: AppHandle,
    context_state: State<'_, ActiveContextState>,
    text: String,
    paste: bool,
) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
        use objc2_foundation::NSString;

        let pb = NSPasteboard::generalPasteboard();
        pb.clearContents();
        let ns_str = NSString::from_str(&text);
        let _ = pb.setString_forType(&ns_str, unsafe { NSPasteboardTypeString });

        if paste {
            if let Some(pill) = app.get_webview_window("pill") {
                let _ = app.emit_to("pill", "swiftclick-hide", ());
                let _ = pill.hide();
            }
            if let Ok(guard) = context_state.0.lock() {
                if let Some(ref ctx) = *guard {
                    send_keystroke_to_target(ctx, "keystroke \"v\" using command down")?;
                }
            }
        }
    }

    #[cfg(not(target_os = "macos"))]
    let _ = (&app, &context_state, &text, paste);

    Ok(())
}

fn truncate_utf8(s: &mut String, max_bytes: usize) {
    if s.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s.truncate(end);
}

#[tauri::command]
pub fn run_mini_terminal(command: String) -> Result<TerminalOutput, String> {
    let trimmed = command.trim();
    if trimmed.is_empty() {
        return Ok(TerminalOutput {
            stdout: String::new(),
            stderr: String::new(),
            exit_code: Some(0),
        });
    }

    let output = if cfg!(target_os = "windows") {
        Command::new("cmd").args(["/C", trimmed]).output()
    } else {
        Command::new("sh").args(["-c", trimmed]).output()
    }
    .map_err(|e| format!("Failed to execute command: {e}"))?;

    let mut stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let mut stderr = String::from_utf8_lossy(&output.stderr).to_string();
    truncate_utf8(&mut stdout, 6000);
    truncate_utf8(&mut stderr, 3000);

    Ok(TerminalOutput {
        stdout,
        stderr,
        exit_code: output.status.code(),
    })
}

#[tauri::command]
pub fn reveal_file_in_finder(path: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .args(["-R", &path])
            .spawn()
            .map_err(|e| format!("Failed to reveal file: {e}"))?;
    }
    #[cfg(not(target_os = "macos"))]
    let _ = path;
    Ok(())
}
