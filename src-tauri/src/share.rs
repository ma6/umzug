//! The share menu of macOS for the report: the person picks Mail,
//! Messages, AirDrop … and sends the two files to someone who helps. Only
//! files Umzug wrote are offered; the report holds no passwords.

use std::path::PathBuf;

/// Where the button is, in CSS pixels of the page: the menu opens below it.
#[derive(Debug, Clone, Copy, serde::Deserialize)]
pub struct Anchor {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[cfg(target_os = "macos")]
mod mac {
    use super::Anchor;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::MainThreadMarker;
    use objc2_app_kit::{NSSharingServicePicker, NSView};
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};
    use std::cell::RefCell;
    use std::path::PathBuf;

    thread_local! {
        /// The open menu; AppKit keeps no strong reference of its own.
        static PICKER: RefCell<Option<Retained<NSSharingServicePicker>>> = const { RefCell::new(None) };
    }

    /// Shows the menu at `anchor` in `webview` (a `WKWebView`, whose
    /// coordinates run top-down like the page's). Main thread only.
    pub fn show(webview: *mut std::ffi::c_void, files: &[PathBuf], anchor: Anchor) {
        let Some(mtm) = MainThreadMarker::new() else { return };
        if webview.is_null() {
            return;
        }
        // SAFETY: Tauri hands over its WKWebView, an NSView that lives
        // while the window does; this runs on the main thread.
        let view: &NSView = unsafe { &*(webview as *const NSView) };
        let urls: Vec<Retained<AnyObject>> = files
            .iter()
            .map(|path| Retained::into_super(Retained::into_super(NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())))))
            .collect();
        let items = NSArray::from_retained_slice(&urls);
        // SAFETY: file URLs are pasteboard-writable items, as required.
        let picker = unsafe { NSSharingServicePicker::initWithItems(mtm.alloc(), &items) };
        let rect = NSRect::new(NSPoint::new(anchor.x, anchor.y), NSSize::new(anchor.width, anchor.height));
        // The web view is flipped: its larger y is lower on screen.
        picker.showRelativeToRect_ofView_preferredEdge(rect, view, NSRectEdge::MaxY);
        PICKER.with(|p| *p.borrow_mut() = Some(picker));
    }
}

/// Opens the share menu for `files` in the main window, below `anchor`.
/// Does nothing on other systems.
pub fn share(app: &tauri::AppHandle, files: Vec<PathBuf>, anchor: Anchor) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use tauri::Manager;
        let window = app.get_webview_window("main").ok_or("no main window")?;
        window.with_webview(move |webview| mac::show(webview.inner(), &files, anchor)).map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (app, files, anchor);
        Ok(())
    }
}
