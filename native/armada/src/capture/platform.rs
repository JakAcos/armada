use super::{Frame, check_size};

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "linux")]
pub use linux::portal;

#[cfg(not(target_os = "linux"))]
pub fn portal() -> bool {
    false
}

#[cfg(target_os = "linux")]
pub fn capture(picker: Option<std::io::PipeReader>) -> Result<Option<Frame>, String> {
    if let Some(cancel) = picker {
        linux::choose(cancel)
            .map_err(|e| format!("Could not use the desktop screenshot picker. {e}"))
    } else {
        linux::focused()
            .map(Some)
            .map_err(|e| format!("Could not capture the focused window. {e}"))
    }
}

#[cfg(any(target_os = "windows", target_os = "macos"))]
pub fn capture(_: Option<std::io::PipeReader>) -> Result<Option<Frame>, String> {
    let windows = xcap::Window::all().map_err(|e| format!("Could not list windows. {e}"))?;
    let window = windows
        .into_iter()
        .find(|w| w.is_focused().unwrap_or(false) && !w.is_minimized().unwrap_or(true))
        .ok_or("Focus a window and check screen recording permissions.")?;
    let app = window.app_name().unwrap_or_default();
    let title = window.title().unwrap_or_default();
    check_size(window.width().unwrap_or(0), window.height().unwrap_or(0))?;
    let pixels = window
        .capture_image()
        .map_err(|_| "Window capture failed. Check screen recording permissions.")?;
    let (width, height) = pixels.dimensions();
    Ok(Some(Frame {
        width,
        height,
        rgba: pixels.into_raw(),
        app,
        title,
    }))
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
pub fn capture(_: Option<std::io::PipeReader>) -> Result<Option<Frame>, String> {
    Err("Screen capture isn’t available on this platform.".into())
}
