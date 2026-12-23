use base64::Engine as _;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use tauri::{AppHandle, Manager, Runtime};

const ICON_SIZE_PX: usize = 128;

fn hash_cache_key(app_path: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(app_path.as_bytes());
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(24);
    for byte in &digest[..12] {
        hex.push_str(&format!("{byte:02x}"));
    }
    hex
}

fn cache_file_path<R: Runtime>(app: &AppHandle<R>, app_path: &str) -> Result<PathBuf, String> {
    let cache_dir = app
        .path()
        .app_cache_dir()
        .map_err(|e| format!("Failed to locate app cache dir: {e}"))?
        .join("icons");
    fs::create_dir_all(&cache_dir)
        .map_err(|e| format!("Failed to create icon cache dir: {e}"))?;
    Ok(cache_dir.join(format!("{}.png", hash_cache_key(app_path))))
}

fn encode_data_url(png_bytes: &[u8]) -> String {
    let encoded = base64::engine::general_purpose::STANDARD.encode(png_bytes);
    format!("data:image/png;base64,{encoded}")
}

#[cfg(target_os = "macos")]
fn find_macos_app_bundle(candidates: &[&str]) -> Option<String> {
    use std::path::Path;

    let home = std::env::var("HOME").ok();
    for name in candidates {
        let app_bundle = format!("{name}.app");
        let roots = [
            format!("/Applications/{app_bundle}"),
            format!("/System/Applications/{app_bundle}"),
            format!("/System/Applications/Utilities/{app_bundle}"),
        ];
        for path in roots {
            if Path::new(&path).exists() {
                return Some(path);
            }
        }
        if let Some(ref home_dir) = home {
            let user_path = format!("{home_dir}/Applications/{app_bundle}");
            if Path::new(&user_path).exists() {
                return Some(user_path);
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
pub fn default_macos_browser_path() -> Option<String> {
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
pub fn resolve_macos_app_path(app_id: &str) -> Option<String> {
    match app_id {
        "vscode" => find_macos_app_bundle(&["Visual Studio Code", "Cursor", "VSCodium"]),
        "browser" => {
            default_macos_browser_path().or_else(|| find_macos_app_bundle(&["Safari"]))
        }
        "terminal" => find_macos_app_bundle(&["Ghostty", "Warp", "iTerm", "Terminal"]),
        "notes" => find_macos_app_bundle(&["Notes", "Obsidian", "Notion"]),
        _ => None,
    }
}

#[cfg(target_os = "macos")]
fn extract_macos_icon_png(app_path: &str, size_px: usize) -> Result<Vec<u8>, String> {
    use objc2::AnyThread;
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSCalibratedRGBColorSpace, NSCompositingOperation,
        NSGraphicsContext, NSImageInterpolation, NSWorkspace,
    };
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString, NSZeroRect};
    use std::ptr;

    let ns_path = NSString::from_str(app_path);
    let workspace = NSWorkspace::sharedWorkspace();
    let image = workspace.iconForFile(&ns_path);

    let size_isize = size_px as isize;
    let size_f64 = size_px as f64;

    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            ptr::null_mut(),
            size_isize,
            size_isize,
            8,
            4,
            true,
            false,
            NSCalibratedRGBColorSpace,
            0,
            0,
        )
    }
    .ok_or_else(|| "Failed to allocate NSBitmapImageRep".to_string())?;

    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)
        .ok_or_else(|| "Failed to create NSGraphicsContext for bitmap".to_string())?;

    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    context.setImageInterpolation(NSImageInterpolation::High);

    let target_rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(size_f64, size_f64));
    image.drawInRect_fromRect_operation_fraction(
        target_rect,
        unsafe { NSZeroRect },
        NSCompositingOperation::Copy,
        1.0,
    );

    NSGraphicsContext::restoreGraphicsState_class();

    let empty_props = NSDictionary::new();
    let png_data = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &empty_props)
    }
    .ok_or_else(|| "Failed to encode NSBitmapImageRep to PNG".to_string())?;

    Ok(png_data.to_vec())
}

#[cfg(target_os = "macos")]
fn extract_icon_on_main_thread<R: Runtime>(
    app: &AppHandle<R>,
    app_path: &str,
) -> Result<Vec<u8>, String> {
    let path_owned = app_path.to_string();
    let (tx, rx) = std::sync::mpsc::channel();

    app.run_on_main_thread(move || {
        let res = extract_macos_icon_png(&path_owned, ICON_SIZE_PX);
        let _ = tx.send(res);
    })
    .map_err(|e| format!("Failed to dispatch icon extraction to main thread: {e}"))?;

    rx.recv()
        .map_err(|e| format!("Icon extraction channel closed: {e}"))?
}

#[cfg(not(target_os = "macos"))]
fn extract_icon_on_main_thread<R: Runtime>(
    _app: &AppHandle<R>,
    _app_path: &str,
) -> Result<Vec<u8>, String> {
    Err("Native icon extraction not yet implemented on this platform".to_string())
}

fn load_or_extract_icon<R: Runtime>(
    app: &AppHandle<R>,
    app_path: &str,
) -> Result<Option<String>, String> {
    if !std::path::Path::new(app_path).exists() {
        return Ok(None);
    }

    let cache_path = cache_file_path(app, app_path)?;
    if let Ok(bytes) = fs::read(&cache_path) {
        if !bytes.is_empty() {
            return Ok(Some(encode_data_url(&bytes)));
        }
    }

    #[cfg(target_os = "macos")]
    {
        let png_bytes = extract_icon_on_main_thread(app, app_path)?;
        let _ = fs::write(&cache_path, &png_bytes);
        Ok(Some(encode_data_url(&png_bytes)))
    }

    #[cfg(not(target_os = "macos"))]
    {
        let _ = extract_icon_on_main_thread(app, app_path);
        Ok(None)
    }
}

fn resolve_path_input(app_path: Option<&str>, app_id: Option<&str>) -> Option<String> {
    if let Some(path) = app_path {
        let trimmed = path.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_string());
        }
    }

    #[cfg(target_os = "macos")]
    if let Some(id) = app_id {
        return resolve_macos_app_path(id);
    }

    #[cfg(not(target_os = "macos"))]
    let _ = app_id;

    None
}

#[tauri::command]
pub fn get_app_icon(
    app: AppHandle,
    app_path: Option<String>,
    app_id: Option<String>,
) -> Result<Option<String>, String> {
    let Some(resolved) = resolve_path_input(app_path.as_deref(), app_id.as_deref()) else {
        return Ok(None);
    };
    load_or_extract_icon(&app, &resolved)
}

#[tauri::command]
pub fn get_app_icons(app: AppHandle, app_ids: Vec<String>) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for id in app_ids {
        if let Some(path) = resolve_path_input(None, Some(&id)) {
            if let Ok(Some(data_url)) = load_or_extract_icon(&app, &path) {
                map.insert(id, data_url);
            }
        }
    }
    map
}
